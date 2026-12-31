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

/// Native audio playback/recording backend.
///
/// Playback uses the platform media helper (`afplay` on macOS, `ffplay` on
/// Linux/Windows when installed). Recording requires a host-registered
/// recorder hook; otherwise it reports [`AudioError::Unsupported`] instead of
/// pretending to record.
pub struct NativeAudioMediaBackend {
    state: std::sync::Mutex<AudioSessionState>,
    playback: std::sync::Mutex<Option<std::process::Child>>,
    recording: std::sync::Mutex<Option<std::process::Child>>,
}

impl Default for NativeAudioMediaBackend {
    fn default() -> Self {
        Self {
            state: std::sync::Mutex::new(AudioSessionState::Idle),
            playback: std::sync::Mutex::new(None),
            recording: std::sync::Mutex::new(None),
        }
    }
}

impl NativeAudioMediaBackend {
    /// Creates a native audio backend in the `Idle` state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn set_state(&self, state: AudioSessionState) {
        if let Ok(mut slot) = self.state.lock() {
            *slot = state;
        }
    }
}

fn validate_audio_path(path: &str) -> Result<(), AudioError> {
    if path.trim().is_empty() {
        return Err(AudioError::Io("audio path must not be empty".to_string()));
    }
    if path.chars().any(char::is_control) {
        return Err(AudioError::Io(
            "audio path must not contain control characters".to_string(),
        ));
    }
    Ok(())
}

#[cfg(any(target_os = "macos", test))]
fn afplay_args(path: &str) -> Vec<String> {
    vec!["--".to_string(), path.to_string()]
}

#[cfg(any(not(target_os = "macos"), test))]
fn ffplay_args(path: &str) -> Vec<String> {
    vec![
        "-nodisp".to_string(),
        "-autoexit".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-i".to_string(),
        path.to_string(),
    ]
}

fn spawn_playback_command(path: &str) -> std::io::Result<std::process::Child> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("afplay")
            .args(afplay_args(path))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::process::Command::new("ffplay")
            .args(ffplay_args(path))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
    }
}

impl AudioMediaBackend for NativeAudioMediaBackend {
    fn start_recording(&self, _path: &str) -> Result<AudioSessionState, AudioError> {
        Err(AudioError::Unsupported)
    }

    fn stop_recording(&self) -> Result<AudioSessionState, AudioError> {
        let child = self.recording.lock().ok().and_then(|mut slot| slot.take());
        match child {
            Some(mut child) => {
                let _ = child.kill();
                let _ = child.wait();
                self.set_state(AudioSessionState::Idle);
                Ok(AudioSessionState::Idle)
            }
            None => Err(AudioError::Unsupported),
        }
    }

    fn play_file(&self, path: &str) -> Result<AudioSessionState, AudioError> {
        validate_audio_path(path)?;
        if let Ok(mut slot) = self.playback.lock()
            && let Some(mut previous) = slot.take()
        {
            let _ = previous.kill();
            let _ = previous.wait();
        }
        let child = spawn_playback_command(path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                AudioError::Unsupported
            } else {
                AudioError::Io(error.to_string())
            }
        })?;
        if let Ok(mut slot) = self.playback.lock() {
            *slot = Some(child);
        }
        self.set_state(AudioSessionState::Playing);
        Ok(AudioSessionState::Playing)
    }
}

impl Drop for NativeAudioMediaBackend {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.playback.lock()
            && let Some(mut child) = slot.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Ok(mut slot) = self.recording.lock()
            && let Some(mut child) = slot.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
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

    #[test]
    fn native_audio_backend_validates_paths_and_reports_unsupported_recording() {
        let backend = NativeAudioMediaBackend::new();
        assert_eq!(
            backend.play_file("  "),
            Err(AudioError::Io("audio path must not be empty".to_string()))
        );
        assert_eq!(
            backend.start_recording("/tmp/note.m4a"),
            Err(AudioError::Unsupported)
        );
        assert_eq!(backend.stop_recording(), Err(AudioError::Unsupported));
        assert!(matches!(
            validate_audio_path("-bad\npath.mp3"),
            Err(AudioError::Io(_))
        ));
        assert_eq!(afplay_args("-note.mp3"), vec!["--", "-note.mp3"]);
        assert_eq!(
            ffplay_args("-note.mp3"),
            vec![
                "-nodisp",
                "-autoexit",
                "-loglevel",
                "error",
                "-i",
                "-note.mp3"
            ]
        );
    }
}
