//! System share sheet contract (`UIActivityViewController` / `ACTION_SEND` / `navigator.share`) (#855).

use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SharePayload {
    pub title: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
    pub file_path: Option<PathBuf>,
}

impl SharePayload {
    /// Creates a share payload containing only text.
    #[must_use]
    pub fn text_only(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..Self::default()
        }
    }

    /// Creates a share payload containing only a URL.
    #[must_use]
    pub fn url(url: impl Into<String>) -> Self {
        Self {
            url: Some(url.into()),
            ..Self::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.as_deref().is_none_or(|s| s.trim().is_empty())
            && self.url.as_deref().is_none_or(|s| s.trim().is_empty())
            && self
                .file_path
                .as_ref()
                .is_none_or(|p| p.as_os_str().is_empty())
    }
}

pub trait ShareSheetBackend {
    fn share(&self, payload: &SharePayload) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopShareSheetBackend;

impl ShareSheetBackend for NoopShareSheetBackend {
    fn share(&self, _payload: &SharePayload) -> Result<(), String> {
        Err("share_sheet is not connected on this platform".to_string())
    }
}

pub fn share_with(payload: &SharePayload, backend: &dyn ShareSheetBackend) -> Result<(), String> {
    if payload.is_empty() {
        return Err("share payload must include text, url, or file_path".to_string());
    }
    backend.share(payload)
}

/// Validates and shares `payload` using the default platform backend.
pub fn share(payload: &SharePayload) -> Result<(), String> {
    share_with(payload, &NoopShareSheetBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Rec(Cell<usize>);
    impl ShareSheetBackend for Rec {
        fn share(&self, _payload: &SharePayload) -> Result<(), String> {
            self.0.set(self.0.get() + 1);
            Ok(())
        }
    }
    #[test]
    fn validates_and_shares_payload() {
        let b = Rec(Cell::new(0));
        assert!(share_with(&SharePayload::default(), &b).is_err());
        let p = SharePayload::url("https://example.com");
        assert!(share(&p).is_err());
        share_with(&p, &b).unwrap();
        assert_eq!(b.0.get(), 1);
        assert!(!SharePayload::text_only("hello").is_empty());
    }
}
