//! Native video playback surface and controls contract (#1421, #2604).
//!
//! Models a `media_kit`-style player: playback state, transport and volume
//! controls, audio/subtitle track selection, and a rendering surface handle for
//! AmeUI layout and Picture-in-Picture integration. Reference mobile adapters
//! live in `swift/Adapters/AmeVideoPlayer.swift` (`AVPlayer`) and
//! `kotlin/mobile/ame/AmeVideoPlayer.kt` (`androidx.media3.exoplayer.ExoPlayer`).

/// Playback state reported by a video player backend.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PlaybackState {
    #[default]
    Idle,
    Buffering,
    Playing,
    Paused,
    Ended,
    Error(String),
}

impl PlaybackState {
    /// Returns `true` while the player is actively playing.
    #[must_use]
    pub const fn is_playing(&self) -> bool {
        matches!(self, Self::Playing)
    }

    /// Returns `true` when the player is stalled buffering.
    #[must_use]
    pub const fn is_buffering(&self) -> bool {
        matches!(self, Self::Buffering)
    }

    /// Returns the error description when the player is in the error state.
    #[must_use]
    pub fn error_message(&self) -> Option<&str> {
        match self {
            Self::Error(message) => Some(message.as_str()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoError {
    Unsupported,
    InvalidSource,
    DecodeFailed(String),
}

/// Selectable audio or subtitle track metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaTrack {
    pub id: String,
    pub label: String,
    pub language: Option<String>,
    pub selected: bool,
}

impl MediaTrack {
    /// Creates a track entry with no language tag.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>, selected: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            language: None,
            selected,
        }
    }

    /// Attaches a BCP-47 language tag to this track.
    #[must_use]
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = Some(language.into());
        self
    }
}

/// Rendering surface contract for video output.
///
/// A backend can render into an AmeUI texture, a native platform view, or an
/// overlay rectangle tracked by AmeUI layout (for PiP and floating players).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VideoSurfaceHandle {
    /// External GPU texture produced by the backend (`AVPlayerItemVideoOutput` /
    /// Media3 `TextureView` / SurfaceTexture).
    Texture { id: u32, width: u32, height: u32 },
    /// Native platform view identified by a host-assigned id.
    NativeView { id: u64 },
    /// Rectangular overlay in logical pixels within the AmeUI window.
    OverlayRect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
}

impl VideoSurfaceHandle {
    /// Returns `true` when the handle describes a usable surface or rect.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        match *self {
            Self::Texture { width, height, .. } => width > 0 && height > 0,
            Self::NativeView { id } => id != 0,
            Self::OverlayRect {
                x,
                y,
                width,
                height,
            } => {
                x.is_finite()
                    && y.is_finite()
                    && width.is_finite()
                    && height.is_finite()
                    && width > 0.0
                    && height > 0.0
            }
        }
    }
}

pub trait VideoPlayerBackend: Send + Sync {
    fn load(&self, uri: &str) -> Result<PlaybackState, VideoError>;
    fn set_playing(&self, playing: bool) -> Result<PlaybackState, VideoError>;
    fn seek_ms(&self, position_ms: u64) -> Result<u64, VideoError>;

    /// Current playback state (defaults to `Idle` for minimal implementations).
    fn playback_state(&self) -> PlaybackState {
        PlaybackState::Idle
    }

    /// Current playback position in milliseconds.
    fn position_ms(&self) -> Result<u64, VideoError> {
        Err(VideoError::Unsupported)
    }

    /// Total media duration in milliseconds once known.
    fn duration_ms(&self) -> Result<u64, VideoError> {
        Err(VideoError::Unsupported)
    }

    /// Sets player volume (`0.0..=1.0`); out-of-range values are rejected.
    fn set_volume(&self, _volume: f32) -> Result<(), VideoError> {
        Err(VideoError::Unsupported)
    }

    /// Mutes or unmutes audio output.
    fn set_muted(&self, _muted: bool) -> Result<(), VideoError> {
        Err(VideoError::Unsupported)
    }

    /// Sets the playback rate (for example `1.0` or `1.5`).
    fn set_playback_rate(&self, _rate: f32) -> Result<(), VideoError> {
        Err(VideoError::Unsupported)
    }

    /// Enables or disables looping at end of media.
    fn set_looping(&self, _looping: bool) -> Result<(), VideoError> {
        Err(VideoError::Unsupported)
    }

    /// Lists available audio tracks.
    fn audio_tracks(&self) -> Vec<MediaTrack> {
        Vec::new()
    }

    /// Selects an audio track by id.
    fn select_audio_track(&self, _id: &str) -> Result<(), VideoError> {
        Err(VideoError::Unsupported)
    }

    /// Lists available subtitle tracks.
    fn subtitle_tracks(&self) -> Vec<MediaTrack> {
        Vec::new()
    }

    /// Selects a subtitle track by id, or disables subtitles with `None`.
    fn select_subtitle_track(&self, _id: Option<&str>) -> Result<(), VideoError> {
        Err(VideoError::Unsupported)
    }

    /// Returns the active rendering surface handle, if attached.
    fn surface(&self) -> Option<VideoSurfaceHandle> {
        None
    }

    /// Attaches a rendering surface for video output.
    fn attach_surface(&self, _surface: VideoSurfaceHandle) -> Result<(), VideoError> {
        Err(VideoError::Unsupported)
    }

    /// Detaches the current rendering surface.
    fn detach_surface(&self) -> Result<(), VideoError> {
        Err(VideoError::Unsupported)
    }
}

type HostVideoPlayerBackend = std::sync::Arc<dyn VideoPlayerBackend>;

static HOST_VIDEO_PLAYER_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostVideoPlayerBackend>>,
> = std::sync::OnceLock::new();

fn host_video_player_slot() -> &'static std::sync::Mutex<Option<HostVideoPlayerBackend>> {
    HOST_VIDEO_PLAYER_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_video_player_backend() -> Option<HostVideoPlayerBackend> {
    let slot = host_video_player_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host video player backend (for example an
/// Android `ExoPlayer`/`MediaPlayer` or iOS `AVPlayer` shim). Registering
/// `None` clears the host backend, causing [`NativeVideoPlayerBackend`] to
/// return [`VideoError::Unsupported`].
pub fn register_host_video_player_backend(backend: Option<std::sync::Arc<dyn VideoPlayerBackend>>) {
    if let Ok(mut slot) = host_video_player_slot().lock() {
        *slot = backend;
    }
}

/// Native video player backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards playback operations.
/// - No adapter registered: returns explicit [`VideoError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeVideoPlayerBackend;

macro_rules! forward_to_host {
    ($self:ident, $method:ident $(, $arg:expr)*) => {
        host_video_player_backend().map_or(Err(VideoError::Unsupported), |backend| {
            backend.$method($($arg),*)
        })
    };
}

impl VideoPlayerBackend for NativeVideoPlayerBackend {
    fn load(&self, uri: &str) -> Result<PlaybackState, VideoError> {
        forward_to_host!(self, load, uri)
    }

    fn set_playing(&self, playing: bool) -> Result<PlaybackState, VideoError> {
        forward_to_host!(self, set_playing, playing)
    }

    fn seek_ms(&self, position_ms: u64) -> Result<u64, VideoError> {
        forward_to_host!(self, seek_ms, position_ms)
    }

    fn playback_state(&self) -> PlaybackState {
        host_video_player_backend().map_or(PlaybackState::Idle, |backend| backend.playback_state())
    }

    fn position_ms(&self) -> Result<u64, VideoError> {
        forward_to_host!(self, position_ms)
    }

    fn duration_ms(&self) -> Result<u64, VideoError> {
        forward_to_host!(self, duration_ms)
    }

    fn set_volume(&self, volume: f32) -> Result<(), VideoError> {
        forward_to_host!(self, set_volume, volume)
    }

    fn set_muted(&self, muted: bool) -> Result<(), VideoError> {
        forward_to_host!(self, set_muted, muted)
    }

    fn set_playback_rate(&self, rate: f32) -> Result<(), VideoError> {
        forward_to_host!(self, set_playback_rate, rate)
    }

    fn set_looping(&self, looping: bool) -> Result<(), VideoError> {
        forward_to_host!(self, set_looping, looping)
    }

    fn audio_tracks(&self) -> Vec<MediaTrack> {
        host_video_player_backend().map_or_else(Vec::new, |backend| backend.audio_tracks())
    }

    fn select_audio_track(&self, id: &str) -> Result<(), VideoError> {
        forward_to_host!(self, select_audio_track, id)
    }

    fn subtitle_tracks(&self) -> Vec<MediaTrack> {
        host_video_player_backend().map_or_else(Vec::new, |backend| backend.subtitle_tracks())
    }

    fn select_subtitle_track(&self, id: Option<&str>) -> Result<(), VideoError> {
        forward_to_host!(self, select_subtitle_track, id)
    }

    fn surface(&self) -> Option<VideoSurfaceHandle> {
        host_video_player_backend()?.surface()
    }

    fn attach_surface(&self, surface: VideoSurfaceHandle) -> Result<(), VideoError> {
        forward_to_host!(self, attach_surface, surface)
    }

    fn detach_surface(&self) -> Result<(), VideoError> {
        forward_to_host!(self, detach_surface)
    }
}

#[derive(Debug, Default)]
pub struct NoopVideoPlayerBackend;

impl VideoPlayerBackend for NoopVideoPlayerBackend {
    fn load(&self, _uri: &str) -> Result<PlaybackState, VideoError> {
        Err(VideoError::Unsupported)
    }

    fn set_playing(&self, _playing: bool) -> Result<PlaybackState, VideoError> {
        Err(VideoError::Unsupported)
    }

    fn seek_ms(&self, _position_ms: u64) -> Result<u64, VideoError> {
        Err(VideoError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_video_player_backend_and_defaults() {
        let b = NoopVideoPlayerBackend;
        assert_eq!(PlaybackState::default(), PlaybackState::Idle);
        assert_eq!(b.load("file:///demo.mp4"), Err(VideoError::Unsupported));
        assert_eq!(b.set_playing(true), Err(VideoError::Unsupported));
        assert_eq!(b.seek_ms(1000), Err(VideoError::Unsupported));
        assert_eq!(b.position_ms(), Err(VideoError::Unsupported));
        assert_eq!(b.duration_ms(), Err(VideoError::Unsupported));
        assert_eq!(b.set_volume(0.5), Err(VideoError::Unsupported));
        assert_eq!(b.set_muted(true), Err(VideoError::Unsupported));
        assert_eq!(b.set_playback_rate(1.5), Err(VideoError::Unsupported));
        assert_eq!(b.set_looping(true), Err(VideoError::Unsupported));
        assert!(b.audio_tracks().is_empty());
        assert!(b.subtitle_tracks().is_empty());
        assert_eq!(b.select_audio_track("a1"), Err(VideoError::Unsupported));
        assert_eq!(b.select_subtitle_track(None), Err(VideoError::Unsupported));
        assert_eq!(b.surface(), None);
    }

    #[test]
    fn expanded_playback_states_expose_predicates() {
        assert!(PlaybackState::Playing.is_playing());
        assert!(PlaybackState::Buffering.is_buffering());
        assert_eq!(
            PlaybackState::Error("decode failed".to_owned()).error_message(),
            Some("decode failed")
        );
        assert_eq!(PlaybackState::Paused.error_message(), None);
    }

    #[test]
    fn media_tracks_and_surface_handles_validate() {
        let audio = MediaTrack::new("a1", "Japanese", true).with_language("ja");
        assert_eq!(audio.language.as_deref(), Some("ja"));
        assert!(audio.selected);

        assert!(
            VideoSurfaceHandle::Texture {
                id: 7,
                width: 1920,
                height: 1080,
            }
            .is_valid()
        );
        assert!(
            !VideoSurfaceHandle::Texture {
                id: 7,
                width: 0,
                height: 1080,
            }
            .is_valid()
        );
        assert!(VideoSurfaceHandle::NativeView { id: 9 }.is_valid());
        assert!(!VideoSurfaceHandle::NativeView { id: 0 }.is_valid());
        assert!(
            VideoSurfaceHandle::OverlayRect {
                x: 10.0,
                y: 20.0,
                width: 640.0,
                height: 360.0,
            }
            .is_valid()
        );
        assert!(
            !VideoSurfaceHandle::OverlayRect {
                x: f32::NAN,
                y: 20.0,
                width: 640.0,
                height: 360.0,
            }
            .is_valid()
        );
    }

    struct MockMediaPlayer {
        state: std::sync::Mutex<PlaybackState>,
        position: std::sync::Mutex<u64>,
        volume: std::sync::Mutex<f32>,
        muted: std::sync::atomic::AtomicBool,
        rate: std::sync::Mutex<f32>,
        looping: std::sync::atomic::AtomicBool,
        audio: Vec<MediaTrack>,
        subtitle: Vec<MediaTrack>,
        surface: std::sync::Mutex<Option<VideoSurfaceHandle>>,
    }

    impl MockMediaPlayer {
        fn new() -> Self {
            Self {
                state: std::sync::Mutex::new(PlaybackState::Idle),
                position: std::sync::Mutex::new(0),
                volume: std::sync::Mutex::new(1.0),
                muted: std::sync::atomic::AtomicBool::new(false),
                rate: std::sync::Mutex::new(1.0),
                looping: std::sync::atomic::AtomicBool::new(false),
                audio: vec![MediaTrack::new("a1", "English", true)],
                subtitle: vec![MediaTrack::new("s1", "Japanese", false).with_language("ja")],
                surface: std::sync::Mutex::new(None),
            }
        }
    }

    impl VideoPlayerBackend for MockMediaPlayer {
        fn load(&self, uri: &str) -> Result<PlaybackState, VideoError> {
            if uri.is_empty() {
                return Err(VideoError::InvalidSource);
            }
            let mut state = self.state.lock().unwrap();
            *state = PlaybackState::Buffering;
            Ok(state.clone())
        }

        fn set_playing(&self, playing: bool) -> Result<PlaybackState, VideoError> {
            let mut state = self.state.lock().unwrap();
            *state = if playing {
                PlaybackState::Playing
            } else {
                PlaybackState::Paused
            };
            Ok(state.clone())
        }

        fn seek_ms(&self, position_ms: u64) -> Result<u64, VideoError> {
            *self.position.lock().unwrap() = position_ms;
            Ok(position_ms)
        }

        fn playback_state(&self) -> PlaybackState {
            self.state.lock().unwrap().clone()
        }

        fn position_ms(&self) -> Result<u64, VideoError> {
            Ok(*self.position.lock().unwrap())
        }

        fn duration_ms(&self) -> Result<u64, VideoError> {
            Ok(120_000)
        }

        fn set_volume(&self, volume: f32) -> Result<(), VideoError> {
            if !(0.0..=1.0).contains(&volume) || !volume.is_finite() {
                return Err(VideoError::DecodeFailed("volume out of range".to_owned()));
            }
            *self.volume.lock().unwrap() = volume;
            Ok(())
        }

        fn set_muted(&self, muted: bool) -> Result<(), VideoError> {
            self.muted.store(muted, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }

        fn set_playback_rate(&self, rate: f32) -> Result<(), VideoError> {
            if !rate.is_finite() || rate <= 0.0 {
                return Err(VideoError::DecodeFailed("invalid rate".to_owned()));
            }
            *self.rate.lock().unwrap() = rate;
            Ok(())
        }

        fn set_looping(&self, looping: bool) -> Result<(), VideoError> {
            self.looping
                .store(looping, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }

        fn audio_tracks(&self) -> Vec<MediaTrack> {
            self.audio.clone()
        }

        fn select_audio_track(&self, id: &str) -> Result<(), VideoError> {
            if self.audio.iter().any(|track| track.id == id) {
                Ok(())
            } else {
                Err(VideoError::DecodeFailed("unknown audio track".to_owned()))
            }
        }

        fn subtitle_tracks(&self) -> Vec<MediaTrack> {
            self.subtitle.clone()
        }

        fn select_subtitle_track(&self, id: Option<&str>) -> Result<(), VideoError> {
            match id {
                None => Ok(()),
                Some(id) if self.subtitle.iter().any(|track| track.id == id) => Ok(()),
                Some(_) => Err(VideoError::DecodeFailed(
                    "unknown subtitle track".to_owned(),
                )),
            }
        }

        fn surface(&self) -> Option<VideoSurfaceHandle> {
            *self.surface.lock().unwrap()
        }

        fn attach_surface(&self, surface: VideoSurfaceHandle) -> Result<(), VideoError> {
            if !surface.is_valid() {
                return Err(VideoError::InvalidSource);
            }
            *self.surface.lock().unwrap() = Some(surface);
            Ok(())
        }

        fn detach_surface(&self) -> Result<(), VideoError> {
            *self.surface.lock().unwrap() = None;
            Ok(())
        }
    }

    #[test]
    fn mock_media_kit_contract_covers_controls_tracks_and_surface() {
        let player = MockMediaPlayer::new();
        assert_eq!(
            player.load("https://example.com/stream.m3u8"),
            Ok(PlaybackState::Buffering)
        );
        assert_eq!(player.set_playing(true), Ok(PlaybackState::Playing));
        assert_eq!(player.seek_ms(5_000), Ok(5_000));
        assert_eq!(player.position_ms(), Ok(5_000));
        assert_eq!(player.duration_ms(), Ok(120_000));
        assert_eq!(player.set_volume(0.25), Ok(()));
        assert_eq!(
            player.set_volume(2.0),
            Err(VideoError::DecodeFailed("volume out of range".to_owned()))
        );
        assert_eq!(player.set_muted(true), Ok(()));
        assert_eq!(player.set_playback_rate(1.5), Ok(()));
        assert_eq!(player.set_looping(true), Ok(()));
        assert_eq!(player.audio_tracks().len(), 1);
        assert_eq!(player.select_audio_track("a1"), Ok(()));
        assert!(player.select_audio_track("missing").is_err());
        assert!(player.select_subtitle_track(Some("s1")).is_ok());
        assert!(player.select_subtitle_track(None).is_ok());
        assert!(player.select_subtitle_track(Some("nope")).is_err());

        let handle = VideoSurfaceHandle::OverlayRect {
            x: 0.0,
            y: 0.0,
            width: 640.0,
            height: 360.0,
        };
        assert_eq!(player.attach_surface(handle), Ok(()));
        assert_eq!(player.surface(), Some(handle));
        assert_eq!(player.detach_surface(), Ok(()));
        assert_eq!(player.surface(), None);
    }
}

#[cfg(test)]
mod host_callback_tests {
    use super::*;

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct ClearingVideoPlayer;

    impl VideoPlayerBackend for ClearingVideoPlayer {
        fn load(&self, _uri: &str) -> Result<PlaybackState, VideoError> {
            register_host_video_player_backend(None);
            Ok(PlaybackState::Playing)
        }

        fn set_playing(&self, _playing: bool) -> Result<PlaybackState, VideoError> {
            Ok(PlaybackState::Playing)
        }

        fn seek_ms(&self, position_ms: u64) -> Result<u64, VideoError> {
            Ok(position_ms)
        }
    }

    #[test]
    fn host_adapter_can_re_register_during_load_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        register_host_video_player_backend(Some(std::sync::Arc::new(ClearingVideoPlayer)));
        let native = NativeVideoPlayerBackend;
        assert_eq!(native.load("file:///demo.mp4"), Ok(PlaybackState::Playing));
        assert_eq!(native.set_playing(true), Err(VideoError::Unsupported));
        register_host_video_player_backend(None);
    }

    #[test]
    fn native_backend_forwards_expanded_controls_to_host() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        struct FullHost;
        impl VideoPlayerBackend for FullHost {
            fn load(&self, _uri: &str) -> Result<PlaybackState, VideoError> {
                Ok(PlaybackState::Buffering)
            }
            fn set_playing(&self, _playing: bool) -> Result<PlaybackState, VideoError> {
                Ok(PlaybackState::Playing)
            }
            fn seek_ms(&self, position_ms: u64) -> Result<u64, VideoError> {
                Ok(position_ms)
            }
            fn position_ms(&self) -> Result<u64, VideoError> {
                Ok(42)
            }
            fn duration_ms(&self) -> Result<u64, VideoError> {
                Ok(4200)
            }
            fn set_playback_rate(&self, rate: f32) -> Result<(), VideoError> {
                if rate > 0.0 {
                    Ok(())
                } else {
                    Err(VideoError::DecodeFailed("bad rate".to_owned()))
                }
            }
            fn audio_tracks(&self) -> Vec<MediaTrack> {
                vec![MediaTrack::new("a1", "Main", true)]
            }
            fn subtitle_tracks(&self) -> Vec<MediaTrack> {
                vec![MediaTrack::new("s1", "JP", false)]
            }
            fn attach_surface(&self, _surface: VideoSurfaceHandle) -> Result<(), VideoError> {
                Ok(())
            }
        }
        register_host_video_player_backend(Some(std::sync::Arc::new(FullHost)));
        let native = NativeVideoPlayerBackend;
        assert_eq!(native.load("file:///a.mp4"), Ok(PlaybackState::Buffering));
        assert_eq!(native.position_ms(), Ok(42));
        assert_eq!(native.duration_ms(), Ok(4200));
        assert_eq!(native.set_playback_rate(2.0), Ok(()));
        assert_eq!(native.audio_tracks().len(), 1);
        assert_eq!(native.subtitle_tracks().len(), 1);
        assert_eq!(
            native.attach_surface(VideoSurfaceHandle::NativeView { id: 3 }),
            Ok(())
        );
        register_host_video_player_backend(None);
        assert_eq!(native.playback_state(), PlaybackState::Idle);
        assert!(native.audio_tracks().is_empty());
    }
}
