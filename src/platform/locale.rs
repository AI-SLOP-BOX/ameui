//! OS preferred locale discovery and live change contract (`LocaleChanged`) (#874).

#![warn(clippy::undocumented_unsafe_blocks)]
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

/// Backend that queries the real operating system locale preferences.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeLocaleBackend;

impl LocaleBackend for NativeLocaleBackend {
    fn preferred_locales(&self) -> Vec<String> {
        native_preferred_locale_candidates()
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

/// Expands colon-separated GNU `LANGUAGE` values into individual candidates.
fn expand_locale_candidate(raw: &str, out: &mut Vec<String>) {
    for part in raw.split(':') {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_owned());
        }
    }
}

/// Collects raw locale candidates from `LC_ALL`, `LC_MESSAGES`, `LANG`, `LANGUAGE`.
fn env_locale_candidates(lookup: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut out = Vec::new();
    for key in crate::locale_negotiation::OS_LOCALE_ENV_KEYS {
        if let Some(value) = lookup(key) {
            expand_locale_candidate(&value, &mut out);
        }
    }
    out
}

/// Extracts locale candidates from a `KEY=value` locale configuration file.
fn locale_conf_candidates(contents: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().strip_prefix("export ").unwrap_or(key.trim());
        if !crate::locale_negotiation::OS_LOCALE_ENV_KEYS.contains(&key) {
            continue;
        }
        let value = value.trim().trim_matches(['"', '\'']);
        expand_locale_candidate(value, &mut out);
    }
    out
}

/// Reads locale configuration files used by common Unix desktops as a fallback.
#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
))]
fn unix_locale_file_candidates() -> Vec<String> {
    let mut paths = vec![
        std::path::PathBuf::from("/etc/locale.conf"),
        std::path::PathBuf::from("/etc/default/locale"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        paths.push(std::path::PathBuf::from(home).join(".config/locale.conf"));
    }
    let mut out = Vec::new();
    for path in paths {
        if let Ok(contents) = std::fs::read_to_string(path) {
            out.extend(locale_conf_candidates(&contents));
        }
    }
    out
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
)))]
fn unix_locale_file_candidates() -> Vec<String> {
    Vec::new()
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn apple_preferred_locale_candidates() -> Vec<String> {
    use objc2_foundation::NSLocale;
    let languages = NSLocale::preferredLanguages();
    languages.iter().map(|tag| tag.to_string()).collect()
}

#[cfg(target_os = "android")]
fn android_preferred_locale_candidates() -> Vec<String> {
    use jni::objects::JString;
    use jni::{Env, jni_sig, jni_str};

    let Some(app) = crate::platform::android::android_app() else {
        return Vec::new();
    };
    let Some(vm) = crate::platform::android::java_vm(app) else {
        return Vec::new();
    };
    let result = vm.attach_current_thread(
        |env: &mut Env<'_>| -> Result<Vec<String>, jni::errors::Error> {
            let outcome = (|| -> Result<Vec<String>, jni::errors::Error> {
                let locale = env
                    .call_static_method(
                        jni_str!("java/util/Locale"),
                        jni_str!("getDefault"),
                        jni_sig!("()Ljava/util/Locale;"),
                        &[],
                    )?
                    .l()?;
                if locale.is_null() {
                    return Ok(Vec::new());
                }
                let tag = env
                    .call_method(
                        &locale,
                        jni_str!("toLanguageTag"),
                        jni_sig!("()Ljava/lang/String;"),
                        &[],
                    )?
                    .l()?;
                if tag.is_null() {
                    return Ok(Vec::new());
                }
                let tag = JString::cast_local(env, tag)?.try_to_string(env)?;
                Ok(vec![tag])
            })();
            if outcome.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            outcome
        },
    );
    result.unwrap_or_default()
}

#[cfg(windows)]
fn windows_preferred_locale_candidates() -> Vec<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    unsafe {
        let mut count = 0u32;
        let mut size = 0u32;
        // SAFETY: GetUserPreferredUILanguages only writes into the caller-provided buffer and length.
        if GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut size,
        ) == 0
            || size == 0
        {
            return Vec::new();
        }
        let mut buffer = vec![0u16; size as usize];
        if GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            buffer.as_mut_ptr(),
            &mut size,
        ) == 0
        {
            return Vec::new();
        }
        let used = (size as usize).min(buffer.len());
        buffer[..used]
            .split(|unit| *unit == 0)
            .filter(|part| !part.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }
}

/// Returns raw locale candidates from the real OS locale source first, then
/// falls back to POSIX environment variables and Unix locale config files.
fn native_preferred_locale_candidates() -> Vec<String> {
    let mut out = Vec::new();
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        out.extend(apple_preferred_locale_candidates());
    }
    #[cfg(target_os = "android")]
    {
        out.extend(android_preferred_locale_candidates());
    }
    #[cfg(windows)]
    {
        out.extend(windows_preferred_locale_candidates());
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android", windows)))]
    {
        out.extend(env_locale_candidates(|key| std::env::var(key).ok()));
        out.extend(unix_locale_file_candidates());
    }
    if out.is_empty() {
        out.extend(env_locale_candidates(|key| std::env::var(key).ok()));
    }
    out
}

/// Reads preferred locales from the real OS and standard environment variables,
/// normalized and deduplicated in priority order.
pub fn preferred_locales() -> Vec<String> {
    preferred_locales_deduped_with(&NativeLocaleBackend)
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

    #[test]
    fn environment_candidates_keep_priority_order_and_expand_language_lists() {
        let lookup = |key: &str| match key {
            "LC_ALL" => Some("C".to_owned()),
            "LC_MESSAGES" => Some("de_DE.UTF-8".to_owned()),
            "LANG" => Some("ja_JP.UTF-8".to_owned()),
            "LANGUAGE" => Some("fr_CA:es".to_owned()),
            _ => None,
        };
        let raw = env_locale_candidates(lookup);
        assert_eq!(raw, vec!["C", "de_DE.UTF-8", "ja_JP.UTF-8", "fr_CA", "es"]);
        let backend = FixedLocales(vec!["C", "de_DE.UTF-8", "ja_JP.UTF-8", "fr_CA", "es"]);
        assert_eq!(
            preferred_locales_deduped_with(&backend),
            vec!["de-DE", "ja-JP", "fr-CA", "es"]
        );
    }

    #[test]
    fn locale_conf_parser_reads_quoted_and_exported_entries() {
        let conf = r#"
# Generated by localectl
LANG="ja_JP.UTF-8"
LC_MESSAGES='fr_FR.UTF-8'
export LANGUAGE=de_DE:es_ES
OTHER=ignored
"#;
        assert_eq!(
            locale_conf_candidates(conf),
            vec!["ja_JP.UTF-8", "fr_FR.UTF-8", "de_DE", "es_ES"]
        );
    }

    #[test]
    fn native_backend_returns_normalized_tags() {
        let tags = preferred_locales_with(&NativeLocaleBackend);
        assert!(tags.iter().all(|tag| !tag.is_empty()));
        assert!(tags.iter().all(|tag| !tag.contains('_')));
    }
}
