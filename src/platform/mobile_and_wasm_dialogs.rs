#![warn(clippy::undocumented_unsafe_blocks)]
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, RwLock};
use std::sync::{Condvar, Mutex};

use super::DialogOutcome;
#[cfg(any(target_arch = "wasm32", target_os = "android", test))]
use super::FileDialogFilter;
use super::{NativeFileDialog, NativeMessageDialog};

/// Host-supplied delegate for native message and file dialogs on platforms
/// without a standalone desktop dialog subprocess (Android, iOS, and wasm32).
pub trait PlatformDialogHandler: Send + Sync {
    fn show_message(&self, _dialog: &NativeMessageDialog) -> Option<bool> {
        None
    }

    fn pick_file(&self, _dialog: &NativeFileDialog) -> Option<Result<Option<PathBuf>, String>> {
        None
    }

    fn pick_files(&self, _dialog: &NativeFileDialog) -> Option<Result<Vec<PathBuf>, String>> {
        None
    }

    fn pick_folder(&self, _dialog: &NativeFileDialog) -> Option<Result<Option<PathBuf>, String>> {
        None
    }

    fn save_file(&self, _dialog: &NativeFileDialog) -> Option<Result<Option<PathBuf>, String>> {
        None
    }
}

static PLATFORM_DIALOG_HANDLER: RwLock<Option<Arc<dyn PlatformDialogHandler>>> = RwLock::new(None);

/// Registers a host-provided dialog handler (for example from an Android
/// Activity, UIKit view controller, or custom wasm32 modal).
pub fn set_platform_dialog_handler(handler: Arc<dyn PlatformDialogHandler>) {
    if let Ok(mut guard) = PLATFORM_DIALOG_HANDLER.write() {
        *guard = Some(handler);
    }
}

/// Clears any registered [`PlatformDialogHandler`].
pub fn clear_platform_dialog_handler() {
    if let Ok(mut guard) = PLATFORM_DIALOG_HANDLER.write() {
        *guard = None;
    }
}

pub(crate) fn with_platform_dialog_handler<R>(
    f: impl FnOnce(&dyn PlatformDialogHandler) -> Option<R>,
) -> Option<R> {
    let handler = PLATFORM_DIALOG_HANDLER
        .read()
        .ok()
        .and_then(|guard| guard.clone())?;
    f(handler.as_ref())
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AndroidDialogKind {
    PickFile,
    PickFiles,
    PickFolder,
    SaveFile,
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
type PendingDialogSlot = Arc<(Mutex<Option<DialogOutcome>>, Condvar)>;

/// Maximum time `run_file_dialog` waits for the host's `onActivityResult`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const ANDROID_DIALOG_WAIT_TIMEOUT: std::time::Duration =
    std::time::Duration::from_secs(300);

/// Rejects calling `run_file_dialog` on the Android main thread, where
/// `onActivityResult` could never be delivered while the wait holds it.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn require_background_dialog_thread(on_main_thread: bool) -> Result<(), String> {
    if on_main_thread {
        Err(
            "Android file dialogs must be opened from a background thread; calling run_file_dialog on the Android main thread would deadlock waiting for Activity.onActivityResult"
                .to_string(),
        )
    } else {
        Ok(())
    }
}

/// Waits up to `timeout` for `onActivityResult` to resolve `slot`.
///
/// Returns `Ok(None)` when the timeout expires before a result arrives so the
/// caller can drop the pending request and avoid leaking it.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn wait_for_android_dialog(
    slot: &PendingDialogSlot,
    timeout: std::time::Duration,
) -> Result<Option<DialogOutcome>, String> {
    let (lock, cvar) = &**slot;
    let mut guard = lock
        .lock()
        .map_err(|_| "Android dialog mutex poisoned".to_owned())?;
    let deadline = std::time::Instant::now() + timeout;
    while guard.is_none() {
        let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) else {
            return Ok(None);
        };
        let (next, wait) = cvar
            .wait_timeout(guard, remaining)
            .map_err(|_| "Android dialog condvar poisoned".to_owned())?;
        guard = next;
        if wait.timed_out() && guard.is_none() {
            return Ok(None);
        }
    }
    Ok(guard.take())
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
static PENDING_ANDROID_DIALOGS: std::sync::LazyLock<Mutex<HashMap<i32, PendingDialogSlot>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

// Activity request codes are 16-bit in Android's ActivityManager.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
const ANDROID_REQUEST_CODE_BASE: i32 = 0x414D;
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
const ANDROID_REQUEST_CODE_MAX: i32 = 0x7FFF;
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
static NEXT_ANDROID_REQUEST_CODE: AtomicI32 = AtomicI32::new(ANDROID_REQUEST_CODE_BASE);

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
static ANDROID_RESULT_BRIDGE_ENABLED: AtomicBool = AtomicBool::new(false);

/// Enables or disables waiting for [`complete_android_file_dialog`] after
/// launching an Android Storage Access Framework `Intent`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn set_android_activity_result_bridge_enabled(enabled: bool) {
    ANDROID_RESULT_BRIDGE_ENABLED.store(enabled, Ordering::Release);
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn android_activity_result_bridge_enabled() -> bool {
    ANDROID_RESULT_BRIDGE_ENABLED.load(Ordering::Acquire)
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn allocate_android_request_code() -> i32 {
    NEXT_ANDROID_REQUEST_CODE
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |code| {
            Some(
                if (ANDROID_REQUEST_CODE_BASE..=ANDROID_REQUEST_CODE_MAX).contains(&code) {
                    code + 1
                } else {
                    ANDROID_REQUEST_CODE_BASE + 1
                },
            )
        })
        .map(|code| {
            if (ANDROID_REQUEST_CODE_BASE..=ANDROID_REQUEST_CODE_MAX).contains(&code) {
                code
            } else {
                ANDROID_REQUEST_CODE_BASE
            }
        })
        .unwrap_or(ANDROID_REQUEST_CODE_BASE)
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn register_pending_android_dialog(request_code: i32) -> PendingDialogSlot {
    let slot = Arc::new((Mutex::new(None), Condvar::new()));
    if let Ok(mut map) = PENDING_ANDROID_DIALOGS.lock() {
        map.insert(request_code, Arc::clone(&slot));
    }
    slot
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn resolve_pending_android_dialog(request_code: i32, outcome: DialogOutcome) -> bool {
    let slot = PENDING_ANDROID_DIALOGS
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&request_code));
    let Some(slot) = slot else {
        return false;
    };
    let (lock, cvar) = &*slot;
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(outcome);
        cvar.notify_all();
        true
    } else {
        false
    }
}

/// Delivers selected file/folder paths from Android's `Activity.onActivityResult`
/// to a pending [`NativeFileDialog`] request. Returns `true` if a matching
/// pending request was found.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub fn complete_android_file_dialog(request_code: i32, paths: Vec<PathBuf>) -> bool {
    let outcome = match paths.len() {
        0 => DialogOutcome::Cancelled,
        1 => paths
            .into_iter()
            .next()
            .map_or(DialogOutcome::Cancelled, DialogOutcome::Picked),
        _ => DialogOutcome::PickedMultiple(paths),
    };
    resolve_pending_android_dialog(request_code, outcome)
}

/// Cancels a pending Android [`NativeFileDialog`] request from `onActivityResult`.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub fn cancel_android_file_dialog(request_code: i32) -> bool {
    resolve_pending_android_dialog(request_code, DialogOutcome::Cancelled)
}

/// Fails a pending Android [`NativeFileDialog`] request with an error message.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub fn fail_android_file_dialog(request_code: i32, error: impl Into<String>) -> bool {
    resolve_pending_android_dialog(request_code, DialogOutcome::Error(error.into()))
}

/// Cancels and removes all pending Android [`NativeFileDialog`] requests on host teardown.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub fn cancel_all_android_file_dialogs() -> usize {
    let slots: Vec<PendingDialogSlot> = PENDING_ANDROID_DIALOGS
        .lock()
        .map(|mut map| {
            let keys: Vec<i32> = map.keys().copied().collect();
            keys.into_iter()
                .filter_map(|code| map.remove(&code))
                .collect()
        })
        .unwrap_or_default();
    let count = slots.len();
    for slot in slots {
        if let Ok(mut g) = slot.0.lock() {
            *g = Some(DialogOutcome::Cancelled);
            slot.1.notify_all();
        }
    }
    count
}

#[cfg(any(target_os = "android", test))]
#[path = "mobile_dialog_mime.rs"]
mod mobile_dialog_mime;
#[cfg(any(target_os = "android", test))]
pub(crate) use mobile_dialog_mime::*;

#[cfg(target_os = "android")]
pub(crate) mod android_backend {
    use super::{
        ANDROID_DIALOG_WAIT_TIMEOUT, AndroidDialogKind, DialogOutcome, PENDING_ANDROID_DIALOGS,
        allocate_android_request_code, android_activity_result_bridge_enabled,
        android_mime_spec_for_filters, register_pending_android_dialog,
        require_background_dialog_thread, wait_for_android_dialog,
    };
    use crate::platform::NativeFileDialog;
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;
    use std::path::PathBuf;

    fn launch_saf_intent(
        dialog: &NativeFileDialog,
        kind: AndroidDialogKind,
        request_code: i32,
    ) -> Result<(), String> {
        let app = crate::platform::android::android_app()
            .ok_or_else(|| "AndroidApp is not registered".to_owned())?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return Err("Android JVM or activity pointer is null".to_owned());
        }
        // SAFETY: the JVM pointer is owned by the live AndroidApp handle and remains valid for the call.
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        struct JniErr(String);
        impl From<jni::errors::Error> for JniErr {
            fn from(error: jni::errors::Error) -> Self {
                Self(error.to_string())
            }
        }
        vm.attach_current_thread(|env: &mut Env<'_>| -> Result<(), JniErr> {
            let result = (|| -> Result<(), JniErr> {
                // SAFETY: the activity jobject pointer comes from the live AndroidApp handle.
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                let action_name = match kind {
                    AndroidDialogKind::PickFile | AndroidDialogKind::PickFiles => {
                        "android.intent.action.OPEN_DOCUMENT"
                    }
                    AndroidDialogKind::SaveFile => "android.intent.action.CREATE_DOCUMENT",
                    AndroidDialogKind::PickFolder => "android.intent.action.OPEN_DOCUMENT_TREE",
                };
                let action_jstr = env.new_string(action_name)?;
                let intent = env.new_object(
                    jni_str!("android/content/Intent"),
                    jni_sig!("(Ljava/lang/String;)V"),
                    &[JValue::Object(&action_jstr)],
                )?;
                if kind != AndroidDialogKind::PickFolder {
                    let category = env.new_string("android.intent.category.OPENABLE")?;
                    env.call_method(
                        &intent,
                        jni_str!("addCategory"),
                        jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
                        &[JValue::Object(&category)],
                    )?;
                    let (primary_mime, extra_mimes) =
                        android_mime_spec_for_filters(dialog.filters());
                    let mime = env.new_string(primary_mime)?;
                    env.call_method(
                        &intent,
                        jni_str!("setType"),
                        jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
                        &[JValue::Object(&mime)],
                    )?;
                    if !extra_mimes.is_empty() {
                        let key = env.new_string("android.intent.extra.MIME_TYPES")?;
                        let len = i32::try_from(extra_mimes.len())
                            .map_err(|_| JniErr("too many MIME types".to_owned()))?;
                        let arr = env.new_object_array(
                            len,
                            jni_str!("java/lang/String"),
                            JObject::null(),
                        )?;
                        for (idx, m) in extra_mimes.iter().enumerate() {
                            let s = env.new_string(*m)?;
                            arr.set_element(env, idx, &s)?;
                        }
                        env.call_method(
                            &intent,
                            jni_str!("putExtra"),
                            jni_sig!(
                                "(Ljava/lang/String;[Ljava/lang/String;)Landroid/content/Intent;"
                            ),
                            &[JValue::Object(&key), JValue::Object(&arr)],
                        )?;
                    }
                }
                if kind == AndroidDialogKind::PickFiles {
                    let key = env.new_string("android.intent.extra.ALLOW_MULTIPLE")?;
                    env.call_method(
                        &intent,
                        jni_str!("putExtra"),
                        jni_sig!("(Ljava/lang/String;Z)Landroid/content/Intent;"),
                        &[JValue::Object(&key), JValue::Bool(true)],
                    )?;
                }
                if kind == AndroidDialogKind::SaveFile
                    && let Some(file_name) = dialog.file_name()
                {
                    let key = env.new_string("android.intent.extra.TITLE")?;
                    let value = env.new_string(file_name)?;
                    env.call_method(
                        &intent,
                        jni_str!("putExtra"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
                        &[JValue::Object(&key), JValue::Object(&value)],
                    )?;
                }
                env.call_method(
                    &*activity,
                    jni_str!("startActivityForResult"),
                    jni_sig!("(Landroid/content/Intent;I)V"),
                    &[JValue::Object(&intent), JValue::Int(request_code)],
                )?;
                Ok(())
            })();
            if result.is_err() {
                // Leave no pending Java exception on the attached event-loop thread.
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        })
        .map_err(|error| error.0)
    }

    fn android_caller_is_main_thread() -> Result<bool, String> {
        let app = crate::platform::android::android_app()
            .ok_or_else(|| "AndroidApp is not registered".to_owned())?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        if vm_ptr.is_null() {
            return Err("Android JVM pointer is null".to_owned());
        }
        // SAFETY: the JVM pointer is owned by the live AndroidApp handle and remains valid for the call.
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        struct JniErr(String);
        impl From<jni::errors::Error> for JniErr {
            fn from(error: jni::errors::Error) -> Self {
                Self(error.to_string())
            }
        }
        vm.attach_current_thread(|env: &mut Env<'_>| -> Result<bool, JniErr> {
            let result = (|| -> Result<bool, JniErr> {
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
                Ok(env.is_same_object(&main_looper, &current_looper)?)
            })();
            if result.is_err() {
                // Leave no pending Java exception on the attached event-loop thread.
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        })
        .map_err(|error| error.0)
    }

    pub(crate) fn run_file_dialog(
        dialog: &NativeFileDialog,
        kind: AndroidDialogKind,
    ) -> Result<DialogOutcome, String> {
        if !android_activity_result_bridge_enabled() {
            return Err(
                "Android Activity result bridge is not registered; call set_platform_dialog_handler or enable set_android_activity_result_bridge_enabled(true)"
                    .to_owned(),
            );
        }
        require_background_dialog_thread(android_caller_is_main_thread()?)?;
        let request_code = allocate_android_request_code();
        let slot = register_pending_android_dialog(request_code);
        if let Err(err) = launch_saf_intent(dialog, kind, request_code) {
            if let Ok(mut map) = PENDING_ANDROID_DIALOGS.lock() {
                map.remove(&request_code);
            }
            return Err(err);
        }
        match wait_for_android_dialog(&slot, ANDROID_DIALOG_WAIT_TIMEOUT)? {
            Some(outcome) => Ok(outcome),
            None => {
                if let Ok(mut map) = PENDING_ANDROID_DIALOGS.lock() {
                    map.remove(&request_code);
                }
                Err(format!(
                    "Android file dialog timed out after {}s waiting for Activity.onActivityResult",
                    ANDROID_DIALOG_WAIT_TIMEOUT.as_secs()
                ))
            }
        }
    }

    pub(crate) fn outcome_to_single(outcome: DialogOutcome) -> Result<Option<PathBuf>, String> {
        match outcome {
            DialogOutcome::Picked(path) => Ok(Some(path)),
            DialogOutcome::PickedMultiple(mut paths) => Ok(paths.drain(..).next()),
            DialogOutcome::Cancelled => Ok(None),
            DialogOutcome::Error(err) => Err(err),
        }
    }

    pub(crate) fn outcome_to_multiple(outcome: DialogOutcome) -> Result<Vec<PathBuf>, String> {
        match outcome {
            DialogOutcome::Picked(path) => Ok(vec![path]),
            DialogOutcome::PickedMultiple(paths) => Ok(paths),
            DialogOutcome::Cancelled => Ok(Vec::new()),
            DialogOutcome::Error(err) => Err(err),
        }
    }
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn format_wasm_message(title: Option<&str>, message: &str) -> String {
    match title.map(str::trim).filter(|t| !t.is_empty()) {
        Some(title) => format!("{title}\n\n{message}"),
        None => message.to_owned(),
    }
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn wasm_accept_attribute(filters: &[FileDialogFilter]) -> Option<String> {
    let mut parts = Vec::new();
    for filter in filters {
        for ext in &filter.extensions {
            let trimmed = ext.trim().trim_start_matches('.');
            if !trimmed.is_empty() {
                parts.push(format!(".{trimmed}"));
            }
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(","))
    }
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn wasm_webkit_relative_root(relative_path: &str) -> Option<String> {
    let first = relative_path.split('/').next()?.trim();
    if first.is_empty() {
        None
    } else {
        Some(first.to_owned())
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) mod wasm {
    use super::{format_wasm_message, wasm_accept_attribute, wasm_webkit_relative_root};
    use crate::platform::{MessageDialogButtons, NativeFileDialog, NativeMessageDialog};
    use js_sys::{Array, Function, Object, Promise, Reflect};
    use std::future::Future;
    use std::path::PathBuf;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    pub(crate) fn show_message_dialog(dialog: &NativeMessageDialog) -> bool {
        let Some(window) = web_sys::window() else {
            return false;
        };
        let prompt_text = format_wasm_message(dialog.title(), dialog.message());
        match dialog.buttons() {
            MessageDialogButtons::Ok => window.alert_with_message(&prompt_text).is_ok(),
            MessageDialogButtons::OkCancel | MessageDialogButtons::YesNo => {
                window.confirm_with_message(&prompt_text).unwrap_or(false)
            }
        }
    }

    pub(crate) fn save_file_prompt(dialog: &NativeFileDialog) -> Result<Option<PathBuf>, String> {
        let window = web_sys::window().ok_or_else(|| "browser Window is unavailable".to_owned())?;
        let prompt = dialog.title().unwrap_or("Save file as:");
        let default_name = dialog.file_name().unwrap_or("");
        match window.prompt_with_message_and_default(prompt, default_name) {
            Ok(Some(value)) => {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(PathBuf::from(trimmed)))
                }
            }
            Ok(None) => Ok(None),
            Err(_) => Err("window.prompt failed".to_owned()),
        }
    }

    struct JsOneShotState<T> {
        value: Option<T>,
        waker: Option<Waker>,
    }

    struct JsOneShot<T> {
        state: Arc<Mutex<JsOneShotState<T>>>,
    }

    impl<T> JsOneShot<T> {
        fn pair() -> (Arc<Mutex<JsOneShotState<T>>>, Self) {
            let state = Arc::new(Mutex::new(JsOneShotState {
                value: None,
                waker: None,
            }));
            (
                Arc::clone(&state),
                Self {
                    state: Arc::clone(&state),
                },
            )
        }

        fn resolve(state: &Arc<Mutex<JsOneShotState<T>>>, val: T) {
            if let Ok(mut guard) = state.lock()
                && guard.value.is_none()
            {
                guard.value = Some(val);
                if let Some(waker) = guard.waker.take() {
                    waker.wake();
                }
            }
        }
    }

    impl<T> Future for JsOneShot<T> {
        type Output = T;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(val) = guard.value.take() {
                Poll::Ready(val)
            } else {
                guard.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }

    fn is_abort_error(err: &JsValue) -> bool {
        if let Some(dom_exc) = err.dyn_ref::<web_sys::DomException>() {
            return dom_exc.name() == "AbortError";
        }
        Reflect::get(err, &JsValue::from_str("name"))
            .ok()
            .and_then(|v| v.as_string())
            .is_some_and(|name| name == "AbortError")
    }

    fn js_err_string(err: &JsValue) -> String {
        err.as_string()
            .or_else(|| {
                Reflect::get(err, &JsValue::from_str("message"))
                    .ok()
                    .and_then(|v| v.as_string())
            })
            .unwrap_or_else(|| "browser file picker failed".to_owned())
    }

    async fn try_show_open_file_picker(
        dialog: &NativeFileDialog,
        multiple: bool,
    ) -> Option<Result<Vec<PathBuf>, String>> {
        let window = web_sys::window()?;
        let func_val = Reflect::get(&window, &JsValue::from_str("showOpenFilePicker")).ok()?;
        let func = func_val.dyn_into::<Function>().ok()?;
        let opts = Object::new();
        let _ = Reflect::set(
            &opts,
            &JsValue::from_str("multiple"),
            &JsValue::from_bool(multiple),
        );
        if let Some(accept_str) = wasm_accept_attribute(dialog.filters()) {
            let types = Array::new();
            let entry = Object::new();
            let _ = Reflect::set(
                &entry,
                &JsValue::from_str("description"),
                &JsValue::from_str("Files"),
            );
            let accept = Object::new();
            let exts = Array::new();
            for ext in accept_str.split(',') {
                exts.push(&JsValue::from_str(ext));
            }
            let _ = Reflect::set(
                &accept,
                &JsValue::from_str("application/octet-stream"),
                &exts,
            );
            let _ = Reflect::set(&entry, &JsValue::from_str("accept"), &accept);
            types.push(&entry);
            let _ = Reflect::set(&opts, &JsValue::from_str("types"), &types);
        }
        let promise_val = match func.call1(&window, &opts) {
            Ok(v) => v,
            Err(e) => return Some(Err(js_err_string(&e))),
        };
        let promise = promise_val.dyn_into::<Promise>().ok()?;
        match JsFuture::from(promise).await {
            Ok(handles_val) => {
                let handles = Array::from(&handles_val);
                let mut out = Vec::new();
                for handle in handles.iter() {
                    if let Ok(name_val) = Reflect::get(&handle, &JsValue::from_str("name"))
                        && let Some(name) = name_val.as_string()
                    {
                        out.push(PathBuf::from(name));
                    }
                }
                Some(Ok(out))
            }
            Err(err) if is_abort_error(&err) => Some(Ok(Vec::new())),
            Err(err) => Some(Err(js_err_string(&err))),
        }
    }

    async fn input_element_pick(
        dialog: &NativeFileDialog,
        multiple: bool,
        directory: bool,
    ) -> Result<Vec<PathBuf>, String> {
        let window = web_sys::window().ok_or_else(|| "browser Window is unavailable".to_owned())?;
        let document = window
            .document()
            .ok_or_else(|| "browser Document is unavailable".to_owned())?;
        let elem = document
            .create_element("input")
            .map_err(|_| "failed to create <input> element".to_owned())?;
        let input: web_sys::HtmlInputElement = elem
            .dyn_into()
            .map_err(|_| "created element is not HtmlInputElement".to_owned())?;
        input.set_type("file");
        input.set_multiple(multiple);
        if directory {
            let _ = input.set_attribute("webkitdirectory", "");
        } else if let Some(accept) = wasm_accept_attribute(dialog.filters()) {
            input.set_accept(&accept);
        }
        let _ = input.set_attribute("style", "display:none");
        if let Some(body) = document.body() {
            let _ = body.append_child(&input);
        }

        let (state, future) = JsOneShot::<Result<Vec<PathBuf>, String>>::pair();
        let state_change = Arc::clone(&state);
        let input_change = input.clone();
        let on_change = Closure::once(move |_ev: web_sys::Event| {
            let mut paths = Vec::new();
            if let Some(files) = input_change.files() {
                for idx in 0..files.length() {
                    if let Some(file) = files.item(idx) {
                        if directory
                            && let Ok(rel) =
                                Reflect::get(&file, &JsValue::from_str("webkitRelativePath"))
                            && let Some(rel_str) = rel.as_string()
                            && let Some(root) = wasm_webkit_relative_root(&rel_str)
                        {
                            if !paths
                                .iter()
                                .any(|p: &PathBuf| p.as_os_str() == root.as_str())
                            {
                                paths.push(PathBuf::from(root));
                            }
                            continue;
                        }
                        paths.push(PathBuf::from(file.name()));
                    }
                }
            }
            JsOneShot::resolve(&state_change, Ok(paths));
        });

        let state_cancel = Arc::clone(&state);
        let on_cancel = Closure::once(move |_ev: web_sys::Event| {
            JsOneShot::resolve(&state_cancel, Ok(Vec::new()));
        });

        struct InputPickerGuard {
            input: web_sys::HtmlInputElement,
            _on_change: Closure<dyn FnMut(web_sys::Event)>,
            _on_cancel: Closure<dyn FnMut(web_sys::Event)>,
        }

        impl Drop for InputPickerGuard {
            fn drop(&mut self) {
                let _ = self.input.remove_event_listener_with_callback(
                    "change",
                    self._on_change.as_ref().unchecked_ref(),
                );
                let _ = self.input.remove_event_listener_with_callback(
                    "cancel",
                    self._on_cancel.as_ref().unchecked_ref(),
                );
                self.input.remove();
            }
        }

        let _ =
            input.add_event_listener_with_callback("change", on_change.as_ref().unchecked_ref());
        let _ =
            input.add_event_listener_with_callback("cancel", on_cancel.as_ref().unchecked_ref());
        let guard = InputPickerGuard {
            input: input.clone(),
            _on_change: on_change,
            _on_cancel: on_cancel,
        };
        input.click();

        let result = future.await;
        drop(guard);
        result
    }

    pub(crate) async fn pick_file_async(
        dialog: &NativeFileDialog,
    ) -> Result<Option<PathBuf>, String> {
        let paths = if let Some(res) = try_show_open_file_picker(dialog, false).await {
            res?
        } else {
            input_element_pick(dialog, false, false).await?
        };
        Ok(paths.into_iter().next())
    }

    pub(crate) async fn pick_files_async(
        dialog: &NativeFileDialog,
    ) -> Result<Vec<PathBuf>, String> {
        if let Some(res) = try_show_open_file_picker(dialog, true).await {
            res
        } else {
            input_element_pick(dialog, true, false).await
        }
    }

    pub(crate) async fn pick_folder_async(
        dialog: &NativeFileDialog,
    ) -> Result<Option<PathBuf>, String> {
        if let Some(window) = web_sys::window()
            && let Ok(func_val) = Reflect::get(&window, &JsValue::from_str("showDirectoryPicker"))
            && let Ok(func) = func_val.dyn_into::<Function>()
            && let Ok(promise_val) = func.call0(&window)
            && let Ok(promise) = promise_val.dyn_into::<Promise>()
        {
            return match JsFuture::from(promise).await {
                Ok(handle) => {
                    let name = Reflect::get(&handle, &JsValue::from_str("name"))
                        .ok()
                        .and_then(|v| v.as_string());
                    Ok(name.map(PathBuf::from))
                }
                Err(err) if is_abort_error(&err) => Ok(None),
                Err(err) => Err(js_err_string(&err)),
            };
        }
        let paths = input_element_pick(dialog, false, true).await?;
        Ok(paths.into_iter().next())
    }

    pub(crate) async fn save_file_async(
        dialog: &NativeFileDialog,
    ) -> Result<Option<PathBuf>, String> {
        if let Some(window) = web_sys::window()
            && let Ok(func_val) = Reflect::get(&window, &JsValue::from_str("showSaveFilePicker"))
            && let Ok(func) = func_val.dyn_into::<Function>()
        {
            let opts = Object::new();
            if let Some(name) = dialog.file_name() {
                let _ = Reflect::set(
                    &opts,
                    &JsValue::from_str("suggestedName"),
                    &JsValue::from_str(name),
                );
            }
            if let Ok(promise_val) = func.call1(&window, &opts)
                && let Ok(promise) = promise_val.dyn_into::<Promise>()
            {
                return match JsFuture::from(promise).await {
                    Ok(handle) => {
                        let name = Reflect::get(&handle, &JsValue::from_str("name"))
                            .ok()
                            .and_then(|v| v.as_string());
                        Ok(name.map(PathBuf::from))
                    }
                    Err(err) if is_abort_error(&err) => Ok(None),
                    Err(err) => Err(js_err_string(&err)),
                };
            }
        }
        save_file_prompt(dialog)
    }
}

#[cfg(test)]
#[path = "mobile_and_wasm_dialogs_tests.rs"]
mod tests;

#[cfg(test)]
mod exact_mime_filter_tests {
    use super::*;

    #[test]
    fn preserves_exact_mime_types_for_android_filters() {
        let png = [FileDialogFilter {
            name: "PNG".into(),
            extensions: vec!["png".into()],
        }];
        assert_eq!(android_mime_type_for_filters(&png), "image/png");
        assert_eq!(
            android_exact_mime_types_for_filters(&png),
            vec!["image/png"]
        );

        let mixed = [FileDialogFilter {
            name: "Docs".into(),
            extensions: vec!["png".into(), "pdf".into()],
        }];
        assert_eq!(android_mime_type_for_filters(&mixed), "*/*");
        assert_eq!(
            android_exact_mime_types_for_filters(&mixed),
            vec!["image/png", "application/pdf"]
        );

        let json = [FileDialogFilter {
            name: "JSON".into(),
            extensions: vec![".JSON".into()],
        }];
        assert_eq!(android_mime_type_for_filters(&json), "application/json");

        let unknown = [FileDialogFilter {
            name: "Unknown".into(),
            extensions: vec!["xyz".into()],
        }];
        assert_eq!(android_mime_type_for_filters(&unknown), "*/*");
        assert_eq!(android_mime_type_for_filters(&[]), "*/*");
    }

    #[test]
    fn exact_and_spec_mime_mappings_agree_for_document_extensions() {
        for (ext, expected) in [
            ("md", "text/markdown"),
            ("toml", "application/toml"),
            ("yaml", "application/yaml"),
            ("yml", "application/yaml"),
        ] {
            let filters = [FileDialogFilter {
                name: ext.into(),
                extensions: vec![ext.into()],
            }];
            assert_eq!(android_mime_spec_for_filters(&filters), (expected, vec![]));
            assert_eq!(
                android_exact_mime_types_for_filters(&filters),
                vec![expected]
            );
            assert_eq!(android_mime_type_for_filters(&filters), expected);
        }

        let mixed = [FileDialogFilter {
            name: "Text".into(),
            extensions: vec!["md".into(), "toml".into()],
        }];
        assert_eq!(
            android_mime_spec_for_filters(&mixed),
            ("text/*", vec!["text/markdown", "application/toml"])
        );
        assert_eq!(
            android_mime_type_for_filters(&mixed),
            "text/*",
            "mixed exact MIME types within one category must widen to the category"
        );
    }
}
