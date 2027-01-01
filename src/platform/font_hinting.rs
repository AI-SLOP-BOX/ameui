//! Cross-platform font hinting mode configuration (#960).
//!
//! Allows apps and platform backends to select a hinting strength (`None`,
//! `Slight`, `Full`, or `SystemDefault`) and resolve `SystemDefault` cleanly
//! for the active OS convention (`None` on macOS/iOS, `Slight` elsewhere).

/// Configurable font rasterizer hinting strength.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontHintingMode {
    /// Disable grid-fitting for smooth, shape-faithful outlines (macOS style).
    None,
    /// Hint primarily along the vertical axis for crisp baselines with natural spacing.
    Slight,
    /// Aggressive horizontal and vertical grid-fitting (classic 1x monitor style).
    Full,
    /// Defer to the host operating system's standard hinting convention.
    #[default]
    SystemDefault,
}

impl FontHintingMode {
    /// All supported hinting modes in canonical cycle order.
    pub const ALL: [Self; 4] = [Self::SystemDefault, Self::None, Self::Slight, Self::Full];

    /// Resolve `SystemDefault` into a concrete hinting mode for a target OS name
    /// (as returned by `std::env::consts::OS`).
    pub const fn resolve_for_os(self, os: &str) -> Self {
        match self {
            Self::SystemDefault => {
                if matches_str(os, "macos") || matches_str(os, "ios") {
                    Self::None
                } else {
                    Self::Slight
                }
            }
            other => other,
        }
    }

    /// Resolve `SystemDefault` for the current compilation target.
    pub const fn resolve(self) -> Self {
        self.resolve_for_os(std::env::consts::OS)
    }

    /// Returns `true` when this mode explicitly enables glyph grid-fitting.
    pub const fn is_grid_fitted(self) -> bool {
        matches!(self, Self::Slight | Self::Full)
    }

    /// Returns `true` when this mode defers to the host OS convention.
    pub const fn is_system_default(self) -> bool {
        matches!(self, Self::SystemDefault)
    }

    /// Returns `true` when hinting is applied primarily along the vertical axis.
    pub const fn vertical_only(self) -> bool {
        matches!(self, Self::Slight)
    }

    /// Advances to the next hinting mode in [`Self::ALL`] order.
    pub const fn next(self) -> Self {
        match self {
            Self::SystemDefault => Self::None,
            Self::None => Self::Slight,
            Self::Slight => Self::Full,
            Self::Full => Self::SystemDefault,
        }
    }

    /// Canonical lowercase identifier for serialization / config files.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Slight => "slight",
            Self::Full => "full",
            Self::SystemDefault => "system_default",
        }
    }

    /// Parse a hinting mode identifier (case-insensitive, surrounding whitespace ignored).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" | "off" => Some(Self::None),
            "slight" | "light" => Some(Self::Slight),
            "full" | "strong" => Some(Self::Full),
            "system" | "system_default" | "default" | "auto" => Some(Self::SystemDefault),
            _ => None,
        }
    }
}

const fn matches_str(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

fn to_core(mode: FontHintingMode) -> crate::font::FontHintingMode {
    match mode {
        FontHintingMode::None => crate::font::FontHintingMode::None,
        FontHintingMode::Slight => crate::font::FontHintingMode::Slight,
        FontHintingMode::Full => crate::font::FontHintingMode::Full,
        FontHintingMode::SystemDefault => crate::font::FontHintingMode::SystemDefault,
    }
}

fn from_core(mode: crate::font::FontHintingMode) -> FontHintingMode {
    match mode {
        crate::font::FontHintingMode::None => FontHintingMode::None,
        crate::font::FontHintingMode::Slight => FontHintingMode::Slight,
        crate::font::FontHintingMode::Full => FontHintingMode::Full,
        crate::font::FontHintingMode::SystemDefault => FontHintingMode::SystemDefault,
    }
}

/// Returns the currently configured font hinting mode.
pub fn font_hinting_mode() -> FontHintingMode {
    from_core(crate::font::font_hinting_mode())
}

/// Returns the concrete font hinting mode after resolving `SystemDefault`.
pub fn effective_font_hinting_mode() -> FontHintingMode {
    font_hinting_mode().resolve()
}

/// Updates the global font hinting mode preference.
pub fn set_font_hinting_mode(mode: FontHintingMode) {
    crate::font::set_font_hinting_mode(to_core(mode));
}

/// Resets the font hinting mode back to `FontHintingMode::SystemDefault`.
pub fn reset_font_hinting_mode() {
    set_font_hinting_mode(FontHintingMode::SystemDefault);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn resolves_system_default_by_os() {
        assert_eq!(
            FontHintingMode::SystemDefault.resolve_for_os("macos"),
            FontHintingMode::None
        );
        assert_eq!(
            FontHintingMode::SystemDefault.resolve_for_os("ios"),
            FontHintingMode::None
        );
        assert_eq!(
            FontHintingMode::SystemDefault.resolve_for_os("linux"),
            FontHintingMode::Slight
        );
        assert_eq!(
            FontHintingMode::SystemDefault.resolve_for_os("windows"),
            FontHintingMode::Slight
        );
        assert_eq!(
            FontHintingMode::Full.resolve_for_os("macos"),
            FontHintingMode::Full
        );
    }

    #[test]
    fn inspects_and_cycles_hinting_modes() {
        assert!(FontHintingMode::SystemDefault.is_system_default());
        assert!(!FontHintingMode::None.is_grid_fitted());
        assert!(FontHintingMode::Slight.is_grid_fitted());
        assert!(FontHintingMode::Full.is_grid_fitted());
        assert!(FontHintingMode::Slight.vertical_only());
        assert!(!FontHintingMode::Full.vertical_only());

        let mut mode = FontHintingMode::ALL[0];
        for expected in FontHintingMode::ALL.iter().skip(1) {
            mode = mode.next();
            assert_eq!(mode, *expected);
        }
        assert_eq!(mode.next(), FontHintingMode::SystemDefault);
    }

    #[test]
    fn parses_and_stores_hinting_mode() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_font_hinting_mode();
        assert_eq!(font_hinting_mode(), FontHintingMode::SystemDefault);
        assert_eq!(
            FontHintingMode::parse(" Slight "),
            Some(FontHintingMode::Slight)
        );
        assert_eq!(FontHintingMode::parse("FULL"), Some(FontHintingMode::Full));
        assert_eq!(FontHintingMode::parse("off"), Some(FontHintingMode::None));
        assert_eq!(
            FontHintingMode::parse("auto"),
            Some(FontHintingMode::SystemDefault)
        );
        assert_eq!(FontHintingMode::parse("unknown"), None);

        set_font_hinting_mode(FontHintingMode::Full);
        assert_eq!(font_hinting_mode(), FontHintingMode::Full);
        assert_eq!(effective_font_hinting_mode(), FontHintingMode::Full);
        assert_eq!(font_hinting_mode().as_str(), "full");

        reset_font_hinting_mode();
    }

    #[test]
    fn platform_and_root_hinting_setters_share_one_setting() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_font_hinting_mode();
        set_font_hinting_mode(FontHintingMode::Full);
        assert_eq!(
            crate::font::font_hinting_mode(),
            crate::font::FontHintingMode::Full,
            "the rasterizer must observe a mode set through the platform API"
        );
        crate::font::set_font_hinting_mode(crate::font::FontHintingMode::None);
        assert_eq!(
            font_hinting_mode(),
            FontHintingMode::None,
            "the platform API must observe a mode set through the root API"
        );
        reset_font_hinting_mode();
    }
}
