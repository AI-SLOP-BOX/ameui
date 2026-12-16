//! Pointer-drag state machine (REQ-384 phase 2c).
//!
//! Replaces `pending_pointer_drag: Option<PendingPointerDrag>` with an
//! explicit [`DragMachine`] machine whose states mirror the historical
//! semantics:
//!
//! - `begin(source, x, y)` — pointer down on a DragSource → `Pending`.
//! - `update(x, y)` — pointer moves; crosses `ACTIVATION_THRESHOLD` (5.0px,
//!   the historical constant from drag_drop.rs:142-160) → `Active` and
//!   returns `(source_id, action_id, payload)` — old
//!   `update_pointer_drag` semantics.
//! - `is_active()` — replaces `pending_pointer_drag.active` reads
//!   (`pointer_drag_active`, `has_drag_autoscroll_candidate`,
//!   `draw_pointer_drag_ghost`, `end_pointer_drag_inner`).
//! - `active_ref()` — `Some(&Self)` when Active; replaces
//!   `.pending_pointer_drag.as_ref().filter(|d| d.active)` sites.
//! - `cancel()` — replaces `cancel_pointer_drag().`
//! - `end()` — returns `(was_active, Some((source_id, action_id, payload)))`
//!   or `(false, None)` when idle, mirroring `end_pointer_drag_inner`.
//! - `current_x()/current_y()/payload()/source_width()/source_height()`
//!   — accessors replacing the old struct fields.
//!
//! Readers in `text_edit.rs` (`has_drag_autoscroll_candidate`,
//! `advance_drag_autoscroll`), `responsive.rs` (`draw_pointer_drag_ghost`),
//! `stacks.rs` (drop-preview filter), `event_handler.rs` (active tick),
//! `drag_drop.rs` — all re-pointed.

use crate::view::ViewId;

pub(crate) enum DragMachine {
    Idle,
    Pending {
        source_id: ViewId,
        action_id: String,
        payload: String,
        source_width: f32,
        source_height: f32,
        start_x: f64,
        start_y: f64,
        current_x: f64,
        current_y: f64,
    },
    Active {
        source_id: ViewId,
        action_id: String,
        payload: String,
        source_width: f32,
        source_height: f32,
        current_x: f64,
        current_y: f64,
    },
}

pub(crate) struct DragStartSpec {
    pub(crate) source_id: ViewId,
    pub(crate) action_id: String,
    pub(crate) payload: String,
    pub(crate) source_width: f32,
    pub(crate) source_height: f32,
    pub(crate) x: f64,
    pub(crate) y: f64,
}

impl DragMachine {
    /// Historical activation threshold: pointer at 5.0px hypot from drag start.
    pub(crate) const ACTIVATION_THRESHOLD: f64 = 5.0;

    /// Records pointer-down on the given DragSource and starts `Pending`.
    /// Mirrors the old `begin_pointer_drag` assignment.
    pub(crate) fn begin(&mut self, spec: DragStartSpec) {
        *self = DragMachine::Pending {
            source_id: spec.source_id,
            action_id: spec.action_id,
            payload: spec.payload,
            source_width: spec.source_width,
            source_height: spec.source_height,
            start_x: spec.x,
            start_y: spec.y,
            current_x: spec.x,
            current_y: spec.y,
        };
    }

    /// Pointer moves. If we were Pending and crossed the threshold, transition
    /// to Active and return `(source_id, action_id, payload)` — old
    /// `update_pointer_drag` semantics. Otherwise record `current_x/y` and
    /// return `None`.
    pub(crate) fn update(&mut self, x: f64, y: f64) -> Option<(ViewId, String, String)> {
        match self {
            DragMachine::Active {
                current_x,
                current_y,
                ..
            } => {
                // Old behavior: current_x/current_y updated even while active.
                *current_x = x;
                *current_y = y;
                return None;
            }
            DragMachine::Idle => return None,
            DragMachine::Pending { .. } => {}
        }
        let DragMachine::Pending {
            source_id,
            action_id,
            payload,
            source_width,
            source_height,
            start_x,
            start_y,
            ..
        } = std::mem::replace(self, DragMachine::Idle)
        else {
            unreachable!("matched Pending above");
        };
        let distance = (x - start_x).hypot(y - start_y);
        if !distance.is_finite() || distance < Self::ACTIVATION_THRESHOLD {
            *self = DragMachine::Pending {
                source_id,
                action_id,
                payload,
                source_width,
                source_height,
                start_x,
                start_y,
                current_x: x,
                current_y: y,
            };
            return None;
        }
        let action_id_ret = action_id.clone();
        let payload_ret = payload.clone();
        *self = DragMachine::Active {
            source_id,
            action_id: action_id_ret.clone(),
            payload: payload_ret.clone(),
            source_width,
            source_height,
            current_x: x,
            current_y: y,
        };
        Some((source_id, action_id_ret, payload_ret))
    }

    /// True when the drag is active.
    pub(crate) fn is_active(&self) -> bool {
        matches!(self, DragMachine::Active { .. })
    }

    /// True when a drag is pending or active — replaces old `pending_pointer_drag.is_some()`.
    pub(crate) fn has_pending(&self) -> bool {
        matches!(
            self,
            DragMachine::Pending { .. } | DragMachine::Active { .. }
        )
    }

    /// Active-drag reference view; replaces old
    /// `pending_pointer_drag.as_ref().filter(|d| d.active)` sites.
    pub(crate) fn active_ref(&self) -> Option<&Self> {
        self.is_active().then_some(self)
    }

    /// Drop the drag. Returns true if something was dropped — replaces old
    /// `cancel_pointer_drag().`
    pub(crate) fn cancel(&mut self) -> bool {
        matches!(
            std::mem::replace(self, DragMachine::Idle),
            DragMachine::Pending { .. } | DragMachine::Active { .. }
        )
    }

    /// Returns `(was_active, Some((source_id, action_id, payload)))` when a
    /// drag existed, `(false, None)` when idle — mirrors
    /// `end_pointer_drag_inner`.
    pub(crate) fn end(&mut self) -> (bool, Option<(ViewId, String, String)>) {
        match std::mem::replace(self, DragMachine::Idle) {
            DragMachine::Active {
                source_id,
                action_id,
                payload,
                ..
            } => (true, Some((source_id, action_id, payload))),
            DragMachine::Pending {
                source_id,
                action_id,
                payload,
                ..
            } => (false, Some((source_id, action_id, payload))),
            DragMachine::Idle => (false, None),
        }
    }

    pub(crate) fn current_x(&self) -> f64 {
        match self {
            DragMachine::Pending { current_x, .. } | DragMachine::Active { current_x, .. } => {
                *current_x
            }
            DragMachine::Idle => 0.0,
        }
    }

    pub(crate) fn current_y(&self) -> f64 {
        match self {
            DragMachine::Pending { current_y, .. } | DragMachine::Active { current_y, .. } => {
                *current_y
            }
            DragMachine::Idle => 0.0,
        }
    }

    pub(crate) fn payload(&self) -> Option<&String> {
        match self {
            DragMachine::Pending { payload, .. } | DragMachine::Active { payload, .. } => {
                Some(payload)
            }
            DragMachine::Idle => None,
        }
    }

    pub(crate) fn source_width(&self) -> f32 {
        match self {
            DragMachine::Pending { source_width, .. }
            | DragMachine::Active { source_width, .. } => *source_width,
            DragMachine::Idle => 0.0,
        }
    }

    pub(crate) fn source_height(&self) -> f32 {
        match self {
            DragMachine::Pending { source_height, .. }
            | DragMachine::Active { source_height, .. } => *source_height,
            DragMachine::Idle => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_with(x: f64, y: f64) -> DragMachine {
        let mut m = DragMachine::Idle;
        m.begin(DragStartSpec {
            source_id: ViewId(7),
            action_id: "activate".to_owned(),
            payload: "payload".to_owned(),
            source_width: 12.0,
            source_height: 30.0,
            x: 0.0,
            y: 0.0,
        });
        m.update(x, y);
        m
    }

    #[test]
    fn drags_below_threshold_stay_pending() {
        let mut m = DragMachine::Idle;
        m.begin(DragStartSpec {
            source_id: ViewId(1),
            action_id: "act".to_owned(),
            payload: "pay".to_owned(),
            source_width: 10.0,
            source_height: 5.0,
            x: 0.0,
            y: 0.0,
        });
        assert!(m.has_pending());
        assert!(!m.is_active());
        assert_eq!(m.update(2.0, 2.0), None); // hypot(2,2) = 2.83 < 5.0
        assert!(!m.is_active());
        assert_eq!(m.current_x(), 2.0);
    }

    #[test]
    fn drag_activates_at_5px_threshold() {
        let mut m = DragMachine::Idle;
        m.begin(DragStartSpec {
            source_id: ViewId(1),
            action_id: "act".to_owned(),
            payload: "pay".to_owned(),
            source_width: 10.0,
            source_height: 5.0,
            x: 0.0,
            y: 0.0,
        });
        assert_eq!(
            m.update(5.0, 0.0),
            Some((ViewId(1), "act".to_owned(), "pay".to_owned()))
        );
        assert!(m.is_active());
        // Subsequent moves keep updating current position; no re-emission.
        assert_eq!(m.update(10.0, 0.0), None);
        assert_eq!(m.current_x(), 10.0);
    }

    #[test]
    fn cancel_returns_whether_anything_was_dropped() {
        let mut m = DragMachine::Idle;
        assert!(!m.cancel());
        m.begin(DragStartSpec {
            source_id: ViewId(2),
            action_id: "act".to_owned(),
            payload: "pay".to_owned(),
            source_width: 10.0,
            source_height: 5.0,
            x: 0.0,
            y: 0.0,
        });
        assert!(m.cancel());
        assert!(!m.has_pending());
    }

    #[test]
    fn end_reports_was_active_and_payload_for_both_states() {
        let mut m = DragMachine::Idle;
        assert_eq!(m.end(), (false, None));
        let mut m = active_with(5.0, 0.0);
        assert_eq!(
            m.end(),
            (
                true,
                Some((ViewId(7), "activate".to_owned(), "payload".to_owned()))
            )
        );
        assert!(!m.has_pending());
    }

    #[test]
    fn end_while_pending_returns_payload_without_active() {
        let mut m = DragMachine::Idle;
        m.begin(DragStartSpec {
            source_id: ViewId(3),
            action_id: "act".to_owned(),
            payload: "pay".to_owned(),
            source_width: 10.0,
            source_height: 5.0,
            x: 0.0,
            y: 0.0,
        });
        assert_eq!(
            m.end(),
            (false, Some((ViewId(3), "act".to_owned(), "pay".to_owned())))
        );
    }

    #[test]
    fn accessors_read_from_either_state() {
        let m = active_with(5.0, 0.0);
        assert_eq!(m.current_x(), 5.0);
        assert_eq!(m.current_y(), 0.0);
        assert_eq!(m.payload().map(|s| s.as_str()), Some("payload"));
        assert_eq!(m.source_width(), 12.0);
        assert_eq!(m.source_height(), 30.0);
    }
}
