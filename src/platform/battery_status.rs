//! Battery level and charging state query contract.
//!
//! Covers Windows `GetSystemPowerStatus`, macOS `IOPSCopyPowerSourcesInfo`,
//! iOS `UIDevice.batteryLevel`, Android `BatteryManager`, and Linux UPower /
//! `/sys/class/power_supply`.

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
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }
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
}
