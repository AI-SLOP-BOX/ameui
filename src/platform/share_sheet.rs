//! System share sheet contract (`UIActivityViewController` / `ACTION_SEND` / `navigator.share`) (#855).

use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct SharePayload {
    pub title: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
    pub file_path: Option<PathBuf>,
}

impl SharePayload {
    /// Creates a share payload containing only text.
    #[must_use]
    pub fn text_only(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..Self::default()
        }
    }

    /// Creates a share payload containing only a URL.
    #[must_use]
    pub fn url(url: impl Into<String>) -> Self {
        Self {
            url: Some(url.into()),
            ..Self::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.as_deref().is_none_or(|s| s.trim().is_empty())
            && self.url.as_deref().is_none_or(|s| s.trim().is_empty())
            && self
                .file_path
                .as_ref()
                .is_none_or(|p| p.as_os_str().is_empty())
    }
}

/// Completion state reported after the share sheet closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareOutcome {
    /// The user completed sharing or the OS accepted the payload.
    Completed,
    /// The user dismissed the share sheet without sharing.
    Cancelled,
}

pub trait ShareSheetBackend {
    fn share(&self, payload: &SharePayload) -> Result<(), String>;

    /// Shares `payload` and invokes `on_complete` with the final outcome.
    fn share_with_completion(
        &self,
        payload: &SharePayload,
        on_complete: &mut dyn FnMut(ShareOutcome),
    ) -> Result<(), String> {
        self.share(payload)?;
        on_complete(ShareOutcome::Completed);
        Ok(())
    }
}

/// Validates and trims the text fields of `payload`.
pub fn validate_share_payload(payload: &SharePayload) -> Result<(), String> {
    if payload.is_empty() {
        return Err("share payload must include text, url, or file_path".to_string());
    }
    if let Some(url) = payload.url.as_deref() {
        if url.trim().is_empty() {
            return Err("share url must not be empty".to_string());
        }
        super::external_url::validate_external_url(url.trim())
            .map_err(|error| format!("share url is invalid: {error}"))?;
    }
    if payload
        .file_path
        .as_ref()
        .is_some_and(|path| path.to_string_lossy().chars().any(char::is_control))
    {
        return Err("share file_path must not contain control characters".to_string());
    }
    Ok(())
}

/// Returns the text passed to Android's `Intent.EXTRA_TEXT`.
///
/// `text` and `url` are trimmed and joined with a newline; empty fields are
/// skipped.
#[must_use]
pub fn android_share_text(payload: &SharePayload) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(text) = payload
        .text
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        parts.push(text);
    }
    if let Some(url) = payload
        .url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        parts.push(url);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

/// MIME type used by the Android `ACTION_SEND` share intent.
#[must_use]
pub const fn android_share_mime_type() -> &'static str {
    "text/plain"
}

/// Returns the JXA script used by the macOS native share backend.
#[must_use]
pub const fn macos_share_jxa_script() -> &'static str {
    "ObjC.import('AppKit'); \
     var payload = JSON.parse($.getenv('AMEUI_SHARE_PAYLOAD')); \
     var items = []; \
     if (payload.text) { items.push(payload.text); } \
     if (payload.url) { items.push($.NSURL.URLWithString(payload.url)); } \
     if (payload.file_path) { items.push($.NSURL.fileURLWithPath(payload.file_path)); } \
     var app = $.NSApplication.sharedApplication; \
     var window = app.keyWindow || app.mainWindow; \
     if (!window) { throw new Error('no key window to anchor the share picker'); } \
     var picker = $.NSSharingServicePicker.alloc.initWithItems($(items)); \
     picker.showRelativeToRectOfViewPreferredEdge($.NSMakeRect(0, 0, 1, 1), window.contentView, 0); \
     $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.5));"
}

/// Native share-sheet backend.
///
/// macOS invokes the system `NSSharingService` picker through JXA, iOS
/// presents `UIActivityViewController`, and Android launches an
/// `Intent.ACTION_SEND` chooser through JNI. File sharing on Android requires
/// a host-configured `FileProvider`. Windows and Linux return an explicit
/// unsupported error so callers can fall back to a host-provided adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeShareSheetBackend;

impl ShareSheetBackend for NativeShareSheetBackend {
    fn share(&self, payload: &SharePayload) -> Result<(), String> {
        validate_share_payload(payload)?;
        if let Some(path) = &payload.file_path
            && !path.exists()
        {
            return Err("share file_path does not exist".to_string());
        }
        #[cfg(target_os = "macos")]
        {
            let encoded = serde_json::to_string(payload)
                .map_err(|e| format!("cannot encode share payload: {e}"))?;
            let output = super::cli_runner::CliCommand::new("osascript")
                .args(["-l", "JavaScript", "-e", macos_share_jxa_script()])
                .env("AMEUI_SHARE_PAYLOAD", encoded)
                .timeout(std::time::Duration::from_secs(10))
                .run()
                .map_err(|e| format!("failed to launch macOS share backend: {e}"))?;
            if output.status.success() {
                Ok(())
            } else {
                Err(format!(
                    "macOS share backend failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ))
            }
        }
        #[cfg(target_os = "ios")]
        {
            ios_share(payload)
        }
        #[cfg(target_os = "android")]
        {
            android_share(payload)
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android")))]
        {
            Err("share_sheet is not connected on this platform".to_string())
        }
    }
}

#[cfg(target_os = "ios")]
fn ios_share(payload: &SharePayload) -> Result<(), String> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{MainThreadMarker, NSArray, NSString, NSURL};
    use objc2_ui_kit::{UIActivityViewController, UIApplication};

    let marker = MainThreadMarker::new()
        .ok_or_else(|| "share sheet must be presented on the main thread".to_string())?;
    let app = UIApplication::sharedApplication(marker);
    #[allow(deprecated)]
    let windows = app.windows();
    let window = windows
        .iter()
        .find(|window| window.isKeyWindow())
        .or_else(|| windows.iter().next())
        .ok_or_else(|| "no active UIWindow is available for the share sheet".to_string())?;
    let mut presenter = window
        .rootViewController()
        .ok_or_else(|| "active UIWindow has no root view controller".to_string())?;
    // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
    while let Some(presented) = unsafe { presenter.presentedViewController() } {
        presenter = presented;
    }

    let mut items: Vec<Retained<AnyObject>> = Vec::new();
    if let Some(text) = payload
        .text
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        items.push(unsafe { Retained::cast::<AnyObject>(NSString::from_str(text)) });
    }
    if let Some(url) = payload
        .url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        let ns_url_string = NSString::from_str(url);
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        if let Some(ns_url) = unsafe { NSURL::URLWithString(&ns_url_string) } {
            items.push(unsafe { Retained::cast::<AnyObject>(ns_url) });
        }
    }
    if let Some(path) = &payload.file_path {
        let ns_path = NSString::from_str(&path.to_string_lossy());
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        let ns_url = unsafe { NSURL::fileURLWithPath(&ns_path) };
        items.push(unsafe { Retained::cast::<AnyObject>(ns_url) });
    }
    if items.is_empty() {
        return Err("share payload produced no activity items".to_string());
    }

    let activity_items = NSArray::from_retained_slice(&items);
    // SAFETY: UIKit presentation and popover configuration run on the main
    // thread and the activity controller retains its items.
    unsafe {
        let controller = UIActivityViewController::initWithActivityItems_applicationActivities(
            marker.alloc::<UIActivityViewController>(),
            &activity_items,
            None,
        );
        if let Some(popover) = controller.popoverPresentationController()
            && let Some(view) = presenter.view()
        {
            popover.setSourceView(Some(&view));
            popover.setSourceRect(view.bounds());
        }
        presenter.presentViewController_animated_completion(&controller, true, None);
    }
    Ok(())
}

#[cfg(target_os = "android")]
fn android_share(payload: &SharePayload) -> Result<(), String> {
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let text = android_share_text(payload).ok_or_else(|| {
        "Android share_sheet file_path sharing requires host FileProvider configuration".to_string()
    })?;
    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return Err("Android JVM or activity pointer is null".to_string());
    }
    // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr(String);
    impl From<jni::errors::Error> for JniErr {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }
    vm.attach_current_thread(|env: &mut Env<'_>| -> Result<(), JniErr> {
        let outcome = (|| -> Result<(), JniErr> {
            // SAFETY: the activity JNI pointer comes from the live AndroidApp handle and is borrowed without taking ownership.
            let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
            let action = env.new_string("android.intent.action.SEND")?;
            let intent = env.new_object(
                jni_str!("android/content/Intent"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&action)],
            )?;
            let mime = env.new_string(android_share_mime_type())?;
            env.call_method(
                &intent,
                jni_str!("setType"),
                jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
                &[JValue::Object(&mime)],
            )?;
            let text_key = env.new_string("android.intent.extra.TEXT")?;
            let text_value = env.new_string(&text)?;
            env.call_method(
                &intent,
                jni_str!("putExtra"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
                &[JValue::Object(&text_key), JValue::Object(&text_value)],
            )?;
            let title = payload
                .title
                .as_deref()
                .map(str::trim)
                .filter(|title| !title.is_empty());
            let title_value = match title {
                Some(title) => Some(env.new_string(title)?),
                None => None,
            };
            if let Some(title_value) = title_value.as_ref() {
                for key_name in [
                    "android.intent.extra.SUBJECT",
                    "android.intent.extra.TITLE",
                ] {
                    let key = env.new_string(key_name)?;
                    env.call_method(
                        &intent,
                        jni_str!("putExtra"),
                        jni_sig!(
                            "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"
                        ),
                        &[JValue::Object(&key), JValue::Object(title_value)],
                    )?;
                }
            }
            let chooser = match title_value.as_ref() {
                Some(title) => env
                    .call_static_method(
                        jni_str!("android/content/Intent"),
                        jni_str!("createChooser"),
                        jni_sig!(
                            "(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;"
                        ),
                        &[JValue::Object(&intent), JValue::Object(title)],
                    )?
                    .l()?,
                None => {
                    let null_title = JObject::null();
                    env.call_static_method(
                        jni_str!("android/content/Intent"),
                        jni_str!("createChooser"),
                        jni_sig!(
                            "(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;"
                        ),
                        &[JValue::Object(&intent), JValue::Object(&null_title)],
                    )?
                    .l()?
                }
            };
            env.call_method(
                &*activity,
                jni_str!("startActivity"),
                jni_sig!("(Landroid/content/Intent;)V"),
                &[JValue::Object(&chooser)],
            )?;
            Ok(())
        })();
        if outcome.is_err() {
            // Leave no pending Java exception on the attached event-loop thread.
            let _ = crate::platform::clear_and_describe_exception(env);
        }
        outcome
    })
    .map_err(|error| error.0)
}

/// Shares `payload` and reports completion through `on_complete` via `backend`.
pub fn share_with_completion(
    payload: &SharePayload,
    backend: &dyn ShareSheetBackend,
    on_complete: &mut dyn FnMut(ShareOutcome),
) -> Result<(), String> {
    validate_share_payload(payload)?;
    backend.share_with_completion(payload, on_complete)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopShareSheetBackend;

impl ShareSheetBackend for NoopShareSheetBackend {
    fn share(&self, _payload: &SharePayload) -> Result<(), String> {
        Err("share_sheet is not connected on this platform".to_string())
    }
}

pub fn share_with(payload: &SharePayload, backend: &dyn ShareSheetBackend) -> Result<(), String> {
    validate_share_payload(payload)?;
    backend.share(payload)
}

/// Returns the default platform share backend for the current target.
#[must_use]
pub fn default_share_sheet_backend() -> &'static (dyn ShareSheetBackend + Sync) {
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
    {
        &NativeShareSheetBackend
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android")))]
    {
        &NoopShareSheetBackend
    }
}

/// Validates and shares `payload` using the default platform backend.
pub fn share(payload: &SharePayload) -> Result<(), String> {
    share_with(payload, default_share_sheet_backend())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Rec(Cell<usize>);
    impl ShareSheetBackend for Rec {
        fn share(&self, _payload: &SharePayload) -> Result<(), String> {
            self.0.set(self.0.get() + 1);
            Ok(())
        }
    }
    #[test]
    fn validates_and_shares_payload() {
        let b = Rec(Cell::new(0));
        assert!(share_with(&SharePayload::default(), &b).is_err());
        let p = SharePayload::url("https://example.com");
        assert!(share_with(&p, &NoopShareSheetBackend).is_err());
        share_with(&p, &b).unwrap();
        assert_eq!(b.0.get(), 1);
        assert!(!SharePayload::text_only("hello").is_empty());
        assert!(validate_share_payload(&SharePayload::default()).is_err());
        assert!(validate_share_payload(&SharePayload::text_only("  ")).is_err());
        assert!(validate_share_payload(&SharePayload::text_only("hello")).is_ok());

        let mut outcomes = Vec::new();
        share_with_completion(&p, &b, &mut |outcome| outcomes.push(outcome)).unwrap();
        assert_eq!(outcomes, vec![ShareOutcome::Completed]);
        assert_eq!(b.0.get(), 2);

        let file = SharePayload {
            title: Some("report".into()),
            text: Some("see attached".into()),
            url: Some("https://example.com/report".into()),
            file_path: Some(PathBuf::from("/tmp/report.pdf")),
        };
        assert!(validate_share_payload(&file).is_ok());
        assert!(validate_share_payload(&SharePayload::url("   ")).is_err());
        assert!(validate_share_payload(&SharePayload::url("javascript:alert(1)")).is_err());
        assert!(validate_share_payload(&SharePayload::url("file:///etc/passwd")).is_err());
        assert!(validate_share_payload(&SharePayload::url("https://example.com")).is_ok());
        let script = macos_share_jxa_script();
        assert!(script.contains("NSSharingServicePicker"));
        assert!(!script.contains("performWithItems"));
    }

    #[test]
    fn android_share_helpers_combine_text_and_url() {
        assert_eq!(android_share_mime_type(), "text/plain");
        assert_eq!(android_share_text(&SharePayload::default()), None);
        assert_eq!(android_share_text(&SharePayload::text_only("  ")), None);
        assert_eq!(
            android_share_text(&SharePayload::text_only(" hello ")).as_deref(),
            Some("hello")
        );
        assert_eq!(
            android_share_text(&SharePayload::url("https://example.com")).as_deref(),
            Some("https://example.com")
        );
        let combined = SharePayload {
            title: Some("report".into()),
            text: Some("see attached".into()),
            url: Some("https://example.com/report".into()),
            file_path: None,
        };
        assert_eq!(
            android_share_text(&combined).as_deref(),
            Some("see attached\nhttps://example.com/report")
        );
    }
}
