//! Unified runtime permissions contract (`PermissionStatus` / `request_permission`) (#861).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Microphone,
    Photos,
    Location,
    Notifications,
    Contacts,
    Calendar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionStatus {
    Granted,
    Denied,
    PermanentlyDenied,
    NotDetermined,
}

impl PermissionStatus {
    /// Returns `true` when the permission is granted.
    #[must_use]
    pub const fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }

    /// Returns `true` when calling `request` is meaningful (not yet granted or permanently denied).
    #[must_use]
    pub const fn can_request(self) -> bool {
        !matches!(self, Self::Granted | Self::PermanentlyDenied)
    }
}

pub trait PermissionBackend: Send + Sync {
    fn check(&self, permission: Permission) -> PermissionStatus;
    fn request(&self, permission: Permission) -> PermissionStatus;
}

type HostPermissionBackend = std::sync::Arc<dyn PermissionBackend>;

static HOST_PERMISSION_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostPermissionBackend>>,
> = std::sync::OnceLock::new();

fn host_permission_slot() -> &'static std::sync::Mutex<Option<HostPermissionBackend>> {
    HOST_PERMISSION_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

/// Registers the process-wide host permission backend (for example an Android
/// `ActivityCompat.requestPermissions` or iOS `AVCaptureDevice` / `PHPhotoLibrary`
/// shim). Registering `None` clears the host backend, causing
/// [`NativePermissionBackend`] to report `NotDetermined` / `Denied`.
pub fn register_host_permission_backend(backend: Option<std::sync::Arc<dyn PermissionBackend>>) {
    if let Ok(mut slot) = host_permission_slot().lock() {
        *slot = backend;
    }
}

/// Native permission backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards check and request calls.
/// - No adapter registered: reports `NotDetermined` on check and `Denied` on
///   request, matching [`NoopPermissionBackend`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativePermissionBackend;

fn host_permission_backend() -> Option<HostPermissionBackend> {
    host_permission_slot()
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
}

/// Maps the raw iOS `AVAuthorizationStatus` value to [`PermissionStatus`].
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn ios_capture_status_from_raw(raw: isize) -> PermissionStatus {
    match raw {
        0 => PermissionStatus::NotDetermined,
        1 => PermissionStatus::PermanentlyDenied,
        2 => PermissionStatus::Denied,
        3 => PermissionStatus::Granted,
        _ => PermissionStatus::NotDetermined,
    }
}

/// Maps the raw iOS `PHAuthorizationStatus` value to [`PermissionStatus`].
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn ios_photo_status_from_raw(raw: isize) -> PermissionStatus {
    match raw {
        0 => PermissionStatus::NotDetermined,
        1 => PermissionStatus::PermanentlyDenied,
        2 => PermissionStatus::Denied,
        3 | 4 => PermissionStatus::Granted,
        _ => PermissionStatus::NotDetermined,
    }
}

/// Maps the raw iOS `CLAuthorizationStatus` value to [`PermissionStatus`].
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn ios_location_status_from_raw(raw: isize) -> PermissionStatus {
    match raw {
        0 => PermissionStatus::NotDetermined,
        1 => PermissionStatus::PermanentlyDenied,
        2 => PermissionStatus::Denied,
        3 | 4 => PermissionStatus::Granted,
        _ => PermissionStatus::NotDetermined,
    }
}

/// Maps the raw iOS `UNAuthorizationStatus` value to [`PermissionStatus`].
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn ios_notification_status_from_raw(raw: isize) -> PermissionStatus {
    match raw {
        0 => PermissionStatus::NotDetermined,
        1 => PermissionStatus::Denied,
        2 | 3 | 4 => PermissionStatus::Granted,
        _ => PermissionStatus::NotDetermined,
    }
}

/// Maps the raw iOS `CNAuthorizationStatus` value to [`PermissionStatus`].
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn ios_contacts_status_from_raw(raw: isize) -> PermissionStatus {
    match raw {
        0 => PermissionStatus::NotDetermined,
        1 => PermissionStatus::PermanentlyDenied,
        2 => PermissionStatus::Denied,
        3 | 4 => PermissionStatus::Granted,
        _ => PermissionStatus::NotDetermined,
    }
}

/// Maps the raw iOS `EKAuthorizationStatus` value to [`PermissionStatus`].
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn ios_calendar_status_from_raw(raw: isize) -> PermissionStatus {
    match raw {
        0 => PermissionStatus::NotDetermined,
        1 => PermissionStatus::PermanentlyDenied,
        2 => PermissionStatus::Denied,
        3 | 4 => PermissionStatus::Granted,
        _ => PermissionStatus::NotDetermined,
    }
}

/// Returns the Android runtime permission string for `permission`.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) const fn android_permission_name(permission: Permission, sdk_int: i32) -> &'static str {
    match permission {
        Permission::Camera => "android.permission.CAMERA",
        Permission::Microphone => "android.permission.RECORD_AUDIO",
        Permission::Photos => {
            if sdk_int >= 33 {
                "android.permission.READ_MEDIA_IMAGES"
            } else {
                "android.permission.READ_EXTERNAL_STORAGE"
            }
        }
        Permission::Location => "android.permission.ACCESS_FINE_LOCATION",
        Permission::Notifications => "android.permission.POST_NOTIFICATIONS",
        Permission::Contacts => "android.permission.READ_CONTACTS",
        Permission::Calendar => "android.permission.READ_CALENDAR",
    }
}

/// Returns `true` when the permission is granted by default on this Android API level.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) const fn android_permission_granted_by_default(
    permission: Permission,
    sdk_int: i32,
) -> bool {
    matches!(permission, Permission::Notifications) && sdk_int < 33
}

impl PermissionBackend for NativePermissionBackend {
    fn check(&self, permission: Permission) -> PermissionStatus {
        if let Some(backend) = host_permission_backend() {
            return backend.check(permission);
        }
        #[cfg(target_os = "ios")]
        {
            return ios::check(permission);
        }
        #[cfg(target_os = "android")]
        {
            return android::check(permission);
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            let _ = permission;
            PermissionStatus::NotDetermined
        }
    }

    fn request(&self, permission: Permission) -> PermissionStatus {
        if let Some(backend) = host_permission_backend() {
            return backend.request(permission);
        }
        #[cfg(target_os = "ios")]
        {
            return ios::request(permission);
        }
        #[cfg(target_os = "android")]
        {
            return android::request(permission);
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            let _ = permission;
            PermissionStatus::Denied
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPermissionBackend;

impl PermissionBackend for NoopPermissionBackend {
    fn check(&self, _permission: Permission) -> PermissionStatus {
        PermissionStatus::NotDetermined
    }
    fn request(&self, _permission: Permission) -> PermissionStatus {
        PermissionStatus::Denied
    }
}

pub fn check_permission_with(
    permission: Permission,
    backend: &dyn PermissionBackend,
) -> PermissionStatus {
    backend.check(permission)
}

pub fn request_permission_with(
    permission: Permission,
    backend: &dyn PermissionBackend,
) -> PermissionStatus {
    backend.request(permission)
}

/// Checks `permission` first and only calls `request` when the current status allows prompting.
pub fn ensure_permission_with(
    permission: Permission,
    backend: &dyn PermissionBackend,
) -> PermissionStatus {
    let status = backend.check(permission);
    if status.can_request() {
        backend.request(permission)
    } else {
        status
    }
}

#[cfg(target_os = "ios")]
mod ios {
    use super::{
        Permission, PermissionStatus, ios_capture_status_from_raw, ios_location_status_from_raw,
        ios_notification_status_from_raw, ios_photo_status_from_raw,
    };
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::sel;
    use objc2_foundation::NSString;
    use std::sync::mpsc;
    use std::time::Duration;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}
    #[link(name = "Photos", kind = "framework")]
    unsafe extern "C" {}
    #[link(name = "CoreLocation", kind = "framework")]
    unsafe extern "C" {}
    #[link(name = "UserNotifications", kind = "framework")]
    unsafe extern "C" {}

    unsafe extern "C" {
        fn dispatch_async_f(
            queue: *mut std::ffi::c_void,
            context: *mut std::ffi::c_void,
            work: extern "C" fn(*mut std::ffi::c_void),
        );
        fn dispatch_get_main_queue() -> *mut std::ffi::c_void;
    }

    const WAIT_DURATION: Duration = Duration::from_secs(30);

    pub(super) fn check(permission: Permission) -> PermissionStatus {
        match permission {
            Permission::Camera => capture_status("vide"),
            Permission::Microphone => capture_status("soun"),
            Permission::Photos => photo_status(),
            Permission::Location => location_status(),
            Permission::Notifications => notification_status(),
            Permission::Contacts => contacts_status(),
            Permission::Calendar => calendar_status(),
        }
    }

    pub(super) fn request(permission: Permission) -> PermissionStatus {
        match permission {
            Permission::Camera => request_capture("vide", ios_capture_status_from_raw),
            Permission::Microphone => request_capture("soun", ios_capture_status_from_raw),
            Permission::Photos => request_photos(),
            Permission::Location => request_location(),
            Permission::Notifications => request_notifications(),
            Permission::Contacts => request_contacts(),
            Permission::Calendar => request_calendar(),
        }
    }

    fn capture_status(media_type: &str) -> PermissionStatus {
        let Some(cls) = AnyClass::get("AVCaptureDevice") else {
            return PermissionStatus::NotDetermined;
        };
        let media = NSString::from_str(media_type);
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let raw: isize = unsafe { objc2::msg_send![cls, authorizationStatusForMediaType: &*media] };
        ios_capture_status_from_raw(raw)
    }

    fn request_capture(media_type: &str, map: fn(isize) -> PermissionStatus) -> PermissionStatus {
        let Some(cls) = AnyClass::get("AVCaptureDevice") else {
            return PermissionStatus::Denied;
        };
        let media = NSString::from_str(media_type);
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let block = block2::RcBlock::new(move |granted: Bool| {
            let _ = tx.send(granted.as_bool());
        });
        let block_ref: &block2::Block<dyn Fn(Bool)> = &block;
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = objc2::msg_send![
                cls,
                requestAccessForMediaType: &*media,
                completionHandler: block_ref
            ];
        }
        match rx.recv_timeout(WAIT_DURATION) {
            Ok(true) => PermissionStatus::Granted,
            Ok(false) => PermissionStatus::Denied,
            Err(_) => map(0),
        }
    }

    fn photo_status() -> PermissionStatus {
        let Some(cls) = AnyClass::get("PHPhotoLibrary") else {
            return PermissionStatus::NotDetermined;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let has_access_level: Bool = unsafe {
            objc2::msg_send![cls, respondsToSelector: sel!(authorizationStatusForAccessLevel:)]
        };
        let raw: isize = if has_access_level.as_bool() {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe { objc2::msg_send![cls, authorizationStatusForAccessLevel: 2isize] }
        } else {
            unsafe { objc2::msg_send![cls, authorizationStatus] }
        };
        ios_photo_status_from_raw(raw)
    }

    fn request_photos() -> PermissionStatus {
        let Some(cls) = AnyClass::get("PHPhotoLibrary") else {
            return PermissionStatus::Denied;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let has_access_level: Bool = unsafe {
            objc2::msg_send![cls, respondsToSelector: sel!(requestAuthorizationForAccessLevel:handler:)]
        };
        let (tx, rx) = mpsc::sync_channel::<isize>(1);
        if has_access_level.as_bool() {
            let block = block2::RcBlock::new(move |status: isize| {
                let _ = tx.send(status);
            });
            let block_ref: &block2::Block<dyn Fn(isize)> = &block;
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe {
                let _: () = objc2::msg_send![
                    cls,
                    requestAuthorizationForAccessLevel: 2isize,
                    handler: block_ref
                ];
            }
        } else {
            let block = block2::RcBlock::new(move |status: isize| {
                let _ = tx.send(status);
            });
            let block_ref: &block2::Block<dyn Fn(isize)> = &block;
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe {
                let _: () = objc2::msg_send![cls, requestAuthorization: block_ref];
            }
        }
        match rx.recv_timeout(WAIT_DURATION) {
            Ok(raw) => ios_photo_status_from_raw(raw),
            Err(_) => PermissionStatus::Denied,
        }
    }

    fn location_status() -> PermissionStatus {
        let Some(cls) = AnyClass::get("CLLocationManager") else {
            return PermissionStatus::NotDetermined;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let raw: isize = unsafe { objc2::msg_send![cls, authorizationStatus] };
        ios_location_status_from_raw(raw)
    }

    static LOCATION_MANAGER: std::sync::Mutex<Option<usize>> = std::sync::Mutex::new(None);

    extern "C" fn request_location_on_main(_: *mut std::ffi::c_void) {
        let Some(cls) = AnyClass::get("CLLocationManager") else {
            return;
        };
        let mut slot = LOCATION_MANAGER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let manager = match *slot {
            Some(raw) => raw as *mut AnyObject,
            None => {
                // SAFETY: alloc/init runs on the main thread and returns an
                // owned (+1) CLLocationManager wrapped in `Retained`.
                let raw: *mut AnyObject = unsafe {
                    let alloc: *mut AnyObject = objc2::msg_send![cls, alloc];
                    objc2::msg_send![alloc, init]
                };
                // SAFETY: the Objective-C pointer is a +1 reference that Rust now owns.
                let Some(manager) = (unsafe { Retained::from_raw(raw) }) else {
                    return;
                };
                let raw = Retained::into_raw(manager);
                *slot = Some(raw as usize);
                raw
            }
        };
        if manager.is_null() {
            return;
        }
        // SAFETY: requestWhenInUseAuthorization is dispatched on the main
        // thread via `dispatch_async_f`.
        let _: () = unsafe { objc2::msg_send![manager, requestWhenInUseAuthorization] };
    }

    fn request_location() -> PermissionStatus {
        let status = location_status();
        if !matches!(status, PermissionStatus::NotDetermined) {
            return status;
        }
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        unsafe {
            dispatch_async_f(
                dispatch_get_main_queue(),
                std::ptr::null_mut(),
                request_location_on_main,
            );
        }
        status
    }

    fn contacts_status() -> PermissionStatus {
        let Some(cls) = AnyClass::get("CNContactStore") else {
            return PermissionStatus::NotDetermined;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let raw: isize = unsafe {
            objc2::msg_send![cls, authorizationStatusForEntityType: 0isize]
        };
        super::ios_contacts_status_from_raw(raw)
    }

    fn request_contacts() -> PermissionStatus {
        let Some(cls) = AnyClass::get("CNContactStore") else {
            return PermissionStatus::Denied;
        };
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let block = block2::RcBlock::new(move |granted: Bool, _error: *mut AnyObject| {
            let _ = tx.send(granted.as_bool());
        });
        let block_ref: &block2::Block<dyn Fn(Bool, *mut AnyObject)> = &block;
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = objc2::msg_send![
                cls,
                requestAccessForEntityType: 0isize,
                completionHandler: block_ref
            ];
        }
        match rx.recv_timeout(WAIT_DURATION) {
            Ok(true) => PermissionStatus::Granted,
            Ok(false) => PermissionStatus::Denied,
            Err(_) => PermissionStatus::NotDetermined,
        }
    }

    fn calendar_status() -> PermissionStatus {
        let Some(cls) = AnyClass::get("EKEventStore") else {
            return PermissionStatus::NotDetermined;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let raw: isize = unsafe {
            objc2::msg_send![cls, authorizationStatusForEntityType: 0isize]
        };
        super::ios_calendar_status_from_raw(raw)
    }

    fn request_calendar() -> PermissionStatus {
        let Some(cls) = AnyClass::get("EKEventStore") else {
            return PermissionStatus::Denied;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let store: Retained<AnyObject> = unsafe {
            let raw: *mut AnyObject = objc2::msg_send![cls, alloc];
            let raw: *mut AnyObject = objc2::msg_send![raw, init];
            match Retained::from_raw(raw) {
                Some(store) => store,
                None => return PermissionStatus::Denied,
            }
        };
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let block = block2::RcBlock::new(move |granted: Bool, _error: *mut AnyObject| {
            let _ = tx.send(granted.as_bool());
        });
        let block_ref: &block2::Block<dyn Fn(Bool, *mut AnyObject)> = &block;
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let has_full_access: Bool = unsafe {
            objc2::msg_send![
                &*store,
                respondsToSelector: sel!(requestFullAccessToEventsWithCompletion:)
            ]
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            if has_full_access.as_bool() {
                let _: () = objc2::msg_send![
                    &*store,
                    requestFullAccessToEventsWithCompletion: block_ref
                ];
            } else {
                let _: () = objc2::msg_send![
                    &*store,
                    requestAccessToEntityType: 0isize,
                    completionHandler: block_ref
                ];
            }
        }
        match rx.recv_timeout(WAIT_DURATION) {
            Ok(true) => PermissionStatus::Granted,
            Ok(false) => PermissionStatus::Denied,
            Err(_) => PermissionStatus::NotDetermined,
        }
    }

    fn notification_status() -> PermissionStatus {
        let Some(cls) = AnyClass::get("UNUserNotificationCenter") else {
            return PermissionStatus::NotDetermined;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let center: *mut AnyObject = unsafe { objc2::msg_send![cls, currentNotificationCenter] };
        if center.is_null() {
            return PermissionStatus::NotDetermined;
        }
        let (tx, rx) = mpsc::sync_channel::<isize>(1);
        let block = block2::RcBlock::new(move |settings: *mut AnyObject| {
            let status = if settings.is_null() {
                0
            } else {
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { objc2::msg_send![settings, authorizationStatus] }
            };
            let _ = tx.send(status);
        });
        let block_ref: &block2::Block<dyn Fn(*mut AnyObject)> = &block;
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = objc2::msg_send![
                center,
                getNotificationSettingsWithCompletionHandler: block_ref
            ];
        }
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(raw) => ios_notification_status_from_raw(raw),
            Err(_) => PermissionStatus::NotDetermined,
        }
    }

    fn request_notifications() -> PermissionStatus {
        let Some(cls) = AnyClass::get("UNUserNotificationCenter") else {
            return PermissionStatus::Denied;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let center: *mut AnyObject = unsafe { objc2::msg_send![cls, currentNotificationCenter] };
        if center.is_null() {
            return PermissionStatus::Denied;
        }
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let block = block2::RcBlock::new(move |granted: Bool, error: *mut AnyObject| {
            let _ = error;
            let _ = tx.send(granted.as_bool());
        });
        let block_ref: &block2::Block<dyn Fn(Bool, *mut AnyObject)> = &block;
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = objc2::msg_send![
                center,
                requestAuthorizationWithOptions: 7usize,
                completionHandler: block_ref
            ];
        }
        match rx.recv_timeout(WAIT_DURATION) {
            Ok(true) => PermissionStatus::Granted,
            Ok(false) => PermissionStatus::Denied,
            Err(_) => PermissionStatus::Denied,
        }
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::{
        Permission, PermissionStatus, android_permission_granted_by_default,
        android_permission_name,
    };
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::collections::HashMap;
    use std::mem::ManuallyDrop;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::{Arc, Condvar, Mutex, OnceLock};
    use std::time::Duration;

    const REQUEST_WAIT_TIMEOUT: Duration = Duration::from_secs(30);
    const PERMISSION_REQUEST_BASE: i32 = 0x4000;

    type WaitSlot = Arc<(Mutex<Option<bool>>, Condvar)>;

    fn pending_requests() -> &'static Mutex<HashMap<i32, WaitSlot>> {
        static PENDING: OnceLock<Mutex<HashMap<i32, WaitSlot>>> = OnceLock::new();
        PENDING.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn next_request_code() -> i32 {
        static NEXT: AtomicI32 = AtomicI32::new(PERMISSION_REQUEST_BASE);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// Delivers the result of an Android `onRequestPermissionsResult` callback
    /// to a pending [`NativePermissionBackend::request`] call.
    ///
    /// Returns `true` when a pending request matched `request_code`.
    #[must_use]
    pub fn complete_android_permission_request(request_code: i32, granted: bool) -> bool {
        let Some(slot) = pending_requests()
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&request_code))
        else {
            return false;
        };
        if let Ok(mut guard) = slot.0.lock() {
            *guard = Some(granted);
            slot.1.notify_all();
            return true;
        }
        false
    }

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

    fn sdk_int(env: &mut Env<'_>) -> Result<i32, JniError> {
        Ok(env
            .get_static_field(
                jni_str!("android/os/Build$VERSION"),
                jni_str!("SDK_INT"),
                jni_sig!("I"),
            )?
            .i()?)
    }

    fn check_with_env(
        env: &mut Env<'_>,
        activity: &JObject,
        permission: Permission,
    ) -> Result<PermissionStatus, JniError> {
        let sdk = sdk_int(env)?;
        if android_permission_granted_by_default(permission, sdk) {
            return Ok(PermissionStatus::Granted);
        }
        let name = android_permission_name(permission, sdk);
        let perm = env.new_string(name)?;
        let granted: i32 = env
            .call_method(
                activity,
                jni_str!("checkSelfPermission"),
                jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&perm)],
            )?
            .i()?;
        if granted == 0 {
            return Ok(PermissionStatus::Granted);
        }
        if permission == Permission::Location {
            let coarse = env.new_string("android.permission.ACCESS_COARSE_LOCATION")?;
            let coarse_granted: i32 = env
                .call_method(
                    activity,
                    jni_str!("checkSelfPermission"),
                    jni_sig!("(Ljava/lang/String;)I"),
                    &[JValue::Object(&coarse)],
                )?
                .i()?;
            if coarse_granted == 0 {
                return Ok(PermissionStatus::Granted);
            }
        }
        Ok(PermissionStatus::Denied)
    }

    fn attach<R>(work: impl FnOnce(&mut Env<'_>, &JObject) -> Result<R, JniError>) -> Option<R> {
        let app = crate::platform::android::android_app()?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return None;
        }
        // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        vm.attach_current_thread(|env: &mut Env<'_>| -> Result<R, JniError> {
            let result = (|| {
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                work(env, &activity)
            })();
            if result.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        })
        .ok()
    }

    pub(super) fn check(permission: Permission) -> PermissionStatus {
        attach(|env, activity| check_with_env(env, activity, permission))
            .unwrap_or(PermissionStatus::NotDetermined)
    }

    fn caller_is_main_thread(env: &mut Env<'_>) -> Result<bool, JniError> {
        let main_looper = env
            .call_static_method(
                jni_str!("android/os/Looper"),
                jni_str!("getMainLooper"),
                jni_sig!("()Landroid/os/Looper;"),
                &[],
            )?
            .l()?;
        let current = env
            .call_static_method(
                jni_str!("android/os/Looper"),
                jni_str!("myLooper"),
                jni_sig!("()Landroid/os/Looper;"),
                &[],
            )?
            .l()?;
        if main_looper.is_null() || current.is_null() {
            return Ok(false);
        }
        Ok(env.is_same_object(&main_looper, &current)?)
    }

    pub(super) fn request(permission: Permission) -> PermissionStatus {
        let Some(app) = crate::platform::android::android_app() else {
            return PermissionStatus::Denied;
        };
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return PermissionStatus::Denied;
        }
        // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        let outcome = vm
            .attach_current_thread(
                |env: &mut Env<'_>| -> Result<Option<(i32, bool)>, JniError> {
                    let result = (|| {
                        let sdk = sdk_int(env)?;
                        if android_permission_granted_by_default(permission, sdk) {
                            return Ok(None);
                        }
                        let activity =
                            // SAFETY: the activity JNI pointer comes from the live AndroidApp handle and is borrowed without taking ownership.
                            ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                        let current = check_with_env(env, &activity, permission)?;
                        if current == PermissionStatus::Granted {
                            return Ok(Some((0, true)));
                        }
                        let name = android_permission_name(permission, sdk);
                        let perm = env.new_string(name)?;
                        let args =
                            env.new_object_array(1, jni_str!("java/lang/String"), JObject::null())?;
                        args.set_element(env, 0, &perm)?;
                        if caller_is_main_thread(env)? {
                            // The result arrives on this thread; never block it.
                            env.call_method(
                                &*activity,
                                jni_str!("requestPermissions"),
                                jni_sig!("([Ljava/lang/String;I)V"),
                                &[JValue::Object(&args), JValue::Int(-1)],
                            )?;
                            return Ok(Some((-1, false)));
                        }
                        let request_code = next_request_code();
                        let slot: WaitSlot = Arc::new((Mutex::new(None), Condvar::new()));
                        if let Ok(mut map) = pending_requests().lock() {
                            map.insert(request_code, Arc::clone(&slot));
                        }
                        env.call_method(
                            &*activity,
                            jni_str!("requestPermissions"),
                            jni_sig!("([Ljava/lang/String;I)V"),
                            &[JValue::Object(&args), JValue::Int(request_code)],
                        )?;
                        let (lock, cvar) = &*slot;
                        let result = match lock.lock() {
                            Ok(guard) => {
                                let (guard, _) = cvar
                                    .wait_timeout_while(guard, REQUEST_WAIT_TIMEOUT, |value| {
                                        value.is_none()
                                    })
                                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                                *guard
                            }
                            Err(_) => None,
                        };
                        if let Ok(mut map) = pending_requests().lock() {
                            map.remove(&request_code);
                        }
                        Ok(Some((request_code, result.unwrap_or(false))))
                    })();
                    if result.is_err() {
                        let _ = crate::platform::clear_and_describe_exception(env);
                    }
                    result
                },
            )
            .ok()
            .flatten();
        match outcome {
            Some((0, true)) => PermissionStatus::Granted,
            Some((0, false)) => PermissionStatus::Denied,
            Some((code, granted)) if code > 0 => {
                if granted {
                    PermissionStatus::Granted
                } else {
                    check(permission)
                }
            }
            _ => check(permission),
        }
    }
}

#[cfg(target_os = "android")]
pub use android::complete_android_permission_request;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct GrantCamera {
        requests: AtomicUsize,
    }
    impl PermissionBackend for GrantCamera {
        fn check(&self, p: Permission) -> PermissionStatus {
            match p {
                Permission::Camera => PermissionStatus::NotDetermined,
                Permission::Photos => PermissionStatus::Granted,
                Permission::Location => PermissionStatus::PermanentlyDenied,
                _ => PermissionStatus::Denied,
            }
        }
        fn request(&self, p: Permission) -> PermissionStatus {
            self.requests.fetch_add(1, Ordering::SeqCst);
            if p == Permission::Camera {
                PermissionStatus::Granted
            } else {
                PermissionStatus::Denied
            }
        }
    }

    #[test]
    fn checks_and_requests_permissions() {
        let backend = GrantCamera {
            requests: AtomicUsize::new(0),
        };
        assert_eq!(
            check_permission_with(Permission::Camera, &backend),
            PermissionStatus::NotDetermined
        );
        assert_eq!(
            request_permission_with(Permission::Camera, &backend),
            PermissionStatus::Granted
        );
        assert_eq!(backend.requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn ensure_permission_skips_prompt_when_terminal() {
        let backend = GrantCamera {
            requests: AtomicUsize::new(0),
        };
        assert!(ensure_permission_with(Permission::Photos, &backend).is_granted());
        assert_eq!(
            ensure_permission_with(Permission::Location, &backend),
            PermissionStatus::PermanentlyDenied
        );
        assert_eq!(backend.requests.load(Ordering::SeqCst), 0);

        assert!(ensure_permission_with(Permission::Camera, &backend).is_granted());
        assert_eq!(backend.requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn ios_status_mappings_cover_authorization_values() {
        use crate::platform::permissions::{
            ios_capture_status_from_raw, ios_location_status_from_raw,
            ios_notification_status_from_raw, ios_photo_status_from_raw,
        };
        assert_eq!(
            ios_capture_status_from_raw(0),
            PermissionStatus::NotDetermined
        );
        assert_eq!(
            ios_capture_status_from_raw(1),
            PermissionStatus::PermanentlyDenied
        );
        assert_eq!(ios_capture_status_from_raw(2), PermissionStatus::Denied);
        assert_eq!(ios_capture_status_from_raw(3), PermissionStatus::Granted);
        assert_eq!(ios_photo_status_from_raw(4), PermissionStatus::Granted);
        assert_eq!(ios_location_status_from_raw(4), PermissionStatus::Granted);
        assert_eq!(
            ios_notification_status_from_raw(1),
            PermissionStatus::Denied
        );
        assert_eq!(
            ios_notification_status_from_raw(3),
            PermissionStatus::Granted
        );
    }

    #[test]
    fn android_permission_names_follow_api_level() {
        use crate::platform::permissions::{
            android_permission_granted_by_default, android_permission_name,
        };
        assert_eq!(
            android_permission_name(Permission::Camera, 33),
            "android.permission.CAMERA"
        );
        assert_eq!(
            android_permission_name(Permission::Photos, 32),
            "android.permission.READ_EXTERNAL_STORAGE"
        );
        assert_eq!(
            android_permission_name(Permission::Photos, 33),
            "android.permission.READ_MEDIA_IMAGES"
        );
        assert_eq!(
            android_permission_name(Permission::Contacts, 33),
            "android.permission.READ_CONTACTS"
        );
        assert_eq!(
            android_permission_name(Permission::Calendar, 33),
            "android.permission.READ_CALENDAR"
        );
        assert!(android_permission_granted_by_default(
            Permission::Notifications,
            32
        ));
        assert!(!android_permission_granted_by_default(
            Permission::Notifications,
            33
        ));
        assert!(!android_permission_granted_by_default(
            Permission::Camera,
            32
        ));
    }
}
