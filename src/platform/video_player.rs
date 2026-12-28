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
