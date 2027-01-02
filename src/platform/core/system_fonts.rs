//! System font family enumeration contract (`enumerate_system_fonts`) (#890).

/// Host backend contract for listing installed font family names.
pub trait SystemFontBackend {
    /// Returns raw installed font family names from the OS.
    fn font_families(&self) -> Vec<String>;
}

/// Default no-op backend returning an empty font list on headless/WASM targets.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSystemFontBackend;

impl SystemFontBackend for NoopSystemFontBackend {
    fn font_families(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Trims empty entries, sorts case-insensitively, and deduplicates font family names.
pub fn normalize_font_families(families: Vec<String>) -> Vec<String> {
    let mut cleaned: Vec<String> = families
        .into_iter()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    cleaned.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    cleaned.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    cleaned
}

/// Returns `true` if `target` (trimmed, ASCII case-insensitive) is present in `families`.
#[must_use]
pub fn contains_font_family(families: &[String], target: &str) -> bool {
    let needle = target.trim();
    if needle.is_empty() {
        return false;
    }
    families
        .iter()
        .any(|family| family.trim().eq_ignore_ascii_case(needle))
}

/// Lists sorted, deduplicated system font family names via `backend`.
pub fn enumerate_system_fonts_with(backend: &dyn SystemFontBackend) -> Vec<String> {
    normalize_font_families(backend.font_families())
}

/// Native system font enumeration backed by the shared Fontique collection.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSystemFontBackend;

impl SystemFontBackend for NativeSystemFontBackend {
    fn font_families(&self) -> Vec<String> {
        let mut font_cx = parley::FontContext::default();
        crate::parley_raster::seed_fallback_font_if_empty(&mut font_cx);
        font_cx
            .collection
            .family_names()
            .map(str::to_owned)
            .collect()
    }
}

/// Lists sorted, deduplicated system font family names using the default platform backend.
pub fn enumerate_system_fonts() -> Vec<String> {
    #[cfg(target_arch = "wasm32")]
    {
        enumerate_system_fonts_with(&NoopSystemFontBackend)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        enumerate_system_fonts_with(&NativeSystemFontBackend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedFonts(Vec<&'static str>);

    impl SystemFontBackend for FixedFonts {
        fn font_families(&self) -> Vec<String> {
            self.0.iter().map(|s| (*s).to_string()).collect()
        }
    }

    #[test]
    fn sorts_deduplicates_and_trims_font_families() {
        let native = enumerate_system_fonts();
        assert!(
            native
                .windows(2)
                .all(|pair| pair[0].to_lowercase() <= pair[1].to_lowercase()),
            "system fonts must be sorted and deduplicated"
        );

        let backend = FixedFonts(vec!["  ", "Roboto", "arial", "Arial", " Inter "]);
        let fonts = enumerate_system_fonts_with(&backend);
        assert_eq!(
            fonts,
            vec![
                "Arial".to_string(),
                "Inter".to_string(),
                "Roboto".to_string()
            ]
        );
        assert!(contains_font_family(&fonts, " inter "));
        assert!(!contains_font_family(&fonts, " "));
        assert!(!contains_font_family(&fonts, "Comic Sans MS"));
    }
}
