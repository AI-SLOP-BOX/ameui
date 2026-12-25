//! Subpixel LCD / ClearType text antialiasing configuration (#957).
//!
//! Allows apps and platform backends to select `Grayscale`, `SubpixelRgb`,
//! `SubpixelBgr`, or `SystemDefault` and resolve automatically for HiDPI
//! scale factors and host OS conventions.

use std::sync::RwLock;

/// Configurable text antialiasing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAntialiasMode {
    /// Standard grayscale coverage antialiasing (recommended on HiDPI / rotated panels).
    Grayscale,
    /// Horizontal RGB subpixel LCD rendering (common on 1x desktop monitors).
    SubpixelRgb,
    /// Horizontal BGR subpixel LCD rendering.
    SubpixelBgr,
    /// Defer to OS conventions and display scale factor.
    #[default]
    SystemDefault,
}

impl TextAntialiasMode {
    /// Resolve `SystemDefault` for the target OS and logical scale factor.
    ///
    /// On HiDPI displays (`scale_factor >= 1.75`) or macOS/iOS, grayscale AA
    /// is preferred to avoid color fringing. On standard-DPI Windows/Linux
    /// monitors, `SubpixelRgb` is returned.
    pub fn resolve_for(self, os: &str, scale_factor: f32) -> Self {
        match self {
            Self::SystemDefault => {
                let hidpi = scale_factor.is_finite() && scale_factor >= 1.75;
                if hidpi || os == "macos" || os == "ios" || os == "android" {
                    Self::Grayscale
                } else {
                    Self::SubpixelRgb
                }
            }
            other => other,
        }
    }

    /// Resolve using the current target OS and the supplied scale factor.
    pub fn resolve(self, scale_factor: f32) -> Self {
        self.resolve_for(std::env::consts::OS, scale_factor)
    }

    /// Parse a mode identifier (case-insensitive).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "grayscale" | "gray" | "grey" => Some(Self::Grayscale),
            "subpixel_rgb" | "rgb" | "cleartype" => Some(Self::SubpixelRgb),
            "subpixel_bgr" | "bgr" => Some(Self::SubpixelBgr),
            "system" | "system_default" | "default" | "auto" => Some(Self::SystemDefault),
            _ => None,
        }
    }
}

static TEXT_AA_MODE: RwLock<TextAntialiasMode> = RwLock::new(TextAntialiasMode::SystemDefault);

/// Returns the currently configured text antialiasing mode.
pub fn text_antialias_mode() -> TextAntialiasMode {
    TEXT_AA_MODE
        .read()
        .map(|guard| *guard)
        .unwrap_or_default()
}

/// Updates the global text antialiasing mode preference.
pub fn set_text_antialias_mode(mode: TextAntialiasMode) {
    if let Ok(mut guard) = TEXT_AA_MODE.write() {
        *guard = mode;
    }
}

/// Resets text antialiasing mode back to `TextAntialiasMode::SystemDefault`.
pub fn reset_text_antialias_mode() {
    set_text_antialias_mode(TextAntialiasMode::SystemDefault);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn resolves_by_os_and_hidpi_scale() {
        assert_eq!(
            TextAntialiasMode::SystemDefault.resolve_for("windows", 1.0),
            TextAntialiasMode::SubpixelRgb
        );
        assert_eq!(
            TextAntialiasMode::SystemDefault.resolve_for("linux", 1.0),
            TextAntialiasMode::SubpixelRgb
        );
        assert_eq!(
            TextAntialiasMode::SystemDefault.resolve_for("windows", 2.0),
            TextAntialiasMode::Grayscale
        );
        assert_eq!(
            TextAntialiasMode::SystemDefault.resolve_for("macos", 1.0),
            TextAntialiasMode::Grayscale
        );
        assert_eq!(
            TextAntialiasMode::SubpixelBgr.resolve_for("macos", 2.0),
            TextAntialiasMode::SubpixelBgr
        );
    }

    #[test]
    fn parses_and_updates_global_mode() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_text_antialias_mode();
        assert_eq!(text_antialias_mode(), TextAntialiasMode::SystemDefault);
        assert_eq!(
            TextAntialiasMode::parse("cleartype"),
            Some(TextAntialiasMode::SubpixelRgb)
        );
        assert_eq!(
            TextAntialiasMode::parse("BGR"),
            Some(TextAntialiasMode::SubpixelBgr)
        );
        assert_eq!(TextAntialiasMode::parse("invalid"), None);

        set_text_antialias_mode(TextAntialiasMode::Grayscale);
        assert_eq!(text_antialias_mode(), TextAntialiasMode::Grayscale);
        reset_text_antialias_mode();
    }
}
