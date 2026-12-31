//! Screen recording contract (`ReplayKit` / `MediaProjection`) (#2632).
//!
//! Complements [`super::screen_capture_state`] (capture detection) with
//! start/stop recording control. Hosts register a `RPScreenRecorder` or
//! `MediaProjection` + foreground-service adapter; desktop platforms return
//! [`ScreenRecordingError::Unsupported`] unless a host adapter is registered.

use std::path::PathBuf;

/// Options controlling a screen recording session.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ScreenRecordingOptions {
    /// Mix device audio into the recording.
    pub record_audio: bool,
    /// Mix microphone audio into the recording.
    pub record_microphone: bool,
    /// Explicit output file path. When `None` the OS picks a temp location
    /// which [`ScreenRecordingBackend::stop`] returns.
    pub output_path: Option<PathBuf>,
}

impl ScreenRecordingOptions {
    /// Recording with system audio only.
    #[must_use]
    pub const fn with_audio() -> Self {
        Self {
            record_audio: true,
            record_microphone: false,
            output_path: None,
        }
    }

    /// Recording with audio and microphone.
    #[must_use]
    pub const fn with_microphone() -> Self {
        Self {
            record_audio: true,
            record_microphone: true,
            output_path: None,
        }
    }
}

/// Errors reported by a screen recording backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenRecordingError {
    /// Screen recording is unavailable on this platform.
    Unsupported,
    /// Screen recording permission was denied.
    PermissionDenied,
    /// A recording session is already active.
    AlreadyRecording,
    /// No recording session is active.
    NotRecording,
    /// Host backend returned an error description.
    Backend(String),
}

impl ScreenRecordingError {
    /// Returns `true` when screen recording is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when recording permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for screen recording sessions.
pub trait ScreenRecordingBackend: Send + Sync {
    /// Starts a recording session with the given `options`.
    fn start(&self, options: &ScreenRecordingOptions) -> Result<(), ScreenRecordingError>;

    /// Stops the active session and returns the output file path, if any.
    fn stop(&self) -> Result<Option<PathBuf>, ScreenRecordingError>;

    /// Returns `true` while a recording session is active.
    fn is_recording(&self) -> bool;
}

type HostScreenRecordingBackend = std::sync::Arc<dyn ScreenRecordingBackend>;

static HOST_SCREEN_RECORDING_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostScreenRecordingBackend>>,
> = std::sync::OnceLock::new();

fn host_screen_recording_slot() -> &'static std::sync::Mutex<Option<HostScreenRecordingBackend>> {
    HOST_SCREEN_RECORDING_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_screen_recording_backend() -> Option<HostScreenRecordingBackend> {
    let slot = host_screen_recording_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host screen recording backend (ReplayKit /
/// MediaProjection). Registering `None` restores the `Unsupported` fallback.
pub fn register_host_screen_recording_backend(
    backend: Option<std::sync::Arc<dyn ScreenRecordingBackend>>,
) {
    if let Ok(mut slot) = host_screen_recording_slot().lock() {
        *slot = backend;
    }
}

/// Native screen recording backend forwarding to the registered host adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeScreenRecordingBackend;

impl ScreenRecordingBackend for NativeScreenRecordingBackend {
    fn start(&self, options: &ScreenRecordingOptions) -> Result<(), ScreenRecordingError> {
        host_screen_recording_backend()
            .map_or(Err(ScreenRecordingError::Unsupported), |b| b.start(options))
    }

    fn stop(&self) -> Result<Option<PathBuf>, ScreenRecordingError> {
        host_screen_recording_backend().map_or(Err(ScreenRecordingError::Unsupported), |b| b.stop())
    }

    fn is_recording(&self) -> bool {
        host_screen_recording_backend().is_some_and(|b| b.is_recording())
    }
}

/// Default no-op screen recording backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopScreenRecordingBackend;

impl ScreenRecordingBackend for NoopScreenRecordingBackend {
    fn start(&self, _options: &ScreenRecordingOptions) -> Result<(), ScreenRecordingError> {
        Err(ScreenRecordingError::Unsupported)
    }

    fn stop(&self) -> Result<Option<PathBuf>, ScreenRecordingError> {
        Err(ScreenRecordingError::Unsupported)
    }

    fn is_recording(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_recording_is_unsupported() {
        let recorder = NoopScreenRecordingBackend;
        let err = recorder
            .start(&ScreenRecordingOptions::with_audio())
            .unwrap_err();
        assert!(err.is_unsupported());
        assert!(!err.is_permission_denied());
        assert!(recorder.stop().is_err());
        assert!(!recorder.is_recording());
        assert!(ScreenRecordingOptions::with_microphone().record_microphone);
    }

    #[test]
    fn host_backend_forwards_lifecycle() {
        use std::sync::Mutex;
        struct Fake {
            recording: Mutex<bool>,
        }
        impl ScreenRecordingBackend for Fake {
            fn start(&self, _options: &ScreenRecordingOptions) -> Result<(), ScreenRecordingError> {
                *self.recording.lock().unwrap() = true;
                Ok(())
            }
            fn stop(&self) -> Result<Option<PathBuf>, ScreenRecordingError> {
                *self.recording.lock().unwrap() = false;
                Ok(Some(PathBuf::from("/tmp/out.mp4")))
            }
            fn is_recording(&self) -> bool {
                *self.recording.lock().unwrap()
            }
        }
        let fake = std::sync::Arc::new(Fake {
            recording: Mutex::new(false),
        });
        register_host_screen_recording_backend(Some(fake));
        let native = NativeScreenRecordingBackend;
        assert!(!native.is_recording());
        native.start(&ScreenRecordingOptions::default()).unwrap();
        assert!(native.is_recording());
        assert_eq!(native.stop().unwrap(), Some(PathBuf::from("/tmp/out.mp4")));
        register_host_screen_recording_backend(None);
        assert!(native.start(&ScreenRecordingOptions::default()).is_err());
    }
}
