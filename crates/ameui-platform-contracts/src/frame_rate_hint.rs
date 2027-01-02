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

    /// Returns a normalized preference where `Range` bounds satisfy `min_hz <= max_hz`.
    #[must_use]
    pub const fn normalized(self) -> Self {
        match self {
            Self::Range { min_hz, max_hz } if min_hz > max_hz => Self::Range {
                min_hz: max_hz,
                max_hz: min_hz,
            },
            other => other,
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
    backend.set_preference(pref.normalized())
}

/// Applies `pref` using the default platform backend.
pub fn set_frame_rate_preference(pref: FrameRatePreference) -> Result<(), String> {
    set_frame_rate_preference_with(pref, &NoopFrameRateHintBackend)
}

/// Tracks the last applied frame rate hint to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameRateHintTracker {
    last_pref: Option<FrameRatePreference>,
}

impl FrameRateHintTracker {
    /// Returns the last successfully applied normalized preference, if any.
    #[must_use]
    pub const fn last_preference(&self) -> Option<FrameRatePreference> {
        self.last_pref
    }

    /// Normalizes `pref` and forwards it only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        pref: FrameRatePreference,
        backend: &dyn FrameRateHintBackend,
    ) -> Result<bool, String> {
        let normalized = pref.normalized();
        if self.last_pref == Some(normalized) {
            return Ok(false);
        }
        backend.set_preference(normalized)?;
        self.last_pref = Some(normalized);
        Ok(true)
    }

    /// Clears the cached preference so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_pref = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingHint {
        last: Cell<FrameRatePreference>,
        calls: Cell<usize>,
    }

    impl FrameRateHintBackend for RecordingHint {
        fn set_preference(&self, pref: FrameRatePreference) -> Result<(), String> {
            self.last.set(pref);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn normalizes_ranges_and_forwards_hint() {
        assert_eq!(FrameRatePreference::Auto.hz_range(), None);
        assert_eq!(FrameRatePreference::High.hz_range(), Some((60, 120)));
        assert_eq!(FrameRatePreference::Standard.hz_range(), Some((30, 60)));
        assert_eq!(FrameRatePreference::Low.hz_range(), Some((10, 30)));
        let swapped = FrameRatePreference::Range {
            min_hz: 120,
            max_hz: 45,
        };
        assert_eq!(swapped.hz_range(), Some((45, 120)));
        assert_eq!(
            swapped.normalized(),
            FrameRatePreference::Range {
                min_hz: 45,
                max_hz: 120
            }
        );
        assert!(set_frame_rate_preference(FrameRatePreference::High).is_ok());

        let backend = RecordingHint {
            last: Cell::new(FrameRatePreference::Auto),
            calls: Cell::new(0),
        };
        set_frame_rate_preference_with(swapped, &backend).unwrap();
        assert_eq!(
            backend.last.get(),
            FrameRatePreference::Range {
                min_hz: 45,
                max_hz: 120
            }
        );
    }

    #[test]
    fn tracker_deduplicates_normalized_preferences() {
        let backend = RecordingHint {
            last: Cell::new(FrameRatePreference::Auto),
            calls: Cell::new(0),
        };
        let mut tracker = FrameRateHintTracker::default();
        assert_eq!(
            tracker.apply(
                FrameRatePreference::Range {
                    min_hz: 120,
                    max_hz: 60
                },
                &backend
            ),
            Ok(true)
        );
        assert_eq!(
            tracker.apply(
                FrameRatePreference::Range {
                    min_hz: 60,
                    max_hz: 120
                },
                &backend
            ),
            Ok(false)
        );
        assert_eq!(backend.calls.get(), 1);
        tracker.reset();
        assert_eq!(
            tracker.apply(
                FrameRatePreference::Range {
                    min_hz: 60,
                    max_hz: 120
                },
                &backend
            ),
            Ok(true)
        );
        assert_eq!(backend.calls.get(), 2);
    }
}
