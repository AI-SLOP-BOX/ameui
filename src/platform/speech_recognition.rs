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

impl SpeechEvent {
    /// Returns `true` when the event holds a finalized transcript.
    #[must_use]
    pub const fn is_final(&self) -> bool {
        matches!(self, Self::FinalTranscript(_))
    }

    /// Returns `true` when the event represents a recognition error.
    #[must_use]
    pub const fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }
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

impl SpeechError {
    /// Returns `true` when speech recognition is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when microphone or speech permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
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
        assert!(backend.start(Some("ja-JP")).unwrap_err().is_unsupported());
        assert!(SpeechError::PermissionDenied.is_permission_denied());
        assert!(SpeechEvent::FinalTranscript("ok".into()).is_final());
        assert!(SpeechEvent::Error("boom".into()).is_error());
        assert_eq!(backend.stop(), Err(SpeechError::Unsupported));
        assert_eq!(backend.poll_event(), None);
    }
}
