//! Microphone recording and audio playback primitives (#1422).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioSessionState {
    #[default]
    Idle,
    Recording,
    Playing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    Unsupported,
    PermissionDenied,
    Io(String),
}

pub trait AudioMediaBackend: Send + Sync {
    fn start_recording(&self, path: &str) -> Result<AudioSessionState, AudioError>;
    fn stop_recording(&self) -> Result<AudioSessionState, AudioError>;
    fn play_file(&self, path: &str) -> Result<AudioSessionState, AudioError>;
}

#[derive(Debug, Default)]
pub struct NoopAudioMediaBackend;

impl AudioMediaBackend for NoopAudioMediaBackend {
    fn start_recording(&self, _path: &str) -> Result<AudioSessionState, AudioError> {
        Err(AudioError::Unsupported)
    }

    fn stop_recording(&self) -> Result<AudioSessionState, AudioError> {
        Err(AudioError::Unsupported)
    }

    fn play_file(&self, _path: &str) -> Result<AudioSessionState, AudioError> {
        Err(AudioError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_audio_media_backend_and_defaults() {
        let b = NoopAudioMediaBackend;
        assert_eq!(AudioSessionState::default(), AudioSessionState::Idle);
        assert_eq!(
            b.start_recording("/tmp/note.m4a"),
            Err(AudioError::Unsupported)
        );
        assert_eq!(b.stop_recording(), Err(AudioError::Unsupported));
        assert_eq!(b.play_file("/tmp/note.m4a"), Err(AudioError::Unsupported));
    }
}
