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
