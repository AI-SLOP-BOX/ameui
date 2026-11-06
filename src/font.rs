//! Validated embedded font assets for Ame applications.

use std::collections::{BTreeSet, HashMap};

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

        // Build the face list from a database that contains only the
        // submitted data. `FontSystem::new()` scans system fonts, which would
        // make an unreadable file appear registered on hosts that have fonts.
        let mut database = cosmic_text::fontdb::Database::new();
        database.load_font_data(data.to_vec());
        let font_system =
            cosmic_text::FontSystem::new_with_locale_and_db("en".to_owned(), database);
        let mut families = BTreeSet::new();
        for face in font_system.db().faces() {
            families.extend(face.families.iter().map(|(family, _)| family.clone()));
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
