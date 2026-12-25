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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingHittestBackend(Cell<bool>);

    impl CursorHittestBackend for RecordingHittestBackend {
        fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), CursorHittestError> {
            self.0.set(ignore);
            Ok(())
        }
    }

    #[test]
    fn dispatches_ignore_cursor_events() {
        assert_eq!(
            set_ignore_cursor_events(&NoopCursorHittestBackend, true),
            Err(CursorHittestError::Unsupported)
        );
        let rec = RecordingHittestBackend(Cell::new(false));
        set_ignore_cursor_events(&rec, true).unwrap();
        assert!(rec.0.get());
    }
}
