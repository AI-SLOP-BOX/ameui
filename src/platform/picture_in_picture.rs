//! Opt-in Picture-in-Picture (PiP) API contract.
//!
//! Models iOS/macOS `AVPictureInPictureController` and Android
//! `PictureInPictureParams` enter/exit requests and lifecycle state tracking.

/// Current PiP lifecycle state reported by the host platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PipState {
    #[default]
    Inactive,
    Starting,
    Active,
    Stopping,
}

impl PipState {
    /// Returns `true` when PiP mode is active.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }

    /// Returns `true` when PiP is entering or exiting.
    #[must_use]
    pub const fn is_transitioning(self) -> bool {
        matches!(self, Self::Starting | Self::Stopping)
    }
}

/// Aspect ratio hint for a Picture-in-Picture window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipAspectRatio {
    pub width: u32,
    pub height: u32,
}

impl PipAspectRatio {
    /// Returns `true` when both `width` and `height` are strictly positive.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.width > 0 && self.height > 0
    }

    /// Returns `width / height` as `f32` when valid.
    #[must_use]
    pub fn as_f32(self) -> Option<f32> {
        self.is_valid()
            .then_some(self.width as f32 / self.height as f32)
    }
}

impl Default for PipAspectRatio {
    fn default() -> Self {
        Self {
            width: 16,
            height: 9,
        }
    }
}

/// Errors reported when entering or exiting PiP mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipError {
    /// PiP is not supported on the current host or configuration.
    Unsupported,
    /// Invalid aspect ratio (zero width or height).
    InvalidAspectRatio,
    /// Host backend returned an error description.
    Backend(String),
}

/// Host backend contract for Picture-in-Picture control.
pub trait PictureInPictureBackend: Send + Sync {
    /// Returns whether PiP is supported on the current host.
    fn is_supported(&self) -> bool;

    /// Requests entering PiP mode with the given `aspect_ratio`.
    fn enter_pip(&self, aspect_ratio: PipAspectRatio) -> Result<(), PipError>;

    /// Requests exiting PiP mode.
    fn exit_pip(&self) -> Result<(), PipError>;

    /// Returns the current PiP lifecycle state.
    fn state(&self) -> PipState;
}

type HostPictureInPictureBackend = std::sync::Arc<dyn PictureInPictureBackend>;

static HOST_PICTURE_IN_PICTURE_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostPictureInPictureBackend>>,
> = std::sync::OnceLock::new();

fn host_picture_in_picture_slot() -> &'static std::sync::Mutex<Option<HostPictureInPictureBackend>>
{
    HOST_PICTURE_IN_PICTURE_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

/// Registers the process-wide host Picture-in-Picture backend (for example an
/// iOS/macOS `AVPictureInPictureController` or Android `PictureInPictureParams`
/// shim). Registering `None` clears the host backend, causing
/// [`NativePictureInPictureBackend`] to report unsupported / inactive.
pub fn register_host_picture_in_picture_backend(
    backend: Option<std::sync::Arc<dyn PictureInPictureBackend>>,
) {
    if let Ok(mut slot) = host_picture_in_picture_slot().lock() {
        *slot = backend;
    }
}

/// Native Picture-in-Picture backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards support query, enter/exit, and state.
/// - No adapter registered: reports unsupported and [`PipState::Inactive`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativePictureInPictureBackend;

impl PictureInPictureBackend for NativePictureInPictureBackend {
    fn is_supported(&self) -> bool {
        let Ok(slot) = host_picture_in_picture_slot().lock() else {
            return false;
        };
        slot.as_ref().is_some_and(|backend| backend.is_supported())
    }

    fn enter_pip(&self, aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
        let Ok(slot) = host_picture_in_picture_slot().lock() else {
            return Err(PipError::Unsupported);
        };
        match slot.as_ref() {
            Some(backend) => backend.enter_pip(aspect_ratio),
            None => Err(PipError::Unsupported),
        }
    }

    fn exit_pip(&self) -> Result<(), PipError> {
        let Ok(slot) = host_picture_in_picture_slot().lock() else {
            return Err(PipError::Unsupported);
        };
        match slot.as_ref() {
            Some(backend) => backend.exit_pip(),
            None => Err(PipError::Unsupported),
        }
    }

    fn state(&self) -> PipState {
        let Ok(slot) = host_picture_in_picture_slot().lock() else {
            return PipState::Inactive;
        };
        match slot.as_ref() {
            Some(backend) => backend.state(),
            None => PipState::Inactive,
        }
    }
}

/// Validates `aspect_ratio` before forwarding `enter_pip` to `backend`.
pub fn enter_pip_validated(
    backend: &dyn PictureInPictureBackend,
    aspect_ratio: PipAspectRatio,
) -> Result<(), PipError> {
    if !aspect_ratio.is_valid() {
        return Err(PipError::InvalidAspectRatio);
    }
    backend.enter_pip(aspect_ratio)
}

/// Default no-op backend for platforms without PiP support.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPictureInPictureBackend;

impl PictureInPictureBackend for NoopPictureInPictureBackend {
    fn is_supported(&self) -> bool {
        false
    }

    fn enter_pip(&self, _aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
        Err(PipError::Unsupported)
    }

    fn exit_pip(&self) -> Result<(), PipError> {
        Err(PipError::Unsupported)
    }

    fn state(&self) -> PipState {
        PipState::Inactive
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_pip_backend_reports_unsupported() {
        let backend = NoopPictureInPictureBackend;
        let ratio = PipAspectRatio::default();
        assert_eq!((ratio.width, ratio.height), (16, 9));
        assert!(ratio.is_valid());
        assert!(ratio.as_f32().unwrap() > 1.7);
        assert!(!backend.is_supported());
        assert_eq!(backend.state(), PipState::Inactive);
        assert!(!PipState::Inactive.is_active());
        assert!(PipState::Starting.is_transitioning());
        assert_eq!(backend.enter_pip(ratio), Err(PipError::Unsupported));
        assert_eq!(
            enter_pip_validated(
                &backend,
                PipAspectRatio {
                    width: 0,
                    height: 9,
                },
            ),
            Err(PipError::InvalidAspectRatio)
        );
        assert_eq!(backend.exit_pip(), Err(PipError::Unsupported));
    }
}
