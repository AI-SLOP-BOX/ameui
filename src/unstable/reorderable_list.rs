//! Coexisting drag-to-reorder and swipe-to-dismiss state machine for list rows.
//!
//! Arbitrates between:
//! - Immediate pointer reorder for mouse/desktop devices
//! - Long-press-delayed reorder for touch devices (preserving vertical scroll)
//! - Axis-locked horizontal swipe actions/dismiss on the same row

/// Pointer device kind controlling reorder activation policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowPointerKind {
    Mouse,
    Touch,
}

/// Configuration for [`ReorderableRowController`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReorderableRowConfig {
    /// Movement threshold before locking into scroll or horizontal swipe.
    pub drag_slop_px: f32,
    /// Touch hold duration required before entering reorder drag.
    pub touch_reorder_delay_ms: u64,
    /// Horizontal distance needed to commit swipe-to-dismiss / action reveal.
    pub swipe_commit_px: f32,
}

impl Default for ReorderableRowConfig {
    fn default() -> Self {
        Self {
            drag_slop_px: 8.0,
            touch_reorder_delay_ms: 300,
            swipe_commit_px: 96.0,
        }
    }
}

/// Active mode owned by a row gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RowInteractionMode {
    #[default]
    Idle,
    Pending,
    Reordering,
    Swiping,
    Scrolling,
}

/// Events emitted by [`ReorderableRowController`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RowGestureEvent {
    ReorderStart { index: usize },
    ReorderMove { from: usize, to: usize },
    ReorderCommit { from: usize, to: usize },
    ReorderCancel { index: usize },
    SwipeUpdate { dx: f32 },
    SwipeCommit { index: usize },
    SwipeCancel { index: usize },
    ScrollYield,
}

/// Computes the target slot index when dragging a row by `dy` pixels.
#[must_use]
pub fn reorder_target_index(from: usize, dy: f32, row_height_px: f32, item_count: usize) -> usize {
    if item_count == 0 || !dy.is_finite() || !row_height_px.is_finite() || row_height_px <= 0.0 {
        return from.min(item_count.saturating_sub(1));
    }
    let delta_slots = (dy / row_height_px).round();
    if !delta_slots.is_finite() {
        return if delta_slots.is_sign_negative() {
            0
        } else {
            item_count.saturating_sub(1)
        };
    }
    let delta_slots = delta_slots as isize;
    let raw = (from as isize).saturating_add(delta_slots);
    raw.clamp(0, item_count.saturating_sub(1) as isize) as usize
}

/// Arbitrates mouse/touch reorder, horizontal swipe, and vertical scroll.
#[derive(Debug, Clone, PartialEq)]
pub struct ReorderableRowController {
    config: ReorderableRowConfig,
    mode: RowInteractionMode,
    pointer_kind: RowPointerKind,
    index: usize,
    start_x: f32,
    start_y: f32,
    down_ms: u64,
    last_target: usize,
}

impl Default for ReorderableRowController {
    fn default() -> Self {
        Self::new(ReorderableRowConfig::default())
    }
}

impl ReorderableRowController {
    #[must_use]
    pub fn new(config: ReorderableRowConfig) -> Self {
        Self {
            config,
            mode: RowInteractionMode::Idle,
            pointer_kind: RowPointerKind::Mouse,
            index: 0,
            start_x: 0.0,
            start_y: 0.0,
            down_ms: 0,
            last_target: 0,
        }
    }

    #[must_use]
    pub fn mode(&self) -> RowInteractionMode {
        self.mode
    }

    pub fn pointer_down(
        &mut self,
        index: usize,
        kind: RowPointerKind,
        x: f32,
        y: f32,
        now_ms: u64,
    ) -> Option<RowGestureEvent> {
        let prev = self.mode;
        if matches!(
            prev,
            RowInteractionMode::Pending
                | RowInteractionMode::Reordering
                | RowInteractionMode::Swiping
        ) {
            let idx = self.index;
            self.mode = RowInteractionMode::Idle;
            return match prev {
                RowInteractionMode::Reordering => {
                    Some(RowGestureEvent::ReorderCancel { index: idx })
                }
                RowInteractionMode::Swiping => Some(RowGestureEvent::SwipeCancel { index: idx }),
                _ => None,
            };
        }
        self.index = index;
        self.last_target = index;
        self.pointer_kind = kind;
        self.start_x = x;
        self.start_y = y;
        self.down_ms = now_ms;
        self.mode = RowInteractionMode::Pending;
        None
    }

    /// For touch pointers, enters reorder mode once `touch_reorder_delay_ms` elapses.
    pub fn tick(&mut self, now_ms: u64) -> Option<RowGestureEvent> {
        if self.mode == RowInteractionMode::Pending
            && self.pointer_kind == RowPointerKind::Touch
            && now_ms.saturating_sub(self.down_ms) >= self.config.touch_reorder_delay_ms
        {
            self.mode = RowInteractionMode::Reordering;
            return Some(RowGestureEvent::ReorderStart { index: self.index });
        }
        None
    }

    pub fn pointer_move(
        &mut self,
        x: f32,
        y: f32,
        row_height_px: f32,
        item_count: usize,
    ) -> Option<RowGestureEvent> {
        let dx = x - self.start_x;
        let dy = y - self.start_y;
        match self.mode {
            RowInteractionMode::Idle | RowInteractionMode::Scrolling => None,
            RowInteractionMode::Pending => {
                if dx.hypot(dy) < self.config.drag_slop_px {
                    return None;
                }
                if dx.abs() > dy.abs() {
                    self.mode = RowInteractionMode::Swiping;
                    Some(RowGestureEvent::SwipeUpdate { dx })
                } else if self.pointer_kind == RowPointerKind::Mouse {
                    self.mode = RowInteractionMode::Reordering;
                    self.last_target =
                        reorder_target_index(self.index, dy, row_height_px, item_count);
                    Some(RowGestureEvent::ReorderStart { index: self.index })
                } else {
                    // Touch vertical drag before delay yields to scrolling.
                    self.mode = RowInteractionMode::Scrolling;
                    Some(RowGestureEvent::ScrollYield)
                }
            }
            RowInteractionMode::Swiping => Some(RowGestureEvent::SwipeUpdate { dx }),
            RowInteractionMode::Reordering => {
                let target = reorder_target_index(self.index, dy, row_height_px, item_count);
                if target != self.last_target {
                    self.last_target = target;
                    return Some(RowGestureEvent::ReorderMove {
                        from: self.index,
                        to: target,
                    });
                }
                None
            }
        }
    }

    pub fn pointer_up(&mut self, x: f32) -> Option<RowGestureEvent> {
        let prev = self.mode;
        let idx = self.index;
        let to = self.last_target;
        self.mode = RowInteractionMode::Idle;
        match prev {
            RowInteractionMode::Reordering => {
                Some(RowGestureEvent::ReorderCommit { from: idx, to })
            }
            RowInteractionMode::Swiping => {
                if (x - self.start_x).abs() >= self.config.swipe_commit_px {
                    Some(RowGestureEvent::SwipeCommit { index: idx })
                } else {
                    Some(RowGestureEvent::SwipeCancel { index: idx })
                }
            }
            _ => None,
        }
    }

    pub fn cancel(&mut self) -> Option<RowGestureEvent> {
        let prev = self.mode;
        let idx = self.index;
        self.mode = RowInteractionMode::Idle;
        match prev {
            RowInteractionMode::Reordering => Some(RowGestureEvent::ReorderCancel { index: idx }),
            RowInteractionMode::Swiping => Some(RowGestureEvent::SwipeCancel { index: idx }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_down_during_active_gesture_cancels_it() {
        let mut c = ReorderableRowController::default();
        c.pointer_down(1, RowPointerKind::Mouse, 0.0, 0.0, 0);
        assert_eq!(
            c.pointer_move(0.0, 12.0, 48.0, 5),
            Some(RowGestureEvent::ReorderStart { index: 1 })
        );
        assert_eq!(
            c.pointer_down(3, RowPointerKind::Mouse, 0.0, 0.0, 10),
            Some(RowGestureEvent::ReorderCancel { index: 1 })
        );
        assert_eq!(c.mode(), RowInteractionMode::Idle);
        assert_eq!(c.pointer_up(0.0), None);
    }

    #[test]
    fn mouse_starts_reorder_immediately_on_vertical_drag() {
        let mut c = ReorderableRowController::default();
        c.pointer_down(1, RowPointerKind::Mouse, 0.0, 0.0, 0);
        assert_eq!(
            c.pointer_move(0.0, 12.0, 48.0, 5),
            Some(RowGestureEvent::ReorderStart { index: 1 })
        );
        assert_eq!(
            c.pointer_move(0.0, 96.0, 48.0, 5),
            Some(RowGestureEvent::ReorderMove { from: 1, to: 3 })
        );
        assert_eq!(
            c.pointer_up(0.0),
            Some(RowGestureEvent::ReorderCommit { from: 1, to: 3 })
        );
    }

    #[test]
    fn touch_yields_to_scroll_before_delay_and_reorders_after_delay() {
        let mut c = ReorderableRowController::default();
        c.pointer_down(0, RowPointerKind::Touch, 0.0, 0.0, 0);
        assert_eq!(
            c.pointer_move(0.0, 20.0, 48.0, 5),
            Some(RowGestureEvent::ScrollYield)
        );
        assert_eq!(c.mode(), RowInteractionMode::Scrolling);

        c.pointer_down(2, RowPointerKind::Touch, 0.0, 0.0, 100);
        assert_eq!(c.tick(399), None);
        assert_eq!(
            c.tick(400),
            Some(RowGestureEvent::ReorderStart { index: 2 })
        );
        assert_eq!(
            c.cancel(),
            Some(RowGestureEvent::ReorderCancel { index: 2 })
        );
    }

    #[test]
    fn horizontal_swipe_commits_or_cancels_cleanly() {
        let mut c = ReorderableRowController::default();
        c.pointer_down(0, RowPointerKind::Touch, 200.0, 10.0, 0);
        assert_eq!(
            c.pointer_move(170.0, 12.0, 48.0, 5),
            Some(RowGestureEvent::SwipeUpdate { dx: -30.0 })
        );
        assert_eq!(
            c.pointer_up(90.0),
            Some(RowGestureEvent::SwipeCommit { index: 0 })
        );

        c.pointer_down(0, RowPointerKind::Mouse, 200.0, 10.0, 50);
        let _ = c.pointer_move(180.0, 10.0, 48.0, 5);
        assert_eq!(
            c.pointer_up(150.0),
            Some(RowGestureEvent::SwipeCancel { index: 0 })
        );
    }

    #[test]
    fn mouse_single_move_crossing_multiple_rows_preserves_target_and_clamps() {
        let mut c = ReorderableRowController::default();
        c.pointer_down(1, RowPointerKind::Mouse, 0.0, 0.0, 0);
        assert_eq!(
            c.pointer_move(0.0, 96.0, 48.0, 5),
            Some(RowGestureEvent::ReorderStart { index: 1 })
        );
        assert_eq!(
            c.pointer_up(0.0),
            Some(RowGestureEvent::ReorderCommit { from: 1, to: 3 })
        );

        // Negative direction and lower clamp.
        c.pointer_down(2, RowPointerKind::Mouse, 0.0, 100.0, 10);
        assert_eq!(
            c.pointer_move(0.0, -200.0, 48.0, 5),
            Some(RowGestureEvent::ReorderStart { index: 2 })
        );
        assert_eq!(
            c.pointer_up(0.0),
            Some(RowGestureEvent::ReorderCommit { from: 2, to: 0 })
        );

        // Upper clamp.
        c.pointer_down(2, RowPointerKind::Mouse, 0.0, 0.0, 20);
        assert_eq!(
            c.pointer_move(0.0, 500.0, 48.0, 5),
            Some(RowGestureEvent::ReorderStart { index: 2 })
        );
        assert_eq!(
            c.pointer_up(0.0),
            Some(RowGestureEvent::ReorderCommit { from: 2, to: 4 })
        );
    }
}
