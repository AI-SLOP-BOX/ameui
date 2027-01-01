//! Screen brightness contract (`UIScreen.brightness` / `screenBrightness`) (#889).

#![warn(clippy::undocumented_unsafe_blocks)]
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

/// Maps Android `WindowManager.LayoutParams.screenBrightness` (`< 0` means
/// the system default) to a clamped brightness.
#[allow(dead_code)]
fn android_brightness_value(raw: f32) -> Option<f32> {
    if raw.is_finite() && raw >= 0.0 {
        Some(clamp_brightness(raw))
    } else {
        None
    }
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
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::MainThreadMarker;
            use objc2_ui_kit::UIScreen;
            let marker = MainThreadMarker::new()?;
            let screen = UIScreen::mainScreen(marker);
            // SAFETY: UIScreen.brightness is a main-thread UIKit property.
            let brightness = unsafe { screen.brightness() };
            Some(clamp_brightness(brightness as f32))
        }
        #[cfg(target_os = "android")]
        {
            android_get_brightness()
        }
        #[cfg(not(any(target_os = "linux", target_os = "ios", target_os = "android")))]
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
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::MainThreadMarker;
            use objc2_ui_kit::UIScreen;
            let marker = MainThreadMarker::new()
                .ok_or_else(|| "UIScreen brightness must be set on the main thread".to_string())?;
            let screen = UIScreen::mainScreen(marker);
            // SAFETY: UIScreen.brightness is a main-thread UIKit property.
            unsafe { screen.setBrightness(clamp_brightness(value) as f64) };
            Ok(())
        }
        #[cfg(target_os = "android")]
        {
            android_set_brightness(value)
        }
        #[cfg(not(any(target_os = "linux", target_os = "ios", target_os = "android")))]
        {
            let _ = value;
            Err("set_screen_brightness is not connected on this platform".to_string())
        }
    }
}

#[cfg(target_os = "android")]
fn with_android_window<T>(
    f: impl FnOnce(&mut jni::Env<'_>, &jni::objects::JObject<'_>) -> Result<T, String>,
) -> Result<T, String> {
    use jni::objects::JObject;
    use jni::{JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return Err("Android JVM or activity pointer is null".to_string());
    }
    // SAFETY: the JVM pointer is owned by the live AndroidApp handle and remains valid for the call.
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr(String);
    impl From<jni::errors::Error> for JniErr {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }
    vm.attach_current_thread(|env| -> Result<T, JniErr> {
        let result = (|| -> Result<T, JniErr> {
            // SAFETY: the activity jobject pointer comes from the live AndroidApp handle.
            let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
            let window = env
                .call_method(
                    &*activity,
                    jni_str!("getWindow"),
                    jni_sig!("()Landroid/view/Window;"),
                    &[],
                )?
                .l()?;
            if window.is_null() {
                return Err(JniErr("Android activity has no window".to_string()));
            }
            f(env, &window).map_err(JniErr)
        })();
        if result.is_err() {
            let _ = crate::platform::clear_and_describe_exception(env);
        }
        result
    })
    .map_err(|error| error.0)
}

#[cfg(target_os = "android")]
fn android_get_brightness() -> Option<f32> {
    use jni::{jni_sig, jni_str};
    with_android_window(|env, window| {
        let lp = env
            .call_method(
                window,
                jni_str!("getAttributes"),
                jni_sig!("()Landroid/view/WindowManager$LayoutParams;"),
                &[],
            )
            .map_err(|e| e.to_string())?
            .l()
            .map_err(|e| e.to_string())?;
        if lp.is_null() {
            return Ok(None);
        }
        let raw = env
            .get_field(&lp, jni_str!("screenBrightness"), jni_sig!("F"))
            .map_err(|e| e.to_string())?
            .f()
            .map_err(|e| e.to_string())?;
        Ok(android_brightness_value(raw))
    })
    .ok()
    .flatten()
}

#[cfg(target_os = "android")]
fn android_set_brightness(value: f32) -> Result<(), String> {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let clamped = clamp_brightness(value);
    with_android_window(|env, window| {
        let lp = env
            .call_method(
                window,
                jni_str!("getAttributes"),
                jni_sig!("()Landroid/view/WindowManager$LayoutParams;"),
                &[],
            )
            .map_err(|e| e.to_string())?
            .l()
            .map_err(|e| e.to_string())?;
        if lp.is_null() {
            return Err("Android window has no LayoutParams".to_string());
        }
        env.set_field(
            &lp,
            jni_str!("screenBrightness"),
            jni_sig!("F"),
            JValue::Float(clamped),
        )
        .map_err(|e| e.to_string())?;
        env.call_method(
            window,
            jni_str!("setAttributes"),
            jni_sig!("(Landroid/view/WindowManager$LayoutParams;)V"),
            &[JValue::Object(&lp)],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })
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
    #[cfg(any(target_os = "linux", target_os = "ios", target_os = "android"))]
    {
        get_screen_brightness_with(&NativeScreenBrightnessBackend)
    }
    #[cfg(not(any(target_os = "linux", target_os = "ios", target_os = "android")))]
    {
        get_screen_brightness_with(&NoopScreenBrightnessBackend)
    }
}

/// Sets screen brightness (clamped to `0.0..=1.0`) using the default platform backend.
pub fn set_screen_brightness(value: f32) -> Result<(), String> {
    #[cfg(any(target_os = "linux", target_os = "ios", target_os = "android"))]
    {
        set_screen_brightness_with(value, &NativeScreenBrightnessBackend)
    }
    #[cfg(not(any(target_os = "linux", target_os = "ios", target_os = "android")))]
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

    #[test]
    fn maps_android_default_brightness_to_none() {
        assert_eq!(android_brightness_value(-1.0), None);
        assert_eq!(android_brightness_value(f32::NAN), None);
        assert_eq!(android_brightness_value(0.4), Some(0.4));
        assert_eq!(android_brightness_value(2.0), Some(1.0));
    }
}
