//! OpenType feature toggles and variable font axis configuration (#954).
//!
//! Provides validated 4-byte OpenType tag helpers for features (`liga`, `calt`,
//! `tnum`, `ss01`) and variable font axes (`wght`, `wdth`, `opsz`) ready to be
//! forwarded to the text shaper.

/// A validated 4-byte ASCII OpenType tag (e.g. `b"liga"`, `b"tnum"`, `b"wght"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OpenTypeTag([u8; 4]);

impl OpenTypeTag {
    /// Parse a 4-character printable ASCII OpenType tag.
    pub fn parse(tag: &str) -> Option<Self> {
        let bytes = tag.as_bytes();
        if bytes.len() != 4 || !bytes.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            return None;
        }
        Some(Self([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// Returns the raw 4-byte tag representation.
    pub const fn bytes(self) -> [u8; 4] {
        self.0
    }

    /// Returns the tag as a 4-character UTF-8 string slice.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.0).ok()
    }
}

/// A single OpenType feature toggle (`tag`, integer `value`, typically `0` or `1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenTypeFeature {
    pub tag: OpenTypeTag,
    pub value: u16,
}

/// A single variable font axis setting (`tag`, finite `value`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontVariationAxis {
    pub tag: OpenTypeTag,
    pub value: f32,
}

/// Ordered collection of OpenType feature toggles and variable font axes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OpenTypeStyleConfig {
    pub features: Vec<OpenTypeFeature>,
    pub variations: Vec<FontVariationAxis>,
}

impl OpenTypeStyleConfig {
    /// Create an empty OpenType style configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` when neither features nor variable font axes are configured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.features.is_empty() && self.variations.is_empty()
    }

    /// Clears all configured features and variable font axes.
    pub fn clear(&mut self) {
        self.features.clear();
        self.variations.clear();
    }

    /// Set or replace an OpenType feature flag by 4-character tag.
    pub fn set_feature(&mut self, tag: &str, value: u16) -> bool {
        let Some(tag) = OpenTypeTag::parse(tag) else {
            return false;
        };
        if let Some(existing) = self.features.iter_mut().find(|f| f.tag == tag) {
            existing.value = value;
        } else {
            self.features.push(OpenTypeFeature { tag, value });
        }
        true
    }

    /// Returns the value configured for an OpenType feature tag, if present.
    #[must_use]
    pub fn get_feature(&self, tag: &str) -> Option<u16> {
        let parsed = OpenTypeTag::parse(tag)?;
        self.features
            .iter()
            .find(|f| f.tag == parsed)
            .map(|f| f.value)
    }

    /// Removes an OpenType feature override by tag, returning `true` if removed.
    pub fn remove_feature(&mut self, tag: &str) -> bool {
        let Some(parsed) = OpenTypeTag::parse(tag) else {
            return false;
        };
        let before = self.features.len();
        self.features.retain(|f| f.tag != parsed);
        self.features.len() < before
    }

    /// Set or replace a variable font axis value (rejecting invalid tags or non-finite values).
    pub fn set_variation(&mut self, tag: &str, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let Some(tag) = OpenTypeTag::parse(tag) else {
            return false;
        };
        if let Some(existing) = self.variations.iter_mut().find(|a| a.tag == tag) {
            existing.value = value;
        } else {
            self.variations.push(FontVariationAxis { tag, value });
        }
        true
    }

    /// Returns the value configured for a variable font axis tag, if present.
    #[must_use]
    pub fn get_variation(&self, tag: &str) -> Option<f32> {
        let parsed = OpenTypeTag::parse(tag)?;
        self.variations
            .iter()
            .find(|a| a.tag == parsed)
            .map(|a| a.value)
    }

    /// Removes a variable font axis override by tag, returning `true` if removed.
    pub fn remove_variation(&mut self, tag: &str) -> bool {
        let Some(parsed) = OpenTypeTag::parse(tag) else {
            return false;
        };
        let before = self.variations.len();
        self.variations.retain(|a| a.tag != parsed);
        self.variations.len() < before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_deduplicates_opentype_features_and_axes() {
        let mut cfg = OpenTypeStyleConfig::new();
        assert!(cfg.is_empty());
        assert!(cfg.set_feature("tnum", 1));
        assert!(cfg.set_feature("liga", 0));
        assert!(cfg.set_feature("tnum", 0));
        assert!(!cfg.set_feature("bad", 1));
        assert_eq!(cfg.features.len(), 2);
        assert_eq!(cfg.features[0].tag.bytes(), *b"tnum");
        assert_eq!(cfg.features[0].tag.as_str(), Some("tnum"));
        assert_eq!(cfg.get_feature("tnum"), Some(0));
        assert!(cfg.remove_feature("liga"));
        assert!(!cfg.remove_feature("liga"));

        assert!(cfg.set_variation("wght", 600.0));
        assert!(cfg.set_variation("opsz", 14.0));
        assert!(cfg.set_variation("wght", 700.0));
        assert!(!cfg.set_variation("wght", f32::NAN));
        assert!(!cfg.set_variation("too_long", 1.0));
        assert_eq!(cfg.variations.len(), 2);
        assert_eq!(cfg.get_variation("wght"), Some(700.0));
        assert!(cfg.remove_variation("opsz"));
        assert!(!cfg.is_empty());

        cfg.clear();
        assert!(cfg.is_empty());
    }
}
