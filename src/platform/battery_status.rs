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
}
