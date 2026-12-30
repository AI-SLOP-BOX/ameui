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
        let Ok(slot) = host_video_player_slot().lock() else {
            return Err(VideoError::Unsupported);
        };
        match slot.as_ref() {
            Some(backend) => backend.load(uri),
            None => Err(VideoError::Unsupported),
        }
    }

    fn set_playing(&self, playing: bool) -> Result<PlaybackState, VideoError> {
        let Ok(slot) = host_video_player_slot().lock() else {
            return Err(VideoError::Unsupported);
        };
        match slot.as_ref() {
            Some(backend) => backend.set_playing(playing),
            None => Err(VideoError::Unsupported),
        }
    }

    fn seek_ms(&self, position_ms: u64) -> Result<u64, VideoError> {
        let Ok(slot) = host_video_player_slot().lock() else {
            return Err(VideoError::Unsupported);
        };
        match slot.as_ref() {
            Some(backend) => backend.seek_ms(position_ms),
            None => Err(VideoError::Unsupported),
        }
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
