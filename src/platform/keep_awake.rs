//! Keep-awake / wakelock contract (`isIdleTimerDisabled` / `FLAG_KEEP_SCREEN_ON`) (#863).

pub trait KeepAwakeBackend {
    fn set_keep_screen_on(&self, enabled: bool) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopKeepAwakeBackend;

impl KeepAwakeBackend for NoopKeepAwakeBackend {
    fn set_keep_screen_on(&self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
}

/// Native platform keep-awake backend (`IOPMAssertion`, `SetThreadExecutionState`,
/// XDG Portal `Inhibit`, `isIdleTimerDisabled`, `FLAG_KEEP_SCREEN_ON`, Wake Lock).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeKeepAwakeBackend;

impl KeepAwakeBackend for NativeKeepAwakeBackend {
    fn set_keep_screen_on(&self, enabled: bool) -> Result<(), String> {
        native_set_keep_screen_on(enabled)
    }
}

#[cfg(target_os = "macos")]
fn native_set_keep_screen_on(enabled: bool) -> Result<(), String> {
    use core_foundation::base::TCFType;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPMAssertionCreateWithName(
            assertion_type: *const std::ffi::c_void,
            level: u32,
            reason: *const std::ffi::c_void,
            assertion_id: *mut u32,
        ) -> i32;
        fn IOPMAssertionRelease(assertion_id: u32) -> i32;
    }
    static ASSERTION_ID: AtomicU32 = AtomicU32::new(0);
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK
        .lock()
        .map_err(|_| "keep-awake lock poisoned".to_string())?;
    if enabled {
        if ASSERTION_ID.load(Ordering::SeqCst) != 0 {
            return Ok(());
        }
        let assertion_type = core_foundation::string::CFString::new("PreventUserIdleDisplaySleep");
        let reason = core_foundation::string::CFString::new("AmeUI is keeping the screen awake");
        let mut id = 0u32;
        // SAFETY: `IOPMAssertionCreateWithName` takes CFString references and a valid out-pointer for the assertion id; the CFStrings outlive the call.
        let result = unsafe {
            IOPMAssertionCreateWithName(
                assertion_type.as_concrete_TypeRef().cast(),
                255,
                reason.as_concrete_TypeRef().cast(),
                &mut id,
            )
        };
        if result == 0 {
            ASSERTION_ID.store(id, Ordering::SeqCst);
            Ok(())
        } else {
            Err("IOPMAssertionCreateWithName failed".to_string())
        }
    } else {
        let id = ASSERTION_ID.swap(0, Ordering::SeqCst);
        if id != 0 {
            // SAFETY: `id` is a non-zero assertion id previously returned by `IOPMAssertionCreateWithName` and not yet released.
            unsafe {
                IOPMAssertionRelease(id);
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn native_set_keep_screen_on(enabled: bool) -> Result<(), String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
    let flags = if enabled {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: `SetThreadExecutionState` takes only a flags word and has no pointer arguments.
    let previous = unsafe { SetThreadExecutionState(flags) };
    if previous == 0 {
        Err("SetThreadExecutionState failed".to_string())
    } else {
        Ok(())
    }
}

#[cfg(any(target_os = "linux", test))]
fn should_request_portal_inhibitor(active_handle: Option<&str>) -> bool {
    active_handle.is_none()
}

/// Extracts the request object path from `dbus-send --print-reply` output for
/// `org.freedesktop.portal.Inhibit.Inhibit`.
///
/// `dbus-send` prints reply values on indented lines with a type prefix, e.g.
/// `   object path "/org/freedesktop/portal/desktop/request/1_55/ameui"`.
#[cfg(any(target_os = "linux", test))]
fn parse_portal_inhibitor_handle(stdout: &str) -> Option<String> {
    const PREFIX: &str = "/org/freedesktop/portal/desktop/request/";
    stdout.lines().find_map(|line| {
        let value = line
            .trim()
            .strip_prefix("object path \"")?
            .strip_suffix('"')?;
        value.starts_with(PREFIX).then(|| value.to_owned())
    })
}

#[cfg(target_os = "linux")]
fn native_set_keep_screen_on(enabled: bool) -> Result<(), String> {
    use std::sync::Mutex;
    static HANDLE: Mutex<Option<String>> = Mutex::new(None);
    if !enabled {
        let handle = HANDLE.lock().ok().and_then(|mut slot| slot.take());
        if let Some(handle) = handle
            && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
        {
            let mut close = super::cli_runner::CliCommand::new("dbus-send");
            close
                .arg("--session")
                .arg("--print-reply")
                .arg("--dest=org.freedesktop.portal.Desktop")
                .arg(&handle)
                .arg("org.freedesktop.portal.Request.Close");
            let _ = close.run();
        }
        return Ok(());
    }
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return Err("keep-awake is unavailable: D-Bus session bus is not configured".to_string());
    }
    let mut slot = HANDLE
        .lock()
        .map_err(|_| "keep-awake lock poisoned".to_string())?;
    if !should_request_portal_inhibitor(slot.as_deref()) {
        return Ok(());
    }
    let mut request = super::cli_runner::CliCommand::new("dbus-send");
    request
        .args(portal_inhibit_screen_awake_args())
        .timeout(std::time::Duration::from_secs(5));
    let output = request
        .run()
        .map_err(|_| "XDG portal Inhibit request failed".to_string())?;
    if !output.status.success() {
        return Err("XDG portal Inhibit request failed".to_string());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let handle = parse_portal_inhibitor_handle(&stdout)
        .ok_or_else(|| "XDG portal Inhibit request returned no inhibitor handle".to_string())?;
    *slot = Some(handle);
    Ok(())
}

/// Builds `dbus-send` arguments for `org.freedesktop.portal.Inhibit.Inhibit`
/// requesting an idle inhibitor for the display.
#[must_use]
pub fn portal_inhibit_screen_awake_args() -> Vec<String> {
    vec![
        "--session".to_string(),
        "--print-reply".to_string(),
        "--dest=org.freedesktop.portal.Desktop".to_string(),
        "/org/freedesktop/portal/desktop".to_string(),
        "org.freedesktop.portal.Inhibit.Inhibit".to_string(),
        "string:".to_string(),
        "uint32:8".to_string(),
        "dict:string:variant:reason,string:AmeUI is keeping the screen awake".to_string(),
    ]
}

#[cfg(target_os = "ios")]
fn native_set_keep_screen_on(enabled: bool) -> Result<(), String> {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::UIApplication;
    let Some(mtm) = MainThreadMarker::new() else {
        return Err("keep-awake must be applied from the main thread on iOS".to_string());
    };
    // SAFETY: `mtm` proves main-thread affinity required for UIApplication state mutation.
    unsafe {
        UIApplication::sharedApplication(mtm).setIdleTimerDisabled(enabled);
    }
    Ok(())
}

#[cfg(target_os = "android")]
fn native_set_keep_screen_on(enabled: bool) -> Result<(), String> {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    const FLAG_KEEP_SCREEN_ON: i32 = 0x0000_0080;
    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let Some((vm, act_ptr)) = crate::platform::android::jni_vm_and_activity(app) else {
        return Err("Android JVM or activity pointer is null".to_string());
    };
    vm.attach_current_thread(|env: &mut jni::Env<'_>| -> Result<(), jni::errors::Error> {
        let result = (|| -> Result<(), jni::errors::Error> {
            if !crate::platform::android::is_on_main_thread(env)? {
                return Err(jni::errors::Error::JavaException);
            }
            let activity = crate::platform::android::activity_ref(env, act_ptr);
            let window = env
                .call_method(
                    &*activity,
                    jni_str!("getWindow"),
                    jni_sig!("()Landroid/view/Window;"),
                    &[],
                )?
                .l()?;
            if window.is_null() {
                return Err(jni::errors::Error::JavaException);
            }
            let method = if enabled {
                jni_str!("addFlags")
            } else {
                jni_str!("clearFlags")
            };
            env.call_method(
                &window,
                method,
                jni_sig!("(I)V"),
                &[JValue::Int(FLAG_KEEP_SCREEN_ON)],
            )?;
            Ok(())
        })();
        if result.is_err() {
            let _ = crate::platform::clear_and_describe_exception(env);
            return Err(jni::errors::Error::JavaException);
        }
        Ok(())
    })
    .map_err(|_| {
        "could not update FLAG_KEEP_SCREEN_ON on the Android main thread; hosts must apply it via Activity.runOnUiThread"
            .to_string()
    })
}

#[cfg(target_arch = "wasm32")]
fn native_set_keep_screen_on(enabled: bool) -> Result<(), String> {
    use std::cell::RefCell;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    thread_local! {
        static SENTINEL: RefCell<Option<JsValue>> = const { RefCell::new(None) };
    }

    let sentinel_released = |sentinel: &JsValue| -> bool {
        js_sys::Reflect::get(sentinel, &JsValue::from_str("released"))
            .ok()
            .and_then(|value| value.as_bool())
            != Some(false)
    };

    if !enabled {
        let sentinel = SENTINEL.with(|slot| slot.borrow_mut().take());
        if let Some(sentinel) = sentinel {
            let release = js_sys::Reflect::get(&sentinel, &JsValue::from_str("release"))
                .ok()
                .and_then(|value| value.dyn_into::<js_sys::Function>().ok());
            if let Some(release) = release {
                let _ = release.call0(&sentinel);
            }
        }
        return Ok(());
    }

    let already_held = SENTINEL.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|sentinel| !sentinel_released(sentinel))
    });
    if already_held {
        return Ok(());
    }

    let window = web_sys::window().ok_or_else(|| "browser Window is unavailable".to_string())?;
    let navigator = js_sys::Reflect::get(&window, &JsValue::from_str("navigator"))
        .map_err(|_| "Screen Wake Lock API is unavailable".to_string())?;
    let wake_lock = js_sys::Reflect::get(&navigator, &JsValue::from_str("wakeLock"))
        .map_err(|_| "Screen Wake Lock API is unavailable".to_string())?;
    if wake_lock.is_undefined() || wake_lock.is_null() {
        return Err("Screen Wake Lock API is unavailable".to_string());
    }
    let request = js_sys::Reflect::get(&wake_lock, &JsValue::from_str("request"))
        .map_err(|_| "Screen Wake Lock API is unavailable".to_string())?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "Screen Wake Lock API is unavailable".to_string())?;
    let promise = request
        .call1(&wake_lock, &JsValue::from_str("screen"))
        .map_err(|_| "Screen Wake Lock API is unavailable".to_string())?
        .dyn_into::<js_sys::Promise>()
        .map_err(|_| "Screen Wake Lock API is unavailable".to_string())?;
    wasm_bindgen_futures::spawn_local(async move {
        if let Ok(sentinel) = JsFuture::from(promise).await {
            let released = js_sys::Reflect::get(&sentinel, &JsValue::from_str("released"))
                .ok()
                .and_then(|value| value.as_bool())
                == Some(true);
            if !released {
                SENTINEL.with(|slot| *slot.borrow_mut() = Some(sentinel));
            }
        }
    });
    Ok(())
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    target_os = "ios",
    target_os = "android",
    target_arch = "wasm32"
)))]
fn native_set_keep_screen_on(_enabled: bool) -> Result<(), String> {
    Err("keep-awake is not connected on this platform".to_string())
}

pub fn set_keep_screen_on_with(
    enabled: bool,
    backend: &dyn KeepAwakeBackend,
) -> Result<(), String> {
    backend.set_keep_screen_on(enabled)
}

/// Applies `enabled` using the default native platform backend.
pub fn set_keep_screen_on(enabled: bool) -> Result<(), String> {
    set_keep_screen_on_with(enabled, &NativeKeepAwakeBackend)
}

/// RAII guard that enables keep-awake and releases it deterministically on drop.
pub struct KeepAwakeGuard<'a> {
    backend: &'a dyn KeepAwakeBackend,
}

impl<'a> KeepAwakeGuard<'a> {
    /// Acquires keep-awake through `backend`.
    pub fn acquire(backend: &'a dyn KeepAwakeBackend) -> Result<Self, String> {
        backend.set_keep_screen_on(true)?;
        Ok(Self { backend })
    }
}

impl Drop for KeepAwakeGuard<'_> {
    fn drop(&mut self) {
        let _ = self.backend.set_keep_screen_on(false);
    }
}

/// Tracks the last applied keep-awake flag to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeepAwakeTracker {
    last_enabled: Option<bool>,
}

impl KeepAwakeTracker {
    /// Returns the last successfully applied keep-screen-on state, if any.
    #[must_use]
    pub const fn last_enabled(&self) -> Option<bool> {
        self.last_enabled
    }

    /// Dispatches `enabled` to `backend` only when it differs from the last applied value.
    pub fn apply(&mut self, enabled: bool, backend: &dyn KeepAwakeBackend) -> Result<bool, String> {
        if self.last_enabled == Some(enabled) {
            return Ok(false);
        }
        backend.set_keep_screen_on(enabled)?;
        self.last_enabled = Some(enabled);
        Ok(true)
    }

    /// Clears the cached state so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_enabled = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Rec {
        enabled: Cell<bool>,
        calls: Cell<usize>,
    }

    impl KeepAwakeBackend for Rec {
        fn set_keep_screen_on(&self, e: bool) -> Result<(), String> {
            self.enabled.set(e);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn toggles_keep_screen_on() {
        let b = Rec {
            enabled: Cell::new(false),
            calls: Cell::new(0),
        };
        set_keep_screen_on_with(true, &b).unwrap();
        assert!(b.enabled.get());
        set_keep_screen_on_with(false, &b).unwrap();
        assert!(!b.enabled.get());
    }

    #[test]
    fn guard_releases_keep_awake_on_drop() {
        let b = Rec {
            enabled: Cell::new(false),
            calls: Cell::new(0),
        };
        {
            let _guard = KeepAwakeGuard::acquire(&b).unwrap();
            assert!(b.enabled.get());
        }
        assert!(!b.enabled.get());
        assert_eq!(b.calls.get(), 2);
        assert!(
            portal_inhibit_screen_awake_args()
                .iter()
                .any(|arg| arg.contains("Inhibit.Inhibit"))
        );
    }

    #[test]
    fn parses_portal_inhibitor_handle_from_dbus_send_reply() {
        let reply = "method return time=1700000000.000001 sender=:1.42 -> destination=:1.55 serial=4 reply_serial=3\n   object path \"/org/freedesktop/portal/desktop/request/1_55/ameui\"\n";
        assert_eq!(
            parse_portal_inhibitor_handle(reply).as_deref(),
            Some("/org/freedesktop/portal/desktop/request/1_55/ameui")
        );
        assert_eq!(
            parse_portal_inhibitor_handle(
                "   object path \"/org/freedesktop/portal/desktop/request/1_9/token\""
            )
            .as_deref(),
            Some("/org/freedesktop/portal/desktop/request/1_9/token")
        );
        assert_eq!(parse_portal_inhibitor_handle("method return\n"), None);
        assert_eq!(
            parse_portal_inhibitor_handle("   object path \"/org/other/path\""),
            None
        );
        assert_eq!(
            parse_portal_inhibitor_handle(
                "   object path \"/org/freedesktop/portal/desktop/request/"
            ),
            None
        );
    }

    #[test]
    fn portal_inhibitor_is_requested_only_when_no_handle_is_active() {
        assert!(should_request_portal_inhibitor(None));
        assert!(!should_request_portal_inhibitor(Some(
            "/org/freedesktop/portal/desktop/request/1_1/ameui"
        )));
    }

    #[test]
    fn tracker_deduplicates_keep_awake_updates() {
        let b = Rec {
            enabled: Cell::new(false),
            calls: Cell::new(0),
        };
        let mut tracker = KeepAwakeTracker::default();
        assert_eq!(tracker.apply(true, &b), Ok(true));
        assert_eq!(tracker.apply(true, &b), Ok(false));
        assert_eq!(tracker.apply(false, &b), Ok(true));
        assert_eq!(tracker.last_enabled(), Some(false));
        assert_eq!(b.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.apply(false, &b), Ok(true));
        assert_eq!(b.calls.get(), 3);
    }
}
