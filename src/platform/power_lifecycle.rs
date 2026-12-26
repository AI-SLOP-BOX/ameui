//! System sleep/wake lifecycle event model (`SystemWillSleep` / `SystemDidWake`) (#896).
//!
//! Desktop hosts holding network sockets, timers, media sessions, or GPU
//! resources can subscribe to suspend/resume notifications and pause cleanly.

use std::sync::{Arc, RwLock};

/// OS power transition lifecycle event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerLifecycleEvent {
    /// Host OS is about to enter sleep / suspend.
    SystemWillSleep,
    /// Host OS has resumed from sleep / suspend.
    SystemDidWake,
}

impl PowerLifecycleEvent {
    /// Returns `true` when the event represents entering sleep / suspend.
    #[must_use]
    pub const fn is_suspending(self) -> bool {
        matches!(self, Self::SystemWillSleep)
    }

    /// Returns `true` when the event represents resuming from sleep.
    #[must_use]
    pub const fn is_resuming(self) -> bool {
        matches!(self, Self::SystemDidWake)
    }

    /// Canonical lowercase label for diagnostics and logging.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SystemWillSleep => "system_will_sleep",
            Self::SystemDidWake => "system_did_wake",
        }
    }
}

type PowerHandler = Arc<dyn Fn(PowerLifecycleEvent) + Send + Sync>;

static POWER_HANDLER: RwLock<Option<PowerHandler>> = RwLock::new(None);

/// Registers a global handler notified on OS sleep/wake transitions.
pub fn set_power_lifecycle_handler<F>(handler: F)
where
    F: Fn(PowerLifecycleEvent) + Send + Sync + 'static,
{
    if let Ok(mut guard) = POWER_HANDLER.write() {
        *guard = Some(Arc::new(handler));
    }
}

/// Clears any registered global sleep/wake lifecycle handler.
pub fn clear_power_lifecycle_handler() {
    if let Ok(mut guard) = POWER_HANDLER.write() {
        *guard = None;
    }
}

/// Dispatches `event` to the registered power lifecycle handler, if any.
///
/// Returns `true` if a handler was invoked.
pub fn dispatch_power_lifecycle_event(event: PowerLifecycleEvent) -> bool {
    let handler = POWER_HANDLER.read().ok().and_then(|guard| guard.clone());
    if let Some(handler) = handler {
        handler(event);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn dispatches_sleep_and_wake_events() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_power_lifecycle_handler();
        assert!(!dispatch_power_lifecycle_event(
            PowerLifecycleEvent::SystemWillSleep
        ));

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        set_power_lifecycle_handler(move |event| {
            sink.lock().unwrap().push(event);
        });
        assert!(dispatch_power_lifecycle_event(
            PowerLifecycleEvent::SystemWillSleep
        ));
        assert!(dispatch_power_lifecycle_event(
            PowerLifecycleEvent::SystemDidWake
        ));
        assert!(PowerLifecycleEvent::SystemWillSleep.is_suspending());
        assert!(!PowerLifecycleEvent::SystemWillSleep.is_resuming());
        assert!(PowerLifecycleEvent::SystemDidWake.is_resuming());
        assert_eq!(
            PowerLifecycleEvent::SystemWillSleep.as_str(),
            "system_will_sleep"
        );
        assert_eq!(
            PowerLifecycleEvent::SystemDidWake.as_str(),
            "system_did_wake"
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                PowerLifecycleEvent::SystemWillSleep,
                PowerLifecycleEvent::SystemDidWake,
            ]
        );
        clear_power_lifecycle_handler();
    }
}
