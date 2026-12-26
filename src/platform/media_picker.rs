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

pub trait MediaPickerBackend {
    fn pick(&self, request: &MediaPickerRequest) -> Result<Vec<String>, String>;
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
    }
}
