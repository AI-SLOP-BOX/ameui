//! App icon badge count contract (`setBadgeCount` / `NSDockTile`) (#870).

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
    set_app_badge_count_with(count, &NoopAppBadgeBackend)
}

/// Clears the app icon badge count using the default platform backend.
pub fn clear_app_badge() -> Result<(), String> {
    clear_app_badge_with(&NoopAppBadgeBackend)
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
}
