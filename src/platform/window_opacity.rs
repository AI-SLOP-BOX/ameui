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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingOpacityBackend(Cell<f32>);

    impl WindowOpacityBackend for RecordingOpacityBackend {
        fn set_window_opacity(&self, alpha: f32) -> Result<(), WindowOpacityError> {
            self.0.set(alpha);
            Ok(())
        }
    }

    #[test]
    fn clamps_and_dispatches_window_opacity() {
        let cfg = WindowOpacityConfig::default();
        assert!(!cfg.transparent);
        assert_eq!(cfg.opacity, 1.0);

        assert_eq!(clamp_opacity(-0.5), 0.0);
        assert_eq!(clamp_opacity(1.8), 1.0);
        assert_eq!(clamp_opacity(f32::NAN), 1.0);

        let rec = RecordingOpacityBackend(Cell::new(1.0));
        set_window_opacity(&rec, 0.75).unwrap();
        assert_eq!(rec.0.get(), 0.75);
        set_window_opacity(&rec, 2.0).unwrap();
        assert_eq!(rec.0.get(), 1.0);

        assert_eq!(
            set_window_opacity(&NoopWindowOpacityBackend, 0.5),
            Err(WindowOpacityError::Unsupported)
        );
    }
}
