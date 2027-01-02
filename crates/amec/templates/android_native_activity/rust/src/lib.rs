//! Android NativeActivity starter.
//!
//! Registers host adapters that forward to the Kotlin reference bridge
//! (`app/src/main/java/dev/ameui/starter/AmeHostBridge.kt` and
//! `AmeImeOverlay.kt`) and runs the embedded Ame program. The JNI entry points
//! at the bottom are called by the Kotlin overlay and lifecycle shims.

#[cfg(target_os = "android")]
mod android_host {
    use std::mem::ManuallyDrop;
    use std::sync::{Arc, Mutex};

    use ame_ui::app::AndroidApp;
    use ame_ui::platform::{
        AndroidImeBridge, AndroidImeEvent, AndroidImeRequest, BackgroundTaskBackend,
        BackgroundTaskHandle, Permission, PermissionBackend, PermissionStatus, TalkBackAction,
        TalkBackBridge, TalkBackNode, ime_utf16_range_to_utf8, push_android_ime_event,
        register_host_android_ime_bridge, register_host_background_task_backend,
        register_host_permission_backend, register_host_talkback_bridge,
    };
    use jni::objects::{JObject, JString, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};

    static ANDROID_APP: Mutex<Option<AndroidApp>> = Mutex::new(None);
    static PERMISSION_STATUSES: Mutex<[u8; 7]> = Mutex::new([3; 7]);

    fn set_android_app(app: AndroidApp) {
        if let Ok(mut slot) = ANDROID_APP.lock() {
            *slot = Some(app);
        }
    }

    fn android_app_handle() -> Result<AndroidApp, String> {
        ANDROID_APP
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
            .ok_or_else(|| "AndroidApp is not registered".to_owned())
    }

    struct JniErr(String);
    impl From<jni::errors::Error> for JniErr {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }

    /// Calls `f(env, activity)` on the current JVM thread.
    fn with_activity<T>(
        f: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> Result<T, JniErr>,
    ) -> Result<T, String> {
        let app = android_app_handle()?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return Err("Android JVM or activity pointer is null".to_owned());
        }
        // SAFETY: `vm_ptr` comes from the live AndroidApp handle's JavaVM and was null-checked above.
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        vm.attach_current_thread(|env| -> Result<T, JniErr> {
            let result = (|| -> Result<T, JniErr> {
                // SAFETY: `act_ptr` is the live activity jobject borrowed for the current JNI frame via `ManuallyDrop` without transferring ownership.
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                f(env, &activity)
            })();
            if result.is_err() {
                env.exception_clear();
            }
            result
        })
        .map_err(|error| error.0)
    }

    fn permission_code(permission: Permission) -> i32 {
        match permission {
            Permission::Camera => 0,
            Permission::Microphone => 1,
            Permission::Photos => 2,
            Permission::Location => 3,
            Permission::Notifications => 4,
            Permission::Contacts => 5,
            Permission::Calendar => 6,
        }
    }

    fn status_from_code(code: i32) -> PermissionStatus {
        match code {
            0 => PermissionStatus::Granted,
            1 => PermissionStatus::Denied,
            2 => PermissionStatus::PermanentlyDenied,
            _ => PermissionStatus::NotDetermined,
        }
    }

    fn permission_status(permission: Permission) -> PermissionStatus {
        let index = usize::try_from(permission_code(permission))
            .ok()
            .filter(|index| *index < 7)
            .unwrap_or(0);
        PERMISSION_STATUSES
            .lock()
            .ok()
            .map(|statuses| status_from_code(i32::from(statuses[index])))
            .unwrap_or(PermissionStatus::NotDetermined)
    }

    struct AndroidPermissions;

    impl PermissionBackend for AndroidPermissions {
        fn check(&self, permission: Permission) -> PermissionStatus {
            permission_status(permission)
        }

        fn request(&self, permission: Permission) -> PermissionStatus {
            let code = permission_code(permission);
            let result = with_activity(|env, activity| {
                env.call_static_method(
                    jni_str!("dev/ameui/starter/AmeHostBridge"),
                    jni_str!("requestPermission"),
                    jni_sig!("(Landroid/app/Activity;I)V"),
                    &[JValue::Object(activity), JValue::Int(code)],
                )?;
                Ok(())
            });
            if let Err(error) = result {
                eprintln!("AmeHostBridge.requestPermission failed: {error}");
            }
            permission_status(permission)
        }
    }

    struct AndroidTalkBack;

    impl TalkBackBridge for AndroidTalkBack {
        fn announce(&self, text: &str) -> bool {
            let result = with_activity(|env, activity| {
                if text.is_empty() {
                    return Ok(false);
                }
                let jtext = env.new_string(text)?;
                let announced = env
                    .call_static_method(
                        jni_str!("dev/ameui/starter/AmeHostBridge"),
                        jni_str!("announce"),
                        jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)Z"),
                        &[JValue::Object(activity), JValue::Object(&jtext)],
                    )?
                    .z()?;
                Ok(announced)
            });
            result.unwrap_or(false)
        }

        fn update_nodes(&self, _nodes: &[TalkBackNode]) -> usize {
            // The Android reference bridge relies on the platform view tree
            // instead of mirroring every custom node.
            0
        }

        fn perform_action(&self, _node_id: u64, _action: TalkBackAction) -> bool {
            false
        }
    }

    struct AndroidBackgroundTask;

    impl BackgroundTaskBackend for AndroidBackgroundTask {
        fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
            let id = with_activity(|env, activity| {
                let jname = env.new_string(name)?;
                let handle = env
                    .call_static_method(
                        jni_str!("dev/ameui/starter/AmeHostBridge"),
                        jni_str!("beginBackgroundTask"),
                        jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)I"),
                        &[JValue::Object(activity), JValue::Object(&jname)],
                    )?
                    .i()?;
                Ok(handle)
            })
            .map_err(|error| format!("AmeHostBridge.beginBackgroundTask failed: {error}"))?;
            if id <= 0 {
                return Err(format!("background task {name:?} was rejected by the host"));
            }
            Ok(BackgroundTaskHandle {
                id: id as u64,
                name: name.to_owned(),
            })
        }

        fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String> {
            let id = i32::try_from(handle.id)
                .map_err(|_| format!("background task id {} is out of range", handle.id))?;
            with_activity(|env, _activity| {
                env.call_static_method(
                    jni_str!("dev/ameui/starter/AmeHostBridge"),
                    jni_str!("endBackgroundTask"),
                    jni_sig!("(I)V"),
                    &[JValue::Int(id)],
                )?;
                Ok(())
            })
            .map_err(|error| format!("AmeHostBridge.endBackgroundTask failed: {error}"))
        }
    }

    struct AndroidImeOverlayBridge;

    impl AndroidImeBridge for AndroidImeOverlayBridge {
        fn on_request_changed(&self, request: AndroidImeRequest) {
            let (x, y, width, height) = request.cursor_area.unwrap_or((0.0, 0.0, 0.0, 0.0));
            let has_area = request.cursor_area.is_some();
            let result = with_activity(|env, _activity| {
                env.call_static_method(
                    jni_str!("dev/ameui/starter/AmeImeBridge"),
                    jni_str!("onRequestChanged"),
                    jni_sig!("(ZFFFFZ)V"),
                    &[
                        JValue::Bool(request.allowed),
                        JValue::Float(x),
                        JValue::Float(y),
                        JValue::Float(width),
                        JValue::Float(height),
                        JValue::Bool(has_area),
                    ],
                )?;
                Ok(())
            });
            if let Err(error) = result {
                eprintln!("AmeImeBridge.onRequestChanged failed: {error}");
            }
        }
    }

    pub fn install(app: AndroidApp) {
        set_android_app(app);
        register_host_permission_backend(Some(Arc::new(AndroidPermissions)));
        register_host_talkback_bridge(Some(Arc::new(AndroidTalkBack)));
        register_host_background_task_backend(Some(Arc::new(AndroidBackgroundTask)));
        register_host_android_ime_bridge(Some(Arc::new(AndroidImeOverlayBridge)));
    }

    /// Called from the Kotlin `AmeHostBridge` permission result callback.
    pub fn store_permission_status(permission: i32, status: i32) {
        let Ok(index) = usize::try_from(permission) else {
            return;
        };
        if index >= 7 {
            return;
        }
        let code = match status_from_code(status) {
            PermissionStatus::Granted => 0,
            PermissionStatus::Denied => 1,
            PermissionStatus::PermanentlyDenied => 2,
            PermissionStatus::NotDetermined => 3,
        };
        if let Ok(mut statuses) = PERMISSION_STATUSES.lock() {
            statuses[index] = code;
        }
    }

    /// Called from the Kotlin `AmeImeOverlay` input connection callbacks.
    pub fn push_preedit(text: String, cursor_start: i32, cursor_end: i32) {
        if text.is_empty() {
            push_android_ime_event(AndroidImeEvent::Commit(String::new()));
            return;
        }
        let cursor = ime_utf16_range_to_utf8(&text, cursor_start, cursor_end);
        push_android_ime_event(AndroidImeEvent::Preedit { text, cursor });
    }

    pub fn push_commit(text: String) {
        push_android_ime_event(AndroidImeEvent::Commit(text));
    }

    pub fn push_cancel() {
        push_android_ime_event(AndroidImeEvent::Commit(String::new()));
    }

    pub fn push_backspace(count: i32) {
        let count = count.clamp(1, 64) as usize;
        push_android_ime_event(AndroidImeEvent::Backspace(count));
    }

    pub fn jni_permission_result(permission: jni::sys::jint, status: jni::sys::jint) {
        store_permission_status(permission, status);
    }

    fn jni_text(env: &mut Env<'_>, text: &JString<'_>) -> Option<String> {
        if text.is_null() {
            return None;
        }
        match text.try_to_string(env) {
            Ok(value) => Some(value),
            Err(_) => {
                env.exception_clear();
                None
            }
        }
    }

    pub fn jni_preedit(
        env: &mut Env<'_>,
        text: &JString<'_>,
        cursor_start: jni::sys::jint,
        cursor_end: jni::sys::jint,
    ) {
        if let Some(value) = jni_text(env, text) {
            push_preedit(value, cursor_start, cursor_end);
        }
    }

    pub fn jni_commit(env: &mut Env<'_>, text: &JString<'_>) {
        if let Some(value) = jni_text(env, text) {
            push_commit(value);
        }
    }
}

#[cfg(target_os = "android")]
mod jni_exports {
    use jni::Env;
    use jni::objects::{JClass, JString};

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_ameui_starter_AmeHostBridge_nativePermissionResult<'local>(
        _env: Env<'local>,
        _class: JClass<'local>,
        permission: jni::sys::jint,
        status: jni::sys::jint,
    ) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            super::android_host::jni_permission_result(permission, status);
        }));
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_ameui_starter_AmeImeOverlay_nativePreedit<'local>(
        mut env: Env<'local>,
        _class: JClass<'local>,
        text: JString<'local>,
        cursor_start: jni::sys::jint,
        cursor_end: jni::sys::jint,
    ) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            super::android_host::jni_preedit(&mut env, &text, cursor_start, cursor_end);
        }));
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_ameui_starter_AmeImeOverlay_nativeCommit<'local>(
        mut env: Env<'local>,
        _class: JClass<'local>,
        text: JString<'local>,
    ) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            super::android_host::jni_commit(&mut env, &text);
        }));
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_ameui_starter_AmeImeOverlay_nativeCancel<'local>(
        _env: Env<'local>,
        _class: JClass<'local>,
    ) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            super::android_host::push_cancel();
        }));
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_ameui_starter_AmeImeOverlay_nativeBackspace<'local>(
        _env: Env<'local>,
        _class: JClass<'local>,
        count: jni::sys::jint,
    ) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            super::android_host::push_backspace(count);
        }));
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android_app: ame_ui::app::AndroidApp) {
    android_host::install(android_app.clone());
    let edition =
        match ame_ui::lang::parse_edition_manifest("ame.toml", include_str!("../../ame.toml")) {
            Ok(edition) => edition,
            Err(error) => panic!("starter Ame manifest failed to parse: {error}"),
        };
    let program =
        match ame_ui::lang::compile_with_edition("main.ame", include_str!("main.ame"), edition) {
            Ok(program) => program,
            Err(error) => panic!("starter Ame program failed to compile: {error}"),
        };

    if let Err(error) = program.run_android(android_app) {
        panic!("Ame Android runtime failed: {error}");
    }
}
