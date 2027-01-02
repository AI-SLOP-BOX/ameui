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

impl DesktopEnvironment {
    /// Stable lowercase identifier suitable for diagnostics and telemetry.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gnome => "gnome",
            Self::Kde => "kde",
            Self::Cosmic => "cosmic",
            Self::Hyprland => "hyprland",
            Self::MacOs => "macos",
            Self::Windows => "windows",
            Self::Unknown => "unknown",
        }
    }
}

/// Dialog action button ordering convention for a desktop environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogButtonOrder {
    /// Cancel on the left, primary/confirm on the right (macOS, GNOME).
    CancelThenPrimary,
    /// Primary/confirm on the left, cancel on the right (Windows, KDE default).
    PrimaryThenCancel,
}

/// UI spacing/control density preset aligned with desktop conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DensityPreset {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

/// Preferred color scheme reported by the OS / portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreferredColorScheme {
    #[default]
    NoPreference,
    Dark,
    Light,
}

impl PreferredColorScheme {
    /// Stable lowercase identifier matching CSS `prefers-color-scheme` values.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoPreference => "no-preference",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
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

    /// Suggested density preset aligned with the detected desktop environment.
    pub const fn suggested_density(&self) -> DensityPreset {
        match self.desktop {
            DesktopEnvironment::Kde => DensityPreset::Compact,
            DesktopEnvironment::Gnome
            | DesktopEnvironment::Cosmic
            | DesktopEnvironment::Hyprland
            | DesktopEnvironment::MacOs
            | DesktopEnvironment::Windows
            | DesktopEnvironment::Unknown => DensityPreset::Comfortable,
        }
    }

    /// Optional distribution accent preset derived from `/etc/os-release` `ID`.
    pub fn os_accent_preset(&self) -> Option<[f32; 3]> {
        let id = self.os_id.as_deref()?;
        os_release_accent_preset(id)
    }

    /// Explicit portal/system accent color, falling back to the distro preset if available.
    pub fn effective_accent_color(&self) -> Option<[f32; 3]> {
        self.accent_color.or_else(|| self.os_accent_preset())
    }

    /// Returns `true` when the OS/portal reported any explicit appearance preference.
    pub const fn has_explicit_preference(&self) -> bool {
        !matches!(self.color_scheme, PreferredColorScheme::NoPreference)
            || self.accent_color.is_some()
            || self.high_contrast
            || self.reduced_motion
    }

    /// Resolve whether dark mode should be active, falling back to `default_dark`
    /// when the OS/portal reports `NoPreference` (`#605`).
    pub const fn effective_is_dark(&self, default_dark: bool) -> bool {
        match self.color_scheme {
            PreferredColorScheme::Dark => true,
            PreferredColorScheme::Light => false,
            PreferredColorScheme::NoPreference => default_dark,
        }
    }

    /// Apply `org.freedesktop.portal.Settings` snapshot values onto this instance
    /// without mutating unrelated desktop or `/etc/os-release` fields (`#605`).
    pub fn with_portal_settings(
        mut self,
        color_scheme: u32,
        accent_rgb: Option<[f64; 3]>,
        contrast: u32,
        reduced_motion: u32,
    ) -> Self {
        self.color_scheme = parse_portal_color_scheme(color_scheme);
        if let Some(rgb) = accent_rgb.and_then(parse_portal_accent_color) {
            self.accent_color = Some(rgb);
        }
        self.high_contrast = self.high_contrast || parse_portal_contrast(contrast);
        self.reduced_motion = self.reduced_motion || parse_portal_reduced_motion(reduced_motion);
        self
    }

    /// Detect appearance from process environment, cached OS high-contrast check,
    /// and `/etc/os-release`.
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
        appearance.high_contrast = super::detect_os_high_contrast();
        if cfg!(target_os = "linux")
            && let Ok(os_release) = std::fs::read_to_string("/etc/os-release")
        {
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

/// Parse `PRETTY_NAME=...` from `/etc/os-release` contents, stripping optional quotes (`#605`).
pub fn parse_os_release_pretty_name(content: &str) -> Option<String> {
    content.lines().find_map(|line| {
        let trimmed = line.trim();
        let value = trimmed.strip_prefix("PRETTY_NAME=")?;
        let unquoted = value.trim().trim_matches('"').trim_matches('\'');
        (!unquoted.is_empty()).then(|| unquoted.to_owned())
    })
}

/// Map a normalized `/etc/os-release` `ID` value to an optional sRGB accent preset.
pub fn os_release_accent_preset(os_id: &str) -> Option<[f32; 3]> {
    match os_id.trim().to_ascii_lowercase().as_str() {
        "ubuntu" => Some([0.91, 0.33, 0.13]),
        "fedora" => Some([0.24, 0.43, 0.72]),
        "arch" => Some([0.09, 0.58, 0.82]),
        "debian" => Some([0.84, 0.03, 0.32]),
        "opensuse" | "opensuse-tumbleweed" | "opensuse-leap" => Some([0.45, 0.73, 0.15]),
        "nixos" => Some([0.32, 0.47, 0.77]),
        _ => None,
    }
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

/// Parse `org.freedesktop.portal.Settings` `contrast` integer value.
/// (`0` = no preference / normal, `1` = higher contrast).
pub const fn parse_portal_contrast(value: u32) -> bool {
    value == 1
}

/// Parse `org.freedesktop.portal.Settings` `reduced-motion` integer value.
/// (`0` = no preference, `1` = reduced motion).
pub const fn parse_portal_reduced_motion(value: u32) -> bool {
    value == 1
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
    fn maps_portal_settings_values() {
        assert_eq!(parse_portal_color_scheme(1), PreferredColorScheme::Dark);
        assert_eq!(parse_portal_color_scheme(2), PreferredColorScheme::Light);
        assert_eq!(
            parse_portal_color_scheme(0),
            PreferredColorScheme::NoPreference
        );
        assert!(parse_portal_contrast(1));
        assert!(!parse_portal_contrast(0));
        assert!(parse_portal_reduced_motion(1));
        assert!(!parse_portal_reduced_motion(0));
        assert_eq!(
            parse_portal_accent_color([0.2, 1.4, -0.1]),
            Some([0.2, 1.0, 0.0])
        );
        assert_eq!(parse_portal_accent_color([f64::NAN, 0.5, 0.5]), None);
    }

    #[test]
    fn dialog_button_order_and_density_match_desktop_convention() {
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
        assert_eq!(gnome.suggested_density(), DensityPreset::Comfortable);
        assert_eq!(
            kde.dialog_button_order(),
            DialogButtonOrder::PrimaryThenCancel
        );
        assert_eq!(kde.suggested_density(), DensityPreset::Compact);
    }

    #[test]
    fn effective_accent_prefers_portal_over_os_release_preset() {
        let distro_only = SystemAppearance {
            os_id: Some("fedora".to_owned()),
            ..Default::default()
        };
        assert_eq!(
            distro_only.effective_accent_color(),
            os_release_accent_preset("fedora")
        );

        let with_portal = SystemAppearance {
            accent_color: Some([0.1, 0.2, 0.3]),
            os_id: Some("fedora".to_owned()),
            ..Default::default()
        };
        assert_eq!(with_portal.effective_accent_color(), Some([0.1, 0.2, 0.3]));
        assert_eq!(os_release_accent_preset("unknown-distro"), None);
    }

    #[test]
    fn portal_settings_merge_and_effective_polarity() {
        let base = SystemAppearance {
            desktop: DesktopEnvironment::Kde,
            os_id: Some("arch".to_owned()),
            ..Default::default()
        };
        assert!(base.effective_is_dark(true));
        assert!(!base.effective_is_dark(false));
        assert!(!base.has_explicit_preference());
        assert_eq!(base.desktop.as_str(), "kde");
        assert_eq!(base.color_scheme.as_str(), "no-preference");

        let merged = base.with_portal_settings(2, Some([0.2, 0.4, 0.8]), 1, 1);
        assert_eq!(merged.desktop, DesktopEnvironment::Kde);
        assert_eq!(merged.os_id.as_deref(), Some("arch"));
        assert!(!merged.effective_is_dark(true));
        assert!(merged.has_explicit_preference());
        assert_eq!(merged.color_scheme.as_str(), "light");
        assert_eq!(merged.accent_color, Some([0.2, 0.4, 0.8]));
        assert!(merged.high_contrast);
        assert!(merged.reduced_motion);

        let sample = "PRETTY_NAME=\"Arch Linux\"\nID=arch\n";
        assert_eq!(
            parse_os_release_pretty_name(sample).as_deref(),
            Some("Arch Linux")
        );
    }
}
