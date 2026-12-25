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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct FlagBackend(Cell<bool>);
    impl ContentProtectionBackend for FlagBackend {
        fn set_content_protected(&self, protected: bool) -> Result<(), String> {
            self.0.set(protected);
            Ok(())
        }
    }

    #[test]
    fn toggles_content_protection() {
        assert!(set_content_protected(true).is_ok());
        let backend = FlagBackend(Cell::new(false));
        set_content_protected_with(true, &backend).unwrap();
        assert!(backend.0.get());
        set_content_protected_with(false, &backend).unwrap();
        assert!(!backend.0.get());
    }
}
