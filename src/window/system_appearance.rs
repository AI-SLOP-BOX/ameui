//! Opt-in `SystemAppearance` parser and desktop-environment preset layer (`#605`).
//!
//! Ownership (#3288): this module is the pure host-fed parser/resolver; the OS
//! accent-colour contract lives in `crate::platform::system_accent`.
//!
//! Parses inputs from `org.freedesktop.portal.Settings`, `XDG_CURRENT_DESKTOP`,
//! and `/etc/os-release` without performing I/O or shelling out, so hosts and
//! tests can feed live or mocked values into one deterministic resolver.

/// Preferred color scheme reported by the OS portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorSchemePreference {
    #[default]
    NoPreference,
    Dark,
    Light,
}

/// Contrast preference reported by the OS portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContrastPreference {
    #[default]
    Normal,
    High,
}

/// Dialog button ordering convention derived from `XDG_CURRENT_DESKTOP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DialogButtonOrder {
    /// Cancel on the left, primary action on the right (GNOME / macOS style).
    #[default]
    CancelPrimary,
    /// Primary action on the left, cancel on the right (Windows / KDE classic).
    PrimaryCancel,
}

/// UI density preset derived from the desktop environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppearanceDensity {
    #[default]
    Default,
    Compact,
    Spacious,
}

/// Resolved desktop appearance profile keeping Obsidian/Alabaster as default.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemAppearance {
    pub color_scheme: ColorSchemePreference,
    /// Optional sRGB accent color in `0.0..=1.0`.
    pub accent_rgb: Option<[f32; 3]>,
    pub contrast: ContrastPreference,
    pub reduced_motion: bool,
    pub dialog_button_order: DialogButtonOrder,
    pub corner_radius_px: f32,
    pub density: AppearanceDensity,
    pub os_id: Option<String>,
}

impl Default for SystemAppearance {
    fn default() -> Self {
        Self {
            color_scheme: ColorSchemePreference::NoPreference,
            accent_rgb: None,
            contrast: ContrastPreference::Normal,
            reduced_motion: false,
            dialog_button_order: DialogButtonOrder::CancelPrimary,
            corner_radius_px: 8.0,
            density: AppearanceDensity::Default,
            os_id: None,
        }
    }
}

/// Maps XDG Desktop Portal `color-scheme` numeric code (`0`/`1`/`2`).
#[must_use]
pub fn parse_portal_color_scheme(code: u32) -> ColorSchemePreference {
    match code {
        1 => ColorSchemePreference::Dark,
        2 => ColorSchemePreference::Light,
        _ => ColorSchemePreference::NoPreference,
    }
}

/// Maps XDG Desktop Portal `contrast` numeric code (`0`/`1`).
#[must_use]
pub fn parse_portal_contrast(code: u32) -> ContrastPreference {
    match code {
        1 => ContrastPreference::High,
        _ => ContrastPreference::Normal,
    }
}

/// Sanitizes an XDG portal `accent-color` RGB tuple into `0.0..=1.0`.
#[must_use]
pub fn sanitize_accent_rgb(rgb: [f32; 3]) -> Option<[f32; 3]> {
    if rgb.iter().all(|c| c.is_finite()) {
        Some([
            rgb[0].clamp(0.0, 1.0),
            rgb[1].clamp(0.0, 1.0),
            rgb[2].clamp(0.0, 1.0),
        ])
    } else {
        None
    }
}

/// Derives desktop conventions from `XDG_CURRENT_DESKTOP` (colon-separated).
#[must_use]
pub fn desktop_preset(xdg_current_desktop: &str) -> (DialogButtonOrder, f32, AppearanceDensity) {
    let lower = xdg_current_desktop.to_ascii_lowercase();
    for entry in lower.split(':') {
        let name = entry.trim();
        if name.contains("gnome") || name.contains("ubuntu") {
            return (
                DialogButtonOrder::CancelPrimary,
                12.0,
                AppearanceDensity::Spacious,
            );
        }
        if name.contains("kde") || name.contains("plasma") {
            return (
                DialogButtonOrder::PrimaryCancel,
                6.0,
                AppearanceDensity::Compact,
            );
        }
        if name.contains("xfce") || name.contains("sway") || name.contains("hyprland") {
            return (
                DialogButtonOrder::CancelPrimary,
                4.0,
                AppearanceDensity::Compact,
            );
        }
    }
    (
        DialogButtonOrder::CancelPrimary,
        8.0,
        AppearanceDensity::Default,
    )
}

/// Parses the `ID=` field from `/etc/os-release` text.
#[must_use]
pub fn parse_os_release_id(contents: &str) -> Option<String> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("ID=") {
            let unquoted = rest.trim().trim_matches('"').trim_matches('\'');
            if !unquoted.is_empty() {
                return Some(unquoted.to_ascii_lowercase());
            }
        }
    }
    None
}

/// Returns whether the user or OS requests reduced surface transparency (#959).
///
/// Backed by the single authoritative store in
/// `crate::platform::reduced_transparency` (#1386).
#[must_use]
pub fn prefers_reduced_transparency() -> bool {
    crate::platform::prefers_reduced_transparency()
}

/// Records the OS/user reduced-transparency accessibility preference (#959).
///
/// Delegates to `crate::platform::reduced_transparency` so window and content
/// policies stay synchronized (#1386).
static PREFERS_REDUCED_MOTION: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Returns whether the OS/user requests reduced motion (#1387).
#[must_use]
pub fn prefers_reduced_motion() -> bool {
    PREFERS_REDUCED_MOTION.load(std::sync::atomic::Ordering::Relaxed)
}

/// Records the OS/user reduced-motion accessibility preference (#1387).
static PREFERS_INCREASED_CONTRAST: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Returns whether the OS/user requests increased contrast (#1388).
#[must_use]
pub fn prefers_increased_contrast() -> bool {
    PREFERS_INCREASED_CONTRAST.load(std::sync::atomic::Ordering::Relaxed)
}

/// Records the OS/user increased-contrast accessibility preference (#1388).
pub fn set_prefers_increased_contrast(enabled: bool) {
    PREFERS_INCREASED_CONTRAST.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// Resolves the effective high-contrast paint flag from the app's declared
/// adaptation, the host-reported increased-contrast preference, and the
/// OS-level high-contrast detection.
#[must_use]
pub fn effective_high_contrast(declared: bool) -> bool {
    declared || prefers_increased_contrast() || crate::platform::detect_os_high_contrast()
}

pub fn set_prefers_reduced_motion(enabled: bool) {
    PREFERS_REDUCED_MOTION.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

pub fn set_prefers_reduced_transparency(enabled: bool) {
    let _ = crate::platform::set_prefers_reduced_transparency(enabled);
}

/// Resolves effective surface alpha honoring `reduced_transparency` (#959).
///
/// When `reduced_transparency` is enabled, translucent glass/blur/acrylic
/// surfaces fall back to solid opaque (`1.0`). Non-finite inputs also fall
/// back to `1.0`.
#[must_use]
pub fn resolve_surface_opacity(requested_alpha: f32, reduced_transparency: bool) -> f32 {
    if reduced_transparency || !requested_alpha.is_finite() {
        1.0
    } else {
        requested_alpha.clamp(0.0, 1.0)
    }
}

impl SystemAppearance {
    /// Builds a resolved profile from raw portal/environment inputs.
    #[must_use]
    pub fn from_sources(
        portal_color_scheme: Option<u32>,
        portal_accent_rgb: Option<[f32; 3]>,
        portal_contrast: Option<u32>,
        reduced_motion: bool,
        xdg_current_desktop: Option<&str>,
        os_release_contents: Option<&str>,
    ) -> Self {
        let (dialog_button_order, corner_radius_px, density) =
            xdg_current_desktop.map(desktop_preset).unwrap_or((
                DialogButtonOrder::CancelPrimary,
                8.0,
                AppearanceDensity::Default,
            ));
        Self {
            color_scheme: portal_color_scheme
                .map(parse_portal_color_scheme)
                .unwrap_or(ColorSchemePreference::NoPreference),
            accent_rgb: portal_accent_rgb.and_then(sanitize_accent_rgb),
            contrast: portal_contrast
                .map(parse_portal_contrast)
                .unwrap_or(ContrastPreference::Normal),
            reduced_motion,
            dialog_button_order,
            corner_radius_px,
            density,
            os_id: os_release_contents.and_then(parse_os_release_id),
        }
    }

    /// Returns the base theme preset name (`"obsidian"` or `"alabaster"`).
    #[must_use]
    pub fn base_theme_preset(&self) -> &'static str {
        match self.color_scheme {
            ColorSchemePreference::Light => "alabaster",
            ColorSchemePreference::Dark | ColorSchemePreference::NoPreference => "obsidian",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_gnome_dark_high_contrast_from_portal_and_env() {
        let app = SystemAppearance::from_sources(
            Some(1),
            Some([0.2, 1.4, -0.1]),
            Some(1),
            true,
            Some("ubuntu:GNOME"),
            Some("NAME=\"Ubuntu\"\nID=ubuntu\n"),
        );
        assert_eq!(app.color_scheme, ColorSchemePreference::Dark);
        assert_eq!(app.base_theme_preset(), "obsidian");
        assert_eq!(app.accent_rgb, Some([0.2, 1.0, 0.0]));
        assert_eq!(app.contrast, ContrastPreference::High);
        assert!(app.reduced_motion);
        assert_eq!(app.dialog_button_order, DialogButtonOrder::CancelPrimary);
        assert_eq!(app.corner_radius_px, 12.0);
        assert_eq!(app.density, AppearanceDensity::Spacious);
        assert_eq!(app.os_id.as_deref(), Some("ubuntu"));
    }

    #[test]
    fn resolves_surface_opacity_for_reduced_transparency() {
        assert_eq!(resolve_surface_opacity(0.65, false), 0.65);
        assert_eq!(resolve_surface_opacity(0.65, true), 1.0);
        assert_eq!(resolve_surface_opacity(1.5, false), 1.0);
        assert_eq!(resolve_surface_opacity(-0.2, false), 0.0);
        assert_eq!(resolve_surface_opacity(f32::NAN, false), 1.0);
    }

    #[test]
    fn resolves_kde_light_and_defaults_to_obsidian_when_unset() {
        let kde = SystemAppearance::from_sources(Some(2), None, Some(0), false, Some("KDE"), None);
        assert_eq!(kde.base_theme_preset(), "alabaster");
        assert_eq!(kde.dialog_button_order, DialogButtonOrder::PrimaryCancel);
        assert_eq!(kde.density, AppearanceDensity::Compact);

        let fallback = SystemAppearance::from_sources(
            None,
            Some([f32::NAN, 0.5, 0.5]),
            None,
            false,
            None,
            None,
        );
        assert_eq!(fallback.base_theme_preset(), "obsidian");
        assert_eq!(fallback.accent_rgb, None);
    }
}

#[cfg(test)]
mod unified_reduced_transparency_tests {
    #[test]
    fn both_reduced_transparency_apis_share_single_store() {
        crate::platform::clear_prefers_reduced_transparency();
        crate::system_appearance::set_prefers_reduced_transparency(true);
        assert!(crate::platform::prefers_reduced_transparency());
        assert!(crate::system_appearance::prefers_reduced_transparency());

        let _ = crate::platform::set_prefers_reduced_transparency(false);
        assert!(!crate::system_appearance::prefers_reduced_transparency());
        assert!(!crate::platform::prefers_reduced_transparency());
    }

    #[test]
    fn reduced_motion_preference_round_trips() {
        crate::system_appearance::set_prefers_reduced_motion(true);
        assert!(crate::system_appearance::prefers_reduced_motion());
        crate::system_appearance::set_prefers_reduced_motion(false);
        assert!(!crate::system_appearance::prefers_reduced_motion());
    }

    #[test]
    fn increased_contrast_preference_round_trips() {
        crate::system_appearance::set_prefers_increased_contrast(true);
        assert!(crate::system_appearance::prefers_increased_contrast());
        crate::system_appearance::set_prefers_increased_contrast(false);
        assert!(!crate::system_appearance::prefers_increased_contrast());
    }

    #[test]
    fn increased_contrast_preference_enables_effective_high_contrast() {
        crate::system_appearance::set_prefers_increased_contrast(true);
        assert!(crate::system_appearance::effective_high_contrast(false));
        crate::system_appearance::set_prefers_increased_contrast(false);
        assert!(crate::system_appearance::effective_high_contrast(true));
    }
}
