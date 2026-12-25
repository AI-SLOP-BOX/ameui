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

/// Aspect ratio hint for a Picture-in-Picture window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipAspectRatio {
    pub width: u32,
    pub height: u32,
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
pub trait PictureInPictureBackend {
    /// Returns whether PiP is supported on the current host.
    fn is_supported(&self) -> bool;

    /// Requests entering PiP mode with the given `aspect_ratio`.
    fn enter_pip(&self, aspect_ratio: PipAspectRatio) -> Result<(), PipError>;

    /// Requests exiting PiP mode.
    fn exit_pip(&self) -> Result<(), PipError>;

    /// Returns the current PiP lifecycle state.
    fn state(&self) -> PipState;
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
        assert!(!backend.is_supported());
        assert_eq!(backend.state(), PipState::Inactive);
        assert_eq!(backend.enter_pip(ratio), Err(PipError::Unsupported));
        assert_eq!(backend.exit_pip(), Err(PipError::Unsupported));
    }
}
