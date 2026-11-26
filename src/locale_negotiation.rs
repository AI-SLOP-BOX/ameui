//! REQ-571: pure locale negotiation, OS-locale discovery and live catalog
//! re-resolution.
//!
//! The shipped internationalization core (see `docs/ame-language.md`) binds a
//! keyed translation catalog to a String locale binding and falls back per key
//! to the declared locale, but the *choice* of initial locale and the choice
//! when the user switches language are still host work. This module is the
//! deterministic, side-effect-free core for that choice:
//!
//! * [`Locale`] — a canonical BCP-47-style tag (`language[-script][-REGION]`)
//!   that also accepts OS spellings (`ja_JP.UTF-8`, `en-US`, `zh-Hant-TW`).
//! * [`parse_accept_language`] — an `Accept-Language` header → priority-ordered
//!   locales (quality sorted, `q=0` dropped, wildcards kept as a sentinel).
//! * [`negotiate`] — pick one locale from the available catalogs: exact match,
//!   then region/script prefix, then the declared default.
//! * [`fallback_chain`] — the ordered keys a catalog lookup walks (exact →
//!   prefix → default), deduplicated.
//! * [`discover_os_locale`] / [`discover_os_locale_from_env`] — pick the first
//!   parseable locale out of host-supplied OS candidates (`LC_ALL`,
//!   `LC_MESSAGES`, `LANG`, `LANGUAGE` priority; `C`/`POSIX` are skipped).
//! * [`TranslationCatalogs`] — an active catalog selection whose [`switch`]
//!   re-negotiates and re-resolves every key, so a live locale change can never
//!   leave stale strings behind. [`Resolved`] reports the catalogue a key came
//!   from and the resolution generation, which is what the pins assert.
//!
//! HONEST SCOPE / RESIDUAL: this is a decision model, not the OS or UI wiring.
//! No environment variable, platform locale API, `.ame` parser, `AmeRuntime`
//! binding, View tree, renderer or host event is touched here. A native host
//! must feed real OS values into [`discover_os_locale_from_env`] and write the
//! negotiated tag back into its locale binding; the existing runtime then
//! rebuilds the tree from the (already re-resolved) catalogs. Live OS locale
//! *change notifications*, plural formatting and per-key diagnostic reporting
//! remain host / existing-runtime work.

use std::fmt;

/// A canonical language tag: `language[-script][-REGION]`.
///
/// Parsing accepts both BCP-47 (`-`) and POSIX (`_`) separators, ignores
/// `.charset` and `@modifier` tails, and normalises casing so that `EN-us`,
/// `en_US` and `en-US` are the same locale. `*` is a wildcard sentinel used by
/// `Accept-Language` headers; it never matches a concrete language but tells
/// [`negotiate`] to take the first available catalog.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Locale {
    language: String,
    script: Option<String>,
    region: Option<String>,
}

impl Locale {
    /// The `Accept-Language` wildcard tag.
    pub const WILDCARD_TAG: &'static str = "*";

    /// Parse an OS or BCP-47 locale tag. `C`, `POSIX`, empty tags and tags
    /// without a valid primary language are rejected instead of guessed at.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if trimmed == Self::WILDCARD_TAG {
            return Some(Self {
                language: Self::WILDCARD_TAG.to_owned(),
                script: None,
                region: None,
            });
        }
        // `.UTF-8` / `@euro` are OS suffixes, not part of a language tag.
        let base = trimmed.split(['.', '@']).next().unwrap_or(trimmed);
        if matches!(base.to_ascii_lowercase().as_str(), "c" | "posix")
            || base.starts_with(['-', '_'])
            || base.ends_with(['-', '_'])
        {
            return None;
        }
        let mut parts = base.split(['-', '_']).filter(|part| !part.is_empty());
        let language_raw = parts.next()?;
        if !valid_language(language_raw) {
            return None;
        }
        let language = language_raw.to_ascii_lowercase();
        let mut script = None;
        let mut region = None;
        for part in parts {
            // Singleton extension markers (`-u-`, `-t-`, ...) carry no locale
            // identity by themselves and are deliberately ignored.
            if part.len() == 1 {
                continue;
            }
            if part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic()) && script.is_none()
            {
                script = Some(capitalize(part));
            } else if valid_region(part) && region.is_none() {
                region = Some(if part.bytes().all(|b| b.is_ascii_alphabetic()) {
                    part.to_ascii_uppercase()
                } else {
                    part.to_owned()
                });
            }
            // Any further subtag is an OS/extension tail that cannot change the
            // negotiated language; ignore it rather than failing the parse.
        }
        Some(Self {
            language,
            script,
            region,
        })
    }

    /// Lowercase primary language subtag (`en`, `ja`, `zh`, `*`).
    pub fn language(&self) -> &str {
        &self.language
    }

    /// Title-cased script subtag, when present (`Hant`, `Latn`).
    pub fn script(&self) -> Option<&str> {
        self.script.as_deref()
    }

    /// Uppercase two-letter or numeric region subtag, when present (`JP`).
    pub fn region(&self) -> Option<&str> {
        self.region.as_deref()
    }

    /// Whether this is the `Accept-Language` `*` sentinel.
    pub fn is_wildcard(&self) -> bool {
        self.language == Self::WILDCARD_TAG
    }

    /// Canonical tag (`en`, `en-US`, `zh-Hant-TW`, `*`).
    pub fn to_tag(&self) -> String {
        self.to_string()
    }

    /// Drop the region subtag: `en-US` → `en`. `None` when there is no region.
    pub fn without_region(&self) -> Option<Self> {
        if self.region.is_none() {
            return None;
        }
        Some(Self {
            language: self.language.clone(),
            script: self.script.clone(),
            region: None,
        })
    }

    /// Drop script and region: `zh-Hant-TW` → `zh`.
    pub fn language_only(&self) -> Self {
        Self {
            language: self.language.clone(),
            script: None,
            region: None,
        }
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.language)?;
        if let Some(script) = &self.script {
            write!(f, "-{script}")?;
        }
        if let Some(region) = &self.region {
            write!(f, "-{region}")?;
        }
        Ok(())
    }
}

fn valid_language(value: &str) -> bool {
    (2..=8).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphabetic())
}

fn valid_region(value: &str) -> bool {
    (value.len() == 2 && value.bytes().all(|b| b.is_ascii_alphabetic()))
        || (value.len() == 3 && value.bytes().all(|b| b.is_ascii_digit()))
}

fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
}

/// Match quality between an available catalog and a requested locale.
///
/// Higher is better. Exact > region-stripped base > same-language sibling >
/// script-stripped base > other script in the same language. Different
/// languages never match.
fn match_score(available: &Locale, requested: &Locale) -> Option<u8> {
    if available.language != requested.language {
        return None;
    }
    let same_script = available.script == requested.script;
    if same_script && available.region == requested.region {
        return Some(4);
    }
    if same_script && available.region.is_none() {
        return Some(3);
    }
    if same_script {
        return Some(2);
    }
    if available.script.is_none() {
        return Some(1);
    }
    Some(0)
}

/// Choose the catalog locale that best satisfies `requested` preferences.
///
/// `requested` is in priority order (as produced by
/// [`parse_accept_language`]); `available` is the set of catalogs actually
/// present, in host priority order for ties. Returns `default` when nothing
/// matches, so the caller always has a usable locale.
pub fn negotiate(requested: &[Locale], available: &[Locale], default: Locale) -> Locale {
    for preference in requested {
        if preference.is_wildcard() {
            if let Some(first) = available.first() {
                return first.clone();
            }
            continue;
        }
        let mut best: Option<(u8, &Locale)> = None;
        for candidate in available {
            if let Some(score) = match_score(candidate, preference)
                && best.map_or(true, |(best_score, _)| score > best_score)
            {
                best = Some((score, candidate));
            }
        }
        if let Some((_, chosen)) = best {
            return chosen.clone();
        }
    }
    default
}

/// Ordered catalog keys to try when resolving a key.
///
/// Walks the requested locale itself, then its region-stripped and
/// script-stripped ancestors (when those catalogs exist), and always ends at
/// `default`. Duplicates are removed; wildcard requests have no ancestors.
pub fn fallback_chain(requested: &Locale, available: &[Locale], default: &Locale) -> Vec<Locale> {
    let mut chain = Vec::new();
    if !requested.is_wildcard() {
        let mut ancestors = vec![requested.clone()];
        if let Some(base) = requested.without_region() {
            ancestors.push(base);
        }
        let language_only = requested.language_only();
        if ancestors.last() != Some(&language_only) {
            ancestors.push(language_only);
        }
        for candidate in ancestors {
            if available.contains(&candidate) {
                push_unique(&mut chain, candidate);
            }
        }
    }
    push_unique(&mut chain, default.clone());
    chain
}

fn push_unique(chain: &mut Vec<Locale>, locale: Locale) {
    if !chain.contains(&locale) {
        chain.push(locale);
    }
}

/// Parse an `Accept-Language` header into priority-ordered locales.
///
/// Quality values are compared in thousandths (RFC 9110 allows three decimals,
/// so `q=0.91` sorts ahead of `q=0.901` without float rounding). Entries with an
/// invalid `q`, an unknown parameter, `q=0`, or an unparseable tag are dropped;
/// equal-quality entries keep header order; repeated tags keep only their best
/// quality.
pub fn parse_accept_language(header: &str) -> Vec<Locale> {
    #[derive(Debug)]
    struct Weighted {
        locale: Locale,
        quality: u16,
        order: usize,
    }

    let mut weighted: Vec<Weighted> = Vec::new();
    for (order, entry) in header.split(',').enumerate() {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let mut fields = entry.split(';');
        let tag = fields.next().unwrap_or_default().trim();
        let mut quality = 1_000u16;
        let mut valid = true;
        for parameter in fields {
            let Some((name, value)) = parameter.trim().split_once('=') else {
                valid = false;
                break;
            };
            match parse_quality(value.trim()) {
                Some(parsed) if name.trim().eq_ignore_ascii_case("q") => quality = parsed,
                _ => {
                    valid = false;
                    break;
                }
            }
        }
        if !valid || quality == 0 {
            continue;
        }
        let Some(locale) = Locale::parse(tag) else {
            continue;
        };
        if let Some(existing) = weighted.iter_mut().find(|item| item.locale == locale) {
            if quality > existing.quality {
                existing.quality = quality;
                existing.order = order;
            }
            continue;
        }
        weighted.push(Weighted {
            locale,
            quality,
            order,
        });
    }
    weighted.sort_by(|a, b| b.quality.cmp(&a.quality).then(a.order.cmp(&b.order)));
    weighted.into_iter().map(|item| item.locale).collect()
}

/// Parse an RFC quality value into thousandths (`1` → 1000, `0.91` → 910).
fn parse_quality(value: &str) -> Option<u16> {
    if value.is_empty() {
        return None;
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    if !matches!(whole, "0" | "1") {
        return None;
    }
    let fraction = match fraction {
        None => return Some(if whole == "1" { 1_000 } else { 0 }),
        Some(fraction) => fraction,
    };
    if fraction.is_empty() || fraction.len() > 3 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digits: u16 = fraction.parse().ok()?;
    let scaled = digits * 10_u16.pow(3 - fraction.len() as u32);
    let total = (if whole == "1" { 1_000 } else { 0 }) + scaled;
    (total <= 1_000).then_some(total)
}

/// Environment keys a native host should probe, highest priority first.
pub const OS_LOCALE_ENV_KEYS: [&str; 4] = ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"];

/// Parse one OS-provided locale string. `C`, `POSIX`, charset and modifier
/// suffixes are handled by [`Locale::parse`].
pub fn parse_os_locale(raw: &str) -> Option<Locale> {
    Locale::parse(raw)
}

/// Choose the first parseable locale from host-supplied candidates.
///
/// Candidates are probed in order; each may be a colon-separated priority list
/// (GNU `LANGUAGE=de:fr_FR`). Placeholder locales (`C`, `POSIX`) and wildcards
/// are skipped so a real language is always preferred.
pub fn discover_os_locale<'a>(candidates: impl IntoIterator<Item = &'a str>) -> Option<Locale> {
    for candidate in candidates {
        for part in candidate.split(':') {
            if let Some(locale) = parse_os_locale(part)
                && !locale.is_wildcard()
            {
                return Some(locale);
            }
        }
    }
    None
}

/// OS-locale discovery driven by a host-supplied environment lookup.
///
/// The module never reads the environment itself: pass e.g.
/// `|key| std::env::var(key).ok()` from a native host. Values are probed in
/// [`OS_LOCALE_ENV_KEYS`] priority order, so an explicit `LC_ALL` wins over a
/// generic `LANG`.
pub fn discover_os_locale_from_env(lookup: impl Fn(&str) -> Option<String>) -> Option<Locale> {
    let values: Vec<String> = OS_LOCALE_ENV_KEYS
        .iter()
        .filter_map(|key| lookup(key))
        .collect();
    discover_os_locale(values.iter().map(String::as_str))
}

/// One catalog: the locale it translates and its `(key, string)` entries.
/// Duplicate keys resolve to the first entry.
#[derive(Clone, Debug)]
pub struct TranslationCatalog<T> {
    pub locale: Locale,
    pub entries: Vec<(String, T)>,
}

/// Result of a live locale switch, including the new resolution generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchOutcome {
    pub from: Locale,
    pub to: Locale,
    pub changed: bool,
    pub generation: u64,
}

/// A resolved key together with the catalog it came from and the generation at
/// which resolution ran. This makes a live switch observable: a stale string
/// would keep the previous catalog and generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolved<'a, T> {
    pub value: &'a T,
    pub locale: &'a Locale,
    pub generation: u64,
}

/// A set of translation catalogs with one active locale.
///
/// Resolution walks [`fallback_chain`] over the active locale, so a key missing
/// from the selected catalog falls back to its language ancestor and finally
/// to the default catalog. [`switch`] re-negotiates from the current catalog
/// set and advances the generation, re-resolving every key.
#[derive(Clone, Debug)]
pub struct TranslationCatalogs<T> {
    catalogs: Vec<TranslationCatalog<T>>,
    available: Vec<Locale>,
    default: Locale,
    active: Locale,
    generation: u64,
}

impl<T> TranslationCatalogs<T> {
    /// Build a catalog set and negotiate its initial active locale from
    /// `requested` (e.g. the OS-discovered locale or an `Accept-Language` list).
    pub fn new(
        catalogs: Vec<TranslationCatalog<T>>,
        default: Locale,
        requested: &[Locale],
    ) -> Self {
        let available: Vec<Locale> = catalogs
            .iter()
            .map(|catalog| catalog.locale.clone())
            .collect();
        let active = negotiate(requested, &available, default.clone());
        Self {
            catalogs,
            available,
            default,
            active,
            generation: 0,
        }
    }

    /// Build with the default locale active (no negotiation input).
    pub fn from_catalogs(catalogs: Vec<TranslationCatalog<T>>, default: Locale) -> Self {
        Self::new(catalogs, default, &[])
    }

    /// Currently active catalog locale.
    pub fn active_locale(&self) -> &Locale {
        &self.active
    }

    /// Number of resolutions performed so far (incremented by every switch).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Catalog locales in declaration order.
    pub fn available_locales(&self) -> &[Locale] {
        &self.available
    }

    /// Re-negotiate from the current catalog set and mark the re-resolution.
    /// An empty `requested` list deliberately falls back to the default.
    pub fn switch(&mut self, requested: &[Locale]) -> SwitchOutcome {
        let from = self.active.clone();
        let to = negotiate(requested, &self.available, self.default.clone());
        self.active = to.clone();
        self.generation = self.generation.saturating_add(1);
        SwitchOutcome {
            changed: from != to,
            from,
            to,
            generation: self.generation,
        }
    }

    /// Current exact → prefix → default resolution chain.
    pub fn fallback_chain(&self) -> Vec<Locale> {
        fallback_chain(&self.active, &self.available, &self.default)
    }

    /// Resolve a key through the active chain.
    pub fn resolve(&self, key: &str) -> Option<&T> {
        self.resolve_with(key).map(|resolved| resolved.value)
    }

    /// Resolve a key with provenance (source catalog and generation).
    pub fn resolve_with(&self, key: &str) -> Option<Resolved<'_, T>> {
        let chain = self.fallback_chain();
        for locale in &chain {
            if let Some(catalog) = self
                .catalogs
                .iter()
                .find(|catalog| catalog.locale == *locale)
                && let Some((_, value)) = catalog.entries.iter().find(|(entry, _)| entry == key)
            {
                return Some(Resolved {
                    value,
                    locale: &catalog.locale,
                    generation: self.generation,
                });
            }
        }
        None
    }
}

// Tests (discriminating pins)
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
    fn locale_parse_normalizes_bcp47_and_os_spellings() {
        assert_eq!(locale("ja_JP.UTF-8").to_tag(), "ja-JP");
        assert_eq!(locale("EN-us").to_tag(), "en-US");
        assert_eq!(locale("en_US.UTF-8@euro").to_tag(), "en-US");
        assert_eq!(locale(" fil ").to_tag(), "fil");
        let zh = locale("zh-Hant-TW");
        assert_eq!(zh.language(), "zh");
        assert_eq!(zh.script(), Some("Hant"));
        assert_eq!(zh.region(), Some("TW"));
        assert_eq!(locale("sr_Latn_RS").to_tag(), "sr-Latn-RS");
        assert_eq!(locale("zh-Hans").to_tag(), "zh-Hans");
        assert!(locale("*").is_wildcard());
        assert_eq!(locale("*").to_tag(), Locale::WILDCARD_TAG);

        for invalid in ["", "  ", "C", "POSIX", "C.UTF-8", "123", "!!", "-en"] {
            assert_eq!(Locale::parse(invalid), None, "{invalid} must be rejected");
        }
        assert_eq!(locale("en-US").without_region(), Some(locale("en")));
        assert_eq!(locale("en").without_region(), None);
        assert_eq!(locale("zh-Hant-TW").language_only(), locale("zh"));
    }

    #[test]
    fn parse_accept_language_orders_by_quality_and_drops_unusable_entries() {
        let header = "fr-CA;q=0.9, en-US;q=0.91, ja;q=1.000, de;q=0, zh-Hant;q=0.501, fr;q=0.8";
        let tags: Vec<String> = parse_accept_language(header)
            .iter()
            .map(Locale::to_tag)
            .collect();
        assert_eq!(tags, ["ja", "en-US", "fr-CA", "fr", "zh-Hant"]);

        // Precision and validity are exact; bad q values never win by accident.
        let tags: Vec<String> =
            parse_accept_language("en;q=1.5, fr;q=abc, de;q=0.1234, ja;q=0.901, zh;q=0.91")
                .iter()
                .map(Locale::to_tag)
                .collect();
        assert_eq!(tags, ["zh", "ja"]);
        // Equal quality keeps header order; a repeated tag keeps its best q.
        let tags: Vec<String> = parse_accept_language("en;q=0.3, en-US, en;q=0.9, fr")
            .iter()
            .map(Locale::to_tag)
            .collect();
        assert_eq!(tags, ["en-US", "fr", "en"]);
        assert!(parse_accept_language("").is_empty());
        assert!(parse_accept_language(" , ;q=0.5").is_empty());
    }

    #[test]
    fn negotiate_prefers_exact_then_prefix_then_default() {
        let available = [
            locale("en-US"),
            locale("en"),
            locale("ja-JP"),
            locale("zh-Hant"),
        ];
        let default = locale("fr");

        // Exact wins even when a later preference also has an available match.
        assert_eq!(
            negotiate(
                &[locale("ja-JP"), locale("en")],
                &available,
                default.clone()
            ),
            locale("ja-JP")
        );
        // Region-stripped base beats a same-language sibling region.
        assert_eq!(
            negotiate(&[locale("en-GB")], &available, default.clone()),
            locale("en")
        );
        // A generic request may still select a concrete regional catalog.
        assert_eq!(
            negotiate(&[locale("ja")], &available, default.clone()),
            locale("ja-JP")
        );
        // Script prefix, and a script-stripped ancestor over a different script.
        assert_eq!(
            negotiate(&[locale("zh-Hant-TW")], &available, default.clone()),
            locale("zh-Hant")
        );
        assert_eq!(
            negotiate(&[locale("zh-Hans")], &available, default.clone()),
            locale("zh-Hant")
        );
        // Nothing matches → declared default, even when default is not in the set.
        assert_eq!(
            negotiate(&[locale("de-DE")], &available, default.clone()),
            locale("fr")
        );
        assert_eq!(negotiate(&[], &available, default.clone()), locale("fr"));
        assert_eq!(negotiate(&[locale("en")], &[], locale("fr")), locale("fr"));
        // Wildcard takes the first available catalog; q=0 entries were already
        // dropped by parse_accept_language.
        assert_eq!(
            negotiate(
                &parse_accept_language("de;q=0,*;q=0.5,en;q=0.1"),
                &available,
                default
            ),
            locale("en-US")
        );
    }

    #[test]
    fn fallback_chain_is_exact_prefix_default_and_deduplicated() {
        let available = [locale("ja-JP"), locale("ja"), locale("zh"), locale("en")];
        let default = locale("en");
        assert_eq!(
            fallback_chain(&locale("ja-JP"), &available, &default),
            [locale("ja-JP"), locale("ja"), locale("en")]
        );
        // Only catalogs that exist are ancestors; the default is always last.
        let narrow = [locale("ja-JP"), locale("en")];
        assert_eq!(
            fallback_chain(&locale("ja-JP"), &narrow, &default),
            [locale("ja-JP"), locale("en")]
        );
        assert_eq!(
            fallback_chain(&locale("zh-Hant-TW"), &available, &default),
            [locale("zh"), locale("en")]
        );
        // A missing locale contributes no ancestors: default only.
        assert_eq!(
            fallback_chain(&locale("de-DE"), &available, &default),
            [locale("en")]
        );
        // Sibling regions are not ancestors of the chain.
        let siblings = [locale("en-US"), locale("en-GB"), locale("en")];
        assert_eq!(
            fallback_chain(&locale("en-AU"), &siblings, &default),
            [locale("en")]
        );
        assert_eq!(
            fallback_chain(&locale("*"), &available, &default),
            [locale("en")]
        );
    }

    #[test]
    fn os_locale_discovery_uses_priority_and_skips_placeholders() {
        let discovered = discover_os_locale(["C", "POSIX", "ja_JP.UTF-8", "en-US"])
            .expect("a real locale exists");
        assert_eq!(discovered, locale("ja-JP"));
        // A colon-separated LANGUAGE list is a priority list, not one locale.
        assert_eq!(discover_os_locale(["de:fr_FR", "en"]), Some(locale("de")));
        assert_eq!(
            discover_os_locale(["*:C.UTF-8", "zh-Hant-TW"]),
            Some(locale("zh-Hant-TW"))
        );
        assert_eq!(discover_os_locale(["", "C", "POSIX"]), None);
        assert_eq!(
            OS_LOCALE_ENV_KEYS,
            ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"]
        );

        let from_env = discover_os_locale_from_env(|key| match key {
            "LC_ALL" => Some("C".to_owned()),
            "LANG" => Some("fr_CA.UTF-8".to_owned()),
            _ => None,
        })
        .expect("host supplied a locale");
        assert_eq!(from_env, locale("fr-CA"));
        assert_eq!(discover_os_locale_from_env(|_| None), None);
    }

    #[test]
    fn live_switch_reresolves_translation_catalogs() {
        let default = locale("en");
        let mut catalogs = TranslationCatalogs::new(
            vec![
                catalog("en", &[("greeting", "Hello"), ("save", "Save")]),
                // `ja-JP` has no `save` entry: key lookup must fall back to `en`.
                catalog("ja-JP", &[("greeting", "こんにちは")]),
                catalog("fr", &[("greeting", "Bonjour"), ("save", "Enregistrer")]),
            ],
            default.clone(),
            &[default.clone()],
        );

        assert_eq!(catalogs.active_locale(), &default);
        assert_eq!(catalogs.generation(), 0);
        assert_eq!(
            catalogs.resolve("greeting").map(String::as_str),
            Some("Hello")
        );
        let initial = catalogs.resolve_with("greeting").expect("key exists");
        assert_eq!(initial.locale, &default);
        assert_eq!(initial.generation, 0);

        // An OS/user switch to a generic `ja` negotiates the `ja-JP` catalog;
        // every key is re-resolved against the new active locale.
        let outcome = catalogs.switch(&parse_accept_language("ja;q=0.9,en;q=0.2"));
        assert!(outcome.changed);
        assert_eq!(outcome.from, locale("en"));
        assert_eq!(outcome.to, locale("ja-JP"));
        assert_eq!(outcome.generation, 1);
        assert_eq!(catalogs.active_locale(), &outcome.to);
        assert_eq!(
            catalogs.resolve("greeting").map(String::as_str),
            Some("こんにちは")
        );
        assert_eq!(
            catalogs
                .resolve_with("greeting")
                .expect("key exists")
                .locale,
            &locale("ja-JP")
        );
        assert_eq!(catalogs.resolve("save").map(String::as_str), Some("Save"));
        assert_eq!(
            catalogs.resolve_with("save").expect("fallback key").locale,
            &default
        );

        // Switching to an unavailable language falls back to the default and
        // re-resolves stale strings again.
        let outcome = catalogs.switch(&[locale("de-DE")]);
        assert_eq!(outcome.to, locale("en"));
        assert_eq!(outcome.generation, 2);
        assert_eq!(
            catalogs.resolve("greeting").map(String::as_str),
            Some("Hello")
        );

        // A repeated switch still records a new resolution generation, but is
        // not reported as a locale change.
        let outcome = catalogs.switch(&[]);
        assert!(!outcome.changed);
        assert_eq!(outcome.to, locale("en"));
        assert_eq!(outcome.generation, 3);
        assert_eq!(
            catalogs.resolve("greeting").map(String::as_str),
            Some("Hello")
        );
        assert_eq!(catalogs.resolve("missing"), None);
    }
}
