//! Small, platform-backed text clipboard API for Ame host applications.

/// Accesses the operating system text clipboard.
///
/// Create this on the UI thread or in the host's event handler. Image and
/// arbitrary MIME payloads are intentionally left to host-specific APIs.
pub struct Clipboard {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    inner: arboard::Clipboard,
    #[cfg(target_os = "ios")]
    _private: (),
}

impl Clipboard {
    /// Opens the system clipboard, returning an error when the platform has no
    /// clipboard service available to this process.
    pub fn new() -> Result<Self, String> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            arboard::Clipboard::new()
                .map(|inner| Self { inner })
                .map_err(|error| error.to_string())
        }
        #[cfg(target_os = "ios")]
        {
            Ok(Self { _private: () })
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "linux"
        )))]
        {
            Err("system text clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Reads clipboard text. Non-text clipboard contents return `Ok(None)`.
    pub fn read_text(&mut self) -> Result<Option<String>, String> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            self.inner
                .get_text()
                .map(Some)
                .or_else(|error| match error {
                    arboard::Error::ContentNotAvailable => Ok(None),
                    other => Err(other.to_string()),
                })
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_ui_kit::UIPasteboard;
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let Some(text) = (unsafe { pasteboard.string() }) else {
                return Ok(None);
            };
            Ok(Some(text.to_string()))
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "linux"
        )))]
        {
            Err("system text clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Replaces the system clipboard text.
    pub fn write_text(&mut self, text: impl Into<String>) -> Result<(), String> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            self.inner
                .set_text(text.into())
                .map_err(|error| error.to_string())
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::NSString;
            use objc2_ui_kit::UIPasteboard;
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let text = NSString::from_str(&text.into());
            unsafe { pasteboard.setString(Some(&text)) };
            Ok(())
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "linux"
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
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            match self.inner.get().html() {
                Ok(html) => Ok(Some(html)),
                Err(arboard::Error::ContentNotAvailable) => Ok(None),
                Err(error) => Err(error.to_string()),
            }
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::NSString;
            use objc2_ui_kit::UIPasteboard;
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let html_type = NSString::from_str("public.html");
            let Some(data) = (unsafe { pasteboard.dataForPasteboardType(&html_type) }) else {
                return Ok(None);
            };
            let html = String::from_utf8(data.bytes().to_vec())
                .map_err(|error| format!("clipboard HTML decode failed: {error}"))?;
            Ok(Some(html))
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "linux"
        )))]
        {
            Err("system HTML clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Places HTML on the system clipboard (with an empty alt-text fallback).
    pub fn write_html(&mut self, html: impl Into<String>) -> Result<(), String> {
        let html = html.into();
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            self.inner
                .set()
                .html(html, None)
                .map_err(|error| error.to_string())
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::{NSData, NSString};
            use objc2_ui_kit::UIPasteboard;
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let data = NSData::from_vec(html.into_bytes());
            unsafe {
                pasteboard.setData_forPasteboardType(&data, &NSString::from_str("public.html"))
            };
            Ok(())
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "linux"
        )))]
        {
            let _ = html;
            Err("system HTML clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Reads clipboard image data if available. Non-image clipboard contents return `Ok(None)`.
    pub fn read_image(&mut self) -> Result<Option<ClipboardImage>, String> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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
            use objc2_foundation::NSString;
            use objc2_ui_kit::UIPasteboard;
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let png_type = NSString::from_str("public.png");
            let Some(data) = (unsafe { pasteboard.dataForPasteboardType(&png_type) }) else {
                return Ok(None);
            };
            let bytes = data.bytes().to_vec();
            let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                .map_err(|error| format!("clipboard image decode failed: {error}"))?
                .to_rgba8();
            Ok(Some(ClipboardImage {
                width: decoded.width() as usize,
                height: decoded.height() as usize,
                rgba: decoded.into_raw().to_vec(),
            }))
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "linux"
        )))]
        {
            Err("system clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Replaces the system clipboard image with RGBA pixel data.
    pub fn write_image(&mut self, image: ClipboardImage) -> Result<(), String> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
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
            use objc2_foundation::{NSData, NSString};
            use objc2_ui_kit::UIPasteboard;
            let frame =
                image::RgbaImage::from_raw(image.width as u32, image.height as u32, image.rgba)
                    .ok_or("clipboard image dimensions do not match the pixel data")?;
            let mut png = Vec::new();
            image::DynamicImage::from(frame)
                .write_with_encoder(image::codecs::png::PngEncoder::new(std::io::Cursor::new(
                    &mut png,
                )))
                .map_err(|error| format!("clipboard image encode failed: {error}"))?;
            let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
            let data = NSData::from_vec(png);
            unsafe {
                pasteboard.setData_forPasteboardType(&data, &NSString::from_str("public.png"))
            };
            Ok(())
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "linux"
        )))]
        {
            let _ = image;
            Err("system clipboard is unavailable on this platform".to_owned())
        }
    }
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
