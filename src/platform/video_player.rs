//! Native video playback surface and controls contract (#1421).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackState {
    #[default]
    Idle,
    Playing,
    Paused,
    Ended,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoError {
    Unsupported,
    InvalidSource,
    DecodeFailed(String),
}

pub trait VideoPlayerBackend: Send + Sync {
    fn load(&self, uri: &str) -> Result<PlaybackState, VideoError>;
    fn set_playing(&self, playing: bool) -> Result<PlaybackState, VideoError>;
    fn seek_ms(&self, position_ms: u64) -> Result<u64, VideoError>;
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

impl VideoPlayerBackend for NativeVideoPlayerBackend {
    fn load(&self, uri: &str) -> Result<PlaybackState, VideoError> {
        host_video_player_backend().map_or(Err(VideoError::Unsupported), |backend| {
            backend.load(uri)
        })
    }

    fn set_playing(&self, playing: bool) -> Result<PlaybackState, VideoError> {
        host_video_player_backend().map_or(Err(VideoError::Unsupported), |backend| {
            backend.set_playing(playing)
        })
    }

    fn seek_ms(&self, position_ms: u64) -> Result<u64, VideoError> {
        host_video_player_backend().map_or(Err(VideoError::Unsupported), |backend| {
            backend.seek_ms(position_ms)
        })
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
        assert_eq!(
            native.set_playing(true),
            Err(VideoError::Unsupported)
        );
        register_host_video_player_backend(None);
    }
}
