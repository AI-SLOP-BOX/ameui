//! JNI exports for the reference Kotlin mobile adapters in `kotlin/android/`.
//!
//! Each adapter declares `external fun` callbacks; these entry points forward
//! them to the same C-ABI bridges the Swift adapters use so the Kotlin and
//! Swift contracts stay in lockstep.

use jni::Env;
use jni::objects::{JObject, JString};
use std::ffi::CString;

fn to_string(env: &mut Env<'_>, value: &JString<'_>) -> Option<String> {
    if value.is_null() {
        return None;
    }
    match value.try_to_string(env) {
        Ok(text) => Some(text),
        Err(_) => {
            env.exception_clear();
            None
        }
    }
}

fn c_string(value: &str) -> Option<CString> {
    CString::new(value).ok()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ui_ame_AmeBarcodeScanner_nativePushResult<'local>(
    mut env: Env<'local>,
    _this: JObject<'local>,
    format: jni::sys::jint,
    value: JString<'local>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(value) = to_string(&mut env, &value) else {
            return;
        };
        if let Some(c_value) = c_string(&value) {
            crate::platform::ame_barcode_push_result(format, c_value.as_ptr());
        }
    }));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ui_ame_AmeFoldableObserver_nativeReport<'local>(
    _env: Env<'local>,
    _this: JObject<'local>,
    posture: jni::sys::jint,
    x: jni::sys::jfloat,
    y: jni::sys::jfloat,
    width: jni::sys::jfloat,
    height: jni::sys::jfloat,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::platform::ame_foldable_report(posture, x, y, width, height);
    }));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ui_ame_AmeMediaSession_nativePushCommand<'local>(
    _env: Env<'local>,
    _this: JObject<'local>,
    code: jni::sys::jint,
    seek_ms: jni::sys::jlong,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::platform::ame_media_controls_push_command(code, seek_ms);
    }));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ui_ame_AmePiP_nativeReportState<'local>(
    _env: Env<'local>,
    _this: JObject<'local>,
    state: jni::sys::jint,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::platform::ame_pip_report_state(state);
    }));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ui_ame_AmePushNotifications_nativeReportToken<'local>(
    mut env: Env<'local>,
    _this: JObject<'local>,
    token: JString<'local>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(token) = to_string(&mut env, &token) else {
            return;
        };
        if let Some(c_token) = c_string(&token) {
            crate::platform::ame_push_report_token(c_token.as_ptr());
        }
    }));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ui_ame_AmePushNotifications_nativeReportRegistrationFailed<'local>(
    mut env: Env<'local>,
    _this: JObject<'local>,
    message: JString<'local>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(message) = to_string(&mut env, &message) else {
            return;
        };
        if let Some(c_message) = c_string(&message) {
            crate::platform::ame_push_report_registration_failed(c_message.as_ptr());
        }
    }));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ui_ame_AmePushNotifications_nativeDeliverPayload<'local>(
    mut env: Env<'local>,
    _this: JObject<'local>,
    id: JString<'local>,
    route: JString<'local>,
    cold_start: jni::sys::jboolean,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(id) = to_string(&mut env, &id) else {
            return;
        };
        let route = to_string(&mut env, &route).and_then(|value| c_string(&value));
        let Some(c_id) = c_string(&id) else {
            return;
        };
        let launch_kind = if cold_start { 0 } else { 1 };
        crate::platform::ame_push_deliver_payload(
            c_id.as_ptr(),
            route
                .as_ref()
                .map_or(std::ptr::null(), |value| value.as_ptr()),
            launch_kind,
        );
    }));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ui_ame_AmeShareIntent_nativePushText<'local>(
    mut env: Env<'local>,
    _this: JObject<'local>,
    text: JString<'local>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(text) = to_string(&mut env, &text) else {
            return;
        };
        if let Some(c_text) = c_string(&text) {
            crate::platform::ame_share_push_text(c_text.as_ptr());
        }
    }));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ui_ame_AmeShareIntent_nativePushFile<'local>(
    mut env: Env<'local>,
    _this: JObject<'local>,
    path: JString<'local>,
    mime_type: JString<'local>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(path) = to_string(&mut env, &path) else {
            return;
        };
        let Some(c_path) = c_string(&path) else {
            return;
        };
        let mime = to_string(&mut env, &mime_type).and_then(|value| c_string(&value));
        crate::platform::ame_share_push_file(
            c_path.as_ptr(),
            mime.as_ref()
                .map_or(std::ptr::null(), |value| value.as_ptr()),
        );
    }));
}
