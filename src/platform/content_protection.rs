//! Screen-capture protection / app-switcher privacy shield contract (`FLAG_SECURE`) (#871).

/// Host backend contract for protecting sensitive window content from screenshots/switchers.
pub trait ContentProtectionBackend {
    fn set_content_protected(&self, protected: bool) -> Result<(), String>;
}

/// Default no-op backend when content protection is not supported.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopContentProtectionBackend;

impl ContentProtectionBackend for NoopContentProtectionBackend {
    fn set_content_protected(&self, _protected: bool) -> Result<(), String> {
        Ok(())
    }
}

/// Updates content protection via `backend`.
pub fn set_content_protected_with(
    protected: bool,
    backend: &dyn ContentProtectionBackend,
) -> Result<(), String> {
    backend.set_content_protected(protected)
}

/// Updates content protection using the default platform backend.
pub fn set_content_protected(protected: bool) -> Result<(), String> {
    set_content_protected_with(protected, &NoopContentProtectionBackend)
}

/// Tracks the last applied content-protection state to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentProtectionTracker {
    last_protected: Option<bool>,
}

impl ContentProtectionTracker {
    /// Returns the last successfully applied protection flag, if any.
    #[must_use]
    pub const fn last_protected(&self) -> Option<bool> {
        self.last_protected
    }

    /// Dispatches `protected` to `backend` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        protected: bool,
        backend: &dyn ContentProtectionBackend,
    ) -> Result<bool, String> {
        if self.last_protected == Some(protected) {
            return Ok(false);
        }
        backend.set_content_protected(protected)?;
        self.last_protected = Some(protected);
        Ok(true)
    }

    /// Clears the cached state so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_protected = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct FlagBackend {
        protected: Cell<bool>,
        calls: Cell<usize>,
    }

    impl ContentProtectionBackend for FlagBackend {
        fn set_content_protected(&self, protected: bool) -> Result<(), String> {
            self.protected.set(protected);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn toggles_content_protection() {
        assert!(set_content_protected(true).is_ok());
        let backend = FlagBackend {
            protected: Cell::new(false),
            calls: Cell::new(0),
        };
        set_content_protected_with(true, &backend).unwrap();
        assert!(backend.protected.get());
        set_content_protected_with(false, &backend).unwrap();
        assert!(!backend.protected.get());
    }

    #[test]
    fn tracker_deduplicates_protection_updates() {
        let backend = FlagBackend {
            protected: Cell::new(false),
            calls: Cell::new(0),
        };
        let mut tracker = ContentProtectionTracker::default();
        assert_eq!(tracker.apply(true, &backend), Ok(true));
        assert_eq!(tracker.apply(true, &backend), Ok(false));
        assert_eq!(tracker.apply(false, &backend), Ok(true));
        assert_eq!(tracker.last_protected(), Some(false));
        assert_eq!(backend.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.apply(false, &backend), Ok(true));
        assert_eq!(backend.calls.get(), 3);
    }
}
