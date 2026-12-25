//! Monitor refresh-rate (`refresh_rate_millihertz`) reporting and pacing helpers (#932).
//!
//! Video players, editors, and animation diagnostics can query the active
//! display's actual refresh rate in millihertz (e.g. `60_000` for 60 Hz,
//! `120_000` for 120 Hz, `144_000` for 144 Hz) and derive frame budgets.

use std::sync::RwLock;

/// Active display refresh rate stored in millihertz (e.g. `60_000` = 60 Hz).
static MONITOR_REFRESH_RATE_MHZ: RwLock<Option<u32>> = RwLock::new(None);

/// Returns the active monitor refresh rate in millihertz, if reported.
pub fn refresh_rate_millihertz() -> Option<u32> {
    MONITOR_REFRESH_RATE_MHZ
        .read()
        .ok()
        .and_then(|guard| *guard)
}

/// Updates the active monitor refresh rate (rejecting `0` as `None`).
pub fn set_refresh_rate_millihertz(millihertz: Option<u32>) -> Option<Option<u32>> {
    let mut guard = MONITOR_REFRESH_RATE_MHZ.write().ok()?;
    let sanitized = millihertz.filter(|v| *v > 0);
    if *guard == sanitized {
        return None;
    }
    *guard = sanitized;
    Some(sanitized)
}

/// Converts a refresh rate in millihertz to whole/fractional Hz.
pub fn millihertz_to_hz(millihertz: u32) -> f32 {
    millihertz as f32 / 1000.0
}

/// Computes the ideal frame duration in milliseconds for a millihertz refresh rate.
pub fn frame_budget_ms_from_millihertz(millihertz: u32) -> Option<f32> {
    if millihertz == 0 {
        return None;
    }
    Some(1_000_000.0 / millihertz as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn stores_refresh_rate_and_computes_frame_budget() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = set_refresh_rate_millihertz(None);
        assert_eq!(refresh_rate_millihertz(), None);
        assert_eq!(set_refresh_rate_millihertz(Some(0)), None);

        assert_eq!(
            set_refresh_rate_millihertz(Some(120_000)),
            Some(Some(120_000))
        );
        assert_eq!(refresh_rate_millihertz(), Some(120_000));
        assert!((millihertz_to_hz(120_000) - 120.0).abs() < 1e-4);
        assert!((frame_budget_ms_from_millihertz(120_000).unwrap() - (1000.0 / 120.0)).abs() < 1e-4);
        assert_eq!(frame_budget_ms_from_millihertz(0), None);

        let _ = set_refresh_rate_millihertz(None);
    }
}
