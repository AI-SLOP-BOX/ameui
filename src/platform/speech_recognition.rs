//! Opt-in speech-to-text / dictation API hook.
//!
//! Models iOS/macOS `SFSpeechRecognizer`, Android `SpeechRecognizer`, and
//! Windows `Windows.Media.SpeechRecognition` streaming transcripts.

/// Streaming recognition event emitted by a speech recognizer backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpeechEvent {
    PartialTranscript(String),
    FinalTranscript(String),
    Error(String),
}

/// Errors reported by a speech recognition backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpeechError {
    /// Speech recognition is unavailable on the current platform.
    Unsupported,
    /// Microphone or speech-recognition permission was denied.
    PermissionDenied,
    /// Host backend returned an error description.
    Backend(String),
}

/// Host backend contract for streaming speech-to-text recognition.
pub trait SpeechRecognitionBackend {
    /// Starts listening for speech in the optional BCP-47 `locale`.
    fn start(&self, locale: Option<&str>) -> Result<(), SpeechError>;

    /// Stops an active recognition session.
    fn stop(&self) -> Result<(), SpeechError>;

    /// Polls the next queued recognition event, if any.
    fn poll_event(&self) -> Option<SpeechEvent>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSpeechRecognitionBackend;

impl SpeechRecognitionBackend for NoopSpeechRecognitionBackend {
    fn start(&self, _locale: Option<&str>) -> Result<(), SpeechError> {
        Err(SpeechError::Unsupported)
    }

    fn stop(&self) -> Result<(), SpeechError> {
        Err(SpeechError::Unsupported)
    }

    fn poll_event(&self) -> Option<SpeechEvent> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_speech_backend_returns_unsupported() {
        let backend = NoopSpeechRecognitionBackend;
        assert_eq!(backend.start(Some("ja-JP")), Err(SpeechError::Unsupported));
        assert_eq!(backend.stop(), Err(SpeechError::Unsupported));
        assert_eq!(backend.poll_event(), None);
    }
}
