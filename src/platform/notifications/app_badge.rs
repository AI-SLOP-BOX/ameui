//! App icon badge count contract (`setBadgeCount` / `NSDockTile`) (#870).

#![warn(clippy::undocumented_unsafe_blocks)]
/// Host backend contract for updating or clearing the OS app icon badge count.
pub trait AppBadgeBackend {
    fn set_badge_count(&self, count: Option<u32>) -> Result<(), String>;
}

/// Default no-op backend for unsupported platforms.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAppBadgeBackend;

impl AppBadgeBackend for NoopAppBadgeBackend {
    fn set_badge_count(&self, _count: Option<u32>) -> Result<(), String> {
        Ok(())
    }
}

/// Native app-icon badge backend.
///
/// On macOS the badge is applied to the process's own `NSDockTile` through
/// AppKit. On iOS it uses `UNUserNotificationCenter.setBadgeCount:` on iOS 16+
/// and falls back to `UIApplication.setApplicationIconBadgeNumber:` on older
/// systems; the app must have been granted `UNAuthorizationOptions.badge`
/// authorization for the badge to appear on the home screen. Other desktop
/// hosts do not expose a generic CLI badge API, so the native backend reports
/// an explicit unsupported error and callers fall back to
/// [`NoopAppBadgeBackend`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeAppBadgeBackend;

impl AppBadgeBackend for NativeAppBadgeBackend {
    fn set_badge_count(&self, count: Option<u32>) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSApplication;
            use objc2_foundation::{MainThreadMarker, NSString};
            let Some(mtm) = MainThreadMarker::new() else {
                // AppKit UI objects must be touched on the main thread; when the
                // host calls from a worker thread, treat the cosmetic update as
                // a no-op instead of failing the application.
                return Ok(());
            };
            let app = NSApplication::sharedApplication(mtm);
            let label = count
                .filter(|n| *n > 0)
                .map(|n| NSString::from_str(&n.to_string()));
            unsafe {
                // SAFETY: AppKit UI updates run on the main thread.
                app.dockTile().setBadgeLabel(label.as_deref());
            }
            Ok(())
        }
        #[cfg(target_os = "ios")]
        {
            use objc2::msg_send;
            use objc2_foundation::MainThreadMarker;
            use objc2_ui_kit::UIApplication;
            use objc2_user_notifications::UNUserNotificationCenter;
            let Some(mtm) = MainThreadMarker::new() else {
                return Ok(());
            };
            let badge = count.filter(|n| *n > 0).map_or(0, |n| n as isize);
            unsafe {
                // SAFETY: badge updates run on the main thread and the selector is checked with respondsToSelector.
                let center = UNUserNotificationCenter::currentNotificationCenter();
                let selector = objc2::sel!(setBadgeCount:withCompletionHandler:);
                let responds: bool = msg_send![&*center, respondsToSelector: selector];
                if responds {
                    center.setBadgeCount_withCompletionHandler(badge, None);
                } else {
                    #[allow(deprecated)]
                    UIApplication::sharedApplication(mtm).setApplicationIconBadgeNumber(badge);
                }
            }
            Ok(())
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        {
            let _ = count;
            Err("native app badge is not connected on this platform".to_string())
        }
    }
}

/// Returns `true` when the native OS app badge backend is compiled in.
#[must_use]
pub const fn app_badge_supported_for_os(os: &str) -> bool {
    matches!(os.as_bytes(), b"macos" | b"ios")
}

/// Returns the default platform badge backend for the current target.
#[must_use]
pub fn default_app_badge_backend() -> &'static (dyn AppBadgeBackend + Sync) {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        &NativeAppBadgeBackend
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        &NoopAppBadgeBackend
    }
}

/// Normalizes `Some(0)` to `None` (clear badge) and forwards to `backend`.
pub fn set_app_badge_count_with(
    count: Option<u32>,
    backend: &dyn AppBadgeBackend,
) -> Result<(), String> {
    let normalized = count.filter(|n| *n > 0);
    backend.set_badge_count(normalized)
}

/// Clears the app icon badge count via `backend`.
pub fn clear_app_badge_with(backend: &dyn AppBadgeBackend) -> Result<(), String> {
    set_app_badge_count_with(None, backend)
}

/// Updates or clears the app icon badge count using the default platform backend.
pub fn set_app_badge_count(count: Option<u32>) -> Result<(), String> {
    set_app_badge_count_with(count, default_app_badge_backend())
}

/// Clears the app icon badge count using the default platform backend.
pub fn clear_app_badge() -> Result<(), String> {
    clear_app_badge_with(default_app_badge_backend())
}

/// Clears any native app badge during application shutdown.
pub fn shutdown_app_badge() -> Result<(), String> {
    clear_app_badge()
}

/// Tracks the last applied normalized badge count to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppBadgeTracker {
    last_count: Option<Option<u32>>,
}

impl AppBadgeTracker {
    /// Returns the last successfully applied normalized badge count, if any.
    #[must_use]
    pub const fn last_count(&self) -> Option<Option<u32>> {
        self.last_count
    }

    /// Normalizes `Some(0)` to `None` and dispatches only when the value changes.
    pub fn apply(
        &mut self,
        count: Option<u32>,
        backend: &dyn AppBadgeBackend,
    ) -> Result<bool, String> {
        let normalized = count.filter(|n| *n > 0);
        if self.last_count == Some(normalized) {
            return Ok(false);
        }
        backend.set_badge_count(normalized)?;
        self.last_count = Some(normalized);
        Ok(true)
    }

    /// Clears the cached state so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_count = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingBadge {
        last: Cell<Option<u32>>,
        calls: Cell<usize>,
    }

    impl AppBadgeBackend for RecordingBadge {
        fn set_badge_count(&self, count: Option<u32>) -> Result<(), String> {
            self.last.set(count);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn normalizes_zero_to_none_and_updates_badge() {
        assert!(set_app_badge_count(Some(5)).is_ok());
        assert!(clear_app_badge().is_ok());
        let backend = RecordingBadge {
            last: Cell::new(None),
            calls: Cell::new(0),
        };
        set_app_badge_count_with(Some(7), &backend).unwrap();
        assert_eq!(backend.last.get(), Some(7));
        set_app_badge_count_with(Some(0), &backend).unwrap();
        assert_eq!(backend.last.get(), None);
        clear_app_badge_with(&backend).unwrap();
        assert_eq!(backend.last.get(), None);
    }

    #[test]
    fn tracker_deduplicates_normalized_badge_counts() {
        let backend = RecordingBadge {
            last: Cell::new(None),
            calls: Cell::new(0),
        };
        let mut tracker = AppBadgeTracker::default();
        assert_eq!(tracker.apply(Some(3), &backend), Ok(true));
        assert_eq!(tracker.apply(Some(3), &backend), Ok(false));
        assert_eq!(tracker.apply(Some(0), &backend), Ok(true));
        assert_eq!(tracker.apply(None, &backend), Ok(false));
        assert_eq!(tracker.last_count(), Some(None));
        assert_eq!(backend.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.apply(None, &backend), Ok(true));
        assert_eq!(backend.calls.get(), 3);
    }

    #[test]
    fn supports_only_macos_and_ios_and_clears_on_shutdown() {
        assert!(app_badge_supported_for_os("macos"));
        assert!(app_badge_supported_for_os("ios"));
        assert!(!app_badge_supported_for_os("windows"));
        assert!(!app_badge_supported_for_os("linux"));
        assert!(!app_badge_supported_for_os(""));

        let backend = RecordingBadge {
            last: Cell::new(Some(4)),
            calls: Cell::new(0),
        };
        clear_app_badge_with(&backend).unwrap();
        assert_eq!(backend.last.get(), None);
        // Default badge calls must not fail on headless hosts.
        assert!(set_app_badge_count(Some(2)).is_ok());
        assert!(shutdown_app_badge().is_ok());
    }
}
