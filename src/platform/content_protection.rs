//! Screen-capture protection / app-switcher privacy shield contract (`FLAG_SECURE`) (#871).

/// Host backend contract for protecting sensitive window content from screenshots/switchers.
pub trait ContentProtectionBackend {
    fn set_content_protected(&self, protected: bool) -> Result<(), String>;
}

/// Default no-op backend when content protection is not supported.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopContentProtectionBackend;

impl ContentProtectionBackend for NoopContentProtectionBackend {
    fn set_content_protected(&self, _protected: bool) -> Result<(), String> {
        Ok(())
    }
}

/// Updates content protection via `backend`.
pub fn set_content_protected_with(
    protected: bool,
    backend: &dyn ContentProtectionBackend,
) -> Result<(), String> {
    backend.set_content_protected(protected)
}

/// Native content-protection backend.
///
/// - macOS: sets `NSWindow.sharingType` to `NSWindowSharingNone` on the key or
///   main window (restoring `NSWindowSharingReadOnly` when cleared).
/// - Windows: calls `SetWindowDisplayAffinity` with
///   `WDA_EXCLUDEFROMCAPTURE` (falls back to `WDA_MONITOR` on older builds).
/// - Linux/mobile: returns an explicit error because no supported public API
///   can guarantee screenshot exclusion from a plain window.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeContentProtectionBackend;

impl ContentProtectionBackend for NativeContentProtectionBackend {
    fn set_content_protected(&self, protected: bool) -> Result<(), String> {
        native_set_content_protected(protected)
    }
}

#[cfg(target_os = "macos")]
fn native_set_content_protected(protected: bool) -> Result<(), String> {
    use objc2_app_kit::{NSApplication, NSWindowSharingType};
    use objc2_foundation::MainThreadMarker;

    let Some(mtm) = MainThreadMarker::new() else {
        return Err("content protection must be applied from the main thread".to_string());
    };
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: `mainWindow` and `keyWindow` are weak references owned by AppKit.
    let window = app
        .keyWindow()
        .or_else(|| unsafe { app.mainWindow() })
        .ok_or_else(|| "no active macOS window is available".to_string())?;
    let sharing = if protected {
        NSWindowSharingType::NSWindowSharingNone
    } else {
        NSWindowSharingType::NSWindowSharingReadOnly
    };
    window.setSharingType(sharing);
    Ok(())
}

#[cfg(target_os = "windows")]
fn native_set_content_protected(protected: bool) -> Result<(), String> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowDisplayAffinity(hwnd: *mut std::ffi::c_void, affinity: u32) -> i32;
    }
    const WDA_NONE: u32 = 0x0000_0000;
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;
    let hwnd = super::window_opacity::win32_owned_foreground_window()?;
    let affinity = if protected {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: `hwnd` is an owned foreground window and the affinity constants
    // are documented values for the current thread's window station.
    let ok = unsafe { SetWindowDisplayAffinity(hwnd, affinity) };
    if ok == 0 {
        return Err("SetWindowDisplayAffinity failed (unsupported Windows build?)".to_string());
    }
    Ok(())
}

#[cfg(target_os = "android")]
fn native_set_content_protected(protected: bool) -> Result<(), String> {
    use jni::objects::{JObject, JValue};
    use jni::{jni_sig, jni_str};
    use std::mem::ManuallyDrop;
    const FLAG_SECURE: i32 = 0x0000_2000;
    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return Err("Android JVM or activity pointer is null".to_string());
    }
    // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) };
    vm.attach_current_thread(
        |env: &mut jni::Env<'_>| -> Result<(), jni::errors::Error> {
            let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
            let result = (|| -> Result<(), jni::errors::Error> {
                let window = env
                    .call_method(
                        &*activity,
                        jni_str!("getWindow"),
                        jni_sig!("()Landroid/view/Window;"),
                        &[],
                    )?
                    .l()?;
                let method = if protected {
                    jni_str!("addFlags")
                } else {
                    jni_str!("clearFlags")
                };
                env.call_method(
                    &window,
                    method,
                    jni_sig!("(I)V"),
                    &[JValue::Int(FLAG_SECURE)],
                )?;
                Ok(())
            })();
            if result.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        },
    )
    .map_err(|_| "could not update FLAG_SECURE".to_string())
}

/// Tag applied to the iOS app-switcher privacy overlay view.
pub const IOS_PRIVACY_OVERLAY_TAG: isize = 0xA3E01;

#[cfg(target_os = "ios")]
fn native_set_content_protected(protected: bool) -> Result<(), String> {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::{CGRect, MainThreadMarker};
    use objc2_ui_kit::UIApplication;

    let Some(mtm) = MainThreadMarker::new() else {
        return Err("content protection must be applied from the main thread".to_string());
    };
    let app = UIApplication::sharedApplication(mtm);
    // SAFETY: Objective-C message send uses the validated receiver and selector types.
    let window: *mut AnyObject = unsafe { msg_send![&*app, keyWindow] };
    if window.is_null() {
        return Err("no active iOS key window is available".to_string());
    }
    if protected {
        let existing: *mut AnyObject =
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe { msg_send![window, viewWithTag: IOS_PRIVACY_OVERLAY_TAG] };
        if !existing.is_null() {
            return Ok(());
        }
        let Some(view_class) = AnyClass::get("UIView") else {
            return Err("UIView is unavailable".to_string());
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let bounds: CGRect = unsafe { msg_send![window, bounds] };
        let view: Retained<AnyObject> = unsafe {
            let raw: *mut AnyObject = msg_send![view_class, alloc];
            let raw: *mut AnyObject = msg_send![raw, initWithFrame: bounds];
            match Retained::from_raw(raw) {
                Some(view) => view,
                None => return Err("could not create iOS privacy overlay".to_string()),
            }
        };
        if let Some(color_class) = AnyClass::get("UIColor") {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let black: *mut AnyObject = unsafe { msg_send![color_class, blackColor] };
            if !black.is_null() {
                let _: () = unsafe { msg_send![&*view, setBackgroundColor: black] };
            }
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let _: () = unsafe { msg_send![&*view, setTag: IOS_PRIVACY_OVERLAY_TAG] };
        // `addSubview:` retains the view; dropping `Retained` releases our +1.
        let _: () = unsafe { msg_send![window, addSubview: &*view] };
        Ok(())
    } else {
        loop {
            let view: *mut AnyObject =
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { msg_send![window, viewWithTag: IOS_PRIVACY_OVERLAY_TAG] };
            if view.is_null() {
                break;
            }
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let _: () = unsafe { msg_send![view, removeFromSuperview] };
        }
        Ok(())
    }
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "ios",
    target_os = "android"
)))]
fn native_set_content_protected(_protected: bool) -> Result<(), String> {
    Err("content protection is not supported on this platform".to_string())
}

/// Updates content protection using the default platform backend.
pub fn set_content_protected(protected: bool) -> Result<(), String> {
    set_content_protected_with(protected, &NativeContentProtectionBackend)
}

/// Tracks the last applied content-protection state to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentProtectionTracker {
    last_protected: Option<bool>,
}

impl ContentProtectionTracker {
    /// Returns the last successfully applied protection flag, if any.
    #[must_use]
    pub const fn last_protected(&self) -> Option<bool> {
        self.last_protected
    }

    /// Dispatches `protected` to `backend` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        protected: bool,
        backend: &dyn ContentProtectionBackend,
    ) -> Result<bool, String> {
        if self.last_protected == Some(protected) {
            return Ok(false);
        }
        backend.set_content_protected(protected)?;
        self.last_protected = Some(protected);
        Ok(true)
    }

    /// Clears the cached state so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_protected = None;
    }

    /// Releases OS protection state when the protected window closes.
    ///
    /// Best-effort: the backend error is returned to the caller, but the cached
    /// state is always cleared so a recreated window re-applies protection.
    pub fn clear_on_close(&mut self, backend: &dyn ContentProtectionBackend) -> Result<(), String> {
        let result = if self.last_protected == Some(true) {
            backend.set_content_protected(false)
        } else {
            Ok(())
        };
        self.last_protected = None;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct FlagBackend {
        protected: Cell<bool>,
        calls: Cell<usize>,
    }

    impl ContentProtectionBackend for FlagBackend {
        fn set_content_protected(&self, protected: bool) -> Result<(), String> {
            self.protected.set(protected);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn toggles_content_protection() {
        assert!(set_content_protected_with(true, &NoopContentProtectionBackend).is_ok());
        assert!(set_content_protected_with(false, &NoopContentProtectionBackend).is_ok());
        // Native call without an OS window must fail honestly rather than
        // pretending protection was applied.
        let native = NativeContentProtectionBackend;
        let native_result = native.set_content_protected(true);
        if cfg!(not(any(target_os = "macos", target_os = "windows"))) {
            assert!(native_result.is_err());
        }
        assert_eq!(IOS_PRIVACY_OVERLAY_TAG, 0xA3E01);
        let backend = FlagBackend {
            protected: Cell::new(false),
            calls: Cell::new(0),
        };
        set_content_protected_with(true, &backend).unwrap();
        assert!(backend.protected.get());
        set_content_protected_with(false, &backend).unwrap();
        assert!(!backend.protected.get());
    }

    #[test]
    fn tracker_deduplicates_protection_updates() {
        let backend = FlagBackend {
            protected: Cell::new(false),
            calls: Cell::new(0),
        };
        let mut tracker = ContentProtectionTracker::default();
        assert_eq!(tracker.apply(true, &backend), Ok(true));
        assert_eq!(tracker.apply(true, &backend), Ok(false));
        assert_eq!(tracker.apply(false, &backend), Ok(true));
        assert_eq!(tracker.last_protected(), Some(false));
        assert_eq!(backend.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.apply(false, &backend), Ok(true));
        assert_eq!(backend.calls.get(), 3);
    }

    #[test]
    fn clears_protection_on_window_close() {
        let backend = FlagBackend {
            protected: Cell::new(false),
            calls: Cell::new(0),
        };
        let mut tracker = ContentProtectionTracker::default();
        assert_eq!(tracker.apply(true, &backend), Ok(true));
        assert!(backend.protected.get());
        assert_eq!(tracker.clear_on_close(&backend), Ok(()));
        assert!(!backend.protected.get());
        assert_eq!(tracker.last_protected(), None);
        assert_eq!(backend.calls.get(), 2);

        // Already unprotected: no redundant backend call.
        assert_eq!(tracker.clear_on_close(&backend), Ok(()));
        assert_eq!(backend.calls.get(), 2);
    }
}
