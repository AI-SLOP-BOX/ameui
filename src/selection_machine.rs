//! Content-selection state machine (REQ-384 phase 2d).
//!
//! Explains the historical selection semantics that are currently spread
//! across `TextField`/`TextArea` (`src/widgets/text_edit/selection.rs`) and
//! table/list selection dispatch:
//!
//! - `Idle` — no selection in progress (or committed/cancelled).
//! - `Pending { origin }` — pointer went down at `origin`; movement is
//!   tracked but nothing is committed until the drag outlives a small
//!   distance (mirrors `should_start_selection`).
//! - `Active { origin, anchor, direction }` — selection is active; `origin`
//!   stays fixed, `anchor` moves with the pointer, `direction` is +1/-1.
//!
//! Transitions:
//! ```text
//! Idle --begin_at(origin)--> Pending{origin}
//! Pending --move_to(end) [dist > threshold]--> Active{origin, anchor: origin, direction}
//! Pending --move_to(end) [dist <= threshold]--> Pending
//! Active --extend(end)--> Active{origin, anchor: end, direction}
//! Active --release(end)--> Idle (finalizes; caller consumes origin/anchor)
//! * --abort()--> Idle
//! ```
//!
//! The machine owns only coordinates/state. Callers resolve cursor
//! positions (`visual_caret_move`, layout measurement) or dispatch actions;
//! this keeps the discrete selection timeline testable headlessly.

/// Small movement that must happen before a press becomes an Active select.
pub(crate) const SELECTION_THRESHOLD: f64 = 4.0;

/// Selection direction while Active: -1 = backwards, +1 = forwards.
pub(crate) type Direction = i8;

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum SelectionMachine {
    #[default]
    Idle,
    Pending {
        origin: [f64; 2],
    },
    Active {
        origin: [f64; 2],
        anchor: [f64; 2],
        direction: Direction,
    },
}

impl SelectionMachine {
    /// Press started at `origin` (pointer down). Returns true when state
    /// changed.
    pub(crate) fn begin_at(&mut self, origin: [f64; 2]) -> bool {
        *self = SelectionMachine::Pending { origin };
        true
    }

    /// Move the pointer while in `Pending`/`Active`. Returns Some(Active-
    /// selection info) when the machine transitioned `Pending → Active`;
    /// None otherwise (drag not yet past threshold / already Active).
    pub(crate) fn move_to(&mut self, end: [f64; 2]) -> Option<ActiveSelection> {
        if !end[0].is_finite() || !end[1].is_finite() {
            return None;
        }
        match self {
            SelectionMachine::Pending { origin } => {
                let (x0, y0) = (origin[0], origin[1]);
                let distance = (end[0] - x0).hypot(end[1] - y0);
                if !distance.is_finite() || distance <= SELECTION_THRESHOLD {
                    return None;
                }
                let direction = if (end[1] - y0).abs() > (end[0] - x0).abs() {
                    (end[1] - y0).signum() as Direction
                } else {
                    (end[0] - x0).signum() as Direction
                };
                let direction = if direction == 0 {
                    // Vertical presses smaller than the horizontal component
                    // still activate selection (like selection on form
                    // inputs); keep the old behaviour of not resetting on
                    // tiny moves.
                    1
                } else {
                    direction
                };
                *self = SelectionMachine::Active {
                    origin: *origin,
                    anchor: *origin,
                    direction,
                };
                self.active_selection()
            }
            SelectionMachine::Active {
                origin,
                anchor,
                direction,
            } => {
                *anchor = end;
                let dx = end[0] - origin[0];
                let dy = end[1] - origin[1];
                let next_dir = if dy.abs() > dx.abs() {
                    dy.signum() as Direction
                } else {
                    dx.signum() as Direction
                };
                if next_dir != 0 {
                    *direction = next_dir;
                }
                None
            }
            SelectionMachine::Idle => None,
        }
    }

    /// Extend the active selection to `end` (keeps `origin` fixed and updates
    /// direction when crossing back over `origin`).
    pub(crate) fn extend(&mut self, end: [f64; 2]) {
        if !end[0].is_finite() || !end[1].is_finite() {
            return;
        }
        if let SelectionMachine::Active {
            origin,
            anchor,
            direction,
        } = self
        {
            *anchor = end;
            let dx = end[0] - origin[0];
            let dy = end[1] - origin[1];
            let next_dir = if dy.abs() > dx.abs() {
                dy.signum() as Direction
            } else {
                dx.signum() as Direction
            };
            if next_dir != 0 {
                *direction = next_dir;
            }
        }
    }

    /// Release: finalizes and resets to Idle. Returns the selection
    /// summary while it was Active, `None` otherwise.
    pub(crate) fn release(&mut self, end: [f64; 2]) -> Option<ActiveSelection> {
        if let SelectionMachine::Active {
            origin,
            anchor,
            direction,
        } = self
        {
            let summary = ActiveSelection {
                origin: *origin,
                anchor: *anchor,
                direction: *direction,
            };
            *self = SelectionMachine::Idle;
            return Some(summary);
        }
        // Completed via release(end) without precomputing? Track the last
        // active anchor when not active.
        let _ = end;
        *self = SelectionMachine::Idle;
        None
    }

    /// The fixed origin of the selection, in both Pending and Active states.
    /// This is the anchor pointer the renderer uses for block selection.
    pub(crate) fn origin(&self) -> Option<[f64; 2]> {
        match self {
            SelectionMachine::Pending { origin } | SelectionMachine::Active { origin, .. } => {
                Some(*origin)
            }
            SelectionMachine::Idle => None,
        }
    }

    /// Abort the selection without committing.
    pub(crate) fn abort(&mut self) -> bool {
        if matches!(self, SelectionMachine::Idle) {
            false
        } else {
            *self = SelectionMachine::Idle;
            true
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        matches!(self, SelectionMachine::Active { .. })
    }

    /// The active selection info (origin, anchor, direction) while Active.
    pub(crate) fn active_selection(&self) -> Option<ActiveSelection> {
        match self {
            SelectionMachine::Active {
                origin,
                anchor,
                direction,
            } => Some(ActiveSelection {
                origin: *origin,
                anchor: *anchor,
                direction: *direction,
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ActiveSelection {
    pub(crate) origin: [f64; 2],
    pub(crate) anchor: [f64; 2],
    pub(crate) direction: Direction,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_at_enters_pending() {
        let mut m = SelectionMachine::default();
        assert!(m.begin_at([10.0, 20.0]));
        assert_eq!(m.move_to([13.0, 20.0]), None); // distance 3 < threshold 4
        assert_eq!(
            m.move_to([10.0, 25.0]),
            Some(ActiveSelection {
                origin: [10.0, 20.0],
                anchor: [10.0, 20.0],
                direction: 1,
            })
        );
    }

    #[test]
    fn backward_drag_activates_with_negative_direction() {
        let mut m = SelectionMachine::default();
        m.begin_at([10.0, 20.0]);
        assert!(m.move_to([10.0, 10.0]).is_some()); // |dy|=10>4
        let active = m.active_selection().unwrap();
        assert_eq!(active.direction, -1);
        let _ = m.release([10.0, 10.0]);
    }

    #[test]
    fn extend_and_release_move_anchor_and_reset() {
        let mut m = SelectionMachine::default();
        m.begin_at([10.0, 20.0]);
        m.move_to([10.0, 25.0]);
        assert!(m.is_active());
        m.extend([10.0, 40.0]);
        assert_eq!(
            m.active_selection().unwrap(),
            ActiveSelection {
                origin: [10.0, 20.0],
                anchor: [10.0, 40.0],
                direction: 1,
            }
        );
        let released = m.release([10.0, 45.0]);
        assert_eq!(released.map(|r| r.anchor[1]), Some(40.0));
        assert!(!m.is_active());
    }

    #[test]
    fn abort_resets_and_reports_changed() {
        let mut m = SelectionMachine::default();
        assert!(!m.abort());
        m.begin_at([10.0, 20.0]);
        assert!(m.abort());
        assert!(!m.is_active());
    }

    #[test]
    fn extend_in_idle_or_pending_is_noop() {
        let mut m = SelectionMachine::default();
        m.extend([10.0, 20.0]);
        assert!(m.release([10.0, 20.0]).is_none());
    }

    #[test]
    fn dragging_back_across_origin_flips_direction() {
        let mut m = SelectionMachine::default();
        m.begin_at([10.0, 20.0]);
        assert_eq!(m.move_to([20.0, 20.0]).map(|s| s.direction), Some(1));
        m.move_to([2.0, 20.0]);
        assert_eq!(m.active_selection().map(|s| s.direction), Some(-1));
        m.extend([30.0, 20.0]);
        assert_eq!(m.active_selection().map(|s| s.direction), Some(1));
        m.extend([10.0, 5.0]);
        assert_eq!(m.active_selection().map(|s| s.direction), Some(-1));
    }
}
