//! Screen brightness contract (`UIScreen.brightness` / `screenBrightness`) (#889).

/// Host backend contract for reading and temporarily adjusting screen brightness.
pub trait ScreenBrightnessBackend {
    /// Returns the current normalized brightness in `0.0..=1.0`, or `None` if unavailable.
    fn get_brightness(&self) -> Option<f32>;

    /// Sets the active window/activity brightness clamped to `0.0..=1.0`.
    fn set_brightness(&self, value: f32) -> Result<(), String>;
}

/// Default no-op backend returning `None` / unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopScreenBrightnessBackend;

impl ScreenBrightnessBackend for NoopScreenBrightnessBackend {
    fn get_brightness(&self) -> Option<f32> {
        None
    }

    fn set_brightness(&self, _value: f32) -> Result<(), String> {
        Err("set_screen_brightness is not connected on this platform".to_string())
    }
}

/// Clamps brightness to `0.0..=1.0`, mapping `NaN` to `0.0`.
pub fn clamp_brightness(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Reads screen brightness via `backend`.
pub fn get_screen_brightness_with(backend: &dyn ScreenBrightnessBackend) -> Option<f32> {
    backend.get_brightness().map(clamp_brightness)
}

/// Sets clamped screen brightness via `backend`.
pub fn set_screen_brightness_with(
    value: f32,
    backend: &dyn ScreenBrightnessBackend,
) -> Result<(), String> {
    backend.set_brightness(clamp_brightness(value))
}

/// Reads screen brightness using the default platform backend.
pub fn get_screen_brightness() -> Option<f32> {
    get_screen_brightness_with(&NoopScreenBrightnessBackend)
}

/// Sets screen brightness (clamped to `0.0..=1.0`) using the default platform backend.
pub fn set_screen_brightness(value: f32) -> Result<(), String> {
    set_screen_brightness_with(value, &NoopScreenBrightnessBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct MemoryBrightness(Cell<Option<f32>>);

    impl ScreenBrightnessBackend for MemoryBrightness {
        fn get_brightness(&self) -> Option<f32> {
            self.0.get()
        }

        fn set_brightness(&self, value: f32) -> Result<(), String> {
            self.0.set(Some(value));
            Ok(())
        }
    }

    #[test]
    fn clamps_and_roundtrips_brightness() {
        assert_eq!(get_screen_brightness(), None);
        assert!(set_screen_brightness(0.5).is_err());
        assert_eq!(clamp_brightness(f32::NAN), 0.0);
        assert_eq!(clamp_brightness(-0.3), 0.0);
        assert_eq!(clamp_brightness(1.8), 1.0);

        let backend = MemoryBrightness(Cell::new(None));
        set_screen_brightness_with(1.4, &backend).unwrap();
        assert_eq!(get_screen_brightness_with(&backend), Some(1.0));
        set_screen_brightness_with(0.35, &backend).unwrap();
        assert_eq!(get_screen_brightness_with(&backend), Some(0.35));
    }
}
