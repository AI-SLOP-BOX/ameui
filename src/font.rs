//! Validated embedded font assets for Ame applications.

use std::collections::{BTreeSet, HashMap};

/// Font rasterizer hinting strength configuration (#960).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FontHintingMode {
    None,
    Slight,
    Full,
    #[default]
    SystemDefault,
}

impl FontHintingMode {
    /// Returns whether glyph hinting is enabled for this mode.
    #[must_use]
    pub const fn is_hinted(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Resolves `SystemDefault` to a concrete platform default
    /// (`None` on macOS for smooth text, `Slight` elsewhere).
    #[must_use]
    pub const fn resolve_for_platform(self, platform: crate::platform::DesktopPlatform) -> Self {
        match self {
            Self::SystemDefault => match platform {
                crate::platform::DesktopPlatform::MacOs => Self::None,
                _ => Self::Slight,
            },
            explicit => explicit,
        }
    }

    /// Packs the hinting mode into a compact integer code.
    #[must_use]
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Slight => 1,
            Self::Full => 2,
            Self::SystemDefault => 3,
        }
    }

    /// Restores a hinting mode from [`Self::to_u8`].
    #[must_use]
    pub const fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::None,
            1 => Self::Slight,
            2 => Self::Full,
            _ => Self::SystemDefault,
        }
    }
}

static FONT_HINTING_MODE: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(FontHintingMode::SystemDefault.to_u8());

/// Returns the current app-wide font hinting mode (#960).
#[must_use]
pub fn font_hinting_mode() -> FontHintingMode {
    FontHintingMode::from_u8(FONT_HINTING_MODE.load(std::sync::atomic::Ordering::Relaxed))
}

/// Sets the app-wide font hinting mode (#960).
pub fn set_font_hinting_mode(mode: FontHintingMode) {
    FONT_HINTING_MODE.store(mode.to_u8(), std::sync::atomic::Ordering::Relaxed);
}

/// Unicode script bucket used by a declarative [`FontProfile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontScript {
    Latin,
    Japanese,
    Chinese,
    Korean,
    Arabic,
    Hebrew,
    Cyrillic,
    Greek,
    Devanagari,
    Thai,
}

/// A script-specific family and visual height multiplier (1000 = 1.0x).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFaceSpec {
    pub family: String,
    pub height_per_mille: u16,
}

/// App-wide font rules. Unmapped scripts fall back to `App::font_family` or
/// AmeUI's platform UI family; explicit per-span family settings take priority.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontProfile {
    pub default_family: Option<String>,
    pub scripts: HashMap<FontScript, FontFaceSpec>,
}

impl FontProfile {
    pub fn family(&self, script: FontScript) -> Option<&str> {
        self.scripts.get(&script).map(|face| face.family.as_str())
    }

    pub fn height_per_mille(&self, script: FontScript) -> u16 {
        self.scripts
            .get(&script)
            .map_or(1000, |face| face.height_per_mille)
    }
}

/// Owned custom font bytes plus the family names exposed by those font files.
///
/// Store this on the app and return [`Self::font_data`] from [`crate::app::App::font_data`].
/// The runtime registers every face before the first frame is rendered.
#[derive(Debug, Clone, Default)]
pub struct FontRegistry {
    fonts: Vec<Box<[u8]>>,
    families: Vec<String>,
}

/// A font could not be registered from the supplied bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRegistrationError {
    EmptyData,
    NoReadableFaces,
}

impl std::fmt::Display for FontRegistrationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyData => formatter.write_str("font data is empty"),
            Self::NoReadableFaces => {
                formatter.write_str("font data contains no readable font faces")
            }
        }
    }
}

impl std::error::Error for FontRegistrationError {}

impl FontRegistry {
    /// Validate and retain a TTF/OTF font file for the Ame rendering runtime.
    /// Returns the family names found in the file so one can be selected with
    /// [`crate::app::App::font_family`] or a per-run `.font_family("...")`
    /// text modifier. Collection fonts can expose multiple faces and family names.
    pub fn load_font(
        &mut self,
        data: impl AsRef<[u8]>,
    ) -> Result<Vec<String>, FontRegistrationError> {
        let data = data.as_ref();
        if data.is_empty() {
            return Err(FontRegistrationError::EmptyData);
        }

        // Build the face list from an isolated Fontique collection that contains only
        // the submitted data so that unreadable files fail immediately.
        let mut collection =
            parley::fontique::Collection::new(parley::fontique::CollectionOptions::default());
        let font_infos = collection.register_fonts(data.to_vec().into(), None);
        let mut families = BTreeSet::new();
        for (family_id, _) in font_infos {
            if let Some(name) = collection.family_name(family_id) {
                families.insert(name.to_owned());
            }
        }
        if families.is_empty() {
            return Err(FontRegistrationError::NoReadableFaces);
        }

        let families = families.into_iter().collect::<Vec<_>>();
        for family in &families {
            if !self.families.contains(family) {
                self.families.push(family.clone());
            }
        }
        self.fonts.push(data.into());
        Ok(families)
    }

    /// Borrow the font files in registration order for `App::font_data`.
    pub fn font_data(&self) -> Vec<&[u8]> {
        self.fonts.iter().map(AsRef::as_ref).collect()
    }

    /// Registered family names in first-registration order.
    pub fn family_names(&self) -> impl ExactSizeIterator<Item = &str> {
        self.families.iter().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.fonts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{FontRegistrationError, FontRegistry};

    #[test]
    fn load_font_reports_families_and_keeps_owned_bytes() {
        let mut fonts = FontRegistry::default();
        let families = fonts
            .load_font(include_bytes!(
                "../tests/fixtures/fonts/FiraMono-Medium.ttf"
            ))
            .expect("fixture font should register");
        assert!(families.iter().any(|family| family == "Fira Mono"));
        assert_eq!(fonts.family_names().collect::<Vec<_>>(), ["Fira Mono"]);
        assert_eq!(fonts.len(), 1);
        assert!(!fonts.is_empty());
        assert_eq!(
            fonts.font_data()[0].len(),
            include_bytes!("../tests/fixtures/fonts/FiraMono-Medium.ttf").len()
        );
    }

    #[test]
    fn font_hinting_mode_round_trips_and_resolves_platform_defaults() {
        use super::FontHintingMode;
        use crate::platform::DesktopPlatform;

        assert_eq!(FontHintingMode::default(), FontHintingMode::SystemDefault);
        assert!(!FontHintingMode::None.is_hinted());
        assert!(FontHintingMode::Slight.is_hinted());
        assert!(FontHintingMode::Full.is_hinted());

        for mode in [
            FontHintingMode::None,
            FontHintingMode::Slight,
            FontHintingMode::Full,
            FontHintingMode::SystemDefault,
        ] {
            assert_eq!(FontHintingMode::from_u8(mode.to_u8()), mode);
        }
        assert_eq!(FontHintingMode::from_u8(99), FontHintingMode::SystemDefault);

        assert_eq!(
            FontHintingMode::SystemDefault.resolve_for_platform(DesktopPlatform::MacOs),
            FontHintingMode::None
        );
        assert_eq!(
            FontHintingMode::SystemDefault.resolve_for_platform(DesktopPlatform::Linux),
            FontHintingMode::Slight
        );
        assert_eq!(
            FontHintingMode::Full.resolve_for_platform(DesktopPlatform::MacOs),
            FontHintingMode::Full
        );
    }

    #[test]
    fn load_font_rejects_empty_and_unreadable_data() {
        let mut fonts = FontRegistry::default();
        assert_eq!(fonts.load_font([]), Err(FontRegistrationError::EmptyData));
        assert_eq!(
            fonts.load_font(b"not a font"),
            Err(FontRegistrationError::NoReadableFaces)
        );
        assert!(fonts.is_empty());
    }
}
