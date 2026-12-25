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

/// Updates or clears the app icon badge count using the default platform backend.
pub fn set_app_badge_count(count: Option<u32>) -> Result<(), String> {
    set_app_badge_count_with(count, &NoopAppBadgeBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingBadge(Cell<Option<u32>>);
    impl AppBadgeBackend for RecordingBadge {
        fn set_badge_count(&self, count: Option<u32>) -> Result<(), String> {
            self.0.set(count);
            Ok(())
        }
    }

    #[test]
    fn normalizes_zero_to_none_and_updates_badge() {
        assert!(set_app_badge_count(Some(5)).is_ok());
        let backend = RecordingBadge(Cell::new(None));
        set_app_badge_count_with(Some(7), &backend).unwrap();
        assert_eq!(backend.0.get(), Some(7));
        set_app_badge_count_with(Some(0), &backend).unwrap();
        assert_eq!(backend.0.get(), None);
    }
}
