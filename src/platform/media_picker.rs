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
    if request.source == MediaPickerSource::Camera && request.multiple {
        return Err("camera source does not support multiple capture".to_string());
    }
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
        let ok = MediaPickerRequest {
            source: MediaPickerSource::Photos,
            multiple: true,
            mime_types: vec!["image/*".into()],
        };
        assert_eq!(pick_media_with(&ok, &StubPicker).unwrap().len(), 1);
    }
}
