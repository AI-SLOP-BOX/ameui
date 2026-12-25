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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct FlagSplash(Cell<bool>);
    impl SplashScreenBackend for FlagSplash {
        fn hold(&self) {
            self.0.set(true);
        }
        fn hide(&self) {
            self.0.set(false);
        }
    }

    #[test]
    fn holds_and_hides_splash_screen() {
        hold_splash_screen();
        hide_splash_screen();
        let backend = FlagSplash(Cell::new(false));
        hold_splash_screen_with(&backend);
        assert!(backend.0.get());
        hide_splash_screen_with(&backend);
        assert!(!backend.0.get());
    }
}
