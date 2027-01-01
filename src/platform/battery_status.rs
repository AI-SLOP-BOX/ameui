//! Battery level and charging state query contract.
//!
//! Covers Windows `GetSystemPowerStatus`, macOS `IOPSCopyPowerSourcesInfo`,
//! iOS `UIDevice.batteryLevel`, Android `BatteryManager`, and Linux UPower /
//! `/sys/class/power_supply`.

#![warn(clippy::undocumented_unsafe_blocks)]
/// Snapshot of the host device's battery status.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BatteryStatus {
    /// Charge fraction in `0.0..=1.0`, when known.
    pub level: Option<f32>,
    /// Whether the device is currently charging or on AC power.
    pub charging: bool,
}

impl BatteryStatus {
    /// Returns a copy with `level` clamped to `0.0..=1.0` and non-finite values mapped to `None`.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let level = self
            .level
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 1.0));
        Self {
            level,
            charging: self.charging,
        }
    }

    /// Returns the charge level rounded to an integer percentage in `0..=100`, when known.
    #[must_use]
    pub fn percentage(&self) -> Option<u8> {
        let level = self.sanitized().level?;
        Some((level * 100.0).round() as u8)
    }

    /// Returns `true` when discharging and the known charge level is at or below `threshold`.
    #[must_use]
    pub fn is_low(&self, threshold: f32) -> bool {
        if self.charging || !threshold.is_finite() {
            return false;
        }
        let Some(level) = self.sanitized().level else {
            return false;
        };
        level <= threshold.clamp(0.0, 1.0)
    }
}

/// Host backend contract for querying battery level and charging status.
pub trait BatteryStatusBackend {
    /// Returns the current battery status, or `None` when unavailable (e.g. desktop).
    fn battery_status(&self) -> Option<BatteryStatus>;
}

/// Default no-op backend returning `None`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopBatteryStatusBackend;

impl BatteryStatusBackend for NoopBatteryStatusBackend {
    fn battery_status(&self) -> Option<BatteryStatus> {
        None
    }
}

/// Native battery status backend using the Linux sysfs power-supply interface.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBatteryStatusBackend;

/// Maps a raw `UIDevice.batteryLevel` value (`-1.0` means unknown) to a fraction.
#[allow(dead_code)]
fn ios_battery_level(raw: f32) -> Option<f32> {
    if raw.is_finite() && raw >= 0.0 {
        Some(raw)
    } else {
        None
    }
}

/// Maps a raw `UIDevice.batteryState` code (`2` charging, `3` full) to charging.
#[allow(dead_code)]
fn ios_battery_charging(state: i64) -> bool {
    matches!(state, 2 | 3)
}

/// Maps `BatteryManager.BATTERY_PROPERTY_CAPACITY` (`0..=100`) to a fraction.
#[allow(dead_code)]
fn android_battery_level(capacity: i32) -> Option<f32> {
    if (0..=100).contains(&capacity) {
        Some(capacity as f32 / 100.0)
    } else {
        None
    }
}

impl BatteryStatusBackend for NativeBatteryStatusBackend {
    fn battery_status(&self) -> Option<BatteryStatus> {
        #[cfg(target_os = "linux")]
        {
            let entries = std::fs::read_dir("/sys/class/power_supply").ok()?;
            for entry in entries.flatten() {
                let path = entry.path();
                let name = path.file_name()?.to_string_lossy();
                if !name.starts_with("BAT") {
                    continue;
                }
                let capacity = std::fs::read_to_string(path.join("capacity"))
                    .ok()
                    .and_then(|raw| raw.trim().parse::<f32>().ok())
                    .map(|percent| percent / 100.0);
                let charging = std::fs::read_to_string(path.join("status"))
                    .map(|raw| matches!(raw.trim(), "Charging" | "Full"))
                    .unwrap_or(false);
                return Some(
                    BatteryStatus {
                        level: capacity,
                        charging,
                    }
                    .sanitized(),
                );
            }
            None
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::MainThreadMarker;
            use objc2_ui_kit::UIDevice;
            let marker = MainThreadMarker::new()?;
            let device = UIDevice::currentDevice(marker);
            // SAFETY: battery monitoring is a main-thread UIDevice property.
            unsafe {
                device.setBatteryMonitoringEnabled(true);
                let level = ios_battery_level(device.batteryLevel());
                let charging = ios_battery_charging(device.batteryState().0 as i64);
                Some(BatteryStatus { level, charging }.sanitized())
            }
        }
        #[cfg(target_os = "android")]
        {
            android_battery_status()
        }
        #[cfg(not(any(target_os = "linux", target_os = "ios", target_os = "android")))]
        {
            None
        }
    }
}

#[cfg(target_os = "android")]
fn android_battery_status() -> Option<BatteryStatus> {
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let app = crate::platform::android::android_app()?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return None;
    }
    // SAFETY: the JVM pointer is owned by the live AndroidApp handle and remains valid for the call.
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    vm.attach_current_thread(
        |env: &mut Env<'_>| -> Result<Option<BatteryStatus>, JniErr> {
            let result = (|| -> Result<Option<BatteryStatus>, JniErr> {
                // SAFETY: the activity jobject pointer comes from the live AndroidApp handle.
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                let service = env.new_string("batterymanager")?;
                let manager = env
                    .call_method(
                        &*activity,
                        jni_str!("getSystemService"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                        &[JValue::Object(&service)],
                    )?
                    .l()?;
                if manager.is_null() {
                    return Ok(None);
                }
                // BatteryManager.BATTERY_PROPERTY_CAPACITY == 4.
                let capacity = env
                    .call_method(
                        &manager,
                        jni_str!("getIntProperty"),
                        jni_sig!("(I)I"),
                        &[JValue::Int(4)],
                    )?
                    .i()?;
                let sdk_int = env
                    .get_static_field(
                        jni_str!("android/os/Build$VERSION"),
                        jni_str!("SDK_INT"),
                        jni_sig!("I"),
                    )?
                    .i()?;
                let charging = if sdk_int >= 23 {
                    env.call_method(&manager, jni_str!("isCharging"), jni_sig!("()Z"), &[])?
                        .z()?
                } else {
                    false
                };
                Ok(Some(
                    BatteryStatus {
                        level: android_battery_level(capacity),
                        charging,
                    }
                    .sanitized(),
                ))
            })();
            if result.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        },
    )
    .ok()
    .flatten()
}

/// Queries battery status using the native platform backend.
#[must_use]
pub fn system_battery_status() -> Option<BatteryStatus> {
    battery_status(&NativeBatteryStatusBackend)
}

/// Queries the current battery status via `backend`.
#[must_use]
pub fn battery_status(backend: &dyn BatteryStatusBackend) -> Option<BatteryStatus> {
    backend.battery_status()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubBatteryBackend;

    impl BatteryStatusBackend for StubBatteryBackend {
        fn battery_status(&self) -> Option<BatteryStatus> {
            Some(BatteryStatus {
                level: Some(0.82),
                charging: true,
            })
        }
    }

    #[test]
    fn queries_battery_status_and_defaults_to_none() {
        assert_eq!(battery_status(&NoopBatteryStatusBackend), None);
        assert_eq!(
            battery_status(&StubBatteryBackend),
            Some(BatteryStatus {
                level: Some(0.82),
                charging: true,
            })
        );
    }

    #[test]
    fn sanitizes_level_percentage_and_low_battery_check() {
        let nan = BatteryStatus {
            level: Some(f32::NAN),
            charging: false,
        };
        assert_eq!(nan.sanitized().level, None);
        assert_eq!(nan.percentage(), None);
        assert!(!nan.is_low(0.2));

        let over = BatteryStatus {
            level: Some(1.4),
            charging: false,
        };
        assert_eq!(over.sanitized().level, Some(1.0));
        assert_eq!(over.percentage(), Some(100));

        let low = BatteryStatus {
            level: Some(0.15),
            charging: false,
        };
        assert_eq!(low.percentage(), Some(15));
        assert!(low.is_low(0.2));
        assert!(!low.is_low(0.1));
        assert!(!low.is_low(f32::NAN));

        let charging_low = BatteryStatus {
            level: Some(0.1),
            charging: true,
        };
        assert!(!charging_low.is_low(0.2));
    }

    #[test]
    fn maps_raw_ios_and_android_battery_values() {
        assert_eq!(ios_battery_level(-1.0), None);
        assert_eq!(ios_battery_level(0.75), Some(0.75));
        assert!(!ios_battery_charging(1));
        assert!(ios_battery_charging(2));
        assert!(ios_battery_charging(3));
        assert_eq!(android_battery_level(-1), None);
        assert_eq!(android_battery_level(101), None);
        assert_eq!(android_battery_level(0), Some(0.0));
        assert_eq!(android_battery_level(42), Some(0.42));
    }
}
