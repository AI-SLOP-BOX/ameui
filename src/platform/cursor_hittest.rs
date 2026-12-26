//! Click-through / `ignore_cursor_events` contract for overlay windows.
//!
//! Maps to winit's `Window::set_cursor_hittest(!ignore)` on desktop platforms
//! so pointer events can pass through floating HUDs and annotation overlays.

/// Errors returned when changing window cursor hit-testing behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CursorHittestError {
    /// Cursor hit-test toggling is unsupported on the current platform.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

impl CursorHittestError {
    /// Returns `true` when click-through toggling is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for toggling click-through window behavior.
pub trait CursorHittestBackend {
    /// Enables (`true`) or disables (`false`) ignoring pointer events on this window.
    fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), CursorHittestError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopCursorHittestBackend;

impl CursorHittestBackend for NoopCursorHittestBackend {
    fn set_ignore_cursor_events(&self, _ignore: bool) -> Result<(), CursorHittestError> {
        Err(CursorHittestError::Unsupported)
    }
}

/// Forwards a click-through toggle to `backend`.
pub fn set_ignore_cursor_events(
    backend: &dyn CursorHittestBackend,
    ignore: bool,
) -> Result<(), CursorHittestError> {
    backend.set_ignore_cursor_events(ignore)
}

/// Enables click-through mode so pointer events pass through the window.
pub fn enable_click_through(backend: &dyn CursorHittestBackend) -> Result<(), CursorHittestError> {
    set_ignore_cursor_events(backend, true)
}

/// Disables click-through mode so the window receives pointer events normally.
pub fn disable_click_through(backend: &dyn CursorHittestBackend) -> Result<(), CursorHittestError> {
    set_ignore_cursor_events(backend, false)
}

/// Tracks the last applied click-through state to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorHittestTracker {
    last_ignore: Option<bool>,
}

impl CursorHittestTracker {
    /// Returns the last successfully applied `ignore_cursor_events` value, if any.
    #[must_use]
    pub const fn last_ignore(&self) -> Option<bool> {
        self.last_ignore
    }

    /// Dispatches `ignore` to `backend` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        backend: &dyn CursorHittestBackend,
        ignore: bool,
    ) -> Result<bool, CursorHittestError> {
        if self.last_ignore == Some(ignore) {
            return Ok(false);
        }
        backend.set_ignore_cursor_events(ignore)?;
        self.last_ignore = Some(ignore);
        Ok(true)
    }

    /// Clears the cached state so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_ignore = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingHittestBackend {
        last: Cell<bool>,
        calls: Cell<usize>,
    }

    impl CursorHittestBackend for RecordingHittestBackend {
        fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), CursorHittestError> {
            self.last.set(ignore);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn dispatches_ignore_cursor_events() {
        let err = set_ignore_cursor_events(&NoopCursorHittestBackend, true).unwrap_err();
        assert!(err.is_unsupported());

        let rec = RecordingHittestBackend {
            last: Cell::new(false),
            calls: Cell::new(0),
        };
        enable_click_through(&rec).unwrap();
        assert!(rec.last.get());
        disable_click_through(&rec).unwrap();
        assert!(!rec.last.get());
        assert_eq!(rec.calls.get(), 2);
    }

    #[test]
    fn tracker_deduplicates_click_through_toggles() {
        let rec = RecordingHittestBackend {
            last: Cell::new(false),
            calls: Cell::new(0),
        };
        let mut tracker = CursorHittestTracker::default();
        assert_eq!(tracker.apply(&rec, true), Ok(true));
        assert_eq!(tracker.apply(&rec, true), Ok(false));
        assert_eq!(tracker.apply(&rec, false), Ok(true));
        assert_eq!(tracker.last_ignore(), Some(false));
        assert_eq!(rec.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.last_ignore(), None);
        assert_eq!(tracker.apply(&rec, false), Ok(true));
        assert_eq!(rec.calls.get(), 3);
    }
}
