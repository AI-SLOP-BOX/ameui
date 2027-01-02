//! Tooltip hover state machine (REQ-384 phase 2).
//!
//! `HoverMachine` unifies the two tooltip fields on the widget renderer
//! (`tooltip_hover_since` + `visible_tooltip`) into one state machine:
//!
//! - [`HoverMachine::Idle`] — nothing hovering;
//! - [`HoverMachine::Hovering { target, since }`] — over a tooltip target,
//!   tooltip not yet visible (500 ms hover delay);
//! - [`HoverMachine::Shown { target }`] — tooltip is visible.
//!
//! `step` handles pointer moves (new targets / leaving); `activate_if_due`
//! is the timer tick that promotes Hovering→Shown when the delay elapses;
//! `clear` fires on leave-window. `step`/`activate_if_due` return `true`
//! when the machine changed state so callers can mark redraw.

use crate::wasm_time::Instant;
use std::time::Duration;

use crate::view::NodePath;

/// Tooltip display delay (500 ms), the historical constant.
pub(crate) const TOOLTIP_DELAY: Duration = Duration::from_millis(500);

/// Pointer speed (px/s) at or above which a crossing is treated as a sweep
/// rather than an intentional hover (#3175). A fast-moving pointer that only
/// brushes an icon must not arm the tooltip timer, even when a warmup would
/// otherwise make it instant.
pub(crate) const SWEEP_SPEED_PX_PER_S: f32 = 600.0;

/// Directional hover intent classification (#3175).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HoverIntent {
    /// Slow enough that the pointer is genuinely resting on the target.
    Neutral,
    /// Moving at sweep speed toward the target centre.
    Approaching,
    /// Moving at sweep speed away from (past) the target centre.
    Leaving,
}

/// Classifies a pointer velocity against the vector from the pointer to the
/// target centre (#3175).
///
/// A pointer moving below [`SWEEP_SPEED_PX_PER_S`] is always `Neutral` so
/// resting/creeping hovers keep the historical 500ms behaviour. Non-finite
/// inputs fail closed to `Neutral` (never suppress a tooltip on bad data).
pub(crate) fn hover_intent(velocity_px_per_s: (f32, f32), to_target: (f32, f32)) -> HoverIntent {
    if !velocity_px_per_s.0.is_finite()
        || !velocity_px_per_s.1.is_finite()
        || !to_target.0.is_finite()
        || !to_target.1.is_finite()
    {
        return HoverIntent::Neutral;
    }
    let speed = velocity_px_per_s.0.hypot(velocity_px_per_s.1);
    if speed < SWEEP_SPEED_PX_PER_S {
        return HoverIntent::Neutral;
    }
    let dot = velocity_px_per_s.0 * to_target.0 + velocity_px_per_s.1 * to_target.1;
    if dot >= 0.0 {
        HoverIntent::Approaching
    } else {
        HoverIntent::Leaving
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum HoverMachine {
    #[default]
    Idle,
    Hovering {
        target: NodePath,
        since: Instant,
        delay: Duration,
    },
    Shown {
        target: NodePath,
    },
}

impl HoverMachine {
    /// Advance after a pointer move: enter `Hovering` on the new tooltip
    /// target, restart the timer, or drop to `Idle` on leave. Returns true
    /// when the state changed.
    pub(crate) fn step(&mut self, target: Option<NodePath>, now: Instant) -> bool {
        self.step_with_delay(target, now, TOOLTIP_DELAY)
    }

    /// Advance after a pointer move with directional hover intent (#3175).
    ///
    /// `velocity_px_per_s` is the pointer's recent velocity and `to_target`
    /// points from the current pointer position to the hovered target centre.
    /// A sweep-speed crossing (`Approaching`/`Leaving`) never arms or keeps a
    /// tooltip — the state drops to `Idle` so crossing a row of icons cannot
    /// flash a tooltip mid-flight. Once the pointer slows below the sweep
    /// threshold, the next call arms the normal delay as before.
    pub(crate) fn step_with_intent(
        &mut self,
        target: Option<NodePath>,
        now: Instant,
        delay: Duration,
        velocity_px_per_s: (f32, f32),
        to_target: (f32, f32),
    ) -> bool {
        let sweeping = target.is_some()
            && matches!(
                hover_intent(velocity_px_per_s, to_target),
                HoverIntent::Approaching | HoverIntent::Leaving
            );
        if sweeping {
            return self.clear();
        }
        self.step_with_delay(target, now, delay)
    }

    /// Advance with an explicit tooltip delay (REQ-446 shared warmup).
    ///
    /// The machine stores the requested delay alongside `since`; a zero delay
    /// makes the deadline `now` and the next `activate_if_due(now)` promotes
    /// immediately.
    pub(crate) fn step_with_delay(
        &mut self,
        target: Option<NodePath>,
        now: Instant,
        delay: Duration,
    ) -> bool {
        let since = now;
        let previous = std::mem::replace(self, HoverMachine::Idle);
        match (previous, target) {
            (HoverMachine::Idle, Some(target)) => {
                *self = HoverMachine::Hovering {
                    target,
                    since,
                    delay,
                };
                true
            }
            (HoverMachine::Idle, None) => false,
            (
                HoverMachine::Hovering {
                    target,
                    since: prev_since,
                    delay: prev_delay,
                },
                Some(next),
            ) => {
                if next == target {
                    // Same target: keep the running timer; no change.
                    *self = HoverMachine::Hovering {
                        target,
                        since: prev_since,
                        delay: prev_delay,
                    };
                    false
                } else {
                    // New target: restart the timer using the freshly computed `since`.
                    *self = HoverMachine::Hovering {
                        target: next,
                        since,
                        delay,
                    };
                    true
                }
            }
            (HoverMachine::Hovering { .. }, None) => {
                *self = HoverMachine::Idle;
                true
            }
            (HoverMachine::Shown { target }, Some(next)) => {
                if next == target {
                    *self = HoverMachine::Shown { target };
                    false
                } else {
                    // Moving to a different tooltip target: re-time.
                    *self = HoverMachine::Hovering {
                        target: next,
                        since,
                        delay,
                    };
                    true
                }
            }
            (HoverMachine::Shown { .. }, None) => {
                *self = HoverMachine::Idle;
                true
            }
        }
    }

    /// Timer tick: promote Hovering → Shown when the delay elapsed.
    /// Returns the tooltip target when it is shown (also on later ticks
    /// while it stays shown).
    pub(crate) fn activate_if_due(&mut self, now: Instant) -> Option<NodePath> {
        let previous = std::mem::replace(self, HoverMachine::Idle);
        match previous {
            HoverMachine::Hovering {
                target,
                since,
                delay,
            } => {
                if now.duration_since(since) >= delay {
                    *self = HoverMachine::Shown {
                        target: target.clone(),
                    };
                    Some(target)
                } else {
                    *self = HoverMachine::Hovering {
                        target,
                        since,
                        delay,
                    };
                    None
                }
            }
            HoverMachine::Shown { target } => {
                // Old behavior: while a tooltip is shown and the hover target
                // matches, `activate_tooltip_if_due` returned true every tick.
                *self = HoverMachine::Shown {
                    target: target.clone(),
                };
                Some(target)
            }
            other => {
                *self = other;
                None
            }
        }
    }

    /// Time at which the tooltip becomes visible, if applicable.
    pub(crate) fn tooltip_deadline(&self) -> Option<Instant> {
        match self {
            HoverMachine::Hovering { since, delay, .. } => Some(*since + *delay),
            _ => None,
        }
    }

    /// Hovering tooltip target (before delay elapses).
    #[cfg(test)]
    pub(crate) fn hovering_target(&self) -> Option<&NodePath> {
        match self {
            HoverMachine::Hovering { target, .. } => Some(target),
            _ => None,
        }
    }

    /// Visible tooltip target, if any.
    pub(crate) fn shown_target(&self) -> Option<&NodePath> {
        match self {
            HoverMachine::Shown { target } => Some(target),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn is_idle(&self) -> bool {
        matches!(self, HoverMachine::Idle)
    }

    /// Clear all tooltip state; returns true if there was anything to clear.
    pub(crate) fn clear(&mut self) -> bool {
        if matches!(self, HoverMachine::Idle) {
            false
        } else {
            *self = HoverMachine::Idle;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_enters_hovering_on_first_target() {
        let a = NodePath::default();
        let t0 = Instant::now();
        let mut m = HoverMachine::default();
        assert!(m.step(Some(a.clone()), t0));
        assert_eq!(m.hovering_target(), Some(&a));
        assert_eq!(m.shown_target(), None);
        assert_eq!(m.tooltip_deadline(), Some(t0 + TOOLTIP_DELAY));
        // Same target again: no state change.
        assert!(!m.step(Some(a.clone()), t0 + Duration::from_millis(10)));
    }

    #[test]
    fn tooltip_shows_after_500ms_then_clears_on_leave() {
        let a = NodePath::default();
        let t0 = Instant::now();
        let mut m = HoverMachine::default();
        assert!(m.step(Some(a.clone()), t0));
        assert_eq!(
            m.activate_if_due(t0 + TOOLTIP_DELAY - Duration::from_millis(1)),
            None
        );
        assert_eq!(m.shown_target(), None);
        assert_eq!(m.activate_if_due(t0 + TOOLTIP_DELAY), Some(a.clone()));
        assert_eq!(m.shown_target(), Some(&a));
        assert_eq!(m.tooltip_deadline(), None);
        // Leave clears the tooltip.
        assert!(m.step(None, t0 + TOOLTIP_DELAY));
        assert_eq!(m.shown_target(), None);
        assert!(m.is_idle());
    }

    #[test]
    fn zero_delay_hover_is_due_on_the_same_instant() {
        let a = NodePath::default();
        let b = NodePath::default().child_slot(3);
        let t0 = Instant::now();
        let mut m = HoverMachine::default();
        assert!(m.step(Some(a), t0));
        assert_eq!(
            m.activate_if_due(t0 + TOOLTIP_DELAY),
            Some(NodePath::default())
        );
        // Warm adjacent hover: the deadline is the new pointer-move instant.
        assert!(m.step_with_delay(Some(b.clone()), t0 + TOOLTIP_DELAY, Duration::ZERO));
        assert_eq!(m.tooltip_deadline(), Some(t0 + TOOLTIP_DELAY));
        assert_eq!(m.activate_if_due(t0 + TOOLTIP_DELAY), Some(b.clone()));
        assert_eq!(m.shown_target(), Some(&b));
    }

    #[test]
    fn partial_delay_shortens_the_deadline() {
        let a = NodePath::default().child_slot(5);
        let t0 = Instant::now();
        let mut m = HoverMachine::default();
        assert!(m.step_with_delay(Some(a.clone()), t0, Duration::from_millis(100)));
        assert_eq!(m.tooltip_deadline(), Some(t0 + Duration::from_millis(100)));
        assert_eq!(m.activate_if_due(t0 + Duration::from_millis(99)), None);
        assert_eq!(m.activate_if_due(t0 + Duration::from_millis(100)), Some(a));
    }

    #[test]
    fn delay_longer_than_default_is_respected() {
        let a = NodePath::default();
        let t0 = Instant::now();
        let mut m = HoverMachine::default();
        assert!(m.step_with_delay(Some(a.clone()), t0, Duration::from_millis(1000)));
        assert_eq!(m.tooltip_deadline(), Some(t0 + Duration::from_millis(1000)));
        assert_eq!(m.activate_if_due(t0 + Duration::from_millis(999)), None);
        assert_eq!(m.activate_if_due(t0 + Duration::from_millis(1000)), Some(a));
    }

    #[test]
    fn changing_target_restarts_timer() {
        let a = NodePath::default();
        let b = NodePath::default().child_slot(7);
        let t0 = Instant::now();
        let mut m = HoverMachine::default();
        assert!(m.step(Some(a), t0));
        assert!(m.step(Some(b.clone()), t0 + Duration::from_millis(100)));
        assert_eq!(m.hovering_target(), Some(&b));
        assert_eq!(
            m.tooltip_deadline(),
            Some(t0 + Duration::from_millis(100) + TOOLTIP_DELAY)
        );
    }

    #[test]
    fn shown_tooltip_goes_idle_on_target_change_or_leave() {
        let a = NodePath::default();
        let b = NodePath::default().child_slot(9);
        let t0 = Instant::now();
        let mut m = HoverMachine::default();
        assert!(m.step(Some(a.clone()), t0));
        assert_eq!(m.activate_if_due(t0 + TOOLTIP_DELAY), Some(a.clone()));
        assert_eq!(m.shown_target(), Some(&a));
        // Same target: stays shown.
        assert!(!m.step(
            Some(a.clone()),
            t0 + TOOLTIP_DELAY + Duration::from_millis(1)
        ));
        assert_eq!(m.shown_target(), Some(&a));
        // Leave: idle.
        assert!(m.step(None, t0 + TOOLTIP_DELAY + Duration::from_millis(2)));
        assert!(m.is_idle());
        // Shown -> change to other target: back to Hovering.
        let mut m2 = HoverMachine::default();
        assert!(m2.step(Some(a.clone()), t0));
        assert_eq!(m2.activate_if_due(t0 + TOOLTIP_DELAY), Some(a.clone()));
        assert!(m2.step(
            Some(b.clone()),
            t0 + TOOLTIP_DELAY + Duration::from_millis(1)
        ));
        assert_eq!(m2.shown_target(), None);
        assert_eq!(m2.hovering_target(), Some(&b));
    }

    /// PIN (#3175): a fast sweep across a row of icons never arms a tooltip,
    /// even when the hover is a zero-delay warmup. Stopping on the icon shows
    /// it after the normal 500ms delay.
    #[test]
    fn fast_sweep_does_not_show_tooltips_but_stopping_does() {
        let a = NodePath::default().child_slot(1);
        let b = NodePath::default().child_slot(2);
        let c = NodePath::default().child_slot(3);
        let t0 = Instant::now();
        let mut m = HoverMachine::default();
        // Sweeping left→right at 1500 px/s across three adjacent icons. Each
        // call is a zero-delay warm target, so a pure time-based machine would
        // show a tooltip on every one.
        for (i, target) in [&a, &b, &c].into_iter().enumerate() {
            let now = t0 + Duration::from_millis(16 * i as u64);
            assert!(!m.step_with_intent(
                Some(target.clone()),
                now,
                Duration::ZERO,
                (1500.0, 0.0),
                (10.0, 0.0)
            ));
            assert_eq!(m.shown_target(), None);
            assert!(
                m.hovering_target().is_none(),
                "sweeping target must not arm"
            );
            assert_eq!(m.activate_if_due(now), None);
        }
        // Pointer stops on `c`: normal 500ms timer applies.
        let stop = t0 + Duration::from_millis(64);
        assert!(m.step_with_intent(
            Some(c.clone()),
            stop,
            TOOLTIP_DELAY,
            (0.0, 0.0),
            (10.0, 0.0)
        ));
        assert_eq!(
            m.activate_if_due(stop + TOOLTIP_DELAY - Duration::from_millis(1)),
            None
        );
        assert_eq!(m.activate_if_due(stop + TOOLTIP_DELAY), Some(c));
    }

    #[test]
    fn hover_intent_threshold_and_finite_safety() {
        assert_eq!(
            hover_intent((100.0, 0.0), (10.0, 0.0)),
            HoverIntent::Neutral
        );
        assert_eq!(
            hover_intent((SWEEP_SPEED_PX_PER_S, 0.0), (10.0, 0.0)),
            HoverIntent::Approaching
        );
        assert_eq!(
            hover_intent((SWEEP_SPEED_PX_PER_S, 0.0), (-10.0, 0.0)),
            HoverIntent::Leaving
        );
        assert_eq!(
            hover_intent((f32::NAN, 0.0), (10.0, 0.0)),
            HoverIntent::Neutral
        );
    }

    #[test]
    fn clear_resets_and_reports_change() {
        let a = NodePath::default();
        let mut m = HoverMachine::default();
        assert!(!m.clear());
        assert!(m.step(Some(a), Instant::now()));
        assert!(m.clear());
        assert!(m.is_idle());
    }
}
