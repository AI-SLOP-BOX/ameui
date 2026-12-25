//! Permission-aware screen / display capture API contract.
//!
//! Covers macOS `ScreenCaptureKit`, Windows `Windows.Graphics.Capture` / DXGI,
//! and Linux XDG Desktop Portal (`org.freedesktop.portal.Screenshot`).

/// Captured RGBA8 image buffer returned by a display capture operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Errors reported when capturing a display or pixel region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureError {
    /// Screen capture permission was denied by the user or OS policy.
    PermissionDenied,
    /// No interactive display is available (e.g. headless CI environment).
    Headless,
    /// Display capture is unsupported on the current platform.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

/// Host backend contract for capturing a display surface.
pub trait DisplayCaptureBackend {
    /// Captures the full display identified by `display_id`.
    fn capture_display(&self, display_id: u32) -> Result<CapturedImage, CaptureError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopDisplayCaptureBackend;

impl DisplayCaptureBackend for NoopDisplayCaptureBackend {
    fn capture_display(&self, _display_id: u32) -> Result<CapturedImage, CaptureError> {
        Err(CaptureError::Unsupported)
    }
}

/// Captures `display_id` through `backend`.
pub fn capture_display(
    backend: &dyn DisplayCaptureBackend,
    display_id: u32,
) -> Result<CapturedImage, CaptureError> {
    backend.capture_display(display_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_capture_returns_unsupported() {
        assert_eq!(
            capture_display(&NoopDisplayCaptureBackend, 0),
            Err(CaptureError::Unsupported)
        );
    }
}
