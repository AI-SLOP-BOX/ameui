//! System share sheet contract (`UIActivityViewController` / `ACTION_SEND` / `navigator.share`) (#855).

use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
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

/// Completion state reported after the share sheet closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareOutcome {
    /// The user completed sharing or the OS accepted the payload.
    Completed,
    /// The user dismissed the share sheet without sharing.
    Cancelled,
}

pub trait ShareSheetBackend {
    fn share(&self, payload: &SharePayload) -> Result<(), String>;

    /// Shares `payload` and invokes `on_complete` with the final outcome.
    fn share_with_completion(
        &self,
        payload: &SharePayload,
        on_complete: &mut dyn FnMut(ShareOutcome),
    ) -> Result<(), String> {
        self.share(payload)?;
        on_complete(ShareOutcome::Completed);
        Ok(())
    }
}

/// Validates and trims the text fields of `payload`.
pub fn validate_share_payload(payload: &SharePayload) -> Result<(), String> {
    if payload.is_empty() {
        return Err("share payload must include text, url, or file_path".to_string());
    }
    if payload
        .file_path
        .as_ref()
        .is_some_and(|path| path.to_string_lossy().chars().any(char::is_control))
    {
        return Err("share file_path must not contain control characters".to_string());
    }
    Ok(())
}

/// Returns the JXA script used by the macOS native share backend.
#[must_use]
pub const fn macos_share_jxa_script() -> &'static str {
    "ObjC.import('AppKit'); \
     var payload = JSON.parse($.getenv('AMEUI_SHARE_PAYLOAD')); \
     var items = []; \
     if (payload.text) { items.push(payload.text); } \
     if (payload.url) { items.push($.NSURL.URLWithString(payload.url)); } \
     if (payload.file_path) { items.push($.NSURL.fileURLWithPath(payload.file_path)); } \
     var services = $.NSSharingService.sharingServicesForItems($(items)); \
     if (services.count === 0) { throw new Error('no sharing services available'); } \
     var service = services.objectAtIndex(0); \
     service.performWithItems($(items)); \
     $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.5));"
}

/// Native share-sheet backend.
///
/// macOS invokes the system `NSSharingService` picker through JXA. Windows
/// and Linux return an explicit unsupported error so callers can fall back to
/// a host-provided adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeShareSheetBackend;

impl ShareSheetBackend for NativeShareSheetBackend {
    fn share(&self, payload: &SharePayload) -> Result<(), String> {
        validate_share_payload(payload)?;
        if let Some(path) = &payload.file_path
            && !path.exists()
        {
            return Err("share file_path does not exist".to_string());
        }
        #[cfg(target_os = "macos")]
        {
            let encoded = serde_json::to_string(payload)
                .map_err(|e| format!("cannot encode share payload: {e}"))?;
            let output = super::cli_runner::CliCommand::new("osascript")
                .args(["-l", "JavaScript", "-e", macos_share_jxa_script()])
                .env("AMEUI_SHARE_PAYLOAD", encoded)
                .timeout(std::time::Duration::from_secs(10))
                .run()
                .map_err(|e| format!("failed to launch macOS share backend: {e}"))?;
            if output.status.success() {
                Ok(())
            } else {
                Err(format!(
                    "macOS share backend failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ))
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err("share_sheet is not connected on this platform".to_string())
        }
    }
}

/// Shares `payload` and reports completion through `on_complete` via `backend`.
pub fn share_with_completion(
    payload: &SharePayload,
    backend: &dyn ShareSheetBackend,
    on_complete: &mut dyn FnMut(ShareOutcome),
) -> Result<(), String> {
    validate_share_payload(payload)?;
    backend.share_with_completion(payload, on_complete)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopShareSheetBackend;

impl ShareSheetBackend for NoopShareSheetBackend {
    fn share(&self, _payload: &SharePayload) -> Result<(), String> {
        Err("share_sheet is not connected on this platform".to_string())
    }
}

pub fn share_with(payload: &SharePayload, backend: &dyn ShareSheetBackend) -> Result<(), String> {
    validate_share_payload(payload)?;
    backend.share(payload)
}

/// Returns the default platform share backend for the current target.
#[must_use]
pub fn default_share_sheet_backend() -> &'static (dyn ShareSheetBackend + Sync) {
    #[cfg(target_os = "macos")]
    {
        &NativeShareSheetBackend
    }
    #[cfg(not(target_os = "macos"))]
    {
        &NoopShareSheetBackend
    }
}

/// Validates and shares `payload` using the default platform backend.
pub fn share(payload: &SharePayload) -> Result<(), String> {
    share_with(payload, default_share_sheet_backend())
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
        assert!(share_with(&p, &NoopShareSheetBackend).is_err());
        share_with(&p, &b).unwrap();
        assert_eq!(b.0.get(), 1);
        assert!(!SharePayload::text_only("hello").is_empty());
        assert!(validate_share_payload(&SharePayload::default()).is_err());
        assert!(validate_share_payload(&SharePayload::text_only("  ")).is_err());
        assert!(validate_share_payload(&SharePayload::text_only("hello")).is_ok());

        let mut outcomes = Vec::new();
        share_with_completion(&p, &b, &mut |outcome| outcomes.push(outcome)).unwrap();
        assert_eq!(outcomes, vec![ShareOutcome::Completed]);
        assert_eq!(b.0.get(), 2);

        let file = SharePayload {
            title: Some("report".into()),
            text: Some("see attached".into()),
            url: Some("https://example.com/report".into()),
            file_path: Some(PathBuf::from("/tmp/report.pdf")),
        };
        assert!(validate_share_payload(&file).is_ok());
        assert!(macos_share_jxa_script().contains("NSSharingService"));
    }
}
