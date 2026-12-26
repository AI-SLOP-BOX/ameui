//! Optional OS text-to-speech contract (`AVSpeechSynthesizer` / `TextToSpeech` / `speechSynthesis`) (#887).

/// Playback options for a single text-to-speech utterance.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeechOptions {
    /// Optional BCP-47 voice language tag (e.g. `"ja-JP"`, `"en-US"`).
    pub language: Option<String>,
    /// Relative speech rate (`1.0` is normal speed).
    pub rate: f32,
    /// Relative pitch multiplier (`1.0` is default pitch).
    pub pitch: f32,
    /// Relative output volume in `0.0..=1.0`.
    pub volume: f32,
}

impl Default for SpeechOptions {
    fn default() -> Self {
        Self {
            language: None,
            rate: 1.0,
            pitch: 1.0,
            volume: 1.0,
        }
    }
}

impl SpeechOptions {
    /// Returns a copy with `volume`, `rate`, and `pitch` clamped to safe bounds.
    pub fn clamped(&self) -> Self {
        Self {
            language: self.language.clone(),
            rate: if self.rate.is_nan() {
                1.0
            } else {
                self.rate.clamp(0.1, 4.0)
            },
            pitch: if self.pitch.is_nan() {
                1.0
            } else {
                self.pitch.clamp(0.5, 2.0)
            },
            volume: if self.volume.is_nan() {
                1.0
            } else {
                self.volume.clamp(0.0, 1.0)
            },
        }
    }

    /// Sets the BCP-47 voice language tag, clearing it when blank.
    #[must_use]
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        let lang = language.into();
        self.language = if lang.trim().is_empty() {
            None
        } else {
            Some(lang)
        };
        self
    }

    /// Returns `true` when an explicit non-blank language tag is configured.
    #[must_use]
    pub fn has_language(&self) -> bool {
        self.language
            .as_deref()
            .is_some_and(|l| !l.trim().is_empty())
    }

    /// Returns `true` when the normalized volume is muted (`0.0`).
    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.clamped().volume <= 0.0
    }
}

/// Host backend contract for speaking text and stopping active speech output.
pub trait TextToSpeechBackend {
    /// Enqueues or starts speaking `text` using `options`.
    fn speak(&self, text: &str, options: &SpeechOptions) -> Result<(), String>;

    /// Stops any active or queued speech output.
    fn stop(&self) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTextToSpeechBackend;

impl TextToSpeechBackend for NoopTextToSpeechBackend {
    fn speak(&self, _text: &str, _options: &SpeechOptions) -> Result<(), String> {
        Err("text_to_speech is not connected on this platform".to_string())
    }

    fn stop(&self) -> Result<(), String> {
        Ok(())
    }
}

/// Speaks `text` via `backend` after normalizing `options`.
pub fn speak_with(
    text: &str,
    options: &SpeechOptions,
    backend: &dyn TextToSpeechBackend,
) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("speech text must not be empty".to_string());
    }
    backend.speak(text, &options.clamped())
}

/// Stops active speech via `backend`.
pub fn stop_speaking_with(backend: &dyn TextToSpeechBackend) -> Result<(), String> {
    backend.stop()
}

/// Speaks `text` using the default platform TTS backend.
pub fn speak(text: &str, options: &SpeechOptions) -> Result<(), String> {
    speak_with(text, options, &NoopTextToSpeechBackend)
}

/// Stops active speech using the default platform TTS backend.
pub fn stop_speaking() -> Result<(), String> {
    stop_speaking_with(&NoopTextToSpeechBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingTts(RefCell<Vec<(String, SpeechOptions)>>);

    impl TextToSpeechBackend for RecordingTts {
        fn speak(&self, text: &str, options: &SpeechOptions) -> Result<(), String> {
            self.0
                .borrow_mut()
                .push((text.to_string(), options.clone()));
            Ok(())
        }

        fn stop(&self) -> Result<(), String> {
            self.0.borrow_mut().clear();
            Ok(())
        }
    }

    #[test]
    fn validates_text_clamps_options_and_stops() {
        assert!(speak("hello", &SpeechOptions::default()).is_err());
        assert!(stop_speaking().is_ok());

        let backend = RecordingTts(RefCell::new(Vec::new()));
        assert!(speak_with("   ", &SpeechOptions::default(), &backend).is_err());

        let opts = SpeechOptions {
            language: Some("ja-JP".to_string()),
            rate: 9.0,
            pitch: 0.1,
            volume: 2.5,
        };
        speak_with("こんにちは", &opts, &backend).unwrap();
        let entries = backend.0.borrow();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].1.rate, 4.0);
        assert_eq!(entries[0].1.pitch, 0.5);
        assert_eq!(entries[0].1.volume, 1.0);
        drop(entries);

        stop_speaking_with(&backend).unwrap();
        assert!(backend.0.borrow().is_empty());
    }

    #[test]
    fn helpers_handle_language_mute_and_nan_options() {
        let opts = SpeechOptions::default().with_language("en-US");
        assert!(opts.has_language());
        assert!(!opts.is_muted());

        let blank = opts.with_language("  ");
        assert!(!blank.has_language());
        assert_eq!(blank.language, None);

        let muted = SpeechOptions {
            volume: -0.5,
            ..SpeechOptions::default()
        };
        assert!(muted.is_muted());

        let nan_opts = SpeechOptions {
            language: None,
            rate: f32::NAN,
            pitch: f32::NAN,
            volume: f32::NAN,
        }
        .clamped();
        assert_eq!(nan_opts.rate, 1.0);
        assert_eq!(nan_opts.pitch, 1.0);
        assert_eq!(nan_opts.volume, 1.0);
    }
}
