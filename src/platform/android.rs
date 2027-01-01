//! Shared Android host bridge helpers.
//!
//! The Android platform backends attach to the JVM through the `AndroidApp`
//! handle registered by the winit event loop and share a single place for
//! capturing pending Java exceptions before clearing them.

use crate::view::EdgeInsets;
use std::sync::OnceLock;
use jni::Env;

static ANDROID_APP: OnceLock<crate::app::AndroidApp> = OnceLock::new();

/// Registers the process-wide Android app handle used by all JNI backends.
pub(crate) fn register_android_app(app: crate::app::AndroidApp) {
    let _ = ANDROID_APP.set(app);
}

/// Returns the registered Android app handle, if any.
pub(crate) fn android_app() -> Option<&'static crate::app::AndroidApp> {
    ANDROID_APP.get()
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
