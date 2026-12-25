//! Window drop-shadow toggle contract for frameless and HUD windows.
//!
//! Best-effort per platform: custom-shaped, frameless, or floating overlay
//! windows can request disabling or enabling the OS-drawn shadow.

/// Window shadow descriptor option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowShadowConfig {
    /// Whether the OS should draw a drop shadow around the window.
    pub has_shadow: bool,
}

impl Default for WindowShadowConfig {
    fn default() -> Self {
        Self { has_shadow: true }
    }
}

/// Errors returned when toggling window shadows on the host backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowShadowError {
    /// The platform does not allow toggling window shadows at runtime.
    Unsupported,
    /// Host backend returned an error message.
    Backend(String),
}

/// Host backend contract for toggling OS window drop shadows.
pub trait WindowShadowBackend {
    /// Applies the requested `has_shadow` setting to the current window.
    fn set_has_shadow(&self, has_shadow: bool) -> Result<(), WindowShadowError>;

    /// Returns the last known shadow state, if reported by the host.
    fn has_shadow(&self) -> Option<bool> {
        None
    }
}

/// Default no-op backend returning `Unsupported` on shadow changes.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWindowShadowBackend;

impl WindowShadowBackend for NoopWindowShadowBackend {
    fn set_has_shadow(&self, _has_shadow: bool) -> Result<(), WindowShadowError> {
        Err(WindowShadowError::Unsupported)
    }
}

/// Applies `has_shadow` through `backend`.
pub fn set_window_shadow(
    backend: &dyn WindowShadowBackend,
    has_shadow: bool,
) -> Result<(), WindowShadowError> {
    backend.set_has_shadow(has_shadow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct MockShadowBackend(Cell<bool>);

    impl WindowShadowBackend for MockShadowBackend {
        fn set_has_shadow(&self, has_shadow: bool) -> Result<(), WindowShadowError> {
            self.0.set(has_shadow);
            Ok(())
        }

        fn has_shadow(&self) -> Option<bool> {
            Some(self.0.get())
        }
    }

    #[test]
    fn toggles_window_shadow_and_defaults_enabled() {
        assert!(WindowShadowConfig::default().has_shadow);

        let noop = NoopWindowShadowBackend;
        assert_eq!(
            set_window_shadow(&noop, false),
            Err(WindowShadowError::Unsupported)
        );
        assert_eq!(noop.has_shadow(), None);

        let mock = MockShadowBackend(Cell::new(true));
        set_window_shadow(&mock, false).unwrap();
        assert_eq!(mock.has_shadow(), Some(false));
    }
}
