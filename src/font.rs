//! Validated embedded font assets for Ame applications.

use std::collections::BTreeSet;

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
    /// [`crate::app::App::font_family`]. Collection fonts can expose multiple
    /// faces and family names.
    pub fn load_font(
        &mut self,
        data: impl AsRef<[u8]>,
    ) -> Result<Vec<String>, FontRegistrationError> {
        let data = data.as_ref();
        if data.is_empty() {
            return Err(FontRegistrationError::EmptyData);
        }

        let mut database = fontdb::Database::new();
        database.load_font_data(data.to_vec());
        let mut families = BTreeSet::new();
        for face in database.faces() {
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
