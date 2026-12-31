//! Mobile photo/camera picker contract (`PHPickerViewController` / `PickVisualMedia`) (#866).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaPickerSource {
    Photos,
    Camera,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaPickerRequest {
    pub source: MediaPickerSource,
    pub multiple: bool,
    pub mime_types: Vec<String>,
}

impl MediaPickerRequest {
    /// Creates a photo library picker request targeting `image/*`.
    #[must_use]
    pub fn photos(multiple: bool) -> Self {
        Self {
            source: MediaPickerSource::Photos,
            multiple,
            mime_types: vec!["image/*".to_string()],
        }
    }

    /// Creates a single-shot camera capture request targeting `image/*`.
    #[must_use]
    pub fn camera() -> Self {
        Self {
            source: MediaPickerSource::Camera,
            multiple: false,
            mime_types: vec!["image/*".to_string()],
        }
    }
}

/// Validates a media picker request before dispatching it to a platform backend.
pub fn validate_media_picker_request(request: &MediaPickerRequest) -> Result<(), String> {
    if request.source == MediaPickerSource::Camera && request.multiple {
        return Err("camera source does not support multiple capture".to_string());
    }
    if request.mime_types.iter().any(|mime| mime.trim().is_empty()) {
        return Err("mime_types must not contain empty entries".to_string());
    }
    Ok(())
}

/// Translates MIME patterns into the file extensions accepted by native pickers.
#[must_use]
pub fn extensions_for_mime_types(mime_types: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for mime in mime_types {
        let normalized = mime.trim().to_ascii_lowercase();
        let exts: &[&str] = match normalized.as_str() {
            "image/*" => &["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "heif"],
            "video/*" => &["mp4", "mov", "webm", "mkv", "avi"],
            "audio/*" => &["mp3", "wav", "m4a", "flac", "ogg"],
            "application/pdf" => &["pdf"],
            "*/*" | "" => &[],
            other => match other.split_once('/') {
                Some(("image", "jpeg")) => &["jpg", "jpeg"],
                Some((_, "png")) => &["png"],
                Some((_, "jpg")) => &["jpg"],
                Some((_, "jpeg")) => &["jpg", "jpeg"],
                Some((_, "gif")) => &["gif"],
                Some((_, "webp")) => &["webp"],
                Some((_, "svg+xml")) => &["svg"],
                Some((_, "mp4")) => &["mp4"],
                Some((_, "mpeg")) => &["mp3", "mpeg"],
                Some((_, "pdf")) => &["pdf"],
                Some((_, "plain")) => &["txt"],
                _ => &[],
            },
        };
        for ext in exts {
            if !out.iter().any(|e| e == ext) {
                out.push((*ext).to_string());
            }
        }
    }
    out
}

/// Returns `true` when the picker returned an empty selection (the user cancelled).
#[must_use]
pub fn selection_was_cancelled(selected: &[String]) -> bool {
    selected.is_empty()
}

/// Maps native picker stderr/exit information into a consistent error.
///
/// Cancellation is represented as an empty selection, so only permission and
/// hard failures reach this function.
pub fn classify_media_picker_failure(stderr: &str, exit_code: i32) -> String {
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("not authorized")
        || lower.contains("permission")
        || lower.contains("operation not permitted")
        || lower.contains("access denied")
    {
        return format!("permission denied: {}", stderr.trim());
    }
    if exit_code == 1 && (lower.contains("cancel") || stderr.trim().is_empty()) {
        return String::new();
    }
    if stderr.trim().is_empty() {
        format!("media picker failed with exit code {exit_code}")
    } else {
        format!("media picker failed: {}", stderr.trim())
    }
}

/// Builds the macOS AppleScript used to pick media files.
pub fn macos_media_picker_script(request: &MediaPickerRequest) -> Result<String, String> {
    validate_media_picker_request(request)?;
    if request.source == MediaPickerSource::Camera {
        return Err("camera capture is not supported by the desktop picker".to_string());
    }
    let multiple = if request.multiple {
        " with multiple selections allowed"
    } else {
        ""
    };
    Ok(format!(
        "set picked to choose file with prompt \"Select media\"{multiple}\n\
         set out to \"\"\n\
         if class of picked is list then\n\
           repeat with f in picked\n\
             set out to out & POSIX path of f & linefeed\n\
           end repeat\n\
         else\n\
           set out to POSIX path of picked\n\
         end if\n\
         return out"
    ))
}

/// Builds the Windows PowerShell script used to pick media files.
pub fn windows_media_picker_script(request: &MediaPickerRequest) -> Result<String, String> {
    validate_media_picker_request(request)?;
    if request.source == MediaPickerSource::Camera {
        return Err("camera capture is not supported by the desktop picker".to_string());
    }
    let exts = extensions_for_mime_types(&request.mime_types);
    let filter = if exts.is_empty() {
        "All files (*.*)|*.*".to_string()
    } else {
        let patterns = exts
            .iter()
            .map(|ext| format!("*.{ext}"))
            .collect::<Vec<_>>()
            .join(";");
        format!("Media files|{patterns}|All files (*.*)|*.*")
    };
    Ok(format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         $d = New-Object System.Windows.Forms.OpenFileDialog; \
         $d.Multiselect = ${0}; \
         $d.Filter = '{1}'; \
         if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ $d.FileNames -join \"`n\" }}",
        if request.multiple { "true" } else { "false" },
        super::escape_powershell_single_quoted(&filter)
    ))
}

/// Builds the Linux zenity argument list used to pick media files.
pub fn linux_media_picker_args(request: &MediaPickerRequest) -> Result<Vec<String>, String> {
    validate_media_picker_request(request)?;
    if request.source == MediaPickerSource::Camera {
        return Err("camera capture is not supported by the desktop picker".to_string());
    }
    let mut args = vec![
        "--file-selection".to_string(),
        "--title=Select media".to_string(),
        "--separator=\n".to_string(),
    ];
    if request.multiple {
        args.push("--multiple".to_string());
    }
    let exts = extensions_for_mime_types(&request.mime_types);
    if !exts.is_empty() {
        let patterns = exts
            .iter()
            .map(|ext| format!("*.{ext}"))
            .collect::<Vec<_>>()
            .join(" ");
        args.push(format!("--file-filter=Media | {patterns}"));
    }
    Ok(args)
}

pub trait MediaPickerBackend {
    fn pick(&self, request: &MediaPickerRequest) -> Result<Vec<String>, String>;
}

#[cfg(target_os = "android")]
pub use android::complete_android_media_picker;

/// Native desktop media picker backend.
///
/// macOS uses `osascript` (`choose file`), Windows uses an OpenFileDialog
/// PowerShell bridge, and Linux uses `zenity` with a `kdialog` fallback.
/// Cancellation is represented as an empty selection.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeMediaPickerBackend;

impl MediaPickerBackend for NativeMediaPickerBackend {
    fn pick(&self, request: &MediaPickerRequest) -> Result<Vec<String>, String> {
        validate_media_picker_request(request)?;
        #[cfg(target_os = "ios")]
        {
            return ios::pick(request);
        }
        #[cfg(target_os = "android")]
        {
            return android::pick(request);
        }
        #[cfg(target_os = "macos")]
        {
            let script = macos_media_picker_script(request)?;
            let output = super::cli_runner::osascript_command(&script)
                .no_timeout()
                .run()
                .map_err(|e| format!("failed to launch osascript: {e}"))?;
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                return Ok(raw
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect());
            }
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let message = classify_media_picker_failure(&stderr, output.status.code().unwrap_or(1));
            if message.is_empty() {
                return Ok(Vec::new());
            }
            Err(message)
        }
        #[cfg(target_os = "windows")]
        {
            let script = windows_media_picker_script(request)?;
            let output = super::cli_runner::powershell_command(&script)
                .no_timeout()
                .run()
                .map_err(|e| format!("failed to launch powershell: {e}"))?;
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                return Ok(raw
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect());
            }
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let message = classify_media_picker_failure(&stderr, output.status.code().unwrap_or(1));
            if message.is_empty() {
                Ok(Vec::new())
            } else {
                Err(message)
            }
        }
        #[cfg(target_os = "linux")]
        {
            let args = linux_media_picker_args(request)?;
            let mut command = super::cli_runner::CliCommand::new("zenity");
            command.args(&args);
            command.no_timeout();
            let mut output = match command.run() {
                Ok(out) => out,
                Err(_) => {
                    let mut kargs = vec![
                        "--getopenfilename".to_string(),
                        ".".to_string(),
                        "Media".to_string(),
                    ];
                    if request.multiple {
                        kargs.push("--multiple".to_string());
                        kargs.push("--separate-output".to_string());
                    }
                    super::cli_runner::CliCommand::new("kdialog")
                        .args(kargs)
                        .no_timeout()
                        .run()
                        .map_err(|e| format!("no zenity or kdialog available: {e}"))?
                }
            };
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                return Ok(raw
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect());
            }
            let _ = &mut output;
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let message = classify_media_picker_failure(&stderr, output.status.code().unwrap_or(1));
            if message.is_empty() {
                Ok(Vec::new())
            } else {
                Err(message)
            }
        }
        #[cfg(not(any(
            target_os = "ios",
            target_os = "android",
            target_os = "macos",
            target_os = "windows",
            target_os = "linux"
        )))]
        {
            Err("media_picker is not connected on this platform".to_string())
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopMediaPickerBackend;

impl MediaPickerBackend for NoopMediaPickerBackend {
    fn pick(&self, _request: &MediaPickerRequest) -> Result<Vec<String>, String> {
        Err("media_picker is not connected on this platform".to_string())
    }
}

pub fn pick_media_with(
    request: &MediaPickerRequest,
    backend: &dyn MediaPickerBackend,
) -> Result<Vec<String>, String> {
    validate_media_picker_request(request)?;
    backend.pick(request)
}

/// Returns the default platform media-picker backend for the current target.
#[must_use]
pub fn default_media_picker_backend() -> &'static (dyn MediaPickerBackend + Sync) {
    #[cfg(any(
        target_os = "ios",
        target_os = "android",
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    ))]
    {
        &NativeMediaPickerBackend
    }
    #[cfg(not(any(
        target_os = "ios",
        target_os = "android",
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    )))]
    {
        &NoopMediaPickerBackend
    }
}

/// Opens the native media picker using the default platform backend.
pub fn pick_media(request: &MediaPickerRequest) -> Result<Vec<String>, String> {
    pick_media_with(request, default_media_picker_backend())
}

/// Native photo picker filter selection derived from MIME patterns.
#[cfg(any(target_os = "ios", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PickerFilterKind {
    None,
    Images,
    Videos,
    Both,
}

/// Maps MIME patterns to the PHPicker filter kind.
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) fn phpicker_filter_kind(mime_types: &[String]) -> PickerFilterKind {
    let mut images = false;
    let mut videos = false;
    for mime in mime_types {
        let normalized = mime.trim().to_ascii_lowercase();
        if normalized == "*/*" || normalized.is_empty() {
            return PickerFilterKind::None;
        }
        if normalized.starts_with("image/") {
            images = true;
        } else if normalized.starts_with("video/") {
            videos = true;
        }
    }
    match (images, videos) {
        (true, true) => PickerFilterKind::Both,
        (true, false) => PickerFilterKind::Images,
        (false, true) => PickerFilterKind::Videos,
        (false, false) => PickerFilterKind::None,
    }
}

/// Returns the file extension for a Uniform Type Identifier returned by PHPicker.
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) fn ios_extension_for_type_identifier(type_identifier: &str) -> &'static str {
    match type_identifier {
        "public.jpeg" | "public.jpg" => "jpg",
        "public.png" => "png",
        "public.heic" | "public.heif" => "heic",
        "com.compuserve.gif" => "gif",
        "org.webmproject.webp" => "webp",
        "public.mpeg-4" | "public.mp4" => "mp4",
        "com.apple.quicktime-movie" => "mov",
        _ => "bin",
    }
}

/// Returns the Android Photo Picker intent action for the given API level.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) const fn android_picker_action(sdk_int: i32) -> &'static str {
    if sdk_int >= 33 {
        "android.provider.action.PICK_IMAGES"
    } else {
        "android.intent.action.GET_CONTENT"
    }
}

/// Returns the maximum selection count passed to the Android Photo Picker.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) const fn android_picker_selection_limit(multiple: bool) -> i32 {
    if multiple { 100 } else { 1 }
}

/// Maximum number of bytes copied from a single Android `content://` stream.
#[cfg(any(target_os = "android", test))]
pub(crate) const MAX_ANDROID_PICKER_TRANSFER_BYTES: usize = 64 * 1024 * 1024;

/// Validates the byte count reported by `InputStream.read` against the buffer
/// length before it is used to slice the converted byte array.
#[cfg(any(target_os = "android", test))]
pub(crate) fn android_picker_chunk_len(read: i32, buffer_len: usize) -> Result<usize, String> {
    let read = usize::try_from(read)
        .map_err(|_| "media picker stream returned a negative byte count".to_string())?;
    if read > buffer_len {
        return Err(format!(
            "media picker stream reported {read} bytes for a {buffer_len}-byte buffer"
        ));
    }
    Ok(read)
}

/// Returns `true` when appending `incoming` bytes would exceed `limit`.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) const fn android_picker_transfer_exceeds_limit(
    written: usize,
    incoming: usize,
    limit: usize,
) -> bool {
    written.saturating_add(incoming) > limit
}

#[cfg(target_os = "android")]
mod android {
    use super::{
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
                env.exception_clear();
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
            let java_string = unsafe { jni::objects::JString::from_raw(env, path.as_raw()) };
            let text = java_string
                .try_to_string(env)
                .map_err(|error| JniError(error.to_string()))?;
            Ok(text)
        })
        .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned())
    }

    fn resolve_result_uris(request_code: i32, uris: &[String]) -> PickResult {
        let mut out = Vec::new();
        let cache = cache_dir();
        for (idx, uri) in uris.iter().enumerate() {
            if !uri.starts_with("content://") {
                let path = uri.strip_prefix("file://").unwrap_or(uri);
                out.push(path.to_string());
                continue;
            }
            let destination =
                std::path::Path::new(&cache).join(format!("ameui_picker_{request_code}_{idx}.bin"));
            let resolved = attach(|env, activity| {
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
                    let buffer =
                        env.new_byte_array(PICKER_COPY_BUFFER_BYTES as i32)?;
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
                        let bytes = env.convert_byte_array(&buffer)?;
                        use std::io::Write;
                        file.write_all(&bytes[..read])
                            .map_err(|error| JniError(error.to_string()))?;
                        written += read;
                    }
                    Ok(())
                })();
                if outcome.is_err() {
                    env.exception_clear();
                }
                let closed =
                    env.call_method(&stream, jni_str!("close"), jni_sig!("()V"), &[]);
                if outcome.is_err() || closed.is_err() {
                    if closed.is_err() {
                        env.exception_clear();
                    }
                    let _ = std::fs::remove_file(&destination);
                }
                outcome?;
                closed.map_err(|error| JniError(error.to_string()))?;
                Ok(destination.to_string_lossy().into_owned())
            })?;
            out.push(resolved);
        }
        Ok(out)
    }

    pub(super) fn pick(request: &MediaPickerRequest) -> Result<Vec<String>, String> {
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

#[cfg(target_os = "ios")]
mod ios {
    use super::{
        MediaPickerRequest, PickerFilterKind, ios_extension_for_type_identifier,
        phpicker_filter_kind,
    };
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
    use objc2::{
        ClassType, DeclaredClass, ProtocolType, declare_class, extern_protocol, msg_send,
        mutability,
    };
    use objc2_foundation::{MainThreadMarker, NSString};
    use objc2_ui_kit::UIApplication;
    use std::ffi::c_void;
    use std::sync::Mutex;
    use std::sync::mpsc::{SyncSender, sync_channel};
    use std::time::Duration;

    #[link(name = "PhotosUI", kind = "framework")]
    unsafe extern "C" {}

    unsafe extern "C" {
        fn dispatch_async_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn dispatch_get_main_queue() -> *mut c_void;
    }

    static PENDING: Mutex<Option<SyncSender<Result<Vec<String>, String>>>> = Mutex::new(None);
    static COLLECTOR: Mutex<Option<Collector>> = Mutex::new(None);
    static DELEGATE: Mutex<Option<usize>> = Mutex::new(None);

    struct Collector {
        sender: SyncSender<Result<Vec<String>, String>>,
        pending: usize,
        paths: Vec<String>,
        error: Option<String>,
    }

    extern_protocol!(
        unsafe trait PHPickerDelegateProtocol: NSObjectProtocol {
            #[method(picker:didFinishPicking:)]
            fn picker_did_finish_picking(&self, picker: &AnyObject, results: &AnyObject);
        }

        unsafe impl ProtocolType for dyn PHPickerDelegateProtocol {
            const NAME: &'static str = "PHPickerViewControllerDelegate";
        }
    );

    declare_class!(
        struct AmePickerDelegate;

        unsafe impl ClassType for AmePickerDelegate {
            type Super = NSObject;
            type Mutability = mutability::InteriorMutable;
            const NAME: &'static str = "AmeUIPickerDelegate";
        }

        impl DeclaredClass for AmePickerDelegate {}

        unsafe impl PHPickerDelegateProtocol for AmePickerDelegate {
            #[method(picker:didFinishPicking:)]
            fn picker_did_finish_picking(&self, picker: &AnyObject, results: &AnyObject) {
                unsafe {
                    let _: () = msg_send![
                        picker,
                        dismissViewControllerAnimated: Bool::YES,
                        completion: std::ptr::null_mut::<AnyObject>()
                    ];
                }
                handle_results(results);
            }
        }
    );

    unsafe impl NSObjectProtocol for AmePickerDelegate {}

    fn send_error(message: impl Into<String>) {
        if let Some(sender) = PENDING.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = sender.send(Err(message.into()));
        }
    }

    unsafe fn string_from_nsstring(value: *mut AnyObject) -> Option<String> {
        if value.is_null() {
            return None;
        }
        let text: &NSString = unsafe { &*(value as *mut NSString) };
        Some(text.to_string())
    }

    fn handle_results(results: &AnyObject) {
        let count: usize = unsafe { msg_send![results, count] };
        if count == 0 {
            if let Some(sender) = PENDING.lock().ok().and_then(|mut slot| slot.take()) {
                let _ = sender.send(Ok(Vec::new()));
            }
            return;
        }
        let Some(sender) = PENDING.lock().ok().and_then(|mut slot| slot.take()) else {
            return;
        };
        if let Ok(mut slot) = COLLECTOR.lock() {
            *slot = Some(Collector {
                sender,
                pending: count,
                paths: Vec::new(),
                error: None,
            });
        }
        for index in 0..count {
            let result: *mut AnyObject = unsafe { msg_send![results, objectAtIndex: index] };
            if result.is_null() {
                record_failure("PHPicker returned an empty result".to_string());
                continue;
            }
            let provider: *mut AnyObject = unsafe { msg_send![result, itemProvider] };
            if provider.is_null() {
                record_failure("PHPicker result has no item provider".to_string());
                continue;
            }
            let identifiers: *mut AnyObject =
                unsafe { msg_send![provider, registeredTypeIdentifiers] };
            let type_count: usize = if identifiers.is_null() {
                0
            } else {
                unsafe { msg_send![identifiers, count] }
            };
            let type_identifier = if type_count > 0 {
                let first: *mut AnyObject =
                    unsafe { msg_send![identifiers, objectAtIndex: 0usize] };
                unsafe { string_from_nsstring(first) }.unwrap_or_else(|| "public.item".to_string())
            } else {
                "public.item".to_string()
            };
            let extension = ios_extension_for_type_identifier(&type_identifier).to_string();
            let type_ns = NSString::from_str(&type_identifier);
            let block = block2::RcBlock::new(move |data: *mut AnyObject, error: *mut AnyObject| {
                if !error.is_null() || data.is_null() {
                    record_failure("failed to load picked media data".to_string());
                    return;
                }
                let bytes: *const u8 = unsafe { msg_send![data, bytes] };
                let length: usize = unsafe { msg_send![data, length] };
                if bytes.is_null() {
                    record_failure("picked media data was empty".to_string());
                    return;
                }
                let slice = unsafe { std::slice::from_raw_parts(bytes, length) };
                let path = match super::stage_picked_media_file(slice, &extension) {
                    Ok(path) => path,
                    Err(error) => {
                        record_failure(format!("failed to copy picked media: {error}"));
                        return;
                    }
                };
                record_success(path.to_string_lossy().into_owned());
            });
            let block_ref: &block2::Block<dyn Fn(*mut AnyObject, *mut AnyObject)> = &block;
            unsafe {
                let _: () = msg_send![
                    provider,
                    loadDataRepresentationForTypeIdentifier: &*type_ns,
                    completionHandler: block_ref
                ];
            }
        }
    }

    fn record_success(path: String) {
        let mut guard = match COLLECTOR.lock() {
            Ok(guard) => guard,
            Err(_) => return,
        };
        let Some(collector) = guard.as_mut() else {
            return;
        };
        collector.paths.push(path);
        collector.pending = collector.pending.saturating_sub(1);
        if collector.pending == 0 {
            let done = guard.take();
            if let Some(collector) = done {
                let _ = collector.sender.send(match collector.error {
                    Some(error) => Err(error),
                    None => Ok(collector.paths),
                });
            }
        }
    }

    fn record_failure(message: String) {
        let mut guard = match COLLECTOR.lock() {
            Ok(guard) => guard,
            Err(_) => return,
        };
        let Some(collector) = guard.as_mut() else {
            return;
        };
        if collector.error.is_none() {
            collector.error = Some(message);
        }
        collector.pending = collector.pending.saturating_sub(1);
        if collector.pending == 0 {
            let done = guard.take();
            if let Some(collector) = done {
                let _ = collector.sender.send(match collector.error {
                    Some(error) => Err(error),
                    None => Ok(collector.paths),
                });
            }
        }
    }

    struct Setup {
        delegate: usize,
        multiple: bool,
        filter: PickerFilterKind,
    }

    extern "C" fn present_on_main(context: *mut c_void) {
        let setup = unsafe { Box::from_raw(context as *mut Setup) };
        unsafe {
            let delegate = setup.delegate as *mut AnyObject;
            let Some(marker) = MainThreadMarker::new() else {
                send_error("PHPicker must be presented on the main thread");
                return;
            };
            let Some(config_cls) = AnyClass::get("PHPickerConfiguration") else {
                send_error("PHPickerConfiguration is unavailable");
                return;
            };
            let Some(picker_cls) = AnyClass::get("PHPickerViewController") else {
                send_error("PHPickerViewController is unavailable");
                return;
            };
            let config: *mut AnyObject = msg_send![config_cls, alloc];
            let config: *mut AnyObject = msg_send![config, init];
            let Some(config) = Retained::<AnyObject>::from_raw(config) else {
                send_error("failed to create PHPickerConfiguration");
                return;
            };
            let filter = build_filter(setup.filter);
            if !filter.is_null() {
                let _: () = msg_send![&*config, setFilter: filter];
            }
            let limit: isize = if setup.multiple { 0 } else { 1 };
            let _: () = msg_send![&*config, setSelectionLimit: limit];
            let picker: *mut AnyObject = msg_send![picker_cls, alloc];
            let picker: *mut AnyObject = msg_send![picker, initWithConfiguration: &*config];
            let Some(picker) = Retained::<AnyObject>::from_raw(picker) else {
                send_error("failed to create PHPickerViewController");
                return;
            };
            let _: () = msg_send![&*picker, setDelegate: delegate];
            let application = UIApplication::sharedApplication(marker);
            #[allow(deprecated)]
            let windows = application.windows();
            let host = windows
                .iter()
                .find(|window| window.isKeyWindow())
                .or_else(|| windows.iter().next())
                .and_then(|window| window.rootViewController());
            let Some(mut host) = host else {
                send_error("no key window root view controller is available");
                return;
            };
            loop {
                let presented: *mut AnyObject = msg_send![&*host, presentedViewController];
                if presented.is_null() {
                    break;
                }
                let retained: Retained<objc2_ui_kit::UIViewController> =
                    Retained::retain(presented.cast()).unwrap();
                host = retained;
            }
            let _: () = msg_send![
                &*host,
                presentViewController: &*picker,
                animated: Bool::YES,
                completion: std::ptr::null_mut::<AnyObject>()
            ];
        }
    }

    fn build_filter(kind: PickerFilterKind) -> *mut AnyObject {
        let Some(filter_cls) = AnyClass::get("PHPickerFilter") else {
            return std::ptr::null_mut();
        };
        let images: *mut AnyObject = unsafe { msg_send![filter_cls, imagesFilter] };
        let videos: *mut AnyObject = unsafe { msg_send![filter_cls, videosFilter] };
        match kind {
            PickerFilterKind::None => std::ptr::null_mut(),
            PickerFilterKind::Images => images,
            PickerFilterKind::Videos => videos,
            PickerFilterKind::Both => {
                let Some(array_cls) = AnyClass::get("NSMutableArray") else {
                    return std::ptr::null_mut();
                };
                unsafe {
                    let array: *mut AnyObject = msg_send![array_cls, alloc];
                    let array: *mut AnyObject = msg_send![array, init];
                    let Some(array) = Retained::<AnyObject>::from_raw(array) else {
                        return std::ptr::null_mut();
                    };
                    let _: () = msg_send![&*array, addObject: images];
                    let _: () = msg_send![&*array, addObject: videos];
                    let combined: *mut AnyObject = msg_send![
                        filter_cls,
                        anyFilterMatchingSubfilters: &*array
                    ];
                    combined
                }
            }
        }
    }

    pub(super) fn pick(request: &MediaPickerRequest) -> Result<Vec<String>, String> {
        if MainThreadMarker::new().is_some() {
            return Err(
                "iOS media picker must be called from a background thread while UIKit presents the picker on the main queue".to_string(),
            );
        }
        let delegate_cls = AmePickerDelegate::class();
        let delegate: *mut AnyObject = unsafe { msg_send![delegate_cls, new] };
        if delegate.is_null() {
            return Err("failed to create PHPicker delegate".to_string());
        }
        let (tx, rx) = sync_channel::<Result<Vec<String>, String>>(1);
        if let Ok(mut slot) = PENDING.lock() {
            *slot = Some(tx);
        }
        if let Ok(mut slot) = DELEGATE.lock() {
            *slot = Some(delegate as usize);
        }
        let setup = Box::new(Setup {
            delegate: delegate as usize,
            multiple: request.multiple,
            filter: phpicker_filter_kind(&request.mime_types),
        });
        unsafe {
            dispatch_async_f(
                dispatch_get_main_queue(),
                Box::into_raw(setup) as *mut c_void,
                present_on_main,
            );
        }
        let result = rx
            .recv_timeout(Duration::from_secs(300))
            .unwrap_or_else(|_| Err("timed out waiting for PHPicker selection".to_string()));
        if let Ok(mut slot) = PENDING.lock() {
            *slot = None;
        }
        if let Some(ptr) = DELEGATE.lock().ok().and_then(|mut slot| slot.take()) {
            unsafe {
                let _: () = msg_send![ptr as *mut AnyObject, release];
            }
        }
        result
    }
}

/// Writes a picked iOS media payload to a unique private temporary file.
#[cfg(any(target_os = "ios", test))]
fn stage_picked_media_file(bytes: &[u8], extension: &str) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write;
    let (path, mut file) = crate::atomic_file::create_private_temp_file(
        &std::env::temp_dir(),
        "ameui_pick_",
        &format!(".{extension}"),
    )?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct StubPicker;
    impl MediaPickerBackend for StubPicker {
        fn pick(&self, _req: &MediaPickerRequest) -> Result<Vec<String>, String> {
            Ok(vec!["content://media/1".into()])
        }
    }
    #[test]
    fn validates_and_picks_media() {
        let bad = MediaPickerRequest {
            source: MediaPickerSource::Camera,
            multiple: true,
            mime_types: vec!["image/*".into()],
        };
        assert!(pick_media_with(&bad, &StubPicker).is_err());

        let blank_mime = MediaPickerRequest {
            source: MediaPickerSource::Photos,
            multiple: false,
            mime_types: vec!["  ".into()],
        };
        assert!(validate_media_picker_request(&blank_mime).is_err());

        let ok = MediaPickerRequest::photos(true);
        assert_eq!(pick_media_with(&ok, &StubPicker).unwrap().len(), 1);
        assert!(validate_media_picker_request(&MediaPickerRequest::camera()).is_ok());

        struct EmptyOrDenied(bool);
        impl MediaPickerBackend for EmptyOrDenied {
            fn pick(&self, _req: &MediaPickerRequest) -> Result<Vec<String>, String> {
                if self.0 {
                    Err("permission denied".to_string())
                } else {
                    Ok(Vec::new())
                }
            }
        }
        let cancelled = pick_media_with(&ok, &EmptyOrDenied(false)).unwrap();
        assert!(selection_was_cancelled(&cancelled));
        assert!(pick_media_with(&ok, &EmptyOrDenied(true)).is_err());
        assert!(selection_was_cancelled(&[]));

        assert!(classify_media_picker_failure("", 1).is_empty());
        assert!(
            classify_media_picker_failure("not authorized to read", 1)
                .contains("permission denied")
        );
        assert!(classify_media_picker_failure("boom", 2).contains("boom"));
    }

    #[test]
    fn builds_native_media_picker_commands() {
        let req = MediaPickerRequest::photos(true);
        let mac = macos_media_picker_script(&req).unwrap();
        assert!(mac.contains("with multiple selections allowed"));
        let win = windows_media_picker_script(&req).unwrap();
        assert!(win.contains("$d.Multiselect = $true"));
        assert!(win.contains("*.png"));
        let linux = linux_media_picker_args(&req).unwrap();
        assert!(linux.contains(&"--multiple".to_string()));
        assert!(linux.iter().any(|a| a.contains("--file-filter")));

        let single = MediaPickerRequest::photos(false);
        assert!(
            !windows_media_picker_script(&single)
                .unwrap()
                .contains("$true")
        );
        assert!(
            !linux_media_picker_args(&single)
                .unwrap()
                .contains(&"--multiple".to_string())
        );
        assert!(
            macos_media_picker_script(&MediaPickerRequest::camera())
                .unwrap_err()
                .contains("camera")
        );
        assert!(
            extensions_for_mime_types(&["application/pdf".into()]).contains(&"pdf".to_string())
        );
    }

    #[test]
    fn stages_picked_media_privately_with_unique_names() {
        let first = stage_picked_media_file(b"media-a", "png").unwrap();
        let second = stage_picked_media_file(b"media-b", "png").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"media-a");
        assert_eq!(std::fs::read(&second).unwrap(), b"media-b");
        let name = first.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("ameui_pick_"));
        assert!(name.ends_with(".png"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&first).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_file(first);
        let _ = std::fs::remove_file(second);
    }

    #[test]
    fn mobile_picker_helpers_map_platform_values() {
        use crate::platform::media_picker::{
            PickerFilterKind, android_picker_action, android_picker_selection_limit,
            ios_extension_for_type_identifier, phpicker_filter_kind,
        };
        assert_eq!(
            phpicker_filter_kind(&["image/*".to_string()]),
            PickerFilterKind::Images
        );
        assert_eq!(
            phpicker_filter_kind(&["image/*".to_string(), "video/*".to_string()]),
            PickerFilterKind::Both
        );
        assert_eq!(
            phpicker_filter_kind(&["*/*".to_string()]),
            PickerFilterKind::None
        );
        assert_eq!(ios_extension_for_type_identifier("public.jpeg"), "jpg");
        assert_eq!(ios_extension_for_type_identifier("public.mpeg-4"), "mp4");
        assert_eq!(
            android_picker_action(33),
            "android.provider.action.PICK_IMAGES"
        );
        assert_eq!(
            android_picker_action(32),
            "android.intent.action.GET_CONTENT"
        );
        assert_eq!(android_picker_selection_limit(true), 100);
        assert_eq!(android_picker_selection_limit(false), 1);
        assert_eq!(android_picker_chunk_len(8192, 8192), Ok(8192));
        assert!(android_picker_chunk_len(8193, 8192).is_err());
        assert!(android_picker_chunk_len(-1, 8192).is_err());
        assert!(!android_picker_transfer_exceeds_limit(10, 5, 15));
        assert!(android_picker_transfer_exceeds_limit(10, 6, 15));
        assert_eq!(MAX_ANDROID_PICKER_TRANSFER_BYTES, 64 * 1024 * 1024);
    }
}
