//! Preferred frame rate / ProMotion hint contract (`CADisplayLink` / `Surface.setFrameRate`) (#881).

/// Desired display refresh cadence hint for LTPO / ProMotion displays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameRatePreference {
    #[default]
    Auto,
    High,
    Standard,
    Low,
    Range {
        min_hz: u32,
        max_hz: u32,
    },
}

impl FrameRatePreference {
    /// Returns the `(min_hz, max_hz)` target hint pair when bounded.
    pub fn hz_range(self) -> Option<(u32, u32)> {
        match self {
            Self::Auto => None,
            Self::High => Some((60, 120)),
            Self::Standard => Some((30, 60)),
            Self::Low => Some((10, 30)),
            Self::Range { min_hz, max_hz } => Some((min_hz.min(max_hz), min_hz.max(max_hz))),
        }
    }
}

/// Host backend contract for applying preferred frame rate hints.
pub trait FrameRateHintBackend {
    fn set_preference(&self, pref: FrameRatePreference) -> Result<(), String>;
}

/// Default no-op backend ignoring frame rate hints on unsupported targets.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopFrameRateHintBackend;

impl FrameRateHintBackend for NoopFrameRateHintBackend {
    fn set_preference(&self, _pref: FrameRatePreference) -> Result<(), String> {
        Ok(())
    }
}

/// Applies `pref` via `backend`.
pub fn set_frame_rate_preference_with(
    pref: FrameRatePreference,
    backend: &dyn FrameRateHintBackend,
) -> Result<(), String> {
    backend.set_preference(pref)
}

/// Applies `pref` using the default platform backend.
pub fn set_frame_rate_preference(pref: FrameRatePreference) -> Result<(), String> {
    set_frame_rate_preference_with(pref, &NoopFrameRateHintBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingHint(Cell<FrameRatePreference>);
    impl FrameRateHintBackend for RecordingHint {
        fn set_preference(&self, pref: FrameRatePreference) -> Result<(), String> {
            self.0.set(pref);
            Ok(())
        }
    }

    #[test]
    fn normalizes_ranges_and_forwards_hint() {
        assert_eq!(FrameRatePreference::Auto.hz_range(), None);
        assert_eq!(FrameRatePreference::High.hz_range(), Some((60, 120)));
        assert_eq!(FrameRatePreference::Standard.hz_range(), Some((30, 60)));
        assert_eq!(FrameRatePreference::Low.hz_range(), Some((10, 30)));
        assert_eq!(
            FrameRatePreference::Range {
                min_hz: 120,
                max_hz: 45
            }
            .hz_range(),
            Some((45, 120))
        );
        assert!(set_frame_rate_preference(FrameRatePreference::High).is_ok());

        let backend = RecordingHint(Cell::new(FrameRatePreference::Auto));
        set_frame_rate_preference_with(FrameRatePreference::Low, &backend).unwrap();
        assert_eq!(backend.0.get(), FrameRatePreference::Low);
    }
}
