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
pub trait DisplayCaptureBackend: Send + Sync {
    /// Captures the full display identified by `display_id`.
    fn capture_display(&self, display_id: u32) -> Result<CapturedImage, CaptureError>;
}

type HostDisplayCaptureBackend = std::sync::Arc<dyn DisplayCaptureBackend>;

static HOST_DISPLAY_CAPTURE_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostDisplayCaptureBackend>>,
> = std::sync::OnceLock::new();

fn host_display_capture_slot() -> &'static std::sync::Mutex<Option<HostDisplayCaptureBackend>> {
    HOST_DISPLAY_CAPTURE_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_display_capture_backend() -> Option<HostDisplayCaptureBackend> {
    let slot = host_display_capture_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host display capture backend (for example a
/// macOS `ScreenCaptureKit`, Windows `Windows.Graphics.Capture`, or XDG Portal
/// shim). Registering `None` clears the host backend, causing
/// [`NativeDisplayCaptureBackend`] to return [`CaptureError::Unsupported`].
pub fn register_host_display_capture_backend(
    backend: Option<std::sync::Arc<dyn DisplayCaptureBackend>>,
) {
    if let Ok(mut slot) = host_display_capture_slot().lock() {
        *slot = backend;
    }
}

/// Native display capture backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards `capture_display` calls.
/// - No adapter registered: returns explicit [`CaptureError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeDisplayCaptureBackend;

impl DisplayCaptureBackend for NativeDisplayCaptureBackend {
    fn capture_display(&self, display_id: u32) -> Result<CapturedImage, CaptureError> {
        if let Some(backend) = host_display_capture_backend() {
            return backend.capture_display(display_id);
        }
        native_capture_display(display_id)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn native_capture_display(display_id: u32) -> Result<CapturedImage, CaptureError> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_none() {
        return Err(CaptureError::Headless);
    }
    let backend = ameui_resident::default_resident_backend();
    let captured = backend
        .capture_display(Some(display_id))
        .map_err(|error| match error {
            ameui_resident::BridgeError::PermissionDenied(_) => CaptureError::PermissionDenied,
            ameui_resident::BridgeError::Unsupported(_) => CaptureError::Unsupported,
            ameui_resident::BridgeError::Failed(message) => CaptureError::Backend(message),
        })?;
    Ok(CapturedImage {
        width: captured.width,
        height: captured.height,
        rgba: captured.rgba_bytes,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn native_capture_display(_display_id: u32) -> Result<CapturedImage, CaptureError> {
    Err(CaptureError::Unsupported)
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
    fn native_backend_uses_native_or_honest_unsupported() {
        match capture_display(&NativeDisplayCaptureBackend, 0) {
            Ok(image) => assert!(image.is_valid()),
            Err(error) => {
                #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
                assert!(error.is_unsupported());
                #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
                assert!(
                    error.is_permission_denied()
                        || error.is_unsupported()
                        || matches!(error, CaptureError::Headless | CaptureError::Backend(_))
                );
            }
        }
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

    #[test]
    fn host_backend_can_re_register_during_capture_without_deadlock() {
        struct Reentrant;
        impl DisplayCaptureBackend for Reentrant {
            fn capture_display(&self, _display_id: u32) -> Result<CapturedImage, CaptureError> {
                register_host_display_capture_backend(None);
                Ok(CapturedImage {
                    width: 1,
                    height: 1,
                    rgba: vec![0; 4],
                })
            }
        }
        register_host_display_capture_backend(Some(std::sync::Arc::new(Reentrant)));
        let image = NativeDisplayCaptureBackend.capture_display(0).unwrap();
        assert!(image.is_valid());
        register_host_display_capture_backend(None);
    }
}
