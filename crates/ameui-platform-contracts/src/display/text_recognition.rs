//! Opt-in on-device OCR contract (`Vision` / `ML Kit Text Recognition`) (#2631).
//!
//! Hosts register a Swift (`VNRecognizeTextRequest`) or Kotlin (ML Kit
//! on-device text recognizer) adapter once at startup; [`NativeTextRecognitionBackend`]
//! forwards to it and returns [`TextRecognitionError::Unsupported`] when no
//! adapter is registered.

use std::path::Path;

/// Normalized bounding box (`0.0..=1.0`) relative to the source image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextBoundingBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl TextBoundingBox {
    /// Returns `true` when every edge is finite and non-negative.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
            && self.x + self.width <= 1.0001
            && self.y + self.height <= 1.0001
    }
}

/// A single recognized text line.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRecognitionLine {
    pub text: String,
    pub confidence: Option<f32>,
    pub bounding_box: Option<TextBoundingBox>,
}

/// A recognized text block grouping one or more lines.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRecognitionBlock {
    pub text: String,
    pub lines: Vec<TextRecognitionLine>,
    pub bounding_box: Option<TextBoundingBox>,
}

/// Result of an OCR pass including the language hints that produced it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TextRecognitionResult {
    pub blocks: Vec<TextRecognitionBlock>,
    pub language_hints: Vec<String>,
}

impl TextRecognitionResult {
    /// Returns `true` when no text was recognized.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(|b| b.text.trim().is_empty())
    }

    /// Concatenates recognized block text, separated by newlines.
    #[must_use]
    pub fn full_text(&self) -> String {
        self.blocks
            .iter()
            .map(|b| b.text.as_str())
            .filter(|t| !t.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Errors reported by an OCR backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextRecognitionError {
    /// On-device OCR is unavailable on this platform.
    Unsupported,
    /// The input image was empty or could not be decoded.
    InvalidImage(String),
    /// The requested language hints are not supported by the on-device model.
    LanguageNotSupported(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl TextRecognitionError {
    /// Returns `true` when OCR is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for on-device optical character recognition.
pub trait TextRecognitionBackend: Send + Sync {
    /// Recognizes text in raw encoded image bytes (PNG/JPEG/HEIC).
    fn recognize_bytes(
        &self,
        image: &[u8],
        language_hints: &[String],
    ) -> Result<TextRecognitionResult, TextRecognitionError>;

    /// Recognizes text from an image file path.
    fn recognize_path(
        &self,
        path: &Path,
        _language_hints: &[String],
    ) -> Result<TextRecognitionResult, TextRecognitionError> {
        if path.as_os_str().is_empty() {
            return Err(TextRecognitionError::InvalidImage(
                "empty image path".to_string(),
            ));
        }
        Err(TextRecognitionError::Unsupported)
    }
}

type HostTextRecognitionBackend = std::sync::Arc<dyn TextRecognitionBackend>;

static HOST_TEXT_RECOGNITION_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostTextRecognitionBackend>>,
> = std::sync::OnceLock::new();

fn host_text_recognition_slot() -> &'static std::sync::Mutex<Option<HostTextRecognitionBackend>> {
    HOST_TEXT_RECOGNITION_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_text_recognition_backend() -> Option<HostTextRecognitionBackend> {
    let slot = host_text_recognition_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host OCR backend (iOS Vision / Android ML Kit).
/// Registering `None` clears the adapter and restores the `Unsupported` fallback.
pub fn register_host_text_recognition_backend(
    backend: Option<std::sync::Arc<dyn TextRecognitionBackend>>,
) {
    if let Ok(mut slot) = host_text_recognition_slot().lock() {
        *slot = backend;
    }
}

/// Native OCR backend forwarding to the registered host adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeTextRecognitionBackend;

impl TextRecognitionBackend for NativeTextRecognitionBackend {
    fn recognize_bytes(
        &self,
        image: &[u8],
        language_hints: &[String],
    ) -> Result<TextRecognitionResult, TextRecognitionError> {
        host_text_recognition_backend().map_or(Err(TextRecognitionError::Unsupported), |b| {
            b.recognize_bytes(image, language_hints)
        })
    }

    fn recognize_path(
        &self,
        path: &Path,
        language_hints: &[String],
    ) -> Result<TextRecognitionResult, TextRecognitionError> {
        host_text_recognition_backend().map_or(Err(TextRecognitionError::Unsupported), |b| {
            b.recognize_path(path, language_hints)
        })
    }
}

/// Default no-op OCR backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTextRecognitionBackend;

impl TextRecognitionBackend for NoopTextRecognitionBackend {
    fn recognize_bytes(
        &self,
        _image: &[u8],
        _language_hints: &[String],
    ) -> Result<TextRecognitionResult, TextRecognitionError> {
        Err(TextRecognitionError::Unsupported)
    }

    fn recognize_path(
        &self,
        _path: &Path,
        _language_hints: &[String],
    ) -> Result<TextRecognitionResult, TextRecognitionError> {
        Err(TextRecognitionError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_ocr_returns_unsupported() {
        let ocr = NoopTextRecognitionBackend;
        let err = ocr
            .recognize_bytes(b"png", &["ja".to_string()])
            .unwrap_err();
        assert!(err.is_unsupported());
        assert_eq!(
            ocr.recognize_path(Path::new("a.png"), &[]),
            Err(TextRecognitionError::Unsupported)
        );
    }

    #[test]
    fn result_helpers_and_validation() {
        let result = TextRecognitionResult {
            blocks: vec![
                TextRecognitionBlock {
                    text: "Hello".to_string(),
                    lines: vec![TextRecognitionLine {
                        text: "Hello".to_string(),
                        confidence: Some(0.9),
                        bounding_box: Some(TextBoundingBox {
                            x: 0.1,
                            y: 0.2,
                            width: 0.5,
                            height: 0.1,
                        }),
                    }],
                    bounding_box: None,
                },
                TextRecognitionBlock {
                    text: "  ".to_string(),
                    lines: vec![],
                    bounding_box: None,
                },
            ],
            language_hints: vec!["en".to_string()],
        };
        assert!(!result.is_empty());
        assert_eq!(result.full_text(), "Hello");
        assert!(TextRecognitionResult::default().is_empty());
    }

    #[test]
    fn bounding_box_bounds_checked() {
        assert!(
            TextBoundingBox {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0
            }
            .is_valid()
        );
        assert!(
            !TextBoundingBox {
                x: 0.8,
                y: 0.0,
                width: 0.5,
                height: 0.1
            }
            .is_valid()
        );
        assert!(
            !TextBoundingBox {
                x: f32::NAN,
                y: 0.0,
                width: 0.1,
                height: 0.1
            }
            .is_valid()
        );
    }

    #[test]
    fn host_backend_roundtrip() {
        struct Fake;
        impl TextRecognitionBackend for Fake {
            fn recognize_bytes(
                &self,
                _image: &[u8],
                hints: &[String],
            ) -> Result<TextRecognitionResult, TextRecognitionError> {
                Ok(TextRecognitionResult {
                    blocks: vec![TextRecognitionBlock {
                        text: "ok".to_string(),
                        lines: vec![],
                        bounding_box: None,
                    }],
                    language_hints: hints.to_vec(),
                })
            }
        }
        register_host_text_recognition_backend(Some(std::sync::Arc::new(Fake)));
        let native = NativeTextRecognitionBackend;
        let res = native.recognize_bytes(b"x", &["ja".to_string()]).unwrap();
        assert_eq!(res.full_text(), "ok");
        assert_eq!(res.language_hints, vec!["ja".to_string()]);
        register_host_text_recognition_backend(None);
        assert!(native.recognize_bytes(b"x", &[]).is_err());
    }
}
