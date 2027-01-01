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
//! * [`TranslationCatalogs`] — an active catalog selection whose [`TranslationCatalogs::switch`]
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

mod formatting;
pub use formatting::{LocalDateTime, format_date_time, format_number};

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
            // Singleton extension / private-use markers (`-u-`, `-t-`, `-x-`, ...)
            // terminate the locale identity portion; ignore them and all following subtags.
            if part.len() == 1 {
                break;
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
        self.region.as_ref()?;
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
                && best.is_none_or(|(best_score, _)| score > best_score)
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
/// to the default catalog. [`TranslationCatalogs::switch`] re-negotiates from the current catalog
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

    /// Catalog locale used when no requested locale matches.
    pub fn default_locale(&self) -> &Locale {
        &self.default
    }

    /// Returns `true` when the active catalog locale uses a right-to-left script.
    pub fn active_is_rtl(&self) -> bool {
        is_rtl_locale(&self.active)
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

/// Returns `true` if `locale` uses a right-to-left writing direction.
/// Checks explicit BCP-47 script subtags first (`Arab`, `Hebr`, `Syrc`, `Thaa`),
/// then common RTL primary language subtags.
pub fn is_rtl_locale(locale: &Locale) -> bool {
    if let Some(script) = locale.script.as_deref() {
        return matches!(
            script,
            "Arab" | "Hebr" | "Syrc" | "Thaa" | "Nkoo" | "Adlm" | "Rohg"
        );
    }
    matches!(
        locale.language.as_str(),
        "ar" | "he" | "iw" | "fa" | "ur" | "ps" | "sd" | "yi" | "ug" | "dv" | "ckb"
    )
}

// Tests (discriminating pins)

#[cfg(test)]
mod tests;
