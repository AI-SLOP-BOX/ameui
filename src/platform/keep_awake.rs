//! Keep-awake / wakelock contract (`isIdleTimerDisabled` / `FLAG_KEEP_SCREEN_ON`) (#863).

pub trait KeepAwakeBackend {
    fn set_keep_screen_on(&self, enabled: bool) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopKeepAwakeBackend;

impl KeepAwakeBackend for NoopKeepAwakeBackend {
    fn set_keep_screen_on(&self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
}

pub fn set_keep_screen_on_with(
    enabled: bool,
    backend: &dyn KeepAwakeBackend,
) -> Result<(), String> {
    backend.set_keep_screen_on(enabled)
}

/// Tracks the last applied keep-awake flag to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeepAwakeTracker {
    last_enabled: Option<bool>,
}

impl KeepAwakeTracker {
    /// Returns the last successfully applied keep-screen-on state, if any.
    #[must_use]
    pub const fn last_enabled(&self) -> Option<bool> {
        self.last_enabled
    }

    /// Dispatches `enabled` to `backend` only when it differs from the last applied value.
    pub fn apply(&mut self, enabled: bool, backend: &dyn KeepAwakeBackend) -> Result<bool, String> {
        if self.last_enabled == Some(enabled) {
            return Ok(false);
        }
        backend.set_keep_screen_on(enabled)?;
        self.last_enabled = Some(enabled);
        Ok(true)
    }

    /// Clears the cached state so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_enabled = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Rec {
        enabled: Cell<bool>,
        calls: Cell<usize>,
    }

    impl KeepAwakeBackend for Rec {
        fn set_keep_screen_on(&self, e: bool) -> Result<(), String> {
            self.enabled.set(e);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn toggles_keep_screen_on() {
        let b = Rec {
            enabled: Cell::new(false),
            calls: Cell::new(0),
        };
        set_keep_screen_on_with(true, &b).unwrap();
        assert!(b.enabled.get());
        set_keep_screen_on_with(false, &b).unwrap();
        assert!(!b.enabled.get());
    }

    #[test]
    fn tracker_deduplicates_keep_awake_updates() {
        let b = Rec {
            enabled: Cell::new(false),
            calls: Cell::new(0),
        };
        let mut tracker = KeepAwakeTracker::default();
        assert_eq!(tracker.apply(true, &b), Ok(true));
        assert_eq!(tracker.apply(true, &b), Ok(false));
        assert_eq!(tracker.apply(false, &b), Ok(true));
        assert_eq!(tracker.last_enabled(), Some(false));
        assert_eq!(b.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.apply(false, &b), Ok(true));
        assert_eq!(b.calls.get(), 3);
    }
}
