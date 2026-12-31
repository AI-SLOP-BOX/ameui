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
    pub artwork_url: Option<String>,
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

/// Runtime effect produced by applying a remote media command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaControlEffect {
    Play,
    Pause,
    SeekTo(u64),
    NextTrack,
    PreviousTrack,
}

/// Applies remote media commands to local playback state and exposes the
/// resulting runtime effect for the player host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaControlsController {
    metadata: MediaMetadata,
    state: MediaPlaybackState,
    position_ms: Option<u64>,
}

impl MediaControlsController {
    /// Creates an empty controller in the `Stopped` state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the current published metadata.
    #[must_use]
    pub fn metadata(&self) -> &MediaMetadata {
        &self.metadata
    }

    /// Returns the current playback state.
    #[must_use]
    pub const fn playback_state(&self) -> MediaPlaybackState {
        self.state
    }

    /// Returns the last reported playback position.
    #[must_use]
    pub const fn position_ms(&self) -> Option<u64> {
        self.position_ms
    }

    /// Updates metadata and pushes it to `backend`.
    pub fn set_metadata(&mut self, metadata: MediaMetadata, backend: &dyn MediaControlsBackend) {
        backend.set_metadata(&metadata);
        self.metadata = metadata;
    }

    /// Updates playback state/position and pushes them to `backend`.
    pub fn set_playback_state(
        &mut self,
        state: MediaPlaybackState,
        position_ms: Option<u64>,
        backend: &dyn MediaControlsBackend,
    ) {
        backend.set_playback_state(state, position_ms);
        self.state = state;
        self.position_ms = position_ms;
    }

    /// Applies one remote command, updating state and returning the effect.
    pub fn apply_command(&mut self, command: MediaCommand) -> MediaControlEffect {
        match command {
            MediaCommand::Play => {
                self.state = MediaPlaybackState::Playing;
                MediaControlEffect::Play
            }
            MediaCommand::Pause => {
                self.state = MediaPlaybackState::Paused;
                MediaControlEffect::Pause
            }
            MediaCommand::TogglePlayPause => match self.state.toggle() {
                MediaPlaybackState::Playing => {
                    self.state = MediaPlaybackState::Playing;
                    MediaControlEffect::Play
                }
                _ => {
                    self.state = MediaPlaybackState::Paused;
                    MediaControlEffect::Pause
                }
            },
            MediaCommand::SeekToMs(ms) => {
                self.position_ms = Some(ms);
                MediaControlEffect::SeekTo(ms)
            }
            MediaCommand::Next => MediaControlEffect::NextTrack,
            MediaCommand::Previous => MediaControlEffect::PreviousTrack,
        }
    }

    /// Drains all queued remote commands from `backend`, applying each in order.
    pub fn drain_commands(
        &mut self,
        backend: &dyn MediaControlsBackend,
    ) -> Vec<MediaControlEffect> {
        let mut effects = Vec::new();
        while let Some(command) = backend.poll_command() {
            effects.push(self.apply_command(command));
        }
        effects
    }
}

/// Host-queue media controls backend used by native adapters (MPRIS, SMTC,
/// `MPNowPlayingInfoCenter`/`MPRemoteCommandCenter`, Android `MediaSession`).
///
/// Native shims publish metadata/playback state into this backend and push
/// inbound transport commands; the runtime polls commands via
/// [`MediaControlsBackend::poll_command`].
#[derive(Debug, Default)]
pub struct HostMediaControlsBackend {
    metadata: std::sync::Mutex<MediaMetadata>,
    playback: std::sync::Mutex<(MediaPlaybackState, Option<u64>)>,
    commands: std::sync::Mutex<std::collections::VecDeque<MediaCommand>>,
    published_metadata: std::sync::atomic::AtomicUsize,
    published_state: std::sync::atomic::AtomicUsize,
}

impl HostMediaControlsBackend {
    /// Creates an empty host media controls backend.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pushes a transport command received from the OS Now Playing surface.
    pub fn push_command(&self, command: MediaCommand) {
        if let Ok(mut queue) = self.commands.lock() {
            queue.push_back(command);
        }
    }

    /// Returns the last metadata published to the host.
    #[must_use]
    pub fn last_metadata(&self) -> MediaMetadata {
        self.metadata
            .lock()
            .map(|meta| meta.clone())
            .unwrap_or_default()
    }

    /// Returns the last playback state published to the host.
    #[must_use]
    pub fn last_playback(&self) -> (MediaPlaybackState, Option<u64>) {
        self.playback.lock().map(|guard| *guard).unwrap_or_default()
    }

    /// Number of metadata updates received.
    #[must_use]
    pub fn metadata_updates(&self) -> usize {
        self.published_metadata
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Number of playback-state updates received.
    #[must_use]
    pub fn state_updates(&self) -> usize {
        self.published_state
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl MediaControlsBackend for HostMediaControlsBackend {
    fn set_metadata(&self, metadata: &MediaMetadata) {
        if let Ok(mut slot) = self.metadata.lock() {
            *slot = metadata.clone();
        }
        self.published_metadata
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn set_playback_state(&self, state: MediaPlaybackState, position_ms: Option<u64>) {
        if let Ok(mut slot) = self.playback.lock() {
            *slot = (state, position_ms);
        }
        self.published_state
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn poll_command(&self) -> Option<MediaCommand> {
        self.commands.lock().ok()?.pop_front()
    }
}

/// Native media controls backend selected for this process.
pub fn native_media_controls_backend() -> HostMediaControlsBackend {
    HostMediaControlsBackend::new()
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
            artwork_url: None,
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

    #[test]
    fn applies_remote_commands_and_reflects_state_into_controller() {
        let backend = native_media_controls_backend();
        let mut controller = MediaControlsController::new();
        let meta = MediaMetadata {
            title: "Track 2".to_owned(),
            artist: Some("Artist".to_owned()),
            album: None,
            duration_ms: Some(120_000),
            artwork_url: None,
        };
        controller.set_metadata(meta.clone(), &backend);
        controller.set_playback_state(MediaPlaybackState::Playing, Some(500), &backend);
        assert_eq!(backend.last_metadata(), meta);
        assert_eq!(
            backend.last_playback(),
            (MediaPlaybackState::Playing, Some(500))
        );
        assert_eq!(backend.metadata_updates(), 1);
        assert_eq!(backend.state_updates(), 1);

        backend.push_command(MediaCommand::Pause);
        backend.push_command(MediaCommand::SeekToMs(42_000));
        backend.push_command(MediaCommand::TogglePlayPause);
        backend.push_command(MediaCommand::Next);
        backend.push_command(MediaCommand::Previous);
        let effects = controller.drain_commands(&backend);
        assert_eq!(
            effects,
            vec![
                MediaControlEffect::Pause,
                MediaControlEffect::SeekTo(42_000),
                MediaControlEffect::Play,
                MediaControlEffect::NextTrack,
                MediaControlEffect::PreviousTrack,
            ]
        );
        assert_eq!(controller.playback_state(), MediaPlaybackState::Playing);
        assert_eq!(controller.position_ms(), Some(42_000));
        assert!(controller.drain_commands(&backend).is_empty());

        assert_eq!(
            controller.apply_command(MediaCommand::Play),
            MediaControlEffect::Play
        );
        assert_eq!(
            controller.apply_command(MediaCommand::TogglePlayPause),
            MediaControlEffect::Pause
        );
        assert_eq!(controller.playback_state(), MediaPlaybackState::Paused);
        let noop = NoopMediaControlsBackend;
        noop.set_metadata(&meta);
        noop.set_playback_state(MediaPlaybackState::Stopped, None);
        assert_eq!(noop.poll_command(), None);
    }
}
