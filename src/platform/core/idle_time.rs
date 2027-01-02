//! OS user idle-time query contract (`GetLastInputInfo` / `CGEventSource`) (#897).
//!
//! Focus timers, presence-aware apps, and auto-lock tools can query system-wide
//! idle duration through an injectable backend.

use std::time::Duration;

/// Presence classification derived from user idle duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleState {
    Active,
    Idle,
}

/// Host backend contract returning elapsed time since the last user input event.
pub trait IdleTimeBackend {
    /// Returns the system-wide user idle duration, or `None` when unavailable.
    fn idle_duration(&self) -> Option<Duration>;
}

/// Default no-op backend returning `None` when no OS idle provider is wired.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopIdleTimeBackend;

impl IdleTimeBackend for NoopIdleTimeBackend {
    fn idle_duration(&self) -> Option<Duration> {
        None
    }
}

/// Normalizes a raw idle duration in seconds, rejecting non-finite or negative values.
#[must_use]
pub fn idle_duration_from_secs_f64(seconds: f64) -> Option<Duration> {
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    // Cap at ~1 year to keep absurd OS values from overflowing Duration arithmetic.
    Some(Duration::from_secs_f64(seconds.min(31_536_000.0)))
}

/// Native idle-time backend backed by OS APIs on supported targets.
///
/// - macOS: `CGEventSourceSecondsSinceLastEventType` (combined session state)
/// - Windows: `GetLastInputInfo` / `GetTickCount`
/// - Linux: best-effort `xprintidle` query when an X11 session provides it;
///   compositor portals and Wayland idle-monitor protocols are host-wired.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeIdleTimeBackend;

impl IdleTimeBackend for NativeIdleTimeBackend {
    fn idle_duration(&self) -> Option<Duration> {
        native_idle_duration()
    }
}

#[cfg(target_os = "macos")]
fn native_idle_duration() -> Option<Duration> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
    }
    const COMBINED_SESSION_STATE: i32 = 0;
    const ANY_INPUT_EVENT_TYPE: u32 = u32::MAX;
    // SAFETY: both arguments are documented constants and the function has no
    // ownership or thread requirements.
    let seconds = unsafe {
        CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION_STATE, ANY_INPUT_EVENT_TYPE)
    };
    idle_duration_from_secs_f64(seconds)
}

#[cfg(target_os = "windows")]
fn native_idle_duration() -> Option<Duration> {
    #[repr(C)]
    struct LastInputInfo {
        cb_size: u32,
        dw_time: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetLastInputInfo(plii: *mut LastInputInfo) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount() -> u32;
    }
    let mut info = LastInputInfo {
        cb_size: u32::try_from(std::mem::size_of::<LastInputInfo>()).ok()?,
        dw_time: 0,
    };
    // SAFETY: `info` is a valid, correctly sized LASTINPUTINFO for the call.
    let ok = unsafe { GetLastInputInfo(&mut info) };
    if ok == 0 {
        return None;
    }
    // SAFETY: GetTickCount has no preconditions.
    let now = unsafe { GetTickCount() };
    let idle_ms = now.wrapping_sub(info.dw_time);
    Some(Duration::from_millis(u64::from(idle_ms)))
}

#[cfg(target_os = "linux")]
fn native_idle_duration() -> Option<Duration> {
    if std::env::var_os("DISPLAY").is_none() {
        return None;
    }
    let output = super::cli_runner::CliCommand::new("xprintidle")
        .timeout(std::time::Duration::from_secs(2))
        .run()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let millis = std::str::from_utf8(&output.stdout)
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    Some(Duration::from_millis(millis))
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn native_idle_duration() -> Option<Duration> {
    None
}

/// Queries the system idle duration via `backend`.
pub fn system_idle_duration_with(backend: &dyn IdleTimeBackend) -> Option<Duration> {
    backend.idle_duration()
}

/// Queries the system idle duration using the default platform backend.
pub fn system_idle_duration() -> Option<Duration> {
    system_idle_duration_with(&NativeIdleTimeBackend)
}

/// Returns `true` when `idle` is at least `threshold`.
pub fn is_user_idle(idle: Duration, threshold: Duration) -> bool {
    idle >= threshold
}

/// Polls `backend` and classifies user presence against `threshold`.
#[must_use]
pub fn poll_idle_state_with(
    threshold: Duration,
    backend: &dyn IdleTimeBackend,
) -> Option<IdleState> {
    let idle = backend.idle_duration()?;
    if is_user_idle(idle, threshold) {
        Some(IdleState::Idle)
    } else {
        Some(IdleState::Active)
    }
}

/// Returns `true` when `backend` reports an idle duration at or above `threshold`.
#[must_use]
pub fn is_user_idle_with(threshold: Duration, backend: &dyn IdleTimeBackend) -> bool {
    poll_idle_state_with(threshold, backend) == Some(IdleState::Idle)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedIdleBackend(Option<Duration>);
    impl IdleTimeBackend for FixedIdleBackend {
        fn idle_duration(&self) -> Option<Duration> {
            self.0
        }
    }

    #[test]
    fn queries_idle_duration_and_compares_threshold() {
        assert_eq!(system_idle_duration_with(&NoopIdleTimeBackend), None);
        let native = system_idle_duration();
        if let Some(duration) = native {
            assert!(duration <= Duration::from_secs(31_536_000));
        }
        let backend = FixedIdleBackend(Some(Duration::from_secs(180)));
        let idle = system_idle_duration_with(&backend).expect("idle duration");
        assert!(is_user_idle(idle, Duration::from_secs(120)));
        assert!(!is_user_idle(idle, Duration::from_secs(300)));

        assert_eq!(
            poll_idle_state_with(Duration::from_secs(120), &backend),
            Some(IdleState::Idle)
        );
        assert_eq!(
            poll_idle_state_with(Duration::from_secs(300), &backend),
            Some(IdleState::Active)
        );
        assert!(is_user_idle_with(Duration::from_secs(180), &backend));
        assert!(!is_user_idle_with(
            Duration::from_secs(1),
            &FixedIdleBackend(None)
        ));
    }

    #[test]
    fn normalizes_raw_idle_seconds_and_rejects_invalid_values() {
        assert_eq!(
            idle_duration_from_secs_f64(1.5),
            Some(Duration::from_millis(1500))
        );
        assert_eq!(idle_duration_from_secs_f64(f64::NAN), None);
        assert_eq!(idle_duration_from_secs_f64(f64::INFINITY), None);
        assert_eq!(idle_duration_from_secs_f64(-0.1), None);
        assert_eq!(
            idle_duration_from_secs_f64(f64::MAX),
            Some(Duration::from_secs(31_536_000))
        );
        assert_eq!(
            poll_idle_state_with(Duration::from_secs(1), &FixedIdleBackend(None)),
            None
        );
    }
}
