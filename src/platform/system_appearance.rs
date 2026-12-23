//! Opt-in system appearance detection (`#605`).
//!
//! Reads `XDG_CURRENT_DESKTOP`, `/etc/os-release`, and portal-style settings
//! values (`color-scheme`, `accent-color`, `contrast`, `reduced-motion`) while
//! leaving AmeUI's Obsidian/Alabaster theme untouched unless the caller opts in.

/// Desktop environment family inferred from `XDG_CURRENT_DESKTOP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DesktopEnvironment {
    Gnome,
    Kde,
    Cosmic,
    Hyprland,
    MacOs,
    Windows,
    #[default]
    Unknown,
}

/// Dialog action button ordering convention for a desktop environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogButtonOrder {
    /// Cancel on the left, primary/confirm on the right (macOS, GNOME).
    CancelThenPrimary,
    /// Primary/confirm on the left, cancel on the right (Windows, KDE default).
    PrimaryThenCancel,
}

/// Preferred color scheme reported by the OS / portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreferredColorScheme {
    #[default]
    NoPreference,
    Dark,
    Light,
}

/// Opt-in snapshot of platform appearance preferences.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemAppearance {
    pub color_scheme: PreferredColorScheme,
    /// Normalized sRGB accent color (`[r, g, b]` in `0.0..=1.0`).
    pub accent_color: Option<[f32; 3]>,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub desktop: DesktopEnvironment,
    /// Distribution identifier from `/etc/os-release` `ID=...` (e.g. `ubuntu`, `fedora`).
    pub os_id: Option<String>,
}

impl Default for SystemAppearance {
    fn default() -> Self {
        Self {
            color_scheme: PreferredColorScheme::NoPreference,
            accent_color: None,
            high_contrast: false,
            reduced_motion: false,
            desktop: DesktopEnvironment::Unknown,
            os_id: None,
        }
    }
}

impl SystemAppearance {
    /// Dialog button ordering convention matching the detected desktop.
    pub const fn dialog_button_order(&self) -> DialogButtonOrder {
        match self.desktop {
            DesktopEnvironment::Windows | DesktopEnvironment::Kde => {
                DialogButtonOrder::PrimaryThenCancel
            }
            DesktopEnvironment::Gnome
            | DesktopEnvironment::Cosmic
            | DesktopEnvironment::Hyprland
            | DesktopEnvironment::MacOs
            | DesktopEnvironment::Unknown => DialogButtonOrder::CancelThenPrimary,
        }
    }

    /// Suggested corner radius (logical px) aligned with the desktop preset.
    pub const fn suggested_radius_px(&self) -> f32 {
        match self.desktop {
            DesktopEnvironment::Gnome | DesktopEnvironment::MacOs => 10.0,
            DesktopEnvironment::Kde => 6.0,
            DesktopEnvironment::Windows => 8.0,
            DesktopEnvironment::Cosmic | DesktopEnvironment::Hyprland => 8.0,
            DesktopEnvironment::Unknown => 8.0,
        }
    }

    /// Detect appearance from process environment and `/etc/os-release`.
    ///
    /// Pure/offline safe: never blocks on D-Bus if unavailable.
    pub fn detect() -> Self {
        let mut appearance = Self::default();
        if let Ok(xdg) = std::env::var("XDG_CURRENT_DESKTOP") {
            appearance.desktop = parse_xdg_current_desktop(&xdg);
        } else if cfg!(target_os = "macos") {
            appearance.desktop = DesktopEnvironment::MacOs;
        } else if cfg!(target_os = "windows") {
            appearance.desktop = DesktopEnvironment::Windows;
        }
        if let Ok(os_release) = std::fs::read_to_string("/etc/os-release") {
            appearance.os_id = parse_os_release_id(&os_release);
        }
        appearance
    }
}

/// Parse `XDG_CURRENT_DESKTOP` (colon-separated list such as `ubuntu:GNOME`).
pub fn parse_xdg_current_desktop(raw: &str) -> DesktopEnvironment {
    for part in raw.split(':').map(|s| s.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "gnome" | "ubuntu" | "gnome-classic" | "pantheon" => {
                return DesktopEnvironment::Gnome;
            }
            "kde" | "plasma" => return DesktopEnvironment::Kde,
            "cosmic" => return DesktopEnvironment::Cosmic,
            "hyprland" => return DesktopEnvironment::Hyprland,
            _ => {}
        }
    }
    DesktopEnvironment::Unknown
}

/// Parse `ID=...` from `/etc/os-release` contents, stripping optional quotes.
pub fn parse_os_release_id(content: &str) -> Option<String> {
    content.lines().find_map(|line| {
        let trimmed = line.trim();
        let value = trimmed.strip_prefix("ID=")?;
        let unquoted = value.trim().trim_matches('"').trim_matches('\'');
        (!unquoted.is_empty()).then(|| unquoted.to_ascii_lowercase())
    })
}

/// Parse `org.freedesktop.portal.Settings` `color-scheme` integer value.
/// (`0` = no preference, `1` = prefer dark, `2` = prefer light).
pub const fn parse_portal_color_scheme(value: u32) -> PreferredColorScheme {
    match value {
        1 => PreferredColorScheme::Dark,
        2 => PreferredColorScheme::Light,
        _ => PreferredColorScheme::NoPreference,
    }
}

/// Clamp and validate `org.freedesktop.portal.Settings` `accent-color` RGB triple.
pub fn parse_portal_accent_color(rgb: [f64; 3]) -> Option<[f32; 3]> {
    if rgb.iter().any(|c| !c.is_finite()) {
        return None;
    }
    Some([
        rgb[0].clamp(0.0, 1.0) as f32,
        rgb[1].clamp(0.0, 1.0) as f32,
        rgb[2].clamp(0.0, 1.0) as f32,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xdg_current_desktop_and_os_release_id() {
        assert_eq!(
            parse_xdg_current_desktop("ubuntu:GNOME"),
            DesktopEnvironment::Gnome
        );
        assert_eq!(parse_xdg_current_desktop("KDE"), DesktopEnvironment::Kde);
        assert_eq!(
            parse_xdg_current_desktop("COSMIC"),
            DesktopEnvironment::Cosmic
        );
        assert_eq!(
            parse_xdg_current_desktop("Hyprland"),
            DesktopEnvironment::Hyprland
        );
        assert_eq!(
            parse_xdg_current_desktop("sway"),
            DesktopEnvironment::Unknown
        );

        let sample = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=41\n";
        assert_eq!(parse_os_release_id(sample).as_deref(), Some("fedora"));
        assert_eq!(
            parse_os_release_id("ID=\"Ubuntu\"\n").as_deref(),
            Some("ubuntu")
        );
    }

    #[test]
    fn maps_portal_color_scheme_and_accent_color() {
        assert_eq!(parse_portal_color_scheme(1), PreferredColorScheme::Dark);
        assert_eq!(parse_portal_color_scheme(2), PreferredColorScheme::Light);
        assert_eq!(
            parse_portal_color_scheme(0),
            PreferredColorScheme::NoPreference
        );
        assert_eq!(
            parse_portal_accent_color([0.2, 1.4, -0.1]),
            Some([0.2, 1.0, 0.0])
        );
        assert_eq!(parse_portal_accent_color([f64::NAN, 0.5, 0.5]), None);
    }

    #[test]
    fn dialog_button_order_matches_desktop_convention() {
        let gnome = SystemAppearance {
            desktop: DesktopEnvironment::Gnome,
            ..Default::default()
        };
        let kde = SystemAppearance {
            desktop: DesktopEnvironment::Kde,
            ..Default::default()
        };
        assert_eq!(
            gnome.dialog_button_order(),
            DialogButtonOrder::CancelThenPrimary
        );
        assert_eq!(
            kde.dialog_button_order(),
            DialogButtonOrder::PrimaryThenCancel
        );
    }
}
