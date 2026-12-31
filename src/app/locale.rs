//! Host-facing locale negotiation backed by the pinned pure core.
//!
//! [`crate::locale_negotiation`] owns the parsing/matching rules; this module
//! turns a host-declared preference (`WindowConfig::locale`) into the concrete
//! catalog selection that the app/runtime observes. Nothing here invents
//! translations: catalogs carry only the entries a host actually supplies.

use crate::locale_negotiation::{
    Locale, TranslationCatalog, TranslationCatalogs, parse_accept_language, parse_os_locale,
};

/// Parse one host locale declaration into a priority-ordered preference list.
///
/// Three spellings are accepted, in this order of detection:
/// * an `Accept-Language` header (`"fr-CA;q=0.9,en;q=0.8"`) → quality-sorted;
/// * a GNU `LANGUAGE` colon list (`"de:fr_FR"`) → declaration order;
/// * a single BCP-47 or OS tag (`"ja_JP.UTF-8"`, `zh-Hant-TW`).
///
/// `None`, blank input and unusable tags produce an empty list, which makes
/// [`negotiate_locale`] fall back to the declared default catalog.
pub fn preferred_locales(raw: Option<&str>) -> Vec<Locale> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let raw = raw.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    if raw.contains(',') {
        return parse_accept_language(raw);
    }
    if raw.contains(':') {
        return raw
            .split(':')
            .filter_map(parse_os_locale)
            .filter(|locale| !locale.is_wildcard())
            .collect();
    }
    parse_os_locale(raw).into_iter().collect()
}

/// Negotiate a host preference against the locales an app actually supports.
///
/// Returns `None` when the host declared no preference, so callers can keep the
/// original behavior untouched. When a preference exists, selection runs
/// through [`TranslationCatalogs`] (the same pinned type a live app uses), so
/// `negotiate`'s exact → prefix → default rules are the only decision maker.
pub fn negotiate_locale(
    raw: Option<&str>,
    available: &[Locale],
    default: Locale,
) -> Option<Locale> {
    let raw = raw?;
    // Empty catalogs: this helper selects a locale, it does not synthesize text.
    let catalogs = available
        .iter()
        .map(|locale| TranslationCatalog::<()> {
            locale: locale.clone(),
            entries: Vec::new(),
        })
        .collect();
    let mut selection = TranslationCatalogs::from_catalogs(catalogs, default);
    Some(selection.switch(&preferred_locales(Some(raw))).to)
}

/// Catalog-backed locale state for a host app.
///
/// Keeps the active catalog locale and a resolution generation, so a live
/// locale switch is observable through both `active_locale()` and `resolve()`.
/// Hosts supply their own catalog entries; an empty entry list is fine when
/// only the selected language matters.
#[derive(Clone, Debug)]
pub struct LocaleCatalogs<T> {
    inner: TranslationCatalogs<T>,
    configured: bool,
}

impl<T> LocaleCatalogs<T> {
    /// Start with `default` active and no host preference applied.
    pub fn new(catalogs: Vec<TranslationCatalog<T>>, default: Locale) -> Self {
        Self {
            inner: TranslationCatalogs::from_catalogs(catalogs, default),
            configured: false,
        }
    }

    /// Apply a host preference and return the newly active locale.
    /// `None` clears the preference and restores the default catalog.
    pub fn select(&mut self, raw: Option<&str>) -> Option<Locale> {
        if raw.is_none() {
            if self.configured {
                self.configured = false;
                if self.inner.active_locale() != self.inner.default_locale() {
                    let _ = self.inner.switch(&[]);
                }
            }
            return None;
        }
        let outcome = self.inner.switch(&preferred_locales(raw));
        self.configured = true;
        Some(outcome.to)
    }

    /// Whether a host preference is currently driving the active catalog.
    pub fn is_configured(&self) -> bool {
        self.configured
    }

    /// Currently active catalog locale.
    pub fn active_locale(&self) -> &Locale {
        self.inner.active_locale()
    }

    /// Catalog locales in declaration order.
    pub fn available_locales(&self) -> &[Locale] {
        self.inner.available_locales()
    }

    /// Resolution generation; advances on every applied preference.
    pub fn generation(&self) -> u64 {
        self.inner.generation()
    }

    /// Resolve a key through the active exact → prefix → default chain.
    pub fn resolve(&self, key: &str) -> Option<&T> {
        self.inner.resolve(key)
    }

    /// Resolve a key with source catalog and generation provenance.
    pub fn resolve_with(&self, key: &str) -> Option<crate::locale_negotiation::Resolved<'_, T>> {
        self.inner.resolve_with(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locale(tag: &str) -> Locale {
        Locale::parse(tag).expect("test tag parses")
    }

    fn catalog(tag: &str, entries: &[(&str, &str)]) -> TranslationCatalog<String> {
        TranslationCatalog {
            locale: locale(tag),
            entries: entries
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn host_locale_negotiates_to_an_available_catalog() {
        let available = [locale("en"), locale("ja-JP"), locale("fr")];
        let default = locale("en");

        assert_eq!(
            negotiate_locale(Some("ja_JP.UTF-8"), &available, default.clone()),
            Some(locale("ja-JP"))
        );
        // A generic host tag selects the concrete regional catalog, and an
        // Accept-Language list respects its quality ordering.
        assert_eq!(
            negotiate_locale(Some("ja"), &available, default.clone()),
            Some(locale("ja-JP"))
        );
        assert_eq!(
            negotiate_locale(Some("de-DE;q=0.2,fr-CA;q=0.9"), &available, default.clone()),
            Some(locale("fr"))
        );
        // Unmatched preferences still return the declared default.
        assert_eq!(
            negotiate_locale(Some("de-DE"), &available, default.clone()),
            Some(default.clone())
        );
    }

    #[test]
    fn no_host_locale_leaves_selection_untouched() {
        let available = [locale("en"), locale("ja-JP")];
        assert_eq!(negotiate_locale(None, &available, locale("en")), None);
        assert_eq!(
            negotiate_locale(Some("   "), &available, locale("en")),
            Some(locale("en"))
        );

        let mut selection = LocaleCatalogs::new(
            vec![
                catalog("en", &[("greeting", "Hello")]),
                catalog("ja-JP", &[("greeting", "こんにちは")]),
            ],
            locale("en"),
        );
        assert_eq!(selection.active_locale(), &locale("en"));
        assert!(!selection.is_configured());
        assert_eq!(selection.generation(), 0);
        assert_eq!(selection.select(None), None);
        assert_eq!(selection.active_locale(), &locale("en"));
        assert!(!selection.is_configured());
        assert_eq!(selection.generation(), 0);
        assert_eq!(
            selection.resolve("greeting").map(String::as_str),
            Some("Hello")
        );
    }

    #[test]
    fn catalog_selection_exposes_active_locale_and_reresolves_on_switch() {
        let mut selection = LocaleCatalogs::new(
            vec![
                catalog("en", &[("greeting", "Hello"), ("save", "Save")]),
                catalog("ja-JP", &[("greeting", "こんにちは")]),
            ],
            locale("en"),
        );

        assert_eq!(selection.select(Some("ja")), Some(locale("ja-JP")));
        assert!(selection.is_configured());
        assert_eq!(selection.active_locale(), &locale("ja-JP"));
        assert_eq!(selection.generation(), 1);
        assert_eq!(
            selection.resolve("greeting").map(String::as_str),
            Some("こんにちは")
        );
        // Missing keys fall back to the default catalog, never to made-up text.
        assert_eq!(selection.resolve("save").map(String::as_str), Some("Save"));
        assert_eq!(selection.resolve("missing"), None);

        assert_eq!(selection.select(Some("de-DE")), Some(locale("en")));
        assert_eq!(selection.active_locale(), &locale("en"));
        assert_eq!(selection.generation(), 2);
        assert_eq!(
            selection.resolve("greeting").map(String::as_str),
            Some("Hello")
        );

        assert_eq!(selection.select(None), None);
        assert!(!selection.is_configured());
        assert_eq!(selection.generation(), 2);
    }

    #[test]
    fn clearing_host_preference_restores_the_default_catalog() {
        let mut selection = LocaleCatalogs::new(
            vec![
                catalog("en", &[("greeting", "Hello")]),
                catalog("ja-JP", &[("greeting", "こんにちは")]),
            ],
            locale("en"),
        );
        assert_eq!(selection.select(Some("ja")), Some(locale("ja-JP")));
        assert_eq!(
            selection.resolve("greeting").map(String::as_str),
            Some("こんにちは")
        );
        assert_eq!(selection.select(None), None);
        assert!(!selection.is_configured());
        assert_eq!(selection.active_locale(), &locale("en"));
        assert_eq!(
            selection.resolve("greeting").map(String::as_str),
            Some("Hello")
        );
        let generation = selection.generation();
        assert_eq!(selection.select(None), None);
        assert_eq!(selection.generation(), generation);
    }

    #[test]
    fn preferred_locales_accepts_os_and_header_spellings() {
        assert!(preferred_locales(None).is_empty());
        assert_eq!(preferred_locales(Some("ja_JP.UTF-8")), [locale("ja-JP")]);
        assert_eq!(preferred_locales(Some("C")), []);
        assert_eq!(
            preferred_locales(Some("de:fr_FR")),
            [locale("de"), locale("fr-FR")]
        );
        let header = preferred_locales(Some("fr-CA;q=0.8,en;q=0.9"));
        assert_eq!(header, [locale("en"), locale("fr-CA")]);
    }
}
