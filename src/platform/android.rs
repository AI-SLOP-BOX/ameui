//! Shared Android host bridge helpers.
//!
//! The Android platform backends attach to the JVM through the `AndroidApp`
//! handle registered by the winit event loop and share a single place for
//! capturing pending Java exceptions before clearing them.

use crate::view::EdgeInsets;
use jni::Env;
use std::sync::OnceLock;

static ANDROID_APP: OnceLock<crate::app::AndroidApp> = OnceLock::new();

/// Registers the process-wide Android app handle used by all JNI backends.
pub(crate) fn register_android_app(app: crate::app::AndroidApp) {
    let _ = ANDROID_APP.set(app);
}

/// Returns the registered Android app handle, if any.
pub(crate) fn android_app() -> Option<&'static crate::app::AndroidApp> {
    ANDROID_APP.get()
}

/// Returns a JNI `JavaVM` wrapper for the registered Android app.
///
/// Returns `None` when the app's JVM pointer is null. The JVM is owned by the
/// process for its whole lifetime, so the wrapper stays valid for as long as the
/// app handle exists.
pub(crate) fn java_vm(app: &crate::app::AndroidApp) -> Option<jni::JavaVM> {
    let ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` is the live, process-wide `JavaVM*` owned by the registered
    // `AndroidApp`; JNI keeps it valid for the process lifetime.
    Some(unsafe { jni::JavaVM::from_raw(ptr) })
}

/// Returns the registered Android app's JVM wrapper together with its live
/// activity jobject pointer.
///
/// Returns `None` when either JNI pointer is null.
pub(crate) fn jni_vm_and_activity(
    app: &crate::app::AndroidApp,
) -> Option<(jni::JavaVM, *mut jni::sys::_jobject)> {
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if act_ptr.is_null() {
        return None;
    }
    Some((java_vm(app)?, act_ptr))
}

/// Re-borrows the registered Android activity as a JNI reference for the
/// current `env` frame without taking ownership.
///
/// `act_ptr` must come from [`jni_vm_and_activity`], which yields the app's
/// process-lifetime global reference. The reference is wrapped in
/// `ManuallyDrop` so no JNI delete is issued for the app-owned handle.
pub(crate) fn activity_ref<'local>(
    env: &jni::Env<'local>,
    act_ptr: *mut jni::sys::_jobject,
) -> std::mem::ManuallyDrop<jni::objects::JObject<'local>> {
    // SAFETY: `act_ptr` is the registered app's live global reference obtained
    // from `jni_vm_and_activity`; the borrow is bounded by the `env` frame and
    // `ManuallyDrop` prevents releasing the app's reference.
    std::mem::ManuallyDrop::new(unsafe { jni::objects::JObject::from_raw(env, act_ptr) })
}

/// Reads the current window's content rect and converts it into view insets.
pub(crate) fn content_rect_safe_area_insets() -> Option<EdgeInsets> {
    let app = ANDROID_APP.get()?;
    let window = app.native_window()?;
    let rect = app.content_rect();
    let win_w = window.width();
    let win_h = window.height();
    crate::platform::android_safe_area_from_content_rect(
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
        win_w,
        win_h,
        app.config().density(),
    )
}

/// Returns whether the current JNI thread is the Android main (UI) thread.
pub(crate) fn is_on_main_thread(env: &mut Env<'_>) -> Result<bool, jni::errors::Error> {
    use jni::{jni_sig, jni_str};

    let main_looper = env
        .call_static_method(
            jni_str!("android/os/Looper"),
            jni_str!("getMainLooper"),
            jni_sig!("()Landroid/os/Looper;"),
            &[],
        )?
        .l()?;
    let current_looper = env
        .call_static_method(
            jni_str!("android/os/Looper"),
            jni_str!("myLooper"),
            jni_sig!("()Landroid/os/Looper;"),
            &[],
        )?
        .l()?;
    if main_looper.is_null() || current_looper.is_null() {
        return Ok(false);
    }
    env.is_same_object(&main_looper, &current_looper)
}

/// Clears a pending Java exception and returns a short description of it.
///
/// Returns `None` when no exception is pending. The description is safe to
/// include in backend error messages (it never includes Rust-side secret
/// arguments, only the JVM's exception class and message).
pub(crate) fn clear_and_describe_exception(env: &mut Env<'_>) -> Option<String> {
    if !env.exception_check() {
        return None;
    }
    match env.exception_catch() {
        Ok(()) => None,
        Err(jni::errors::Error::CaughtJavaException { name, msg, .. }) => {
            if msg.is_empty() || msg == "<NULL>" {
                Some(name)
            } else {
                Some(format!("{name}: {msg}"))
            }
        }
        Err(error) => Some(error.to_string()),
    }
}
