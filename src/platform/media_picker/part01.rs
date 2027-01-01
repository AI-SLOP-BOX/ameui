#[cfg(target_os = "android")]
pub(crate) mod android_backend {
    use super::super::{
        MAX_ANDROID_PICKER_TRANSFER_BYTES, MediaPickerRequest, android_picker_action,
        android_picker_chunk_len, android_picker_selection_limit,
        android_picker_transfer_exceeds_limit,
    };
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::collections::HashMap;
    use std::mem::ManuallyDrop;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::{Arc, Condvar, Mutex, OnceLock};
    use std::time::Duration;

    const WAIT_TIMEOUT: Duration = Duration::from_secs(120);
    const REQUEST_BASE: i32 = 0x5000;
    const PICKER_COPY_BUFFER_BYTES: usize = 8192;

    type PickResult = Result<Vec<String>, String>;
    type WaitSlot = Arc<(Mutex<Option<PickResult>>, Condvar)>;

    fn pending() -> &'static Mutex<HashMap<i32, WaitSlot>> {
        static PENDING: OnceLock<Mutex<HashMap<i32, WaitSlot>>> = OnceLock::new();
        PENDING.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn next_request_code() -> i32 {
        static NEXT: AtomicI32 = AtomicI32::new(REQUEST_BASE);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// Delivers the result of an Android `onActivityResult` media picker callback.
    ///
    /// `uris` may contain `content://` URIs, which are copied into the app's
    /// private cache directory, or direct filesystem paths.
    #[must_use]
    pub fn complete_android_media_picker(request_code: i32, uris: Vec<String>) -> bool {
        let resolved = resolve_result_uris(request_code, &uris);
        let Some(slot) = pending()
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&request_code))
        else {
            return false;
        };
        if let Ok(mut guard) = slot.0.lock() {
            *guard = Some(resolved);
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

    fn attach<R>(
        work: impl FnOnce(&mut Env<'_>, &JObject) -> Result<R, JniError>,
    ) -> Result<R, String> {
        let app = crate::platform::android::android_app()
            .ok_or_else(|| "AndroidApp is not registered".to_string())?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return Err("Android JVM or activity pointer is null".to_string());
        }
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
        .map_err(|error| error.to_string())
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

    fn launch_picker(request: &MediaPickerRequest, request_code: i32) -> Result<(), String> {
        attach(|env, activity| {
            if caller_is_main_thread(env)? {
                return Err(JniError(
                    "Android media picker must be called from a background thread; forward the result with complete_android_media_picker".to_string(),
                ));
            }
            let sdk = sdk_int(env)?;
            let action = env.new_string(android_picker_action(sdk))?;
            let intent = env.new_object(
                jni_str!("android/content/Intent"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&action)],
            )?;
            let mimes = &request.mime_types;
            if sdk >= 33 {
                if !mimes.is_empty() {
                    let key = env.new_string("android.provider.extra.PICK_IMAGES_MIME_TYPES")?;
                    let arr = env.new_object_array(
                        mimes.len() as i32,
                        jni_str!("java/lang/String"),
                        JObject::null(),
                    )?;
                    for (idx, mime) in mimes.iter().enumerate() {
                        let value = env.new_string(mime)?;
                        arr.set_element(env, idx, &value)?;
                    }
                    env.call_method(
                        &intent,
                        jni_str!("putExtra"),
                        jni_sig!("(Ljava/lang/String;[Ljava/lang/String;)Landroid/content/Intent;"),
                        &[JValue::Object(&key), JValue::Object(&arr)],
                    )?;
                }
                if request.multiple {
                    let key = env.new_string("android.provider.extra.PICK_IMAGES_MAX")?;
                    env.call_method(
                        &intent,
                        jni_str!("putExtra"),
                        jni_sig!("(Ljava/lang/String;I)Landroid/content/Intent;"),
                        &[
                            JValue::Object(&key),
                            JValue::Int(android_picker_selection_limit(true)),
                        ],
                    )?;
                }
            } else {
                let primary = mimes
                    .iter()
                    .map(|mime| mime.trim())
                    .find(|mime| !mime.is_empty())
                    .unwrap_or("*/*");
                let mime = env.new_string(primary)?;
                env.call_method(
                    &intent,
                    jni_str!("setType"),
                    jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
                    &[JValue::Object(&mime)],
                )?;
                let openable = env.new_string("android.intent.category.OPENABLE")?;
                env.call_method(
                    &intent,
                    jni_str!("addCategory"),
                    jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
                    &[JValue::Object(&openable)],
                )?;
                if mimes.len() > 1 {
                    let key = env.new_string("android.intent.extra.MIME_TYPES")?;
                    let arr = env.new_object_array(
                        mimes.len() as i32,
                        jni_str!("java/lang/String"),
                        JObject::null(),
                    )?;
                    for (idx, mime) in mimes.iter().enumerate() {
                        let value = env.new_string(mime)?;
                        arr.set_element(env, idx, &value)?;
                    }
                    env.call_method(
                        &intent,
                        jni_str!("putExtra"),
                        jni_sig!("(Ljava/lang/String;[Ljava/lang/String;)Landroid/content/Intent;"),
                        &[JValue::Object(&key), JValue::Object(&arr)],
                    )?;
                }
                if request.multiple {
                    let key = env.new_string("android.intent.extra.ALLOW_MULTIPLE")?;
                    env.call_method(
                        &intent,
                        jni_str!("putExtra"),
                        jni_sig!("(Ljava/lang/String;Z)Landroid/content/Intent;"),
                        &[JValue::Object(&key), JValue::Bool(true)],
                    )?;
                }
            }
            env.call_method(
                activity,
                jni_str!("startActivityForResult"),
                jni_sig!("(Landroid/content/Intent;I)V"),
                &[JValue::Object(&intent), JValue::Int(request_code)],
            )?;
            Ok(())
        })
        .map_err(|error| error)
    }

    fn cache_dir() -> String {
        attach(|env, activity| {
            let dir = env
                .call_method(
                    activity,
                    jni_str!("getCacheDir"),
                    jni_sig!("()Ljava/io/File;"),
                    &[],
                )?
                .l()?;
            if dir.is_null() {
                return Ok(std::env::temp_dir().to_string_lossy().into_owned());
            }
            let path = env
                .call_method(
                    &dir,
                    jni_str!("getAbsolutePath"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            if path.is_null() {
                return Err(JniError("cache directory path is unavailable".to_string()));
            }
            let java_string = jni::objects::JString::cast_local(env, path)?;
            let text = java_string
                .try_to_string(env)
                .map_err(|error| JniError(error.to_string()))?;
            Ok(text)
        })
        .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned())
    }

    fn resolve_result_uris(request_code: i32, uris: &[String]) -> PickResult {
        let mut out = Vec::new();
        let mut temp_paths: Vec<String> = Vec::new();
        let cache = cache_dir();
        for (idx, uri) in uris.iter().enumerate() {
            if !uri.starts_with("content://") {
                let path = uri.strip_prefix("file://").unwrap_or(uri);
                out.push(path.to_string());
                continue;
            }
            let destination =
                std::path::Path::new(&cache).join(format!("ameui_picker_{request_code}_{idx}.bin"));
            let resolved = match attach(|env, activity| {
                let resolver = env
                    .call_method(
                        activity,
                        jni_str!("getContentResolver"),
                        jni_sig!("()Landroid/content/ContentResolver;"),
                        &[],
                    )?
                    .l()?;
                let uri_class = env.find_class(jni_str!("android/net/Uri"))?;
                let uri_string = env.new_string(uri)?;
                let parsed = env
                    .call_static_method(
                        &uri_class,
                        jni_str!("parse"),
                        jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                        &[JValue::Object(&uri_string)],
                    )?
                    .l()?;
                let stream = env
                    .call_method(
                        &resolver,
                        jni_str!("openInputStream"),
                        jni_sig!("(Landroid/net/Uri;)Ljava/io/InputStream;"),
                        &[JValue::Object(&parsed)],
                    )?
                    .l()?;
                if stream.is_null() {
                    return Err(JniError("content resolver returned no stream".to_string()));
                }
                let outcome = (|| -> Result<(), JniError> {
                    let mut file = std::fs::File::create(&destination)
                        .map_err(|error| JniError(error.to_string()))?;
                    let buffer = env.new_byte_array(PICKER_COPY_BUFFER_BYTES)?;
                    let mut chunk = vec![0i8; PICKER_COPY_BUFFER_BYTES];
                    let mut written = 0usize;
                    loop {
                        let read = env
                            .call_method(
                                &stream,
                                jni_str!("read"),
                                jni_sig!("([B)I"),
                                &[JValue::Object(&buffer)],
                            )?
                            .i()?;
                        if read <= 0 {
                            break;
                        }
                        let read = android_picker_chunk_len(read, PICKER_COPY_BUFFER_BYTES)
                            .map_err(JniError)?;
                        if android_picker_transfer_exceeds_limit(
                            written,
                            read,
                            MAX_ANDROID_PICKER_TRANSFER_BYTES,
                        ) {
                            return Err(JniError(
                                "media picker file exceeds maximum size".to_string(),
                            ));
                        }
                        buffer.get_region(env, 0, &mut chunk[..read])?;
                        // SAFETY: `chunk` contains `read` initialized bytes and
                        // the signed/unsigned reborrow has the same layout.
                        let bytes = unsafe {
                            std::slice::from_raw_parts(chunk.as_ptr().cast::<u8>(), read)
                        };
                        use std::io::Write;
                        file.write_all(bytes)
                            .map_err(|error| JniError(error.to_string()))?;
                        written += read;
                    }
                    Ok(())
                })();
                if outcome.is_err() {
                    let _ = crate::platform::clear_and_describe_exception(env);
                }
                let closed = env.call_method(&stream, jni_str!("close"), jni_sig!("()V"), &[]);
                if outcome.is_err() || closed.is_err() {
                    if closed.is_err() {
                        let _ = crate::platform::clear_and_describe_exception(env);
                    }
                    let _ = std::fs::remove_file(&destination);
                }
                outcome?;
                closed.map_err(|error| JniError(error.to_string()))?;
                Ok(destination.to_string_lossy().into_owned())
            }) {
                Ok(resolved) => resolved,
                Err(error) => {
                    for temp in &temp_paths {
                        let _ = std::fs::remove_file(temp);
                    }
                    return Err(error);
                }
            };
            temp_paths.push(resolved.clone());
            out.push(resolved);
        }
        Ok(out)
    }

    pub(crate) fn pick(request: &MediaPickerRequest) -> Result<Vec<String>, String> {
        let request_code = next_request_code();
        let slot: WaitSlot = Arc::new((Mutex::new(None), Condvar::new()));
        if let Ok(mut map) = pending().lock() {
            map.insert(request_code, Arc::clone(&slot));
        }
        if let Err(error) = launch_picker(request, request_code) {
            if let Ok(mut map) = pending().lock() {
                map.remove(&request_code);
            }
            return Err(error);
        }
        let (lock, cvar) = &*slot;
        let mut guard = lock
            .lock()
            .map_err(|_| "media picker mutex poisoned".to_string())?;
        let deadline = std::time::Instant::now() + WAIT_TIMEOUT;
        while guard.is_none() {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            let (next, _) = cvar
                .wait_timeout(guard, remaining)
                .map_err(|_| "media picker condvar poisoned".to_string())?;
            guard = next;
        }
        if guard.is_none() {
            if let Ok(mut map) = pending().lock() {
                map.remove(&request_code);
            }
            return Err(
                "Android media picker timed out waiting for Activity.onActivityResult".to_string(),
            );
        }
        guard.take().unwrap_or(Ok(Vec::new()))
    }
}
