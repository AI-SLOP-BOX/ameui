//! Window opacity and transparency configuration contract.
//!
//! Supports `transparent` window descriptor options and clamped runtime
//! `set_window_opacity(alpha)` requests for overlays and floating HUD windows.

/// Window transparency descriptor options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowOpacityConfig {
    /// Whether the window surface requests a transparent background.
    pub transparent: bool,
    /// Overall window opacity clamped to `0.0..=1.0`.
    pub opacity: f32,
}

impl Default for WindowOpacityConfig {
    fn default() -> Self {
        Self {
            transparent: false,
            opacity: 1.0,
        }
    }
}

impl WindowOpacityConfig {
    /// Returns a copy with `opacity` sanitized into `0.0..=1.0`.
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            transparent: self.transparent,
            opacity: clamp_opacity(self.opacity),
        }
    }

    /// Returns `true` when either background transparency or reduced opacity is requested.
    #[must_use]
    pub fn is_translucent(&self) -> bool {
        self.transparent || clamp_opacity(self.opacity) < 1.0
    }
}

/// Clamps an opacity value into `0.0..=1.0`, mapping `NaN` to `1.0`.
#[must_use]
pub fn clamp_opacity(alpha: f32) -> f32 {
    if alpha.is_nan() {
        return 1.0;
    }
    alpha.clamp(0.0, 1.0)
}

/// Errors reported when applying window opacity on the host backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowOpacityError {
    /// Runtime opacity adjustments are unsupported on the current platform.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

impl WindowOpacityError {
    /// Returns `true` when the platform does not support runtime opacity updates.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for setting overall window opacity.
pub trait WindowOpacityBackend {
    /// Sets overall window opacity in `0.0..=1.0`.
    fn set_window_opacity(&self, alpha: f32) -> Result<(), WindowOpacityError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWindowOpacityBackend;

impl WindowOpacityBackend for NoopWindowOpacityBackend {
    fn set_window_opacity(&self, _alpha: f32) -> Result<(), WindowOpacityError> {
        Err(WindowOpacityError::Unsupported)
    }
}

/// Clamps `alpha` to `0.0..=1.0` and forwards it to `backend`.
pub fn set_window_opacity(
    backend: &dyn WindowOpacityBackend,
    alpha: f32,
) -> Result<(), WindowOpacityError> {
    backend.set_window_opacity(clamp_opacity(alpha))
}

/// Tracks the last applied window opacity to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowOpacityTracker {
    last_opacity: Option<f32>,
}

impl WindowOpacityTracker {
    /// Returns the last successfully applied opacity, if any.
    #[must_use]
    pub const fn last_opacity(&self) -> Option<f32> {
        self.last_opacity
    }

    /// Clamps `alpha` and forwards it only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        backend: &dyn WindowOpacityBackend,
        alpha: f32,
    ) -> Result<bool, WindowOpacityError> {
        let clamped = clamp_opacity(alpha);
        if self.last_opacity == Some(clamped) {
            return Ok(false);
        }
        backend.set_window_opacity(clamped)?;
        self.last_opacity = Some(clamped);
        Ok(true)
    }

    /// Clears the cached opacity so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_opacity = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingOpacityBackend {
        last: Cell<f32>,
        calls: Cell<usize>,
    }

    impl WindowOpacityBackend for RecordingOpacityBackend {
        fn set_window_opacity(&self, alpha: f32) -> Result<(), WindowOpacityError> {
            self.last.set(alpha);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn clamps_and_dispatches_window_opacity() {
        let cfg = WindowOpacityConfig::default();
        assert!(!cfg.transparent);
        assert_eq!(cfg.opacity, 1.0);
        assert!(!cfg.is_translucent());

        let dirty = WindowOpacityConfig {
            transparent: false,
            opacity: f32::NAN,
        };
        assert_eq!(dirty.sanitized().opacity, 1.0);
        assert!(!dirty.is_translucent());

        let hud = WindowOpacityConfig {
            transparent: false,
            opacity: 0.8,
        };
        assert!(hud.is_translucent());

        assert_eq!(clamp_opacity(-0.5), 0.0);
        assert_eq!(clamp_opacity(1.8), 1.0);
        assert_eq!(clamp_opacity(f32::NAN), 1.0);

        let rec = RecordingOpacityBackend {
            last: Cell::new(1.0),
            calls: Cell::new(0),
        };
        set_window_opacity(&rec, 0.75).unwrap();
        assert_eq!(rec.last.get(), 0.75);
        set_window_opacity(&rec, 2.0).unwrap();
        assert_eq!(rec.last.get(), 1.0);

        let err = set_window_opacity(&NoopWindowOpacityBackend, 0.5).unwrap_err();
        assert!(err.is_unsupported());
    }

    #[test]
    fn tracker_deduplicates_opacity_updates() {
        let rec = RecordingOpacityBackend {
            last: Cell::new(1.0),
            calls: Cell::new(0),
        };
        let mut tracker = WindowOpacityTracker::default();
        assert_eq!(tracker.apply(&rec, 0.5), Ok(true));
        assert_eq!(tracker.apply(&rec, 0.5), Ok(false));
        assert_eq!(tracker.apply(&rec, 1.5), Ok(true));
        assert_eq!(tracker.apply(&rec, f32::NAN), Ok(false));
        assert_eq!(tracker.last_opacity(), Some(1.0));
        assert_eq!(rec.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.last_opacity(), None);
        assert_eq!(tracker.apply(&rec, 1.0), Ok(true));
        assert_eq!(rec.calls.get(), 3);
    }
}
