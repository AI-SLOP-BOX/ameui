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

type HostCameraBackend = std::sync::Arc<dyn CameraBackend>;

static HOST_CAMERA_BACKEND: std::sync::OnceLock<std::sync::Mutex<Option<HostCameraBackend>>> =
    std::sync::OnceLock::new();

fn host_camera_slot() -> &'static std::sync::Mutex<Option<HostCameraBackend>> {
    HOST_CAMERA_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

/// Registers the process-wide host camera backend (for example an Android
/// `CameraX` or iOS `AVCaptureSession` shim). Registering `None` clears the
/// host backend, causing [`NativeCameraBackend`] to return
/// [`CameraError::Unsupported`].
pub fn register_host_camera_backend(backend: Option<std::sync::Arc<dyn CameraBackend>>) {
    if let Ok(mut slot) = host_camera_slot().lock() {
        *slot = backend;
    }
}

/// Native camera backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards all operations to it.
/// - No adapter registered: returns explicit [`CameraError::Unsupported`] and
///   keeps the camera stopped.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeCameraBackend;

impl CameraBackend for NativeCameraBackend {
    fn start_preview(&self, facing: CameraFacing) -> Result<CameraState, CameraError> {
        let Ok(slot) = host_camera_slot().lock() else {
            return Err(CameraError::Unsupported);
        };
        match slot.as_ref() {
            Some(backend) => backend.start_preview(facing),
            None => Err(CameraError::Unsupported),
        }
    }

    fn capture_photo(&self) -> Result<Vec<u8>, CameraError> {
        let Ok(slot) = host_camera_slot().lock() else {
            return Err(CameraError::Unsupported);
        };
        match slot.as_ref() {
            Some(backend) => backend.capture_photo(),
            None => Err(CameraError::Unsupported),
        }
    }

    fn stop(&self) -> CameraState {
        let Ok(slot) = host_camera_slot().lock() else {
            return CameraState::Stopped;
        };
        match slot.as_ref() {
            Some(backend) => backend.stop(),
            None => CameraState::Stopped,
        }
    }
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
