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

impl CapturedImage {
    /// Returns the expected RGBA8 buffer length (`width * height * 4`), checking for overflow.
    #[must_use]
    pub fn expected_byte_len(&self) -> Option<usize> {
        (self.width as usize)
            .checked_mul(self.height as usize)?
            .checked_mul(4)
    }

    /// Returns `true` when `rgba.len()` matches `width * height * 4` without overflow.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.expected_byte_len() == Some(self.rgba.len())
    }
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

impl CaptureError {
    /// Returns `true` when screen capture permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }

    /// Returns `true` when display capture is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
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
        let err = capture_display(&NoopDisplayCaptureBackend, 0).unwrap_err();
        assert!(err.is_unsupported());
        assert!(!err.is_permission_denied());
        assert!(CaptureError::PermissionDenied.is_permission_denied());
    }

    #[test]
    fn validates_captured_image_buffer_size() {
        let valid = CapturedImage {
            width: 2,
            height: 3,
            rgba: vec![0; 24],
        };
        assert_eq!(valid.expected_byte_len(), Some(24));
        assert!(valid.is_valid());

        let truncated = CapturedImage {
            width: 2,
            height: 3,
            rgba: vec![0; 10],
        };
        assert!(!truncated.is_valid());
    }
}
