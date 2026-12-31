//! Bounded mobile background task lease contract (`beginBackgroundTask` / `WorkManager`) (#872).
//!
//! - iOS: `UIApplication.beginBackgroundTaskWithName:expirationHandler:` with
//!   the expiration handler ending the task cleanly (see `swift/Mobile/AmeBackgroundTasks.swift`
//!   for the WorkManager side on Android).
//! - Android: a bounded `PowerManager.WakeLock` (`PARTIAL_WAKE_LOCK`) with a
//!   hard safety timeout, released by [`BackgroundTaskBackend::end_task`].

/// Opaque handle representing an active OS background-execution lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundTaskHandle {
    pub id: u64,
    pub name: String,
}

/// Host backend contract for acquiring and releasing bounded background execution leases.
pub trait BackgroundTaskBackend: Send + Sync {
    fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String>;
    fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String>;
}

type HostBackgroundTaskBackend = std::sync::Arc<dyn BackgroundTaskBackend>;

static HOST_BACKGROUND_TASK_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostBackgroundTaskBackend>>,
> = std::sync::OnceLock::new();

fn host_background_task_slot() -> &'static std::sync::Mutex<Option<HostBackgroundTaskBackend>> {
    HOST_BACKGROUND_TASK_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_background_task_backend() -> Option<HostBackgroundTaskBackend> {
    let slot = host_background_task_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host background task backend (for example an iOS
/// `UIApplication.beginBackgroundTask` or Android `WorkManager` shim).
/// Registering `None` clears the host backend, causing
/// [`NativeBackgroundTaskBackend`] to return an explicit error.
pub fn register_host_background_task_backend(
    backend: Option<std::sync::Arc<dyn BackgroundTaskBackend>>,
) {
    if let Ok(mut slot) = host_background_task_slot().lock() {
        *slot = backend;
    }
}

/// Native background task backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards lease begin and end calls.
/// - No adapter registered: returns an explicit error instead of issuing
///   synthetic leases.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBackgroundTaskBackend;

impl BackgroundTaskBackend for NativeBackgroundTaskBackend {
    fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
        if let Some(backend) = host_background_task_backend() {
            return backend.begin_task(name);
        }
        platform_begin_task(name)
    }

    fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String> {
        if let Some(backend) = host_background_task_backend() {
            return backend.end_task(handle);
        }
        platform_end_task(handle)
    }
}

/// Maximum time a native background lease may stay active before the OS
/// reclaims it (matches the ~30s budget iOS grants background assertions).
pub const MAX_BACKGROUND_TASK_SECONDS: u32 = 30_000;

fn platform_begin_task(name: &str) -> Result<BackgroundTaskHandle, String> {
    #[cfg(target_os = "ios")]
    {
        return ios_begin_task(name);
    }
    #[cfg(target_os = "android")]
    {
        return android_begin_task(name);
    }
    #[allow(unreachable_code)]
    {
        let _ = name;
        Err("background task host backend unavailable".to_string())
    }
}

fn platform_end_task(handle: &BackgroundTaskHandle) -> Result<(), String> {
    #[cfg(target_os = "ios")]
    {
        return ios_end_task(handle);
    }
    #[cfg(target_os = "android")]
    {
        return android_end_task(handle);
    }
    #[allow(unreachable_code)]
    {
        let _ = handle;
        Err("background task host backend unavailable".to_string())
    }
}

#[cfg(target_os = "ios")]
static IOS_LEASES: std::sync::OnceLock<std::sync::Mutex<Vec<(u64, usize)>>> =
    std::sync::OnceLock::new();
#[cfg(target_os = "ios")]
static NEXT_LEASE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[cfg(target_os = "ios")]
fn ios_begin_task(name: &str) -> Result<BackgroundTaskHandle, String> {
    use objc2_foundation::{MainThreadMarker, NSString};
    use objc2_ui_kit::UIApplication;

    let marker = MainThreadMarker::new()
        .ok_or_else(|| "background task must begin on the main thread".to_string())?;
    let app = UIApplication::sharedApplication(marker);
    let task_name = NSString::from_str(name);
    let id = NEXT_LEASE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // SAFETY: UIKit background task registration runs on the main thread.
    let identifier =
        unsafe { app.beginBackgroundTaskWithName_expirationHandler(Some(&task_name), None) };
    let raw = identifier;
    if raw == usize::MAX || raw == 0 {
        return Err("UIApplication refused to begin a background task".to_string());
    }
    IOS_LEASES
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .map_err(|_| "background task registry poisoned".to_string())?
        .push((id, raw));
    Ok(BackgroundTaskHandle {
        id,
        name: name.to_string(),
    })
}

#[cfg(target_os = "ios")]
fn ios_end_task(handle: &BackgroundTaskHandle) -> Result<(), String> {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::UIApplication;

    let raw = {
        let mut guard = IOS_LEASES
            .get_or_init(|| std::sync::Mutex::new(Vec::new()))
            .lock()
            .map_err(|_| "background task registry poisoned".to_string())?;
        let Some(pos) = guard.iter().position(|(id, _)| *id == handle.id) else {
            return Ok(());
        };
        guard.remove(pos).1
    };
    let marker = MainThreadMarker::new()
        .ok_or_else(|| "background task must end on the main thread".to_string())?;
    let app = UIApplication::sharedApplication(marker);
    // SAFETY: ending a registered task identifier on the main thread.
    unsafe { app.endBackgroundTask(raw) };
    Ok(())
}

#[cfg(target_os = "android")]
static ANDROID_LEASES: std::sync::OnceLock<
    std::sync::Mutex<
        std::collections::HashMap<u64, jni::refs::Global<jni::objects::JObject<'static>>>,
    >,
> = std::sync::OnceLock::new();
#[cfg(target_os = "android")]
static NEXT_ANDROID_LEASE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[cfg(target_os = "android")]
fn android_begin_task(name: &str) -> Result<BackgroundTaskHandle, String> {
    use jni::objects::{JObject, JValue};
    use jni::{JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return Err("Android JVM or activity pointer is null".to_string());
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    let tag = format!("ame-ui:{name}");
    let lease = vm
        .attach_current_thread(
            |env| -> Result<jni::refs::Global<jni::objects::JObject<'static>>, jni::errors::Error> {
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                let power: JObject = env.new_string("power")?.into();
                let pm = env
                    .call_method(
                        &*activity,
                        jni_str!("getSystemService"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                        &[JValue::Object(&power)],
                    )?
                    .l()?;
                let tag_obj: JObject = env.new_string(&tag)?.into();
                let wake_lock = env
                    .call_method(
                        &pm,
                        jni_str!("newWakeLock"),
                        jni_sig!("(ILjava/lang/String;)Landroid/os/PowerManager$WakeLock;"),
                        &[
                            JValue::Int(1), // PowerManager.PARTIAL_WAKE_LOCK
                            JValue::Object(&tag_obj),
                        ],
                    )?
                    .l()?;
                env.call_method(
                    &wake_lock,
                    jni_str!("acquire"),
                    jni_sig!("(J)V"),
                    &[JValue::Long(i64::from(MAX_BACKGROUND_TASK_SECONDS) * 1000)],
                )?;
                env.new_global_ref(&wake_lock)
            },
        )
        .map_err(|_| "failed to acquire Android wake lock".to_string())?;
    let id = NEXT_ANDROID_LEASE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    ANDROID_LEASES
        .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
        .lock()
        .map_err(|_| "background task registry poisoned".to_string())?
        .insert(id, lease);
    Ok(BackgroundTaskHandle {
        id,
        name: name.to_string(),
    })
}

#[cfg(target_os = "android")]
fn android_end_task(handle: &BackgroundTaskHandle) -> Result<(), String> {
    use jni::{JavaVM, jni_sig, jni_str};

    let lease = {
        let mut guard = ANDROID_LEASES
            .get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
            .lock()
            .map_err(|_| "background task registry poisoned".to_string())?;
        guard.remove(&handle.id)
    };
    let Some(lease) = lease else {
        return Ok(());
    };
    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    if vm_ptr.is_null() {
        return Err("Android JVM pointer is null".to_string());
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
        let lock = lease.as_obj();
        let is_held = env
            .call_method(lock, jni_str!("isHeld"), jni_sig!("()Z"), &[])?
            .z()
            .unwrap_or(false);
        if is_held {
            env.call_method(lock, jni_str!("release"), jni_sig!("()V"), &[])?;
        }
        Ok(())
    })
    .map_err(|_| "failed to release Android wake lock".to_string())
}

/// Default no-op backend issuing synthetic local lease IDs.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopBackgroundTaskBackend;

impl BackgroundTaskBackend for NoopBackgroundTaskBackend {
    fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
        Ok(BackgroundTaskHandle {
            id: 0,
            name: name.to_string(),
        })
    }

    fn end_task(&self, _handle: &BackgroundTaskHandle) -> Result<(), String> {
        Ok(())
    }
}

/// Starts a named background task lease via `backend`.
pub fn begin_background_task_with(
    name: &str,
    backend: &dyn BackgroundTaskBackend,
) -> Result<BackgroundTaskHandle, String> {
    if name.trim().is_empty() {
        return Err("background task name must not be empty".to_string());
    }
    backend.begin_task(name)
}

/// Ends a background task lease via `backend`.
pub fn end_background_task_with(
    handle: &BackgroundTaskHandle,
    backend: &dyn BackgroundTaskBackend,
) -> Result<(), String> {
    backend.end_task(handle)
}

/// Tracks active background task leases to prevent duplicate release calls.
#[derive(Clone, Debug, Default)]
pub struct BackgroundTaskRegistry {
    active: Vec<BackgroundTaskHandle>,
}

impl BackgroundTaskRegistry {
    /// Returns the number of currently active task leases.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Returns `true` when a lease with `id` is currently tracked as active.
    #[must_use]
    pub fn is_active(&self, id: u64) -> bool {
        self.active.iter().any(|h| h.id == id)
    }

    /// Starts a named background task lease and records it as active.
    pub fn begin(
        &mut self,
        name: &str,
        backend: &dyn BackgroundTaskBackend,
    ) -> Result<BackgroundTaskHandle, String> {
        let handle = begin_background_task_with(name, backend)?;
        self.active.push(handle.clone());
        Ok(handle)
    }

    /// Ends a tracked task lease. Returns `Ok(false)` if it was already ended or unknown.
    pub fn end(&mut self, id: u64, backend: &dyn BackgroundTaskBackend) -> Result<bool, String> {
        let Some(pos) = self.active.iter().position(|h| h.id == id) else {
            return Ok(false);
        };
        let handle = self.active.remove(pos);
        match end_background_task_with(&handle, backend) {
            Ok(()) => Ok(true),
            Err(err) => {
                self.active.insert(pos, handle);
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct RecordingTasks(Mutex<Vec<u64>>);
    impl BackgroundTaskBackend for RecordingTasks {
        fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
            let mut ids = self.0.lock().unwrap();
            let id = (ids.len() as u64) + 1;
            ids.push(id);
            Ok(BackgroundTaskHandle {
                id,
                name: name.to_string(),
            })
        }
        fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String> {
            self.0.lock().unwrap().retain(|id| *id != handle.id);
            Ok(())
        }
    }

    #[test]
    fn acquires_and_releases_task_lease() {
        let backend = RecordingTasks(Mutex::new(Vec::new()));
        assert!(begin_background_task_with(" ", &backend).is_err());
        let handle = begin_background_task_with("flush_uploads", &backend).unwrap();
        assert_eq!(backend.0.lock().unwrap().len(), 1);
        end_background_task_with(&handle, &backend).unwrap();
        assert!(backend.0.lock().unwrap().is_empty());
    }

    #[test]
    fn registry_tracks_active_leases_and_prevents_double_end() {
        let backend = RecordingTasks(Mutex::new(Vec::new()));
        let mut reg = BackgroundTaskRegistry::default();
        let h1 = reg.begin("sync", &backend).unwrap();
        assert_eq!(reg.active_count(), 1);
        assert!(reg.is_active(h1.id));

        assert_eq!(reg.end(h1.id, &backend), Ok(true));
        assert_eq!(reg.active_count(), 0);
        assert!(!reg.is_active(h1.id));
        assert_eq!(reg.end(h1.id, &backend), Ok(false));
    }
}

#[cfg(test)]
mod native_lease_tests {
    use super::*;
    use std::sync::Arc;

    struct CountBackend(std::sync::atomic::AtomicUsize);

    impl BackgroundTaskBackend for CountBackend {
        fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
            let n = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            Ok(BackgroundTaskHandle {
                id: n as u64,
                name: name.to_string(),
            })
        }
        fn end_task(&self, _handle: &BackgroundTaskHandle) -> Result<(), String> {
            self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn registered_host_backend_takes_precedence() {
        let backend = Arc::new(CountBackend(std::sync::atomic::AtomicUsize::new(0)));
        register_host_background_task_backend(Some(backend.clone()));
        let native = NativeBackgroundTaskBackend;
        let handle = native.begin_task("sync").unwrap();
        assert_eq!(backend.0.load(std::sync::atomic::Ordering::SeqCst), 1);
        native.end_task(&handle).unwrap();
        assert_eq!(backend.0.load(std::sync::atomic::Ordering::SeqCst), 0);
        register_host_background_task_backend(None);
    }

    #[test]
    fn timeout_cap_is_bounded() {
        assert!(MAX_BACKGROUND_TASK_SECONDS > 0 && MAX_BACKGROUND_TASK_SECONDS <= 30_000);
    }

    #[test]
    fn host_backend_can_re_register_during_callbacks_without_deadlock() {
        struct Reentrant;
        impl BackgroundTaskBackend for Reentrant {
            fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
                register_host_background_task_backend(None);
                Ok(BackgroundTaskHandle {
                    id: 7,
                    name: name.to_string(),
                })
            }
            fn end_task(&self, _handle: &BackgroundTaskHandle) -> Result<(), String> {
                register_host_background_task_backend(None);
                Ok(())
            }
        }
        let native = NativeBackgroundTaskBackend;
        register_host_background_task_backend(Some(Arc::new(Reentrant)));
        let handle = native.begin_task("sync").unwrap();
        assert_eq!(handle.id, 7);
        register_host_background_task_backend(Some(Arc::new(Reentrant)));
        native.end_task(&handle).unwrap();
        register_host_background_task_backend(None);
    }
}
