//! Selective click-through controller for transparent overlay windows.
//!
//! Enables Paco-style macOS overlays and Windows `WS_EX_TRANSPARENT` dynamic
//! passthrough using one cross-platform model:
//! - Interactive regions (cards, draggable icons, buttons) capture pointer
//!   events (`hittest = true`).
//! - Transparent background outside those regions passes clicks and wheel
//!   events through to the app underneath (`hittest = false`).
//! - Active outbound drag sessions can force passthrough (`drag_passthrough`)
//!   so OS drop targets directly beneath the overlay receive the drop.
//! - Edge-triggered deduplication avoids redundant OS `set_cursor_hittest`
//!   calls during high-frequency pointer motion.

use crate::app::WindowManager;

/// Logical-pixel rectangle of an interactive overlay element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayHitRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl OverlayHitRect {
    /// Creates a new interactive hit rectangle in logical window coordinates.
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Returns `true` when `(px, py)` lies inside this rectangle. Non-finite
    /// coordinates or non-positive dimensions always return `false`.
    pub fn contains(&self, px: f64, py: f64) -> bool {
        if !px.is_finite()
            || !py.is_finite()
            || !self.x.is_finite()
            || !self.y.is_finite()
            || !self.width.is_finite()
            || !self.height.is_finite()
            || self.width <= 0.0
            || self.height <= 0.0
        {
            return false;
        }
        px >= self.x && py >= self.y && px <= self.x + self.width && py <= self.y + self.height
    }
}

/// Tracks interactive overlay rectangles and edge-triggers `set_cursor_hittest`
/// only when the effective hit-test state changes.
#[derive(Debug, Clone, Default)]
pub struct OverlayPassthroughController {
    regions: Vec<OverlayHitRect>,
    drag_passthrough: bool,
    last_hittest: Option<bool>,
}

impl OverlayPassthroughController {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the current frame's interactive overlay rectangles.
    pub fn set_regions(&mut self, regions: impl IntoIterator<Item = OverlayHitRect>) {
        self.regions.clear();
        self.regions.extend(regions);
    }

    /// Forces click-through during an active outbound drag session so the OS
    /// drop target underneath the overlay can receive the drop.
    pub fn set_drag_passthrough(&mut self, active: bool) {
        self.drag_passthrough = active;
    }

    /// Returns whether outbound drag passthrough is currently forced on.
    pub fn is_drag_passthrough(&self) -> bool {
        self.drag_passthrough
    }

    /// Clears regions, drag passthrough, and edge-trigger history so a hidden
    /// or recreated overlay never retains stale hit-test state.
    pub fn reset(&mut self) {
        self.regions.clear();
        self.drag_passthrough = false;
        self.last_hittest = None;
    }

    /// Returns whether the window should accept pointer hit-testing for the
    /// given logical cursor position.
    pub fn should_capture_pointer(&self, cursor_pos: Option<(f64, f64)>) -> bool {
        if self.drag_passthrough {
            return false;
        }
        let Some((px, py)) = cursor_pos else {
            return false;
        };
        self.regions.iter().any(|rect| rect.contains(px, py))
    }

    /// Evaluates the next hit-test state and returns `Some(new_state)` only when
    /// it differs from the last emitted state.
    pub fn evaluate_transition(&mut self, cursor_pos: Option<(f64, f64)>) -> Option<bool> {
        let next = self.should_capture_pointer(cursor_pos);
        if self.last_hittest == Some(next) {
            None
        } else {
            self.last_hittest = Some(next);
            Some(next)
        }
    }

    /// Synchronizes any state change to `WindowManager::set_cursor_hittest`.
    /// Returns `true` if a command was emitted and accepted.
    pub fn sync_to_window(
        &mut self,
        manager: &WindowManager,
        window_key: &str,
        cursor_pos: Option<(f64, f64)>,
    ) -> bool {
        match self.evaluate_transition(cursor_pos) {
            Some(hittest) => manager.set_cursor_hittest(window_key, hittest),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::WindowCommand;
    use std::sync::{Arc, Mutex};

    #[test]
    fn selective_regions_and_drag_passthrough_edge_trigger_cleanly() {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&commands);
        let manager = WindowManager::new(move |cmd| {
            sink.lock().unwrap().push(cmd);
            true
        });

        let mut controller = OverlayPassthroughController::new();
        controller.set_regions([OverlayHitRect::new(100.0, 80.0, 220.0, 140.0)]);

        // Outside interactive card -> click-through (`false`).
        assert!(controller.sync_to_window(&manager, "overlay", Some((20.0, 20.0))));
        // Moving while still outside -> deduplicated (no redundant command).
        assert!(!controller.sync_to_window(&manager, "overlay", Some((30.0, 30.0))));

        // Entering the card -> capture pointer (`true`).
        assert!(controller.sync_to_window(&manager, "overlay", Some((150.0, 120.0))));
        assert!(!controller.sync_to_window(&manager, "overlay", Some((160.0, 130.0))));

        // Starting outbound drag over the card -> forced click-through (`false`).
        controller.set_drag_passthrough(true);
        assert!(controller.sync_to_window(&manager, "overlay", Some((160.0, 130.0))));

        // Ending outbound drag while still over the card -> capture again (`true`).
        controller.set_drag_passthrough(false);
        assert!(controller.sync_to_window(&manager, "overlay", Some((160.0, 130.0))));

        let recorded = commands.lock().unwrap();
        assert_eq!(recorded.len(), 4);
        assert!(matches!(
            &recorded[0],
            WindowCommand::SetCursorHittest { key, hittest: false } if key == "overlay"
        ));
        assert!(matches!(
            &recorded[1],
            WindowCommand::SetCursorHittest { key, hittest: true } if key == "overlay"
        ));
        assert!(matches!(
            &recorded[2],
            WindowCommand::SetCursorHittest { key, hittest: false } if key == "overlay"
        ));
        assert!(matches!(
            &recorded[3],
            WindowCommand::SetCursorHittest { key, hittest: true } if key == "overlay"
        ));
    }

    #[test]
    fn non_finite_or_empty_rects_never_capture() {
        let rect = OverlayHitRect::new(0.0, 0.0, 100.0, 100.0);
        assert!(!rect.contains(f64::NAN, 10.0));
        assert!(!rect.contains(10.0, f64::INFINITY));

        let empty = OverlayHitRect::new(0.0, 0.0, 0.0, 50.0);
        assert!(!empty.contains(0.0, 10.0));
    }

    #[test]
    fn reset_clears_regions_drag_and_edge_trigger_cache() {
        let mut controller = OverlayPassthroughController::new();
        controller.set_regions([OverlayHitRect::new(0.0, 0.0, 50.0, 50.0)]);
        controller.set_drag_passthrough(true);
        assert!(controller.is_drag_passthrough());
        assert_eq!(
            controller.evaluate_transition(Some((10.0, 10.0))),
            Some(false)
        );
        controller.reset();
        assert!(!controller.is_drag_passthrough());
        assert_eq!(
            controller.evaluate_transition(Some((10.0, 10.0))),
            Some(false)
        );
    }
}
