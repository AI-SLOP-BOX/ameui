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

/// Native backlight backend using Linux sysfs backlight devices.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeScreenBrightnessBackend;

fn linux_backlight_dir() -> Option<std::path::PathBuf> {
    let entries = std::fs::read_dir("/sys/class/backlight").ok()?;
    entries.flatten().map(|entry| entry.path()).next()
}

impl ScreenBrightnessBackend for NativeScreenBrightnessBackend {
    fn get_brightness(&self) -> Option<f32> {
        #[cfg(target_os = "linux")]
        {
            let dir = linux_backlight_dir()?;
            let current = std::fs::read_to_string(dir.join("brightness"))
                .ok()?
                .trim()
                .parse::<f32>()
                .ok()?;
            let max = std::fs::read_to_string(dir.join("max_brightness"))
                .ok()?
                .trim()
                .parse::<f32>()
                .ok()?;
            if max <= 0.0 || !current.is_finite() || !max.is_finite() {
                return None;
            }
            Some(clamp_brightness(current / max))
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    fn set_brightness(&self, value: f32) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            let dir = linux_backlight_dir()
                .ok_or_else(|| "no Linux backlight device is available".to_string())?;
            let max = std::fs::read_to_string(dir.join("max_brightness"))
                .map_err(|error| format!("cannot read max_brightness: {error}"))?
                .trim()
                .parse::<f32>()
                .map_err(|error| format!("invalid max_brightness: {error}"))?;
            if max <= 0.0 || !max.is_finite() {
                return Err("invalid max_brightness".to_string());
            }
            let raw = (clamp_brightness(value) * max).round() as u32;
            std::fs::write(dir.join("brightness"), raw.to_string())
                .map_err(|error| format!("cannot write brightness: {error}"))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = value;
            Err("set_screen_brightness is not connected on this platform".to_string())
        }
    }
}

/// Clamps brightness to `0.0..=1.0`, mapping `NaN` to `0.0`.
#[must_use]
pub fn clamp_brightness(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Returns `true` when `value` is finite and within `0.0..=1.0`.
#[must_use]
pub fn is_brightness_valid(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

/// Tracks the last applied clamped brightness to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreenBrightnessTracker {
    last_brightness: Option<f32>,
}

impl ScreenBrightnessTracker {
    /// Returns the last successfully applied brightness, if any.
    #[must_use]
    pub const fn last_brightness(&self) -> Option<f32> {
        self.last_brightness
    }

    /// Dispatches clamped `value` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        value: f32,
        backend: &dyn ScreenBrightnessBackend,
    ) -> Result<bool, String> {
        let clamped = clamp_brightness(value);
        if self.last_brightness == Some(clamped) {
            return Ok(false);
        }
        backend.set_brightness(clamped)?;
        self.last_brightness = Some(clamped);
        Ok(true)
    }

    /// Clears the cached brightness so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_brightness = None;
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
    #[cfg(target_os = "linux")]
    {
        get_screen_brightness_with(&NativeScreenBrightnessBackend)
    }
    #[cfg(not(target_os = "linux"))]
    {
        get_screen_brightness_with(&NoopScreenBrightnessBackend)
    }
}

/// Sets screen brightness (clamped to `0.0..=1.0`) using the default platform backend.
pub fn set_screen_brightness(value: f32) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        set_screen_brightness_with(value, &NativeScreenBrightnessBackend)
    }
    #[cfg(not(target_os = "linux"))]
    {
        set_screen_brightness_with(value, &NoopScreenBrightnessBackend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct MemoryBrightness {
        value: Cell<Option<f32>>,
        calls: Cell<usize>,
    }

    impl ScreenBrightnessBackend for MemoryBrightness {
        fn get_brightness(&self) -> Option<f32> {
            self.value.get()
        }

        fn set_brightness(&self, value: f32) -> Result<(), String> {
            self.value.set(Some(value));
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn clamps_and_roundtrips_brightness() {
        assert_eq!(
            get_screen_brightness_with(&NoopScreenBrightnessBackend),
            None
        );
        assert!(set_screen_brightness_with(0.5, &NoopScreenBrightnessBackend).is_err());
        assert_eq!(clamp_brightness(f32::NAN), 0.0);
        assert_eq!(clamp_brightness(-0.3), 0.0);
        assert_eq!(clamp_brightness(1.8), 1.0);
        assert!(is_brightness_valid(0.5));
        assert!(!is_brightness_valid(1.2));
        assert!(!is_brightness_valid(f32::NAN));

        let backend = MemoryBrightness {
            value: Cell::new(None),
            calls: Cell::new(0),
        };
        set_screen_brightness_with(1.4, &backend).unwrap();
        assert_eq!(get_screen_brightness_with(&backend), Some(1.0));
        set_screen_brightness_with(0.35, &backend).unwrap();
        assert_eq!(get_screen_brightness_with(&backend), Some(0.35));
    }

    #[test]
    fn tracker_deduplicates_clamped_brightness() {
        let backend = MemoryBrightness {
            value: Cell::new(None),
            calls: Cell::new(0),
        };
        let mut tracker = ScreenBrightnessTracker::default();
        assert_eq!(tracker.apply(1.5, &backend), Ok(true));
        assert_eq!(tracker.apply(1.0, &backend), Ok(false));
        assert_eq!(tracker.last_brightness(), Some(1.0));
        assert_eq!(backend.calls.get(), 1);
        tracker.reset();
        assert_eq!(tracker.apply(1.0, &backend), Ok(true));
        assert_eq!(backend.calls.get(), 2);
    }
}
