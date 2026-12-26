//! Safe outgoing external URL launcher contract (`open_external_url`) (#873).

/// Allowed outgoing URL schemes for `open_external_url`.
pub const ALLOWED_URL_SCHEMES: &[&str] = &["https", "http", "mailto"];

/// Extracts the lowercased URL scheme from `url`, when present.
#[must_use]
pub fn url_scheme(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let (scheme, rest) = trimmed.split_once(':')?;
    if scheme.is_empty() || rest.is_empty() {
        return None;
    }
    Some(scheme.to_ascii_lowercase())
}

/// Validates that `url` uses an allowlisted scheme and contains no control characters.
pub fn validate_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("external URL must not be empty".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("external URL must not contain control characters".to_string());
    }
    let Some((scheme, rest)) = trimmed.split_once(':') else {
        return Err(format!("external URL missing scheme: {trimmed}"));
    };
    if rest.is_empty() {
        return Err("external URL body must not be empty".to_string());
    }
    let lower = scheme.to_ascii_lowercase();
    if !ALLOWED_URL_SCHEMES.contains(&lower.as_str()) {
        return Err(format!("disallowed external URL scheme: {scheme}"));
    }
    Ok(())
}

/// Returns `true` when `url` passes [`validate_external_url`].
#[must_use]
pub fn is_allowed_external_url(url: &str) -> bool {
    validate_external_url(url).is_ok()
}

/// Host backend contract for opening validated external URLs in the OS default handler.
pub trait ExternalUrlBackend {
    fn open_url(&self, url: &str) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopExternalUrlBackend;

impl ExternalUrlBackend for NoopExternalUrlBackend {
    fn open_url(&self, url: &str) -> Result<(), String> {
        Err(format!(
            "open_external_url is not connected on this platform: {url}"
        ))
    }
}

/// Validates and opens `url` via `backend`.
pub fn open_external_url_with(url: &str, backend: &dyn ExternalUrlBackend) -> Result<(), String> {
    validate_external_url(url)?;
    backend.open_url(url.trim())
}

/// Validates and opens `url` using the default platform backend.
pub fn open_external_url(url: &str) -> Result<(), String> {
    open_external_url_with(url, &NoopExternalUrlBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingUrl(RefCell<Vec<String>>);
    impl ExternalUrlBackend for RecordingUrl {
        fn open_url(&self, url: &str) -> Result<(), String> {
            self.0.borrow_mut().push(url.to_string());
            Ok(())
        }
    }

    #[test]
    fn allowlists_schemes_and_forwards_valid_urls() {
        assert_eq!(url_scheme("HTTPS://example.com"), Some("https".to_string()));
        assert_eq!(url_scheme("no-scheme"), None);
        assert!(is_allowed_external_url("https://example.com"));
        assert!(!is_allowed_external_url("javascript:alert(1)"));

        assert!(open_external_url("javascript:alert(1)").is_err());
        assert!(open_external_url("file:///etc/passwd").is_err());
        assert!(open_external_url("https://example.com\n").is_err());
        assert!(open_external_url("https://example.com").is_err());

        let backend = RecordingUrl(RefCell::new(Vec::new()));
        open_external_url_with("https://example.com", &backend).unwrap();
        open_external_url_with("mailto:test@example.com", &backend).unwrap();
        assert_eq!(
            backend.0.borrow().as_slice(),
            &["https://example.com", "mailto:test@example.com"]
        );
    }
}
