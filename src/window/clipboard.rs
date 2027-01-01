//! Small, platform-backed text clipboard API for Ame host applications.

/// Accesses the operating system text clipboard.
///
/// Create this on the UI thread or in the host's event handler. Image and
/// arbitrary MIME payloads are intentionally left to host-specific APIs.
pub struct Clipboard {
    #[cfg(all(
        feature = "clipboard",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ))]
    inner: arboard::Clipboard,
    #[cfg(any(target_os = "ios", target_os = "android"))]
    _private: (),
}

impl Clipboard {
    /// Opens the system clipboard, returning an error when the platform has no
    /// clipboard service available to this process.
    pub fn new() -> Result<Self, String> {
        #[cfg(all(
            feature = "clipboard",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        ))]
        {
            arboard::Clipboard::new()
                .map(|inner| Self { inner })
                .map_err(|error| error.to_string())
        }
        #[cfg(target_os = "ios")]
        {
            Ok(Self { _private: () })
        }
        #[cfg(target_os = "android")]
        {
            if crate::platform::android::android_app().is_none() {
                return Err("AndroidApp is not registered yet".to_owned());
            }
            Ok(Self { _private: () })
        }
        #[cfg(not(any(
            all(
                feature = "clipboard",
                any(target_os = "macos", target_os = "windows", target_os = "linux")
            ),
            target_os = "ios",
            target_os = "android"
        )))]
        {
            Err("system text clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Reads clipboard text. Non-text clipboard contents return `Ok(None)`.
    pub fn read_text(&mut self) -> Result<Option<String>, String> {
        #[cfg(all(
            feature = "clipboard",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        ))]
        {
            let text = match self.inner.get_text() {
                Ok(text) => text,
                Err(arboard::Error::ContentNotAvailable) => return Ok(None),
                Err(error) => return Err(error.to_string()),
            };
            validate_clipboard_byte_len("text", text.len(), MAX_CLIPBOARD_TEXT_BYTES)?;
            Ok(Some(text))
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::MainThreadMarker;
            use objc2_ui_kit::UIPasteboard;
            let Some(_mtm) = MainThreadMarker::new() else {
                return Err("iOS clipboard text reads must run on the main thread".to_owned());
            };
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let Some(text) = (unsafe { pasteboard.string() }) else {
                return Ok(None);
            };
            let text = text.to_string();
            validate_clipboard_byte_len("text", text.len(), MAX_CLIPBOARD_TEXT_BYTES)?;
            Ok(Some(text))
        }
        #[cfg(target_os = "android")]
        {
            android_jni::read_text()
        }
        #[cfg(not(any(
            all(
                feature = "clipboard",
                any(target_os = "macos", target_os = "windows", target_os = "linux")
            ),
            target_os = "ios",
            target_os = "android"
        )))]
        {
            Err("system text clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Replaces the system clipboard text.
    pub fn write_text(&mut self, text: impl Into<String>) -> Result<(), String> {
        #[cfg(all(
            feature = "clipboard",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        ))]
        {
            self.inner
                .set_text(text.into())
                .map_err(|error| error.to_string())
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::{MainThreadMarker, NSString};
            use objc2_ui_kit::UIPasteboard;
            let Some(_mtm) = MainThreadMarker::new() else {
                return Err("iOS clipboard text writes must run on the main thread".to_owned());
            };
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let text = NSString::from_str(&text.into());
            unsafe { pasteboard.setString(Some(&text)) };
            Ok(())
        }
        #[cfg(target_os = "android")]
        {
            android_jni::write_text(&text.into())
        }
        #[cfg(not(any(
            all(
                feature = "clipboard",
                any(target_os = "macos", target_os = "windows", target_os = "linux")
            ),
            target_os = "ios",
            target_os = "android"
        )))]
        {
            let _ = text;
            Err("system text clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Reads clipboard HTML if available. Non-HTML clipboard contents return `Ok(None)`.
    ///
    /// Delivered `text/html` on macOS/Windows/Linux through the platform
    /// clipboard. Plain text remains the default paste flavor; this is the
    /// rich-MIME entry point for hosts that want HTML content directly.
    pub fn read_html(&mut self) -> Result<Option<String>, String> {
        #[cfg(all(
            feature = "clipboard",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        ))]
        {
            match self.inner.get().html() {
                Ok(html) => {
                    validate_clipboard_byte_len("HTML", html.len(), MAX_CLIPBOARD_HTML_BYTES)?;
                    Ok(Some(html))
                }
                Err(arboard::Error::ContentNotAvailable) => Ok(None),
                Err(error) => Err(error.to_string()),
            }
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::{MainThreadMarker, NSString};
            use objc2_ui_kit::UIPasteboard;
            let Some(_mtm) = MainThreadMarker::new() else {
                return Err("iOS clipboard HTML reads must run on the main thread".to_owned());
            };
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let html_type = NSString::from_str("public.html");
            let Some(data) = (unsafe { pasteboard.dataForPasteboardType(&html_type) }) else {
                return Ok(None);
            };
            validate_clipboard_byte_len("HTML", data.length() as usize, MAX_CLIPBOARD_HTML_BYTES)?;
            let html = String::from_utf8(data.bytes().to_vec())
                .map_err(|error| format!("clipboard HTML decode failed: {error}"))?;
            Ok(Some(html))
        }
        #[cfg(target_os = "android")]
        {
            android_jni::read_html()
        }
        #[cfg(not(any(
            all(
                feature = "clipboard",
                any(target_os = "macos", target_os = "windows", target_os = "linux")
            ),
            target_os = "ios",
            target_os = "android"
        )))]
        {
            Err("system HTML clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Places HTML on the system clipboard with a plain-text fallback.
    pub fn write_html(&mut self, html: impl Into<String>) -> Result<(), String> {
        use crate::platform::{
            RichClipboardKind, html_to_plain_text, validate_rich_clipboard_payload,
        };
        let html = html.into();
        validate_rich_clipboard_payload(RichClipboardKind::Html, &html)?;
        let fallback = html_to_plain_text(&html);
        #[cfg(all(
            feature = "clipboard",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        ))]
        {
            self.inner
                .set()
                .html(html, Some(fallback))
                .map_err(|error| error.to_string())
        }
        #[cfg(target_os = "ios")]
        {
            use objc2::rc::Retained;
            use objc2::runtime::AnyObject;
            use objc2_foundation::{MainThreadMarker, NSArray, NSData, NSDictionary, NSString};
            use objc2_ui_kit::UIPasteboard;
            let Some(_mtm) = MainThreadMarker::new() else {
                return Err("iOS clipboard HTML writes must run on the main thread".to_owned());
            };
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            // Both representations must live in one pasteboard item: calling
            // setData:... and then setString: separately replaces the first.
            let html_key = NSString::from_str("public.html");
            let text_key = NSString::from_str("public.utf8-plain-text");
            let html_data = NSData::from_vec(html.into_bytes());
            let text = NSString::from_str(&fallback);
            let item = NSDictionary::from_vec(
                &[&*html_key, &*text_key],
                // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
                vec![unsafe { Retained::cast::<AnyObject>(html_data) }, unsafe {
                    Retained::cast::<AnyObject>(text)
                }],
            );
            let items = NSArray::from_vec(vec![item]);
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            unsafe { pasteboard.setItems(&items) };
            Ok(())
        }
        #[cfg(target_os = "android")]
        {
            android_jni::write_html(&html, &fallback)
        }
        #[cfg(not(any(
            all(
                feature = "clipboard",
                any(target_os = "macos", target_os = "windows", target_os = "linux")
            ),
            target_os = "ios",
            target_os = "android"
        )))]
        {
            let _ = (html, fallback);
            Err("system HTML clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Reads clipboard RTF if available. Non-RTF clipboard contents return `Ok(None)`.
    ///
    /// Supported on macOS, Windows, and Linux desktop clipboards; other
    /// platforms return an explicit error instead of pretending to support RTF.
    pub fn read_rtf(&mut self) -> Result<Option<String>, String> {
        crate::platform::read_native_rtf()
    }

    /// Places RTF on the system clipboard with a derived plain-text fallback.
    ///
    /// Rejects blank payloads and payloads over [`crate::platform::MAX_RICH_CLIPBOARD_BYTES`].
    pub fn write_rtf(&mut self, rtf: impl Into<String>) -> Result<(), String> {
        use crate::platform::{
            RichClipboardKind, rtf_to_plain_text, validate_rich_clipboard_payload, write_native_rtf,
        };
        let rtf = rtf.into();
        validate_rich_clipboard_payload(RichClipboardKind::Rtf, &rtf)?;
        let fallback = rtf_to_plain_text(&rtf);
        write_native_rtf(&rtf, Some(&fallback))
    }

    /// Reads clipboard image data if available. Non-image clipboard contents return `Ok(None)`.
    pub fn read_image(&mut self) -> Result<Option<ClipboardImage>, String> {
        #[cfg(all(
            feature = "clipboard",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        ))]
        {
            self.inner
                .get_image()
                .map(|img| {
                    Some(ClipboardImage {
                        width: img.width,
                        height: img.height,
                        rgba: img.bytes.into_owned(),
                    })
                })
                .or_else(|error| match error {
                    arboard::Error::ContentNotAvailable => Ok(None),
                    other => Err(other.to_string()),
                })
        }
        #[cfg(target_os = "ios")]
        {
            // The pasteboard carries encoded images; read PNG data and
            // decode to RGBA with the shared image codec.
            use objc2_foundation::{MainThreadMarker, NSString};
            use objc2_ui_kit::UIPasteboard;
            let Some(_mtm) = MainThreadMarker::new() else {
                return Err("iOS clipboard image reads must run on the main thread".to_owned());
            };
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let png_type = NSString::from_str("public.png");
            let Some(data) = (unsafe { pasteboard.dataForPasteboardType(&png_type) }) else {
                return Ok(None);
            };
            validate_clipboard_byte_len(
                "image",
                data.length() as usize,
                MAX_CLIPBOARD_IMAGE_BYTES,
            )?;
            let bytes = data.bytes().to_vec();
            Ok(Some(decode_clipboard_png(&bytes)?))
        }
        #[cfg(not(any(
            all(
                feature = "clipboard",
                any(target_os = "macos", target_os = "windows", target_os = "linux")
            ),
            target_os = "ios"
        )))]
        {
            Err("system clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Replaces the system clipboard image with RGBA pixel data.
    pub fn write_image(&mut self, image: ClipboardImage) -> Result<(), String> {
        validate_clipboard_image(&image)?;
        #[cfg(all(
            feature = "clipboard",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        ))]
        {
            let img_data = arboard::ImageData {
                width: image.width,
                height: image.height,
                bytes: std::borrow::Cow::Owned(image.rgba),
            };
            self.inner
                .set_image(img_data)
                .map_err(|error| error.to_string())
        }
        #[cfg(target_os = "ios")]
        {
            // The pasteboard accepts encoded data; encode RGBA to PNG and
            // hand it over under the public.png UTI.
            use objc2_foundation::{MainThreadMarker, NSData, NSString};
            use objc2_ui_kit::UIPasteboard;
            let Some(_mtm) = MainThreadMarker::new() else {
                return Err("iOS clipboard image writes must run on the main thread".to_owned());
            };
            let frame =
                image::RgbaImage::from_raw(image.width as u32, image.height as u32, image.rgba)
                    .ok_or("clipboard image dimensions do not match the pixel data")?;
            let mut png = Vec::new();
            image::DynamicImage::from(frame)
                .write_with_encoder(image::codecs::png::PngEncoder::new(std::io::Cursor::new(
                    &mut png,
                )))
                .map_err(|error| format!("clipboard image encode failed: {error}"))?;
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let data = NSData::from_vec(png);
            unsafe {
                pasteboard.setData_forPasteboardType(&data, &NSString::from_str("public.png"))
            };
            Ok(())
        }
        #[cfg(not(any(
            all(
                feature = "clipboard",
                any(target_os = "macos", target_os = "windows", target_os = "linux")
            ),
            target_os = "ios"
        )))]
        {
            let _ = image;
            Err("system clipboard is unavailable on this platform".to_owned())
        }
    }
}

const MAX_CLIPBOARD_HTML_BYTES: usize = crate::platform::MAX_RICH_CLIPBOARD_BYTES;
const MAX_CLIPBOARD_IMAGE_BYTES: usize = crate::image::MAX_SOURCE_BYTES;
const MAX_CLIPBOARD_TEXT_BYTES: usize = crate::cap_policy::MAX_PASTE_BYTES;

fn validate_clipboard_byte_len(kind: &str, len: usize, max: usize) -> Result<(), String> {
    if len > max {
        return Err(format!(
            "clipboard {kind} is {len} bytes, exceeding the {max} byte limit"
        ));
    }
    Ok(())
}

#[cfg(any(target_os = "ios", test))]
fn decode_clipboard_png(bytes: &[u8]) -> Result<ClipboardImage, String> {
    use crate::image::{MAX_DIMENSION, MAX_PIXELS};
    let (width, height) =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png)
            .into_dimensions()
            .map_err(|error| format!("clipboard image decode failed: {error}"))?;
    crate::image::validate_dimensions(width, height)
        .map_err(|error| format!("clipboard image rejected: {error}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_PIXELS.saturating_mul(8));
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|error| format!("clipboard image decode failed: {error}"))?
        .to_rgba8();
    crate::image::validate_dimensions(decoded.width(), decoded.height())
        .map_err(|error| format!("clipboard image rejected: {error}"))?;
    Ok(ClipboardImage {
        width: decoded.width() as usize,
        height: decoded.height() as usize,
        rgba: decoded.into_raw(),
    })
}

/// Checks that `image` carries exactly `width * height * 4` RGBA bytes.
fn validate_clipboard_image(image: &ClipboardImage) -> Result<(), String> {
    if image.width == 0 || image.height == 0 {
        return Err("clipboard image dimensions must be non-zero".to_owned());
    }
    let expected = image
        .width
        .checked_mul(image.height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "clipboard image dimensions overflow".to_owned())?;
    if image.rgba.len() != expected {
        return Err(format!(
            "clipboard image has {} RGBA bytes, expected {expected} for {}x{}",
            image.rgba.len(),
            image.width,
            image.height
        ));
    }
    Ok(())
}

/// An unpremultiplied 8-bit RGBA image transferred via the system clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardImage {
    /// Width of the image in pixels.
    pub width: usize,
    /// Height of the image in pixels.
    pub height: usize,
    /// Unpremultiplied RGBA8 pixel bytes, 4 bytes per pixel.
    pub rgba: Vec<u8>,
}

impl ClipboardImage {
    /// Creates a new clipboard image container.
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba,
        }
    }
}

/// Rejects Android clipboard JNI calls from threads without a prepared `Looper`.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn require_android_clipboard_looper(has_looper: bool) -> Result<(), String> {
    if has_looper {
        Ok(())
    } else {
        Err("Android clipboard access requires a thread with a Looper; call Clipboard methods from the Android main thread".to_string())
    }
}

#[cfg(target_os = "android")]
mod android_jni {
    use jni::objects::{JObject, JString, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    fn with_clipboard_manager<T>(
        f: impl FnOnce(&mut Env<'_>, &JObject<'_>, &JObject<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let app = crate::platform::android::android_app()
            .ok_or_else(|| "AndroidApp is not registered".to_owned())?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return Err("Android JVM or activity pointer is null".to_owned());
        }
        // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        struct JniErr(String);
        impl From<jni::errors::Error> for JniErr {
            fn from(error: jni::errors::Error) -> Self {
                Self(error.to_string())
            }
        }
        vm.attach_current_thread(|env| -> Result<T, JniErr> {
            let result = (|| -> Result<T, JniErr> {
                // `activity_as_ptr()` is a global ref owned by `AndroidApp`; wrap in
                // `ManuallyDrop` so JNI local-ref Drop never calls `DeleteLocalRef` on it.
                // SAFETY: the activity JNI pointer comes from the live AndroidApp handle and is borrowed without taking ownership.
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                let current_looper = env
                    .call_static_method(
                        jni_str!("android/os/Looper"),
                        jni_str!("myLooper"),
                        jni_sig!("()Landroid/os/Looper;"),
                        &[],
                    )?
                    .l()?;
                super::require_android_clipboard_looper(!current_looper.is_null())
                    .map_err(JniErr)?;
                let service_name = env.new_string("clipboard")?;
                let manager = env
                    .call_method(
                        &*activity,
                        jni_str!("getSystemService"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                        &[JValue::Object(&service_name)],
                    )?
                    .l()?;
                if manager.is_null() {
                    return Err(JniErr(
                        "Android ClipboardManager service is unavailable".to_owned(),
                    ));
                }
                f(env, &manager, &activity).map_err(JniErr)
            })();
            if result.is_err() {
                // Leave no pending Java exception on the attached event-loop thread.
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        })
        .map_err(|error| error.0)
    }

    fn primary_clip_item<'local>(
        env: &mut Env<'local>,
        manager: &JObject<'_>,
    ) -> Result<Option<JObject<'local>>, String> {
        let has_clip = env
            .call_method(manager, jni_str!("hasPrimaryClip"), jni_sig!("()Z"), &[])
            .map_err(|error| error.to_string())?
            .z()
            .map_err(|error| error.to_string())?;
        if !has_clip {
            return Ok(None);
        }
        let clip = env
            .call_method(
                manager,
                jni_str!("getPrimaryClip"),
                jni_sig!("()Landroid/content/ClipData;"),
                &[],
            )
            .map_err(|error| error.to_string())?
            .l()
            .map_err(|error| error.to_string())?;
        if clip.is_null() {
            return Ok(None);
        }
        let count = env
            .call_method(&clip, jni_str!("getItemCount"), jni_sig!("()I"), &[])
            .map_err(|error| error.to_string())?
            .i()
            .map_err(|error| error.to_string())?;
        if count <= 0 {
            return Ok(None);
        }
        let item = env
            .call_method(
                &clip,
                jni_str!("getItemAt"),
                jni_sig!("(I)Landroid/content/ClipData$Item;"),
                &[JValue::Int(0)],
            )
            .map_err(|error| error.to_string())?
            .l()
            .map_err(|error| error.to_string())?;
        if item.is_null() {
            Ok(None)
        } else {
            Ok(Some(item))
        }
    }

    pub(super) fn read_text() -> Result<Option<String>, String> {
        with_clipboard_manager(|env, manager, activity| {
            let Some(item) = primary_clip_item(env, manager)? else {
                return Ok(None);
            };
            let mut text_cs = env
                .call_method(
                    &item,
                    jni_str!("getText"),
                    jni_sig!("()Ljava/lang/CharSequence;"),
                    &[],
                )
                .map_err(|error| error.to_string())?
                .l()
                .map_err(|error| error.to_string())?;
            if text_cs.is_null() {
                text_cs = env
                    .call_method(
                        &item,
                        jni_str!("coerceToText"),
                        jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"),
                        &[JValue::Object(activity)],
                    )
                    .map_err(|error| error.to_string())?
                    .l()
                    .map_err(|error| error.to_string())?;
            }
            if text_cs.is_null() {
                return Ok(None);
            }
            let text_obj = env
                .call_method(
                    &text_cs,
                    jni_str!("toString"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )
                .map_err(|error| error.to_string())?
                .l()
                .map_err(|error| error.to_string())?;
            if text_obj.is_null() {
                return Ok(None);
            }
            let jstr = env
                .cast_local::<JString>(text_obj)
                .map_err(|error| error.to_string())?;
            let text = jstr.try_to_string(env).map_err(|error| error.to_string())?;
            super::validate_clipboard_byte_len(
                "text",
                text.len(),
                super::MAX_CLIPBOARD_TEXT_BYTES,
            )?;
            Ok(Some(text))
        })
    }

    pub(super) fn write_text(text: &str) -> Result<(), String> {
        with_clipboard_manager(|env, manager, _activity| {
            let label = env
                .new_string("ame-ui")
                .map_err(|error| error.to_string())?;
            let jtext = env.new_string(text).map_err(|error| error.to_string())?;
            let clip = env
                .call_static_method(
                    jni_str!("android/content/ClipData"),
                    jni_str!("newPlainText"),
                    jni_sig!(
                        "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"
                    ),
                    &[JValue::Object(&label), JValue::Object(&jtext)],
                )
                .map_err(|error| error.to_string())?
                .l()
                .map_err(|error| error.to_string())?;
            env.call_method(
                manager,
                jni_str!("setPrimaryClip"),
                jni_sig!("(Landroid/content/ClipData;)V"),
                &[JValue::Object(&clip)],
            )
            .map_err(|error| error.to_string())?;
            Ok(())
        })
    }

    pub(super) fn read_html() -> Result<Option<String>, String> {
        with_clipboard_manager(|env, manager, _activity| {
            let Some(item) = primary_clip_item(env, manager)? else {
                return Ok(None);
            };
            let html_obj = env
                .call_method(
                    &item,
                    jni_str!("getHtmlText"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )
                .map_err(|error| error.to_string())?
                .l()
                .map_err(|error| error.to_string())?;
            if html_obj.is_null() {
                return Ok(None);
            }
            let jstr = env
                .cast_local::<JString>(html_obj)
                .map_err(|error| error.to_string())?;
            let html = jstr.try_to_string(env).map_err(|error| error.to_string())?;
            super::validate_clipboard_byte_len(
                "HTML",
                html.len(),
                super::MAX_CLIPBOARD_HTML_BYTES,
            )?;
            Ok(Some(html))
        })
    }

    pub(super) fn write_html(html: &str, plain: &str) -> Result<(), String> {
        with_clipboard_manager(|env, manager, _activity| {
            let label = env
                .new_string("ame-ui")
                .map_err(|error| error.to_string())?;
            let jplain = env.new_string(plain).map_err(|error| error.to_string())?;
            let jhtml = env.new_string(html).map_err(|error| error.to_string())?;
            let clip = env
                .call_static_method(
                    jni_str!("android/content/ClipData"),
                    jni_str!("newHtmlText"),
                    jni_sig!(
                        "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/String;)Landroid/content/ClipData;"
                    ),
                    &[
                        JValue::Object(&label),
                        JValue::Object(&jplain),
                        JValue::Object(&jhtml),
                    ],
                )
                .map_err(|error| error.to_string())?
                .l()
                .map_err(|error| error.to_string())?;
            env.call_method(
                manager,
                jni_str!("setPrimaryClip"),
                jni_sig!("(Landroid/content/ClipData;)V"),
                &[JValue::Object(&clip)],
            )
            .map_err(|error| error.to_string())?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_clipboard_requires_a_prepared_looper() {
        assert!(require_android_clipboard_looper(true).is_ok());
        let error = require_android_clipboard_looper(false).unwrap_err();
        assert!(error.contains("Looper"));
        assert!(error.contains("Android main thread"));
    }

    #[test]
    fn clipboard_image_dimensions_and_bytes_must_agree() {
        assert!(validate_clipboard_image(&ClipboardImage::new(2, 2, vec![0; 16])).is_ok());
        assert!(validate_clipboard_image(&ClipboardImage::new(2, 2, vec![0; 15])).is_err());
        assert!(validate_clipboard_image(&ClipboardImage::new(0, 0, Vec::new())).is_err());
        assert!(validate_clipboard_image(&ClipboardImage::new(usize::MAX, 2, vec![0; 8])).is_err());
    }

    #[test]
    fn clipboard_byte_caps_reject_oversized_payloads() {
        assert!(
            validate_clipboard_byte_len("HTML", MAX_CLIPBOARD_HTML_BYTES, MAX_CLIPBOARD_HTML_BYTES)
                .is_ok()
        );
        assert!(
            validate_clipboard_byte_len(
                "HTML",
                MAX_CLIPBOARD_HTML_BYTES + 1,
                MAX_CLIPBOARD_HTML_BYTES
            )
            .is_err()
        );
        assert!(
            validate_clipboard_byte_len(
                "image",
                MAX_CLIPBOARD_IMAGE_BYTES,
                MAX_CLIPBOARD_IMAGE_BYTES
            )
            .is_ok()
        );
        assert!(
            validate_clipboard_byte_len(
                "image",
                MAX_CLIPBOARD_IMAGE_BYTES + 1,
                MAX_CLIPBOARD_IMAGE_BYTES
            )
            .is_err()
        );
    }

    #[test]
    fn clipboard_png_decode_bounds_dimensions_and_returns_rgba() {
        let mut png = Vec::new();
        let frame = image::RgbaImage::from_raw(2, 2, vec![255; 16]).expect("2x2 frame");
        image::DynamicImage::from(frame)
            .write_with_encoder(image::codecs::png::PngEncoder::new(std::io::Cursor::new(
                &mut png,
            )))
            .expect("encode png");
        let decoded = decode_clipboard_png(&png).expect("decode clipboard png");
        assert_eq!((decoded.width, decoded.height), (2, 2));
        assert_eq!(decoded.rgba, vec![255; 16]);

        let oversized = png_header(crate::image::MAX_DIMENSION + 1, 1);
        assert!(decode_clipboard_png(&oversized).is_err());
        let empty = png_header(0, 1);
        assert!(decode_clipboard_png(&empty).is_err());
    }

    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let mut chunk = Vec::new();
        chunk.extend_from_slice(b"IHDR");
        chunk.extend_from_slice(&width.to_be_bytes());
        chunk.extend_from_slice(&height.to_be_bytes());
        chunk.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(&chunk);
        bytes.extend_from_slice(&crc32(&chunk).to_be_bytes());
        bytes
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
}
