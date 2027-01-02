//! Microphone audio recording contract (#2620).
//!
//! Maps to `AVAudioRecorder` on iOS/macOS, `MediaRecorder`/`AudioRecord` on
//! Android, and a host-provided recorder on desktop. Runtime permission checks
//! pair with [`crate::platform::permissions::Permission::Microphone`].

use std::path::PathBuf;

/// Supported recording container/codec formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AudioRecordingFormat {
    Aac,
    Wav,
    Opus,
}

impl AudioRecordingFormat {
    /// Preferred file extension for the format.
    #[must_use]
    pub const fn file_extension(self) -> &'static str {
        match self {
            Self::Aac => "m4a",
            Self::Wav => "wav",
            Self::Opus => "opus",
        }
    }
}

/// Recording parameters validated before reaching a backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioRecorderConfig {
    pub format: AudioRecordingFormat,
    pub sample_rate: u32,
    pub bit_rate: u32,
    pub channels: u8,
    /// Optional destination path; backends pick a temp file when `None`.
    pub output_path: Option<PathBuf>,
}

impl Default for AudioRecorderConfig {
    fn default() -> Self {
        Self {
            format: AudioRecordingFormat::Aac,
            sample_rate: 44_100,
            bit_rate: 128_000,
            channels: 1,
            output_path: None,
        }
    }
}

/// Errors returned by recorder backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioRecorderError {
    Unsupported,
    PermissionDenied,
    InvalidConfig(String),
    InvalidState(String),
    Backend(String),
}

impl std::fmt::Display for AudioRecorderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("audio recording is unsupported on this host"),
            Self::PermissionDenied => f.write_str("microphone permission was denied"),
            Self::InvalidConfig(reason) => write!(f, "invalid recorder config: {reason}"),
            Self::InvalidState(reason) => write!(f, "invalid recorder state: {reason}"),
            Self::Backend(reason) => write!(f, "audio recorder backend error: {reason}"),
        }
    }
}

impl std::error::Error for AudioRecorderError {}

/// Validates format constraints shared by every backend.
pub fn validate_audio_recorder_config(
    config: &AudioRecorderConfig,
) -> Result<(), AudioRecorderError> {
    if !(8_000..=192_000).contains(&config.sample_rate) {
        return Err(AudioRecorderError::InvalidConfig(
            "sample_rate must be between 8000 and 192000 Hz".to_string(),
        ));
    }
    if !(8_000..=512_000).contains(&config.bit_rate) {
        return Err(AudioRecorderError::InvalidConfig(
            "bit_rate must be between 8000 and 512000 bps".to_string(),
        ));
    }
    if !(1..=2).contains(&config.channels) {
        return Err(AudioRecorderError::InvalidConfig(
            "channels must be 1 (mono) or 2 (stereo)".to_string(),
        ));
    }
    if config.format == AudioRecordingFormat::Wav && config.bit_rate % 8 != 0 {
        return Err(AudioRecorderError::InvalidConfig(
            "WAV bit_rate must be byte-aligned".to_string(),
        ));
    }
    Ok(())
}

/// Recorder lifecycle state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AudioRecorderState {
    #[default]
    Idle,
    Recording,
    Paused,
}

/// Metadata for a completed recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioRecording {
    pub path: Option<PathBuf>,
    pub format: AudioRecordingFormat,
    pub duration_ms: u64,
    pub byte_len: u64,
}

/// Backend contract for microphone recording.
pub trait AudioRecorderBackend: Send + Sync {
    /// Starts recording with `config`.
    fn start(&self, config: &AudioRecorderConfig) -> Result<(), AudioRecorderError>;
    /// Pauses an active recording.
    fn pause(&self) -> Result<(), AudioRecorderError>;
    /// Resumes a paused recording.
    fn resume(&self) -> Result<(), AudioRecorderError>;
    /// Stops and finalizes the active recording.
    fn stop(&self) -> Result<AudioRecording, AudioRecorderError>;
    /// Cancels and discards the active recording.
    fn cancel(&self) -> Result<(), AudioRecorderError>;
    /// Returns the current state.
    fn state(&self) -> AudioRecorderState;
    /// Returns the current input amplitude in `0.0..=1.0` when recording.
    fn level(&self) -> Option<f32> {
        None
    }
}

/// Default no-op recorder.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAudioRecorderBackend;

impl AudioRecorderBackend for NoopAudioRecorderBackend {
    fn start(&self, config: &AudioRecorderConfig) -> Result<(), AudioRecorderError> {
        validate_audio_recorder_config(config)?;
        Err(AudioRecorderError::Unsupported)
    }

    fn pause(&self) -> Result<(), AudioRecorderError> {
        Err(AudioRecorderError::Unsupported)
    }

    fn resume(&self) -> Result<(), AudioRecorderError> {
        Err(AudioRecorderError::Unsupported)
    }

    fn stop(&self) -> Result<AudioRecording, AudioRecorderError> {
        Err(AudioRecorderError::Unsupported)
    }

    fn cancel(&self) -> Result<(), AudioRecorderError> {
        Err(AudioRecorderError::Unsupported)
    }

    fn state(&self) -> AudioRecorderState {
        AudioRecorderState::Idle
    }
}

/// Reference in-memory state machine implementing the contract; useful for
/// tests, previews, and host bridges that only need lifecycle bookkeeping.
#[derive(Debug, Default)]
pub struct MemoryAudioRecorderBackend {
    inner: std::sync::Mutex<MemoryRecorderInner>,
}

#[derive(Debug, Default)]
struct MemoryRecorderInner {
    state: AudioRecorderState,
    config: Option<AudioRecorderConfig>,
    recorded_bytes: u64,
    level: f32,
}

impl MemoryAudioRecorderBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends captured bytes while recording (host-bridge hook).
    pub fn push_level(&self, level: f32) {
        if let Ok(mut inner) = self.inner.lock() {
            if !level.is_finite() {
                return;
            }
            inner.level = level.clamp(0.0, 1.0);
            if inner.state == AudioRecorderState::Recording {
                inner.recorded_bytes += 1024;
            }
        }
    }
}

impl AudioRecorderBackend for MemoryAudioRecorderBackend {
    fn start(&self, config: &AudioRecorderConfig) -> Result<(), AudioRecorderError> {
        validate_audio_recorder_config(config)?;
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| AudioRecorderError::Backend("recorder lock poisoned".to_string()))?;
        if inner.state != AudioRecorderState::Idle {
            return Err(AudioRecorderError::InvalidState(
                "recorder is already active".to_string(),
            ));
        }
        inner.config = Some(config.clone());
        inner.recorded_bytes = 0;
        inner.state = AudioRecorderState::Recording;
        Ok(())
    }

    fn pause(&self) -> Result<(), AudioRecorderError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| AudioRecorderError::Backend("recorder lock poisoned".to_string()))?;
        if inner.state != AudioRecorderState::Recording {
            return Err(AudioRecorderError::InvalidState(
                "pause requires the Recording state".to_string(),
            ));
        }
        inner.state = AudioRecorderState::Paused;
        Ok(())
    }

    fn resume(&self) -> Result<(), AudioRecorderError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| AudioRecorderError::Backend("recorder lock poisoned".to_string()))?;
        if inner.state != AudioRecorderState::Paused {
            return Err(AudioRecorderError::InvalidState(
                "resume requires the Paused state".to_string(),
            ));
        }
        inner.state = AudioRecorderState::Recording;
        Ok(())
    }

    fn stop(&self) -> Result<AudioRecording, AudioRecorderError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| AudioRecorderError::Backend("recorder lock poisoned".to_string()))?;
        if inner.state == AudioRecorderState::Idle {
            return Err(AudioRecorderError::InvalidState(
                "stop requires an active recording".to_string(),
            ));
        }
        let config = inner.config.take().unwrap_or_default();
        let byte_len = inner.recorded_bytes;
        inner.state = AudioRecorderState::Idle;
        inner.recorded_bytes = 0;
        Ok(AudioRecording {
            path: config.output_path.clone(),
            format: config.format,
            duration_ms: 0,
            byte_len,
        })
    }

    fn cancel(&self) -> Result<(), AudioRecorderError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| AudioRecorderError::Backend("recorder lock poisoned".to_string()))?;
        if inner.state == AudioRecorderState::Idle {
            return Err(AudioRecorderError::InvalidState(
                "cancel requires an active recording".to_string(),
            ));
        }
        inner.state = AudioRecorderState::Idle;
        inner.config = None;
        inner.recorded_bytes = 0;
        Ok(())
    }

    fn state(&self) -> AudioRecorderState {
        self.inner
            .lock()
            .map(|i| i.state)
            .unwrap_or(AudioRecorderState::Idle)
    }

    fn level(&self) -> Option<f32> {
        let inner = self.inner.lock().ok()?;
        (inner.state == AudioRecorderState::Recording).then_some(inner.level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_config_ranges() {
        assert!(validate_audio_recorder_config(&AudioRecorderConfig::default()).is_ok());
        let mut config = AudioRecorderConfig::default();
        config.sample_rate = 0;
        assert!(validate_audio_recorder_config(&config).is_err());
        let mut config = AudioRecorderConfig::default();
        config.bit_rate = 1;
        assert!(validate_audio_recorder_config(&config).is_err());
        let mut config = AudioRecorderConfig::default();
        config.channels = 0;
        assert!(validate_audio_recorder_config(&config).is_err());
        let mut config = AudioRecorderConfig::default();
        config.format = AudioRecordingFormat::Opus;
        config.sample_rate = 48_000;
        assert!(validate_audio_recorder_config(&config).is_ok());
        assert_eq!(AudioRecordingFormat::Wav.file_extension(), "wav");
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopAudioRecorderBackend;
        assert_eq!(
            backend.start(&AudioRecorderConfig::default()),
            Err(AudioRecorderError::Unsupported)
        );
        assert_eq!(backend.state(), AudioRecorderState::Idle);
        assert_eq!(backend.level(), None);
    }

    #[test]
    fn memory_backend_state_machine() {
        let backend = MemoryAudioRecorderBackend::new();
        let config = AudioRecorderConfig {
            format: AudioRecordingFormat::Wav,
            output_path: Some(PathBuf::from("/tmp/clip.wav")),
            ..AudioRecorderConfig::default()
        };
        assert!(backend.pause().is_err());
        assert!(backend.stop().is_err());
        backend.start(&config).unwrap();
        assert!(backend.start(&config).is_err());
        backend.push_level(0.4);
        assert_eq!(backend.level(), Some(0.4));
        backend.pause().unwrap();
        assert_eq!(backend.level(), None);
        backend.resume().unwrap();
        let recording = backend.stop().unwrap();
        assert_eq!(recording.format, AudioRecordingFormat::Wav);
        assert_eq!(recording.byte_len, 1024);
        assert_eq!(recording.path, Some(PathBuf::from("/tmp/clip.wav")));
        assert_eq!(backend.state(), AudioRecorderState::Idle);

        backend.start(&AudioRecorderConfig::default()).unwrap();
        backend.cancel().unwrap();
        assert_eq!(backend.state(), AudioRecorderState::Idle);
        assert!(backend.cancel().is_err());
    }
}
