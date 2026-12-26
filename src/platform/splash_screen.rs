//! Mobile startup splash screen hold/hide contract (`SplashScreen` / `LaunchScreen`) (#868).

/// Host backend contract for keeping the native splash screen visible until first ready frame.
pub trait SplashScreenBackend {
    fn hold(&self);
    fn hide(&self);
}

/// Default no-op backend on desktop/headless targets.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSplashScreenBackend;

impl SplashScreenBackend for NoopSplashScreenBackend {
    fn hold(&self) {}
    fn hide(&self) {}
}

/// Holds the native splash screen via `backend`.
pub fn hold_splash_screen_with(backend: &dyn SplashScreenBackend) {
    backend.hold();
}

/// Hides the native splash screen via `backend`.
pub fn hide_splash_screen_with(backend: &dyn SplashScreenBackend) {
    backend.hide();
}

/// Holds the native splash screen using the default platform backend.
pub fn hold_splash_screen() {
    hold_splash_screen_with(&NoopSplashScreenBackend);
}

/// Hides the native splash screen using the default platform backend.
pub fn hide_splash_screen() {
    hide_splash_screen_with(&NoopSplashScreenBackend);
}

/// Tracks splash screen hold state so `hold` and `hide` are only dispatched on transitions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SplashScreenTracker {
    held: bool,
}

impl SplashScreenTracker {
    /// Returns `true` while the splash screen is currently held visible.
    #[must_use]
    pub const fn is_held(&self) -> bool {
        self.held
    }

    /// Holds the splash screen if not already held; returns `true` if dispatched.
    pub fn hold(&mut self, backend: &dyn SplashScreenBackend) -> bool {
        if self.held {
            return false;
        }
        backend.hold();
        self.held = true;
        true
    }

    /// Hides the splash screen if currently held; returns `true` if dispatched.
    pub fn hide(&mut self, backend: &dyn SplashScreenBackend) -> bool {
        if !self.held {
            return false;
        }
        backend.hide();
        self.held = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct FlagSplash {
        held: Cell<bool>,
        calls: Cell<usize>,
    }
    impl SplashScreenBackend for FlagSplash {
        fn hold(&self) {
            self.held.set(true);
            self.calls.set(self.calls.get() + 1);
        }
        fn hide(&self) {
            self.held.set(false);
            self.calls.set(self.calls.get() + 1);
        }
    }

    #[test]
    fn holds_and_hides_splash_screen() {
        hold_splash_screen();
        hide_splash_screen();
        let backend = FlagSplash {
            held: Cell::new(false),
            calls: Cell::new(0),
        };
        hold_splash_screen_with(&backend);
        assert!(backend.held.get());
        hide_splash_screen_with(&backend);
        assert!(!backend.held.get());
    }

    #[test]
    fn tracker_deduplicates_splash_transitions() {
        let backend = FlagSplash {
            held: Cell::new(false),
            calls: Cell::new(0),
        };
        let mut tracker = SplashScreenTracker::default();
        assert!(!tracker.hide(&backend));
        assert!(tracker.hold(&backend));
        assert!(!tracker.hold(&backend));
        assert!(tracker.is_held());
        assert!(tracker.hide(&backend));
        assert!(!tracker.is_held());
        assert_eq!(backend.calls.get(), 2);
    }
}
