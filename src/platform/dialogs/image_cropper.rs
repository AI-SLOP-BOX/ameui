//! Native image crop / rotate UI contract (`image_cropper`) (#2633).
//!
//! Hosts wire the iOS `UIImagePickerController`-based or Android
//! `uCrop`/`CropImageActivity` adapter; a cancelled crop returns `Ok(None)`.

use std::path::PathBuf;

/// Aspect ratio preset for the crop UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ImageCropAspectRatio {
    /// Free-form cropping.
    #[default]
    Free,
    Square,
    Ratio4x3,
    Ratio3x4,
    Ratio16x9,
    Ratio9x16,
}

impl ImageCropAspectRatio {
    /// Returns `(width, height)` for fixed presets, or `None` for free crop.
    #[must_use]
    pub const fn dimensions(self) -> Option<(u32, u32)> {
        match self {
            Self::Free => None,
            Self::Square => Some((1, 1)),
            Self::Ratio4x3 => Some((4, 3)),
            Self::Ratio3x4 => Some((3, 4)),
            Self::Ratio16x9 => Some((16, 9)),
            Self::Ratio9x16 => Some((9, 16)),
        }
    }

    /// Canonical identifier for host bridges.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Square => "square",
            Self::Ratio4x3 => "4:3",
            Self::Ratio3x4 => "3:4",
            Self::Ratio16x9 => "16:9",
            Self::Ratio9x16 => "9:16",
        }
    }
}

/// Crop mask shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ImageCropShape {
    #[default]
    Rectangle,
    Circle,
}

/// Options passed to the native crop UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageCropOptions {
    pub input_path: PathBuf,
    pub aspect_ratio: ImageCropAspectRatio,
    pub shape: ImageCropShape,
    pub max_output_width: Option<u32>,
    pub max_output_height: Option<u32>,
    /// JPEG/WebP compression quality `0..=100`.
    pub quality: u8,
}

impl ImageCropOptions {
    /// Creates default options for `input_path` (free crop, rectangle, 90%).
    #[must_use]
    pub fn new(input_path: impl Into<PathBuf>) -> Self {
        Self {
            input_path: input_path.into(),
            aspect_ratio: ImageCropAspectRatio::Free,
            shape: ImageCropShape::Rectangle,
            max_output_width: None,
            max_output_height: None,
            quality: 90,
        }
    }

    /// Validates option bounds before dispatching to the host.
    pub fn validate(&self) -> Result<(), ImageCropperError> {
        if self.input_path.as_os_str().is_empty() {
            return Err(ImageCropperError::InvalidOptions(
                "input_path must not be empty".to_string(),
            ));
        }
        if self.quality > 100 {
            return Err(ImageCropperError::InvalidOptions(
                "quality must be in 0..=100".to_string(),
            ));
        }
        if self.max_output_width == Some(0) || self.max_output_height == Some(0) {
            return Err(ImageCropperError::InvalidOptions(
                "max output dimensions must be greater than zero".to_string(),
            ));
        }
        Ok(())
    }
}

/// Result of a completed crop operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CroppedImage {
    pub output_path: PathBuf,
    pub width: u32,
    pub height: u32,
}

/// Errors reported by an image cropper backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageCropperError {
    /// Native crop UI is unavailable on this platform.
    Unsupported,
    /// Options failed validation.
    InvalidOptions(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl ImageCropperError {
    /// Returns `true` when the cropper is unsupported.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for the native image crop / rotate UI.
///
/// Returns `Ok(None)` when the user cancels the crop UI.
pub trait ImageCropperBackend: Send + Sync {
    fn crop(&self, options: &ImageCropOptions) -> Result<Option<CroppedImage>, ImageCropperError>;
}

type HostImageCropperBackend = std::sync::Arc<dyn ImageCropperBackend>;

static HOST_IMAGE_CROPPER_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostImageCropperBackend>>,
> = std::sync::OnceLock::new();

fn host_image_cropper_slot() -> &'static std::sync::Mutex<Option<HostImageCropperBackend>> {
    HOST_IMAGE_CROPPER_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_image_cropper_backend() -> Option<HostImageCropperBackend> {
    let slot = host_image_cropper_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host image cropper backend.
pub fn register_host_image_cropper_backend(
    backend: Option<std::sync::Arc<dyn ImageCropperBackend>>,
) {
    if let Ok(mut slot) = host_image_cropper_slot().lock() {
        *slot = backend;
    }
}

/// Native image cropper backend forwarding to the registered host adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeImageCropperBackend;

impl ImageCropperBackend for NativeImageCropperBackend {
    fn crop(&self, options: &ImageCropOptions) -> Result<Option<CroppedImage>, ImageCropperError> {
        options.validate()?;
        host_image_cropper_backend()
            .map_or(Err(ImageCropperError::Unsupported), |b| b.crop(options))
    }
}

/// Default no-op image cropper backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopImageCropperBackend;

impl ImageCropperBackend for NoopImageCropperBackend {
    fn crop(&self, options: &ImageCropOptions) -> Result<Option<CroppedImage>, ImageCropperError> {
        options.validate()?;
        Err(ImageCropperError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_options() {
        let mut options = ImageCropOptions::new("/tmp/in.png");
        assert!(options.validate().is_ok());
        options.quality = 101;
        assert!(matches!(
            options.validate(),
            Err(ImageCropperError::InvalidOptions(_))
        ));
        options.quality = 80;
        options.max_output_width = Some(0);
        assert!(options.validate().is_err());
        let empty = ImageCropOptions::new("");
        assert!(empty.validate().is_err());
    }

    #[test]
    fn aspect_ratio_presets() {
        assert_eq!(ImageCropAspectRatio::Free.dimensions(), None);
        assert_eq!(ImageCropAspectRatio::Square.dimensions(), Some((1, 1)));
        assert_eq!(ImageCropAspectRatio::Ratio16x9.dimensions(), Some((16, 9)));
        assert_eq!(ImageCropAspectRatio::Ratio16x9.as_str(), "16:9");
    }

    #[test]
    fn noop_cropper_returns_unsupported() {
        let cropper = NoopImageCropperBackend;
        let err = cropper
            .crop(&ImageCropOptions::new("/tmp/in.png"))
            .unwrap_err();
        assert!(err.is_unsupported());
    }

    #[test]
    fn host_backend_can_signal_cancel() {
        struct Cancel;
        impl ImageCropperBackend for Cancel {
            fn crop(
                &self,
                _options: &ImageCropOptions,
            ) -> Result<Option<CroppedImage>, ImageCropperError> {
                Ok(None)
            }
        }
        register_host_image_cropper_backend(Some(std::sync::Arc::new(Cancel)));
        assert_eq!(
            NativeImageCropperBackend
                .crop(&ImageCropOptions::new("/tmp/a.jpg"))
                .unwrap(),
            None
        );
        register_host_image_cropper_backend(None);
    }
}
