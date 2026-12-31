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

    #[test]
    fn long_sleep_wake_recovers_gpu_monitors_focus_and_clamps_window() {
        use crate::platform::{
            DisplayChangeEvent, DisplaySnapshot, DisplayTopologyTracker, GpuLossKind,
            GpuRecoveryOutcome, GpuRecoveryTracker, MonitorScaleEvent, MonitorScaleSnapshot,
            MonitorScaleTracker, WindowPlacement,
        };
        use crate::popover::{FocusId, PopoverSession};

        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        set_power_lifecycle_handler(move |event| {
            sink.lock().unwrap().push(event);
        });

        let builtin = DisplaySnapshot {
            id: "builtin".to_owned(),
            origin_x: 0,
            origin_y: 0,
            width: 1440,
            height: 900,
            scale_factor: 2.0,
        };
        let external = DisplaySnapshot {
            id: "external".to_owned(),
            origin_x: 1440,
            origin_y: 0,
            width: 1920,
            height: 1080,
            scale_factor: 1.0,
        };
        let mut topology = DisplayTopologyTracker::new();
        topology.update(vec![builtin.clone(), external.clone()]);

        let mut scales = MonitorScaleTracker::new();
        scales.update_monitors(&[
            MonitorScaleSnapshot::new("builtin", 2.0, 1440, 900),
            MonitorScaleSnapshot::new("external", 1.0, 1920, 1080),
        ]);
        scales.enter_monitor(MonitorScaleSnapshot::new("external", 1.0, 1920, 1080));
        let raster_before_sleep = scales.text_raster_generation();
        let layout_before_sleep = scales.layout_generation();

        let mut gpu = GpuRecoveryTracker::new(3, 2);
        let lost_device = 100u64;
        let saved_window = WindowPlacement {
            x: 2800,
            y: 900,
            width: 1400,
            height: 1000,
            maximized: false,
            monitor_id: Some("external".to_owned()),
        };
        let mut popover = PopoverSession::new();
        assert!(popover.open(FocusId(41)));
        popover.focus_within(FocusId(99));

        // Sleep and wake with a long gap between them. The lifecycle handler
        // sees both transitions in order.
        assert!(dispatch_power_lifecycle_event(
            PowerLifecycleEvent::SystemWillSleep
        ));
        assert!(dispatch_power_lifecycle_event(
            PowerLifecycleEvent::SystemDidWake
        ));
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                PowerLifecycleEvent::SystemWillSleep,
                PowerLifecycleEvent::SystemDidWake,
            ]
        );

        // GPU device lost across resume: a stale handle is rejected without
        // advancing the generation, and a fresh device advances it.
        let stale = gpu.recover_with_factory(GpuLossKind::DeviceLost, &lost_device, |_| {
            Ok::<_, &'static str>((lost_device, ()))
        });
        assert!(stale.is_err());
        assert_eq!(gpu.device_generation(), 1);
        let recreated = gpu
            .recover_with_factory(GpuLossKind::DeviceLost, &lost_device, |next| {
                Ok::<_, &'static str>((200u64, next))
            })
            .expect("fresh device");
        assert_eq!(
            recreated,
            GpuRecoveryOutcome::Recreated {
                old_generation: 1,
                new_generation: 2,
                value: 2,
            }
        );
        assert!(!gpu.is_generation_current(1));
        assert!(gpu.is_generation_current(2));

        // An external display disappeared during sleep: topology reports the
        // removal and the scale tracker invalidates layout + text rasters.
        let changes = topology.update(vec![builtin.clone()]);
        assert!(changes.iter().any(|change| matches!(
            change,
            DisplayChangeEvent::Removed(id) if id == "external"
        )));
        let scale_events =
            scales.update_monitors(&[MonitorScaleSnapshot::new("builtin", 2.0, 1440, 900)]);
        assert!(scale_events.iter().any(|event| matches!(
            event,
            MonitorScaleEvent::Left { monitor_id } if monitor_id == "external"
        )));
        assert!(scales.text_raster_generation() > raster_before_sleep);
        assert!(scales.layout_generation() > layout_before_sleep);

        // The window saved on the unplugged monitor is clamped into the
        // remaining builtin work area.
        let restored = saved_window
            .restore_within(&[(
                Some("builtin"),
                crate::platform::MonitorWorkArea {
                    x: 0,
                    y: 25,
                    width: 1440,
                    height: 875,
                },
            )])
            .expect("restores onto builtin");
        assert!(restored.x >= 0 && restored.y >= 25);
        assert!(i64::from(restored.x) + i64::from(restored.width) <= 1440);
        assert!(i64::from(restored.y) + i64::from(restored.height) <= 900);

        // Focus returns to the element that opened the popover, not the
        // transient child focused while open.
        assert_eq!(popover.escape_key(), Some(FocusId(41)));

        // The first successful presented frame after resume resets retry
        // counters so a later transient loss starts with a fresh budget.
        gpu.record_present_ok();
        assert_eq!(gpu.consecutive_device_losses(), 0);
        assert_eq!(gpu.consecutive_surface_losses(), 0);

        clear_power_lifecycle_handler();
    }
}
