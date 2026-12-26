//! OS media controls / Now Playing integration contract.
//!
//! Covers Linux MPRIS D-Bus, Windows SMTC, macOS/iOS
//! `MPNowPlayingInfoCenter` / `MPRemoteCommandCenter`, and Android `MediaSession`.

/// Current playback state reported to the OS Now Playing surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MediaPlaybackState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

impl MediaPlaybackState {
    /// Returns `true` when media is actively playing.
    #[must_use]
    pub const fn is_playing(self) -> bool {
        matches!(self, Self::Playing)
    }

    /// Toggles between `Playing` and `Paused` (starting playback when `Stopped`).
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Playing => Self::Paused,
            Self::Stopped | Self::Paused => Self::Playing,
        }
    }
}

/// Now Playing metadata published to the host OS.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MediaMetadata {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
}

impl MediaMetadata {
    /// Returns `true` when no title text is present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.title.trim().is_empty()
    }
}

/// Transport control command delivered by the host OS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaCommand {
    Play,
    Pause,
    TogglePlayPause,
    Next,
    Previous,
    SeekToMs(u64),
}

/// Host backend contract for publishing metadata and polling media commands.
pub trait MediaControlsBackend {
    /// Updates the OS Now Playing metadata.
    fn set_metadata(&self, metadata: &MediaMetadata);

    /// Updates the OS playback state and optional position in milliseconds.
    fn set_playback_state(&self, state: MediaPlaybackState, position_ms: Option<u64>);

    /// Polls the next queued remote transport command, if any.
    fn poll_command(&self) -> Option<MediaCommand>;
}

/// Default no-op media controls backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopMediaControlsBackend;

impl MediaControlsBackend for NoopMediaControlsBackend {
    fn set_metadata(&self, _metadata: &MediaMetadata) {}

    fn set_playback_state(&self, _state: MediaPlaybackState, _position_ms: Option<u64>) {}

    fn poll_command(&self) -> Option<MediaCommand> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_media_controls_handles_metadata_and_returns_no_commands() {
        let backend = NoopMediaControlsBackend;
        let meta = MediaMetadata {
            title: "Track 1".to_owned(),
            artist: Some("Artist".to_owned()),
            album: None,
            duration_ms: Some(180_000),
        };
        assert!(!meta.is_empty());
        assert!(MediaMetadata::default().is_empty());

        backend.set_metadata(&meta);
        backend.set_playback_state(MediaPlaybackState::Playing, Some(1_000));
        assert_eq!(backend.poll_command(), None);

        assert!(MediaPlaybackState::Playing.is_playing());
        assert_eq!(
            MediaPlaybackState::Playing.toggle(),
            MediaPlaybackState::Paused
        );
        assert_eq!(
            MediaPlaybackState::Stopped.toggle(),
            MediaPlaybackState::Playing
        );
    }
}
