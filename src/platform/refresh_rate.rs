//! Monitor refresh-rate (`refresh_rate_millihertz`) reporting and pacing helpers (#932).
//!
//! Video players, editors, and animation diagnostics can query the active
//! display's actual refresh rate in millihertz (e.g. `60_000` for 60 Hz,
//! `120_000` for 120 Hz, `144_000` for 144 Hz) and derive frame budgets.

use std::sync::RwLock;
use std::time::Duration;

/// Active display refresh rate stored in millihertz (e.g. `60_000` = 60 Hz).
static MONITOR_REFRESH_RATE_MHZ: RwLock<Option<u32>> = RwLock::new(None);

/// Refresh-rate snapshot for a single connected monitor (#932).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorRefreshInfo {
    /// OS-reported monitor name, when available.
    pub monitor_name: Option<String>,
    /// Reported refresh rate in millihertz (`0` is normalized to `None`).
    pub refresh_rate_millihertz: Option<u32>,
}

impl MonitorRefreshInfo {
    /// Constructs a snapshot, normalizing `Some(0)` refresh rates to `None`
    /// and blank monitor names to `None`.
    #[must_use]
    pub fn new(monitor_name: Option<String>, refresh_rate_millihertz: Option<u32>) -> Self {
        Self {
            monitor_name: monitor_name.filter(|name| !name.trim().is_empty()),
            refresh_rate_millihertz: sanitize_refresh_rate_millihertz(refresh_rate_millihertz),
        }
    }

    /// Returns the refresh rate in Hz, if known.
    #[must_use]
    pub fn hz(&self) -> Option<f32> {
        self.refresh_rate_millihertz.map(millihertz_to_hz)
    }

    /// Returns the ideal frame duration in milliseconds, if known.
    #[must_use]
    pub fn frame_budget_ms(&self) -> Option<f32> {
        self.refresh_rate_millihertz
            .and_then(frame_budget_ms_from_millihertz)
    }

    /// Returns the ideal frame duration using integer nanosecond math, if known.
    #[must_use]
    pub fn frame_budget(&self) -> Option<Duration> {
        self.refresh_rate_millihertz
            .and_then(frame_budget_from_millihertz)
    }
}

/// Normalizes a raw millihertz refresh rate, rejecting `0` as `None`.
#[must_use]
pub const fn sanitize_refresh_rate_millihertz(millihertz: Option<u32>) -> Option<u32> {
    match millihertz {
        Some(v) if v > 0 => Some(v),
        _ => None,
    }
}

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
    let sanitized = sanitize_refresh_rate_millihertz(millihertz);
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

/// Computes the ideal frame duration for a millihertz refresh rate using exact
/// integer nanosecond division (`1_000_000_000_000 / millihertz`).
#[must_use]
pub const fn frame_budget_from_millihertz(millihertz: u32) -> Option<Duration> {
    if millihertz == 0 {
        return None;
    }
    let nanos = 1_000_000_000_000u64 / millihertz as u64;
    Some(Duration::from_nanos(nanos))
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
        assert!(
            (frame_budget_ms_from_millihertz(120_000).unwrap() - (1000.0 / 120.0)).abs() < 1e-4
        );
        assert_eq!(frame_budget_ms_from_millihertz(0), None);
        assert_eq!(
            frame_budget_from_millihertz(60_000),
            Some(Duration::from_nanos(16_666_666))
        );
        assert_eq!(
            frame_budget_from_millihertz(120_000),
            Some(Duration::from_nanos(8_333_333))
        );
        assert_eq!(frame_budget_from_millihertz(0), None);

        let _ = set_refresh_rate_millihertz(None);
    }

    #[test]
    fn monitor_refresh_info_sanitizes_name_and_rate() {
        let empty = MonitorRefreshInfo::new(Some("   ".to_owned()), Some(0));
        assert_eq!(empty.monitor_name, None);
        assert_eq!(empty.refresh_rate_millihertz, None);
        assert_eq!(empty.hz(), None);
        assert_eq!(empty.frame_budget_ms(), None);
        assert_eq!(empty.frame_budget(), None);

        let ntsc = MonitorRefreshInfo::new(Some("DP-1".to_owned()), Some(119_880));
        assert_eq!(ntsc.monitor_name.as_deref(), Some("DP-1"));
        assert_eq!(ntsc.refresh_rate_millihertz, Some(119_880));
        assert!((ntsc.hz().unwrap() - 119.88).abs() < 1e-2);
        assert!(ntsc.frame_budget().is_some());
    }
}
