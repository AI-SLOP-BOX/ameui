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

fn host_camera_backend() -> Option<HostCameraBackend> {
    let slot = host_camera_slot().lock().ok()?;
    slot.clone()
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
        host_camera_backend().map_or(Err(CameraError::Unsupported), |backend| {
            backend.start_preview(facing)
        })
    }

    fn capture_photo(&self) -> Result<Vec<u8>, CameraError> {
        host_camera_backend().map_or(Err(CameraError::Unsupported), |backend| {
            backend.capture_photo()
        })
    }

    fn stop(&self) -> CameraState {
        host_camera_backend().map_or(CameraState::Stopped, |backend| backend.stop())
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

#[cfg(test)]
mod host_callback_tests {
    use super::*;

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct ClearingCamera;

    impl CameraBackend for ClearingCamera {
        fn start_preview(&self, _facing: CameraFacing) -> Result<CameraState, CameraError> {
            register_host_camera_backend(None);
            Ok(CameraState::Previewing)
        }

        fn capture_photo(&self) -> Result<Vec<u8>, CameraError> {
            Ok(vec![1, 2, 3])
        }

        fn stop(&self) -> CameraState {
            CameraState::Stopped
        }
    }

    #[test]
    fn host_adapter_can_re_register_during_preview_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        register_host_camera_backend(Some(std::sync::Arc::new(ClearingCamera)));
        let native = NativeCameraBackend;
        assert_eq!(
            native.start_preview(CameraFacing::Back),
            Ok(CameraState::Previewing)
        );
        assert_eq!(
            native.capture_photo(),
            Err(CameraError::Unsupported),
            "cleared host adapter must disable further calls"
        );
        register_host_camera_backend(None);
    }
}
