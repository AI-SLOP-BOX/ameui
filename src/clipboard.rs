//! Small, platform-backed text clipboard API for Ame host applications.

/// Accesses the operating system text clipboard.
///
/// Create this on the UI thread or in the host's event handler. Image and
/// arbitrary MIME payloads are intentionally left to host-specific APIs.
pub struct Clipboard {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    inner: arboard::Clipboard,
}

impl Clipboard {
    /// Opens the system clipboard, returning an error when the platform has no
    /// clipboard service available to this process.
    pub fn new() -> Result<Self, String> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            return arboard::Clipboard::new()
                .map(|inner| Self { inner })
                .map_err(|error| error.to_string());
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Err("system text clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Reads clipboard text. Non-text clipboard contents return `Ok(None)`.
    pub fn read_text(&mut self) -> Result<Option<String>, String> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            return self
                .inner
                .get_text()
                .map(Some)
                .or_else(|error| match error {
                    arboard::Error::ContentNotAvailable => Ok(None),
                    other => Err(other.to_string()),
                });
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Err("system text clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Replaces the system clipboard text.
    pub fn write_text(&mut self, text: impl Into<String>) -> Result<(), String> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            return self
                .inner
                .set_text(text.into())
                .map_err(|error| error.to_string());
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = text;
            Err("system text clipboard is unavailable on this platform".to_owned())
        }
    }

    /// Reads clipboard image data if available. Non-image clipboard contents return `Ok(None)`.
    pub fn read_image(&mut self) -> Result<Option<ClipboardImage>, String> {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            return self
                .inner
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
                });
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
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
            return self
                .inner
                .set_image(img_data)
                .map_err(|error| error.to_string());
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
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
