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
        if let Some(backend) = host_camera_backend() {
            return backend.start_preview(facing);
        }
        #[cfg(target_os = "ios")]
        {
            return ios::start_preview(facing);
        }
        #[cfg(target_os = "android")]
        {
            return android::start_preview(facing);
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            let _ = facing;
            Err(CameraError::Unsupported)
        }
    }

    fn capture_photo(&self) -> Result<Vec<u8>, CameraError> {
        if let Some(backend) = host_camera_backend() {
            return backend.capture_photo();
        }
        #[cfg(target_os = "ios")]
        {
            return ios::capture_photo();
        }
        #[cfg(target_os = "android")]
        {
            return android::capture_photo();
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            Err(CameraError::Unsupported)
        }
    }

    fn stop(&self) -> CameraState {
        if let Some(backend) = host_camera_backend() {
            return backend.stop();
        }
        #[cfg(target_os = "ios")]
        {
            return ios::stop();
        }
        #[cfg(target_os = "android")]
        {
            return android::stop();
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            CameraState::Stopped
        }
    }
}

/// Maps a [`CameraFacing`] to the `AVCaptureDevicePosition` raw value.
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn ios_capture_position_for_facing(facing: CameraFacing) -> isize {
    match facing {
        CameraFacing::Back => 1,
        CameraFacing::Front => 2,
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

#[cfg(target_os = "ios")]
mod ios {
    use super::{
        CameraError, CameraFacing, CameraState, ios_capture_position_for_facing,
    };
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
    use objc2::{
        declare_class, extern_protocol, msg_send, mutability, ClassType, DeclaredClass,
        ProtocolType,
    };
    use objc2_foundation::NSString;
    use std::sync::mpsc::{SyncSender, sync_channel};
    use std::sync::Mutex;
    use std::time::Duration;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}

    fn error_description(error: *mut AnyObject) -> Option<String> {
        if error.is_null() {
            return None;
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let text: *mut NSString = unsafe { msg_send![error, localizedDescription] };
        if text.is_null() {
            return None;
        }
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        Some(unsafe { (*text).to_string() })
    }

    static SESSION: Mutex<Option<usize>> = Mutex::new(None);
    static OUTPUT: Mutex<Option<usize>> = Mutex::new(None);
    static PHOTO_DELEGATE: Mutex<Option<usize>> = Mutex::new(None);
    static PHOTO_SENDER: Mutex<Option<SyncSender<Result<Vec<u8>, CameraError>>>> =
        Mutex::new(None);

    extern_protocol!(
        unsafe trait PhotoCaptureDelegateProtocol: NSObjectProtocol {
            #[method(photoOutput:didFinishProcessingPhoto:error:)]
            fn photo_output_did_finish_processing_photo(
                &self,
                output: &AnyObject,
                photo: &AnyObject,
                error: &AnyObject,
            );
        }

        unsafe impl ProtocolType for dyn PhotoCaptureDelegateProtocol {
            const NAME: &'static str = "AVCapturePhotoCaptureDelegate";
        }
    );

    declare_class!(
        struct AmePhotoDelegate;

        unsafe impl ClassType for AmePhotoDelegate {
            type Super = NSObject;
            type Mutability = mutability::InteriorMutable;
            const NAME: &'static str = "AmeCameraPhotoDelegate";
        }

        impl DeclaredClass for AmePhotoDelegate {}

        unsafe impl PhotoCaptureDelegateProtocol for AmePhotoDelegate {
            #[method(photoOutput:didFinishProcessingPhoto:error:)]
            fn photo_output_did_finish_processing_photo(
                &self,
                _output: &AnyObject,
                photo: &AnyObject,
                error: Option<&AnyObject>,
            ) {
                let result = if error.is_some() {
                    Err(CameraError::DeviceUnavailable)
                } else {
                    let data: *mut AnyObject =
                        // SAFETY: Objective-C message send uses the validated receiver and selector types.
                        unsafe { msg_send![photo, fileDataRepresentation] };
                    if data.is_null() {
                        Err(CameraError::DeviceUnavailable)
                    } else {
                        // SAFETY: Objective-C message send uses the validated receiver and selector types.
                        let bytes: *const u8 = unsafe { msg_send![data, bytes] };
                        let length: usize = unsafe { msg_send![data, length] };
                        if bytes.is_null() || length == 0 {
                            Err(CameraError::DeviceUnavailable)
                        } else {
                            let slice =
                                // SAFETY: the buffer and length describe initialized memory within the same allocation.
                                unsafe { std::slice::from_raw_parts(bytes, length) };
                            Ok(slice.to_vec())
                        }
                    }
                };
                if let Some(sender) = PHOTO_SENDER
                    .lock()
                    .ok()
                    .and_then(|mut slot| slot.take())
                {
                    let _ = sender.send(result);
                }
            }
        }
    );

    unsafe impl NSObjectProtocol for AmePhotoDelegate {}

    fn authorization_status() -> isize {
        let Some(cls) = AnyClass::get("AVCaptureDevice") else {
            return -1;
        };
        let media = NSString::from_str("vide");
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe { msg_send![cls, authorizationStatusForMediaType: &*media] }
    }

    fn find_device(facing: CameraFacing) -> Option<*mut AnyObject> {
        let device_cls = AnyClass::get("AVCaptureDevice")?;
        let media = NSString::from_str("vide");
        let devices: *mut AnyObject =
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe { msg_send![device_cls, devicesWithMediaType: &*media] };
        let target_position = ios_capture_position_for_facing(facing);
        unsafe {
            if !devices.is_null() {
                let count: usize = msg_send![devices, count];
                for index in 0..count {
                    let device: *mut AnyObject = msg_send![devices, objectAtIndex: index];
                    if device.is_null() {
                        continue;
                    }
                    let position: isize = msg_send![device, position];
                    if position == target_position {
                        return Some(device);
                    }
                }
            }
            let default_device: *mut AnyObject =
                msg_send![device_cls, defaultDeviceWithMediaType: &*media];
            if default_device.is_null() {
                None
            } else {
                let position: isize = msg_send![default_device, position];
                if position == target_position {
                    Some(default_device)
                } else {
                    None
                }
            }
        }
    }

    fn new_object(cls: &AnyClass) -> Option<Retained<AnyObject>> {
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let raw: *mut AnyObject = msg_send![cls, alloc];
            let raw: *mut AnyObject = msg_send![raw, init];
            Retained::from_raw(raw)
        }
    }

    pub(super) fn start_preview(facing: CameraFacing) -> Result<CameraState, CameraError> {
        if authorization_status() != 3 {
            return Err(CameraError::PermissionDenied);
        }
        if SESSION.lock().ok().and_then(|slot| *slot).is_some() {
            return Ok(CameraState::Previewing);
        }
        let Some(device) = find_device(facing) else {
            return Err(CameraError::DeviceUnavailable);
        };
        let Some(session_cls) = AnyClass::get("AVCaptureSession") else {
            return Err(CameraError::DeviceUnavailable);
        };
        let Some(output_cls) = AnyClass::get("AVCapturePhotoOutput") else {
            return Err(CameraError::DeviceUnavailable);
        };
        let Some(input_cls) = AnyClass::get("AVCaptureDeviceInput") else {
            return Err(CameraError::DeviceUnavailable);
        };
        let Some(session) = new_object(session_cls) else {
            return Err(CameraError::DeviceUnavailable);
        };
        let mut error: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let input: *mut AnyObject = unsafe {
            msg_send![input_cls, deviceInputWithDevice: device, error: &mut error]
        };
        if input.is_null() {
            if let Some(description) = error_description(error) {
                eprintln!("AVCaptureDeviceInput creation failed: {description}");
            }
            return Err(CameraError::DeviceUnavailable);
        }
        let Some(output) = new_object(output_cls) else {
            return Err(CameraError::DeviceUnavailable);
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = msg_send![&*session, beginConfiguration];
            let added: Bool = msg_send![&*session, canAddInput: input];
            if !added.as_bool() {
                let _: () = msg_send![&*session, commitConfiguration];
                return Err(CameraError::DeviceUnavailable);
            }
            let _: () = msg_send![&*session, addInput: input];
            let can_add_output: Bool = msg_send![&*session, canAddOutput: &*output];
            if !can_add_output.as_bool() {
                let _: () = msg_send![&*session, commitConfiguration];
                return Err(CameraError::DeviceUnavailable);
            }
            let _: () = msg_send![&*session, addOutput: &*output];
            let _: () = msg_send![&*session, commitConfiguration];
            let _: () = msg_send![&*session, startRunning];
            if let Ok(mut slot) = SESSION.lock() {
                *slot = Some(Retained::into_raw(session) as usize);
            }
            if let Ok(mut slot) = OUTPUT.lock() {
                *slot = Some(Retained::into_raw(output) as usize);
            }
        }
        Ok(CameraState::Previewing)
    }

    pub(super) fn capture_photo() -> Result<Vec<u8>, CameraError> {
        let output = OUTPUT
            .lock()
            .ok()
            .and_then(|slot| *slot)
            .map(|ptr| ptr as *mut AnyObject)
            .ok_or(CameraError::DeviceUnavailable)?;
        let Some(settings_cls) = AnyClass::get("AVCapturePhotoSettings") else {
            return Err(CameraError::DeviceUnavailable);
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let settings: *mut AnyObject = unsafe { msg_send![settings_cls, photoSettings] };
        if settings.is_null() {
            return Err(CameraError::DeviceUnavailable);
        }
        let _ = AmePhotoDelegate::class();
        let Some(delegate_cls) = AnyClass::get("AmeCameraPhotoDelegate") else {
            return Err(CameraError::DeviceUnavailable);
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let delegate: *mut AnyObject = unsafe { msg_send![delegate_cls, new] };
        if delegate.is_null() {
            return Err(CameraError::DeviceUnavailable);
        }
        let (tx, rx) = sync_channel::<Result<Vec<u8>, CameraError>>(1);
        if let Ok(mut slot) = PHOTO_SENDER.lock() {
            *slot = Some(tx);
        }
        if let Ok(mut slot) = PHOTO_DELEGATE.lock() {
            *slot = Some(delegate as usize);
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = msg_send![
                output,
                capturePhotoWithSettings: settings,
                delegate: delegate
            ];
        }
        let result = rx
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or(Err(CameraError::DeviceUnavailable));
        if let Ok(mut slot) = PHOTO_SENDER.lock() {
            slot.take();
        }
        if let Some(ptr) = PHOTO_DELEGATE
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
        {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe {
                let _: () = msg_send![ptr as *mut AnyObject, release];
            }
        }
        result
    }

    pub(super) fn stop() -> CameraState {
        let session = SESSION
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
            .map(|ptr| ptr as *mut AnyObject);
        let output = OUTPUT
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
            .map(|ptr| ptr as *mut AnyObject);
        if let Some(session) = session {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe {
                let _: () = msg_send![session, stopRunning];
                drop(Retained::from_raw(session));
            }
        }
        if let Some(output) = output {
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            unsafe {
                drop(Retained::from_raw(output));
            }
        }
        CameraState::Stopped
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::{CameraError, CameraFacing, CameraState};

    struct JniError(String);

    impl std::fmt::Display for JniError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str(&self.0)
        }
    }

    impl From<jni::errors::Error> for JniError {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }

    fn attach<R>(
        work: impl FnOnce(&mut jni::Env<'_>, &jni::objects::JObject) -> Result<R, JniError>,
    ) -> Result<R, String> {
        use jni::objects::JObject;
        use std::mem::ManuallyDrop;
        let app = crate::platform::android::android_app()
            .ok_or_else(|| "AndroidApp is not registered".to_string())?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return Err("Android JVM or activity pointer is null".to_string());
        }
        // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) };
        vm.attach_current_thread(|env: &mut jni::Env<'_>| -> Result<R, JniError> {
            let result = (|| {
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                work(env, &activity)
            })();
            if result.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        })
        .map_err(|error| error.to_string())
    }

    fn camera_permission_granted() -> Result<bool, String> {
        use jni::objects::JValue;
        use jni::{jni_sig, jni_str};
        attach(|env, activity| {
            let permission = env.new_string("android.permission.CAMERA")?;
            let granted: i32 = env
                .call_method(
                    activity,
                    jni_str!("checkSelfPermission"),
                    jni_sig!("(Ljava/lang/String;)I"),
                    &[JValue::Object(&permission)],
                )?
                .i()?;
            Ok(granted == 0)
        })
    }

    pub(super) fn start_preview(facing: CameraFacing) -> Result<CameraState, CameraError> {
        let _ = facing;
        match camera_permission_granted() {
            Ok(true) => Err(CameraError::DeviceUnavailable),
            Ok(false) => Err(CameraError::PermissionDenied),
            Err(_) => Err(CameraError::DeviceUnavailable),
        }
    }

    pub(super) fn capture_photo() -> Result<Vec<u8>, CameraError> {
        match camera_permission_granted() {
            Ok(true) => Err(CameraError::DeviceUnavailable),
            Ok(false) => Err(CameraError::PermissionDenied),
            Err(_) => Err(CameraError::DeviceUnavailable),
        }
    }

    pub(super) fn stop() -> CameraState {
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

    #[test]
    fn camera_facing_maps_to_ios_positions() {
        use crate::platform::camera::ios_capture_position_for_facing;
        assert_eq!(ios_capture_position_for_facing(CameraFacing::Back), 1);
        assert_eq!(ios_capture_position_for_facing(CameraFacing::Front), 2);
    }
}
