//! OS user idle-time query contract (`GetLastInputInfo` / `CGEventSource`) (#897).
//!
//! Focus timers, presence-aware apps, and auto-lock tools can query system-wide
//! idle duration through an injectable backend.

use std::time::Duration;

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

/// Queries the system idle duration via `backend`.
pub fn system_idle_duration_with(backend: &dyn IdleTimeBackend) -> Option<Duration> {
    backend.idle_duration()
}

/// Queries the system idle duration using the default platform backend.
///
/// Currently returns `None` until native OS backends (`CGEventSourceSecondsSinceLastEventType`,
/// `GetLastInputInfo`, or Linux IdleMonitor/MIT-SCREEN-SAVER) are linked.
pub fn system_idle_duration() -> Option<Duration> {
    system_idle_duration_with(&NoopIdleTimeBackend)
}

/// Returns `true` when `idle` is at least `threshold`.
pub fn is_user_idle(idle: Duration, threshold: Duration) -> bool {
    idle >= threshold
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
        assert_eq!(system_idle_duration(), None);
        let backend = FixedIdleBackend(Some(Duration::from_secs(180)));
        let idle = system_idle_duration_with(&backend).expect("idle duration");
        assert!(is_user_idle(idle, Duration::from_secs(120)));
        assert!(!is_user_idle(idle, Duration::from_secs(300)));
    }
}
