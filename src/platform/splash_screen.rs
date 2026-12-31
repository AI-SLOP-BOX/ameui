//! Mobile startup splash screen hold/hide contract (`SplashScreen` / `LaunchScreen`) (#868).
//!
//! Reference adapters: `kotlin/android/AmeSplashScreen.kt` (installs
//! `installSplashScreen()` before `super.onCreate()` and drives
//! `setKeepOnScreenCondition { isHeld }`) and
//! `swift/Mobile/AmeSplashScreen.swift` (fades out the launch overlay once).

/// Host backend contract for keeping the native splash screen visible until first ready frame.
pub trait SplashScreenBackend: Send + Sync {
    fn hold(&self);
    fn hide(&self);
}

type HostSplashScreenBackend = std::sync::Arc<dyn SplashScreenBackend>;

static HOST_SPLASH_SCREEN_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostSplashScreenBackend>>,
> = std::sync::OnceLock::new();

fn host_splash_screen_slot() -> &'static std::sync::Mutex<Option<HostSplashScreenBackend>> {
    HOST_SPLASH_SCREEN_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_splash_screen_backend() -> Option<HostSplashScreenBackend> {
    let slot = host_splash_screen_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host splash screen backend (for example an
/// Android `SplashScreen` or iOS `LaunchScreen` storyboard shim). Registering
/// `None` clears the host backend, causing [`NativeSplashScreenBackend`] to
/// become a no-op.
pub fn register_host_splash_screen_backend(
    backend: Option<std::sync::Arc<dyn SplashScreenBackend>>,
) {
    if let Ok(mut slot) = host_splash_screen_slot().lock() {
        *slot = backend;
    }
}

/// Native splash screen backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards hold and hide calls.
/// - No adapter registered: no-op.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSplashScreenBackend;

impl SplashScreenBackend for NativeSplashScreenBackend {
    fn hold(&self) {
        if let Some(backend) = host_splash_screen_backend() {
            backend.hold();
        }
    }

    fn hide(&self) {
        if let Some(backend) = host_splash_screen_backend() {
            backend.hide();
        }
    }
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
    hold_splash_screen_with(&NativeSplashScreenBackend);
}

/// Hides the native splash screen using the default platform backend.
pub fn hide_splash_screen() {
    hide_splash_screen_with(&NativeSplashScreenBackend);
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

    /// Unconditionally hides the splash screen so an app can never remain
    /// stuck when `hold` was skipped or the tracker was out of sync.
    pub fn release(&mut self, backend: &dyn SplashScreenBackend) {
        backend.hide();
        self.held = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct FlagSplash {
        held: AtomicBool,
        calls: AtomicUsize,
    }
    impl SplashScreenBackend for FlagSplash {
        fn hold(&self) {
            self.held.store(true, Ordering::SeqCst);
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
        fn hide(&self) {
            self.held.store(false, Ordering::SeqCst);
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn holds_and_hides_splash_screen() {
        hold_splash_screen();
        hide_splash_screen();
        let backend = FlagSplash {
            held: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
        };
        hold_splash_screen_with(&backend);
        assert!(backend.held.load(Ordering::SeqCst));
        hide_splash_screen_with(&backend);
        assert!(!backend.held.load(Ordering::SeqCst));
    }

    #[test]
    fn tracker_deduplicates_splash_transitions() {
        let backend = FlagSplash {
            held: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
        };
        let mut tracker = SplashScreenTracker::default();
        assert!(!tracker.hide(&backend));
        assert!(tracker.hold(&backend));
        assert!(!tracker.hold(&backend));
        assert!(tracker.is_held());
        assert!(tracker.hide(&backend));
        assert!(!tracker.is_held());
        assert_eq!(backend.calls.load(Ordering::SeqCst), 2);
    }
}

#[cfg(test)]
mod release_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingSplash(AtomicUsize);
    impl SplashScreenBackend for CountingSplash {
        fn hold(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
        fn hide(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn release_hides_even_when_not_held() {
        let backend = CountingSplash(AtomicUsize::new(0));
        let mut tracker = SplashScreenTracker::default();
        tracker.release(&backend);
        assert_eq!(backend.0.load(Ordering::SeqCst), 1);
        assert!(!tracker.is_held());
    }

    #[test]
    fn host_backend_can_re_register_during_callbacks_without_deadlock() {
        struct Reentrant;
        impl SplashScreenBackend for Reentrant {
            fn hold(&self) {
                register_host_splash_screen_backend(None);
            }
            fn hide(&self) {
                register_host_splash_screen_backend(None);
            }
        }
        let native = NativeSplashScreenBackend;
        register_host_splash_screen_backend(Some(std::sync::Arc::new(Reentrant)));
        native.hold();
        register_host_splash_screen_backend(Some(std::sync::Arc::new(Reentrant)));
        native.hide();
        register_host_splash_screen_backend(None);
    }
}
