//! Spring-driven bottom sheet / modal drawer primitives.
//!
//! Runtime renderers use these helpers for enter/exit motion, swipe-down
//! dismissal thresholds, and safe-area/IME-aware bottom padding. The math is
//! deterministic and renderer-independent so hosts can pin it directly.

/// Motion and gesture parameters for a bottom sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BottomSheetConfig {
    pub open_velocity: f32,
    pub close_velocity: f32,
    pub dismiss_distance: f32,
    pub dismiss_velocity: f32,
    pub safe_area_bottom: f32,
    pub ime_height: f32,
}

impl Default for BottomSheetConfig {
    fn default() -> Self {
        Self {
            open_velocity: 3.6,
            close_velocity: 4.2,
            dismiss_distance: 96.0,
            dismiss_velocity: 700.0,
            safe_area_bottom: 0.0,
            ime_height: 0.0,
        }
    }
}

/// Effective bottom inset for a sheet: the keyboard wins when visible, else
/// the device safe area applies. Matches [`crate::platform::SoftKeyboardInset`].
pub fn effective_bottom_inset(safe_area_bottom: f32, ime_height: f32) -> f32 {
    if !safe_area_bottom.is_finite() || !ime_height.is_finite() {
        return 0.0;
    }
    safe_area_bottom.max(ime_height).max(0.0)
}

/// Mutable state for one bottom sheet panel.
#[derive(Clone, Debug, PartialEq)]
pub struct BottomSheetState {
    pub config: BottomSheetConfig,
    /// 0.0 = fully below the edge, 1.0 = fully open.
    pub progress: f32,
    /// Whether the sheet is targeting open or dismissed.
    pub open: bool,
    /// Damped spring velocity used while settling.
    pub velocity: f32,
    /// Live pointer drag offset in logical pixels (positive = down).
    pub drag: f32,
    pub dragging: bool,
}

impl BottomSheetState {
    pub fn new(config: BottomSheetConfig) -> Self {
        Self {
            config,
            progress: 0.0,
            open: true,
            velocity: 0.0,
            drag: 0.0,
            dragging: false,
        }
    }

    pub fn begin_drag(&mut self) {
        self.dragging = true;
        self.drag = 0.0;
        self.velocity = 0.0;
    }

    pub fn update_drag(&mut self, delta_y: f32) {
        if !self.dragging || !delta_y.is_finite() {
            return;
        }
        self.drag = delta_y.max(0.0);
        self.progress = (1.0 - self.drag / 420.0).clamp(0.0, 1.0);
    }

    /// Ends a drag. Returns `true` when the sheet should dismiss.
    pub fn end_drag(&mut self, velocity_y: f32) -> bool {
        if !self.dragging {
            return false;
        }
        self.dragging = false;
        let velocity_y = if velocity_y.is_finite() {
            velocity_y
        } else {
            0.0
        };
        let dismiss =
            self.drag >= self.config.dismiss_distance || velocity_y >= self.config.dismiss_velocity;
        if dismiss {
            self.open = false;
            self.progress = 0.0;
            self.velocity = 0.0;
            self.drag = 0.0;
        } else {
            self.drag = 0.0;
        }
        dismiss
    }

    /// Advances the slide spring by `dt_secs`. Returns `true` while still
    /// animating toward the open or closed target.
    pub fn advance(&mut self, dt_secs: f32) -> bool {
        if self.dragging {
            return true;
        }
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return self.is_animating();
        }
        let dt = dt_secs.min(0.05);
        // Semi-implicit spring: stiff enough to feel iOS-like, critically
        // damped so the panel does not bounce past its edge.
        let target = if self.open { 1.0 } else { 0.0 };
        let stiffness = if target > 0.5 {
            self.config.open_velocity * 24.0
        } else {
            self.config.close_velocity * 24.0
        };
        let damping = 2.0 * stiffness.sqrt() * 0.92;
        let accel = (target - self.progress) * stiffness - self.velocity * damping;
        self.velocity += accel * dt;
        self.progress = (self.progress + self.velocity * dt).clamp(0.0, 1.0);
        if (self.progress - target).abs() < 0.001 && self.velocity.abs() < 0.01 {
            self.progress = target;
            self.velocity = 0.0;
            return false;
        }
        true
    }

    pub fn is_animating(&self) -> bool {
        self.dragging
            || (self.progress - if self.open { 1.0 } else { 0.0 }).abs() > 0.001
            || self.velocity.abs() > 0.01
    }

    /// Remaining downward travel in logical pixels for painting.
    pub fn offset_y(&self, panel_height: f32) -> f32 {
        let height = if panel_height.is_finite() {
            panel_height.max(0.0)
        } else {
            0.0
        };
        (1.0 - self.progress.clamp(0.0, 1.0)) * (height + 24.0) + self.drag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_area_and_keyboard_never_double_count() {
        assert_eq!(effective_bottom_inset(34.0, 0.0), 34.0);
        assert_eq!(effective_bottom_inset(34.0, 280.0), 280.0);
        assert_eq!(effective_bottom_inset(-1.0, 0.0), 0.0);
        assert_eq!(effective_bottom_inset(f32::NAN, 20.0), 0.0);
    }

    #[test]
    fn spring_opens_and_dismiss_threshold_fires() {
        let mut state = BottomSheetState::new(BottomSheetConfig::default());
        state.progress = 0.01;
        for _ in 0..240 {
            if !state.advance(0.016) {
                break;
            }
        }
        assert!(state.progress > 0.99);
        state.begin_drag();
        state.update_drag(120.0);
        assert!(state.end_drag(200.0));
        assert_eq!(state.progress, 0.0);
    }

    #[test]
    fn short_drag_and_fling_restore() {
        let mut state = BottomSheetState::new(BottomSheetConfig::default());
        state.progress = 1.0;
        state.begin_drag();
        state.update_drag(40.0);
        assert!(!state.end_drag(0.0));
        assert_eq!(state.drag, 0.0);
    }
}
