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

impl WindowShadowConfig {
    /// Shadow enabled configuration (default).
    #[must_use]
    pub const fn enabled() -> Self {
        Self { has_shadow: true }
    }

    /// Shadow disabled configuration (for HUD / custom-shaped windows).
    #[must_use]
    pub const fn disabled() -> Self {
        Self { has_shadow: false }
    }
}

impl Default for WindowShadowConfig {
    fn default() -> Self {
        Self::enabled()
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

impl WindowShadowError {
    /// Returns `true` when the error indicates lack of platform support.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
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

/// Toggles the window shadow based on the backend's current reported state.
///
/// Returns the new shadow state, or `Unsupported` if the backend cannot report
/// its current state or toggle shadows.
pub fn toggle_window_shadow(backend: &dyn WindowShadowBackend) -> Result<bool, WindowShadowError> {
    let current = backend.has_shadow().ok_or(WindowShadowError::Unsupported)?;
    let next = !current;
    backend.set_has_shadow(next)?;
    Ok(next)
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
        assert!(!WindowShadowConfig::disabled().has_shadow);

        let noop = NoopWindowShadowBackend;
        let err = set_window_shadow(&noop, false).unwrap_err();
        assert!(err.is_unsupported());
        assert!(toggle_window_shadow(&noop).unwrap_err().is_unsupported());
        assert_eq!(noop.has_shadow(), None);

        let mock = MockShadowBackend(Cell::new(true));
        set_window_shadow(&mock, false).unwrap();
        assert_eq!(mock.has_shadow(), Some(false));
        assert_eq!(toggle_window_shadow(&mock), Ok(true));
    }
}
