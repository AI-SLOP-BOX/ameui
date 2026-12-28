//! OS preferred locale detection and live change contract (`LocaleChanged`) (#874).

/// Host backend contract for querying OS preferred BCP-47 locales.
pub trait LocaleBackend {
    fn preferred_locales(&self) -> Vec<String>;
}

/// Default no-op backend returning no locales.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopLocaleBackend;

impl LocaleBackend for NoopLocaleBackend {
    fn preferred_locales(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Normalizes a raw locale string (e.g. `"ja_JP.UTF-8"` -> `"ja-JP"`).
pub fn normalize_bcp47_tag(raw: &str) -> Option<String> {
    let base = raw.split('.').next()?.split('@').next()?.trim();
    if base.is_empty() || base.eq_ignore_ascii_case("C") || base.eq_ignore_ascii_case("POSIX") {
        return None;
    }
    Some(base.replace('_', "-"))
}

/// Returns the primary language subtag from a BCP-47 tag (e.g. `"ja-JP"` -> `"ja"`).
#[must_use]
pub fn primary_language_subtag(tag: &str) -> Option<&str> {
    let primary = tag.trim().split(['-', '_']).next()?;
    if primary.is_empty() {
        None
    } else {
        Some(primary)
    }
}

/// Reads normalized BCP-47 preferred locales via `backend`.
pub fn preferred_locales_with(backend: &dyn LocaleBackend) -> Vec<String> {
    backend
        .preferred_locales()
        .into_iter()
        .filter_map(|tag| normalize_bcp47_tag(&tag))
        .collect()
}

/// Reads normalized BCP-47 preferred locales via `backend`, deduplicating while preserving order.
pub fn preferred_locales_deduped_with(backend: &dyn LocaleBackend) -> Vec<String> {
    let mut out = Vec::new();
    for tag in preferred_locales_with(backend) {
        if !out
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&tag))
        {
            out.push(tag);
        }
    }
    out
}

/// Reads preferred locales from standard environment variables as a best-effort fallback.
pub fn preferred_locales() -> Vec<String> {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(val) = std::env::var_os(key).map(|v| v.to_string_lossy().into_owned())
            && let Some(tag) = normalize_bcp47_tag(&val)
        {
            return vec![tag];
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedLocales(Vec<&'static str>);
    impl LocaleBackend for FixedLocales {
        fn preferred_locales(&self) -> Vec<String> {
            self.0.iter().map(|s| (*s).to_string()).collect()
        }
    }

    #[test]
    fn normalizes_and_filters_locale_tags() {
        assert_eq!(normalize_bcp47_tag("ja_JP.UTF-8"), Some("ja-JP".into()));
        assert_eq!(normalize_bcp47_tag("C"), None);
        assert_eq!(normalize_bcp47_tag("POSIX"), None);
        assert_eq!(primary_language_subtag("ja-JP"), Some("ja"));
        assert_eq!(primary_language_subtag(" "), None);

        let backend = FixedLocales(vec!["ja_JP.UTF-8", "C", "ja-jp", "en_US@euro"]);
        assert_eq!(
            preferred_locales_with(&backend),
            vec!["ja-JP", "ja-jp", "en-US"]
        );
        assert_eq!(
            preferred_locales_deduped_with(&backend),
            vec!["ja-JP", "en-US"]
        );
    }
}
