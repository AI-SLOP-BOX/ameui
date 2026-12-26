//! Audio session / audio focus contract (`AVAudioSession` / `AudioFocus`) (#867).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioSessionCategory {
    #[default]
    Ambient,
    Playback,
    PlayAndRecord,
}

impl AudioSessionCategory {
    /// Returns `true` when this category activates microphone recording input.
    #[must_use]
    pub const fn allows_recording(self) -> bool {
        matches!(self, Self::PlayAndRecord)
    }

    /// Canonical lowercase identifier for diagnostics and serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ambient => "ambient",
            Self::Playback => "playback",
            Self::PlayAndRecord => "play_and_record",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFocusEvent {
    Gained,
    Lost,
    LostTransient,
    Duck,
}

impl AudioFocusEvent {
    /// Returns `true` when active playback should pause.
    #[must_use]
    pub const fn should_pause(self) -> bool {
        matches!(self, Self::Lost | Self::LostTransient)
    }

    /// Returns `true` when active playback should lower its volume temporarily.
    #[must_use]
    pub const fn should_duck(self) -> bool {
        matches!(self, Self::Duck)
    }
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

/// Tracks the last applied audio session category to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioSessionTracker {
    last_category: Option<AudioSessionCategory>,
}

impl AudioSessionTracker {
    /// Returns the last successfully applied session category, if any.
    #[must_use]
    pub const fn last_category(&self) -> Option<AudioSessionCategory> {
        self.last_category
    }

    /// Dispatches `category` to `backend` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        category: AudioSessionCategory,
        backend: &dyn AudioSessionBackend,
    ) -> Result<bool, String> {
        if self.last_category == Some(category) {
            return Ok(false);
        }
        backend.set_category(category)?;
        self.last_category = Some(category);
        Ok(true)
    }

    /// Clears the cached category so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_category = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Rec {
        last: Cell<AudioSessionCategory>,
        calls: Cell<usize>,
    }

    impl AudioSessionBackend for Rec {
        fn set_category(&self, c: AudioSessionCategory) -> Result<(), String> {
            self.last.set(c);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn sets_audio_session_category() {
        let b = Rec {
            last: Cell::new(AudioSessionCategory::Ambient),
            calls: Cell::new(0),
        };
        set_audio_session_category_with(AudioSessionCategory::Playback, &b).unwrap();
        assert_eq!(b.last.get(), AudioSessionCategory::Playback);
        assert_eq!(AudioSessionCategory::Playback.as_str(), "playback");
        assert!(!AudioSessionCategory::Playback.allows_recording());
        assert!(AudioSessionCategory::PlayAndRecord.allows_recording());

        assert!(AudioFocusEvent::Lost.should_pause());
        assert!(AudioFocusEvent::LostTransient.should_pause());
        assert!(!AudioFocusEvent::Gained.should_pause());
        assert!(AudioFocusEvent::Duck.should_duck());
    }

    #[test]
    fn tracker_deduplicates_category_updates() {
        let b = Rec {
            last: Cell::new(AudioSessionCategory::Ambient),
            calls: Cell::new(0),
        };
        let mut tracker = AudioSessionTracker::default();
        assert_eq!(tracker.apply(AudioSessionCategory::Playback, &b), Ok(true));
        assert_eq!(tracker.apply(AudioSessionCategory::Playback, &b), Ok(false));
        assert_eq!(
            tracker.apply(AudioSessionCategory::PlayAndRecord, &b),
            Ok(true)
        );
        assert_eq!(
            tracker.last_category(),
            Some(AudioSessionCategory::PlayAndRecord)
        );
        assert_eq!(b.calls.get(), 2);

        tracker.reset();
        assert_eq!(
            tracker.apply(AudioSessionCategory::PlayAndRecord, &b),
            Ok(true)
        );
        assert_eq!(b.calls.get(), 3);
    }
}
