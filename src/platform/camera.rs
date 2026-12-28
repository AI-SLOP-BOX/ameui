//! Live camera preview/capture contract (#1420).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraFacing {
    #[default]
    Back,
    Front,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraState {
    #[default]
    Stopped,
    Previewing,
    Capturing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraError {
    Unsupported,
    PermissionDenied,
    DeviceUnavailable,
}

pub trait CameraBackend: Send + Sync {
    fn start_preview(&self, facing: CameraFacing) -> Result<CameraState, CameraError>;
    fn capture_photo(&self) -> Result<Vec<u8>, CameraError>;
    fn stop(&self) -> CameraState;
}

#[derive(Debug, Default)]
pub struct NoopCameraBackend;

impl CameraBackend for NoopCameraBackend {
    fn start_preview(&self, _facing: CameraFacing) -> Result<CameraState, CameraError> {
        Err(CameraError::Unsupported)
    }

    fn capture_photo(&self) -> Result<Vec<u8>, CameraError> {
        Err(CameraError::Unsupported)
    }

    fn stop(&self) -> CameraState {
        CameraState::Stopped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_camera_backend_and_defaults() {
        let b = NoopCameraBackend;
        assert_eq!(
            b.start_preview(CameraFacing::Front),
            Err(CameraError::Unsupported)
        );
        assert_eq!(b.capture_photo(), Err(CameraError::Unsupported));
        assert_eq!(b.stop(), CameraState::Stopped);
    }
}
