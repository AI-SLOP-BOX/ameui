//! Audio session / audio focus contract (`AVAudioSession` / `AudioFocus`) (#867).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioSessionCategory {
    #[default]
    Ambient,
    Playback,
    PlayAndRecord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFocusEvent {
    Gained,
    Lost,
    LostTransient,
    Duck,
}

pub trait AudioSessionBackend {
    fn set_category(&self, category: AudioSessionCategory) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAudioSessionBackend;

impl AudioSessionBackend for NoopAudioSessionBackend {
    fn set_category(&self, _category: AudioSessionCategory) -> Result<(), String> {
        Ok(())
    }
}

pub fn set_audio_session_category_with(
    category: AudioSessionCategory,
    backend: &dyn AudioSessionBackend,
) -> Result<(), String> {
    backend.set_category(category)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Rec(Cell<AudioSessionCategory>);
    impl AudioSessionBackend for Rec {
        fn set_category(&self, c: AudioSessionCategory) -> Result<(), String> {
            self.0.set(c);
            Ok(())
        }
    }
    #[test]
    fn sets_audio_session_category() {
        let b = Rec(Cell::new(AudioSessionCategory::Ambient));
        set_audio_session_category_with(AudioSessionCategory::Playback, &b).unwrap();
        assert_eq!(b.0.get(), AudioSessionCategory::Playback);
    }
}
