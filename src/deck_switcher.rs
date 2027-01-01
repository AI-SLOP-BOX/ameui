//! iOS-style deck/card switcher primitive for mobile tab browsers.
//!
//! The module owns the renderer-independent math for the Nami-style deck
//! switcher: overlapped horizontal stacking, progressive scale/dim depth,
//! early axis locking, rubber-band paging, swipe-to-dismiss, gap closing and
//! the live preview header slot.

use serde::{Deserialize, Serialize};

/// Visual and gesture parameters for a deck switcher.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeckConfig {
    pub card_width: f32,
    pub card_height: f32,
    pub stack_offset: f32,
    pub side_scale_step: f32,
    pub min_scale: f32,
    pub side_dim: f32,
    pub axis_lock_threshold: f32,
    pub rubber_band: f32,
    pub dismiss_distance: f32,
    pub dismiss_velocity: f32,
    pub snap_velocity: f32,
    pub gap_close_rate: f32,
    pub header_height: f32,
}

impl Default for DeckConfig {
    fn default() -> Self {
        Self {
            card_width: 300.0,
            card_height: 430.0,
            stack_offset: 44.0,
            side_scale_step: 0.07,
            min_scale: 0.58,
            side_dim: 0.18,
            axis_lock_threshold: 8.0,
            rubber_band: 0.55,
            dismiss_distance: 120.0,
            dismiss_velocity: 650.0,
            snap_velocity: 280.0,
            gap_close_rate: 12.0,
            header_height: 34.0,
        }
    }
}

/// Gesture axis chosen after the early drag slop threshold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckAxis {
    Horizontal,
    Vertical,
}

/// Per-card paint pose relative to the active card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeckCardPose {
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub dim: f32,
    pub z_index: i32,
}

/// Live preview header pose rendered above the clipped rounded card surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeckHeaderPose {
    pub visible: bool,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

/// Layout pose for `index` when `active` is the centered card.
pub fn deck_card_pose(index: usize, active: usize, config: &DeckConfig) -> DeckCardPose {
    let distance = index as f32 - active as f32;
    let abs = distance.abs();
    let dir = distance.signum();
    // Left cards collapse slightly faster into the deck than right cards fan out.
    let non_linear = if distance < 0.0 {
        abs + (abs - 1.0).max(0.0) * 0.22
    } else {
        abs + (abs - 1.0).max(0.0) * 0.08
    };
    let x = dir * config.stack_offset * non_linear;
    let scale = (1.0 - abs.max(0.0) * config.side_scale_step).clamp(config.min_scale, 1.0);
    let dim = (abs * config.side_dim).clamp(0.0, 0.72);
    let z_index = 1000 - (abs * 100.0).round() as i32;
    DeckCardPose {
        index,
        x: if x.is_finite() { x } else { 0.0 },
        y: 0.0,
        scale,
        dim,
        z_index,
    }
}

/// Layout for the live preview header; the header scales with the active card
/// and tracks horizontal paging progress without leaving the deck bounds.
pub fn deck_header_pose(active_fraction: f32, config: &DeckConfig) -> DeckHeaderPose {
    let fraction = if active_fraction.is_finite() {
        active_fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    DeckHeaderPose {
        visible: config.header_height > 0.0,
        x: (fraction - 0.5) * config.stack_offset * 0.4,
        y: 0.0,
        scale: 1.0 - fraction * config.side_scale_step * 0.5,
    }
}

/// Resolves the drag axis once movement passes the slop threshold. Choosing
/// one axis makes the gesture sticky for its remainder.
pub fn axis_lock(dx: f32, dy: f32, threshold: f32) -> Option<DeckAxis> {
    if !dx.is_finite() || !dy.is_finite() {
        return None;
    }
    let threshold = threshold.max(0.0);
    if dx.abs().max(dy.abs()) < threshold {
        return None;
    }
    if dx.abs() >= dy.abs() {
        Some(DeckAxis::Horizontal)
    } else {
        Some(DeckAxis::Vertical)
    }
}

/// Rubber-band resistance for a paging drag beyond the deck edge.
pub fn rubber_band(delta: f32, edge_distance: f32, factor: f32) -> f32 {
    if !delta.is_finite() || !edge_distance.is_finite() || !factor.is_finite() {
        return 0.0;
    }
    let factor = factor.clamp(0.0, 1.0);
    let magnitude = delta.abs();
    let limit = edge_distance.abs().max(1.0);
    let resisted = limit * (1.0 - 1.0 / (magnitude * factor / limit + 1.0));
    resisted.copysign(delta)
}

/// Horizontal offsets for page indicator dots, centered around 0 in paint
/// order. With a single page there is nothing to indicate.
pub fn deck_dot_positions(count: usize, spacing: f32) -> Vec<f32> {
    if count <= 1 || !spacing.is_finite() || spacing <= 0.0 {
        return Vec::new();
    }
    let center = (count - 1) as f32 * 0.5;
    (0..count)
        .map(|index| (index as f32 - center) * spacing)
        .collect()
}

/// Prints the closest deck page index for a horizontal page offset.
pub fn nearest_deck_page(offset: f32, step: f32, count: usize) -> usize {
    if count <= 1 || !offset.is_finite() || !step.is_finite() || step <= 0.0 {
        return 0;
    }
    let max = (count - 1) as f32;
    (offset / step).clamp(0.0, max).round() as usize
}

/// A single drag's evolving state.
#[derive(Clone, Debug, PartialEq)]
pub struct DeckDrag {
    pub start_x: f32,
    pub start_y: f32,
    pub x: f32,
    pub y: f32,
    pub axis: Option<DeckAxis>,
    pub base_offset: f32,
}

impl DeckDrag {
    pub fn displacement(&self) -> (f32, f32) {
        (self.x - self.start_x, self.y - self.start_y)
    }
}

/// Outcome of releasing a deck drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeckRelease {
    Page(usize),
    Dismiss(usize),
    Snap(usize),
    Cancel,
}

/// Swipe-to-dismiss and gap-closing transition for the active card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeckDismissal {
    pub index: usize,
    pub y: f32,
    pub velocity: f32,
    pub progress: f32,
}

impl DeckDismissal {
    pub fn new(index: usize, y: f32, velocity: f32) -> Self {
        Self {
            index,
            y: if y.is_finite() { y } else { 0.0 },
            velocity: if velocity.is_finite() { velocity } else { 0.0 },
            progress: 0.0,
        }
    }

    /// Advances the off-screen flight and gap closing. Returns `true` while
    /// the animation still needs frames.
    pub fn advance(&mut self, dt_secs: f32, config: &DeckConfig) -> bool {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return self.progress < 1.0;
        }
        let dt = dt_secs.min(0.1);
        let direction = if self.velocity.abs() > f32::EPSILON {
            self.velocity.signum()
        } else if self.y.abs() > f32::EPSILON {
            self.y.signum()
        } else {
            1.0
        };
        let gravity = config.dismiss_velocity.max(1.0) * 2.2;
        self.velocity += gravity * direction * dt;
        self.y += self.velocity * dt;
        let travel = (self.y.abs() / (config.card_height.max(1.0) * 0.75)).clamp(0.0, 1.0);
        self.progress = (self.progress + dt / 0.24).max(travel).clamp(0.0, 1.0);
        self.progress < 1.0
    }
}

/// Stateful deck gesture machine combining paging and swipe-to-dismiss.
#[derive(Clone, Debug, PartialEq)]
pub struct DeckState {
    pub config: DeckConfig,
    pub count: usize,
    pub active: usize,
    pub offset: f32,
    pub drag: Option<DeckDrag>,
    pub dismissal: Option<DeckDismissal>,
    /// Display index removed when the active dismissal finishes; host renderers
    /// consume this to keep their source-card mapping aligned.
    pub pending_removal: Option<usize>,
}

impl DeckState {
    pub fn new(count: usize, config: DeckConfig) -> Self {
        Self {
            config,
            count,
            active: 0,
            offset: 0.0,
            drag: None,
            dismissal: None,
            pending_removal: None,
        }
    }

    /// Synchronizes the card count after a host rebuild while preserving the
    /// current page and any in-flight gesture.
    pub fn sync_count(&mut self, count: usize) {
        if self.count == count {
            return;
        }
        self.count = count;
        if count == 0 {
            self.active = 0;
            self.offset = 0.0;
        } else {
            self.active = self.active.min(count - 1);
            let step = (self.config.card_width + self.config.stack_offset).max(1.0);
            self.offset = self.offset.clamp(0.0, (count - 1) as f32 * step);
        }
    }

    /// Cancels the current pointer drag and settles back onto the active page.
    pub fn cancel_drag(&mut self) {
        self.drag = None;
        let step = (self.config.card_width + self.config.stack_offset).max(1.0);
        self.offset = self.active as f32 * step;
    }

    pub fn begin_drag(&mut self, x: f32, y: f32) {
        if !x.is_finite() || !y.is_finite() || self.dismissal.is_some() {
            return;
        }
        self.drag = Some(DeckDrag {
            start_x: x,
            start_y: y,
            x,
            y,
            axis: None,
            base_offset: self.offset,
        });
    }

    pub fn update_drag(&mut self, x: f32, y: f32) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        drag.x = x;
        drag.y = y;
        let (dx, dy) = drag.displacement();
        if drag.axis.is_none() {
            drag.axis = axis_lock(dx, dy, self.config.axis_lock_threshold);
        }
        if drag.axis == Some(DeckAxis::Horizontal) {
            let step = self.config.card_width + self.config.stack_offset;
            let max_offset = (self.count.saturating_sub(1)) as f32 * step;
            let raw = drag.base_offset - dx;
            let clamped = raw.clamp(0.0, max_offset);
            self.offset = if (clamped - raw).abs() > 0.0 {
                clamped
                    + rubber_band(
                        raw - clamped,
                        self.config.card_width * self.config.rubber_band,
                        0.5,
                    )
            } else {
                raw
            };
        }
    }

    pub fn end_drag(&mut self, velocity_x: f32, velocity_y: f32) -> DeckRelease {
        let Some(drag) = self.drag.take() else {
            return DeckRelease::Cancel;
        };
        let (_dx, dy) = drag.displacement();
        let step = (self.config.card_width + self.config.stack_offset).max(1.0);
        match drag.axis {
            Some(DeckAxis::Vertical) => {
                let fling = velocity_y.abs() >= self.config.dismiss_velocity;
                if dy.abs() >= self.config.dismiss_distance || fling {
                    let index = self.active;
                    self.dismissal = Some(DeckDismissal::new(index, dy, velocity_y));
                    return DeckRelease::Dismiss(index);
                }
                DeckRelease::Cancel
            }
            Some(DeckAxis::Horizontal) => {
                let projected = self.offset - velocity_x * 0.18;
                let mut page = nearest_deck_page(projected, step, self.count);
                if velocity_x.abs() >= self.config.snap_velocity {
                    let forward = velocity_x < 0.0;
                    page = if forward {
                        (self.active + 1).min(self.count.saturating_sub(1))
                    } else {
                        self.active.saturating_sub(1)
                    };
                }
                self.active = page;
                let target = page as f32 * step;
                if (target - self.offset).abs() < 0.5 {
                    self.offset = target;
                    DeckRelease::Snap(page)
                } else {
                    DeckRelease::Page(page)
                }
            }
            None => DeckRelease::Cancel,
        }
    }

    /// Advances page snap, dismissal and remaining-card gap closing. Returns
    /// every card's pose for the current frame.
    pub fn advance(&mut self, dt_secs: f32) -> bool {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return self.is_animating();
        }
        let dt = dt_secs.min(0.1);
        let step = (self.config.card_width + self.config.stack_offset).max(1.0);
        let target = self.active as f32 * step;
        let delta = target - self.offset;
        if delta.abs() > 0.01 {
            let follow = 1.0 - (-self.config.gap_close_rate * dt).exp();
            self.offset += delta * follow;
        } else {
            self.offset = target;
        }
        let mut finished = None;
        if let Some(dismissal) = self.dismissal.as_mut() {
            if !dismissal.advance(dt, &self.config) {
                finished = Some(dismissal.index);
            }
        }
        if let Some(dismissed_index) = finished {
            self.dismissal = None;
            self.pending_removal = Some(dismissed_index);
            if self.count > 0 {
                self.count -= 1;
                let remaining = self.count;
                if remaining == 0 {
                    self.active = 0;
                } else {
                    self.active = dismissed_index.min(remaining - 1);
                }
                self.offset = self.active as f32 * step;
            }
        }
        self.is_animating()
    }

    pub fn is_animating(&self) -> bool {
        let step = (self.config.card_width + self.config.stack_offset).max(1.0);
        let target = self.active as f32 * step;
        self.dismissal.is_some() || (target - self.offset).abs() > 0.01
    }

    /// Current gap-closing progress in `0.0..=1.0`.
    pub fn gap_closing(&self) -> f32 {
        let step = (self.config.card_width + self.config.stack_offset).max(1.0);
        let target = self.active as f32 * step;
        if step <= 0.0 {
            return 1.0;
        }
        (1.0 - (target - self.offset).abs() / step).clamp(0.0, 1.0)
    }

    pub fn card_poses(&self) -> Vec<DeckCardPose> {
        let step = (self.config.card_width + self.config.stack_offset).max(1.0);
        let page_fraction = self.offset / step;
        let mut poses = Vec::with_capacity(self.count);
        for index in 0..self.count {
            let base = deck_card_pose(index, self.active, &self.config);
            let x = base.x - (page_fraction - self.active as f32) * step;
            let mut y = base.y;
            let mut scale = base.scale;
            if let Some(drag) = &self.drag
                && drag.axis == Some(DeckAxis::Vertical)
                && index == self.active
            {
                y += drag.y - drag.start_y;
            }
            if let Some(dismissal) = &self.dismissal
                && dismissal.index == index
            {
                y = dismissal.y;
                scale *= 1.0 - dismissal.progress * 0.08;
            }
            poses.push(DeckCardPose {
                index,
                x,
                y,
                scale,
                dim: base.dim,
                z_index: base.z_index,
            });
        }
        poses
    }

    pub fn header_pose(&self) -> DeckHeaderPose {
        let step = (self.config.card_width + self.config.stack_offset).max(1.0);
        let page = self.offset / step;
        deck_header_pose(page - page.floor(), &self.config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_layout_overlaps_left_cards_more_than_right_and_dim_fades() {
        let config = DeckConfig::default();
        let center = deck_card_pose(2, 2, &config);
        let left = deck_card_pose(1, 2, &config);
        let right = deck_card_pose(3, 2, &config);
        assert_eq!(center.scale, 1.0);
        assert!(left.x < 0.0 && right.x > 0.0);
        assert!(left.scale < center.scale && right.scale < center.scale);
        assert!(left.dim > 0.0 && right.dim > 0.0);
        assert!(left.z_index < center.z_index);
    }

    #[test]
    fn axis_lock_waits_for_threshold_and_sticks_to_larger_component() {
        assert_eq!(axis_lock(3.0, 2.0, 8.0), None);
        assert_eq!(axis_lock(12.0, 4.0, 8.0), Some(DeckAxis::Horizontal));
        assert_eq!(axis_lock(2.0, 14.0, 8.0), Some(DeckAxis::Vertical));
    }

    #[test]
    fn horizontal_drag_snaps_with_rubber_band_at_edges() {
        let config = DeckConfig::default();
        let mut state = DeckState::new(3, config);
        state.begin_drag(400.0, 100.0);
        state.update_drag(
            400.0 - (config.card_width + config.stack_offset + 80.0),
            101.0,
        );
        assert!(state.offset > config.card_width + config.stack_offset);
        let release = state.end_drag(-900.0, 0.0);
        assert_eq!(release, DeckRelease::Page(1));
        while state.advance(0.016) {}
        assert_eq!(state.active, 1);
        assert!((state.offset - (config.card_width + config.stack_offset)).abs() < 0.02);
    }

    #[test]
    fn vertical_fling_dismisses_active_card_and_closes_gap() {
        let config = DeckConfig::default();
        let mut state = DeckState::new(2, config);
        state.begin_drag(150.0, 100.0);
        state.update_drag(151.0, 20.0);
        assert_eq!(state.end_drag(0.0, -800.0), DeckRelease::Dismiss(0));
        assert!(state.dismissal.is_some());
        let mut frames = 0;
        while state.is_animating() && frames < 500 {
            state.advance(0.016);
            frames += 1;
        }
        assert!(frames < 500);
        assert_eq!(state.count, 1);
        assert_eq!(state.active, 0);
    }

    #[test]
    fn page_dot_positions_center_around_zero() {
        let positions = deck_dot_positions(4, 14.0);
        assert_eq!(positions, vec![-21.0, -7.0, 7.0, 21.0]);
        assert!(deck_dot_positions(1, 14.0).is_empty());
        assert!(deck_dot_positions(0, 14.0).is_empty());
    }

    #[test]
    fn dismissal_flight_moves_away_in_the_gesture_direction() {
        let config = DeckConfig::default();
        let mut downward = DeckDismissal::new(0, 120.0, 600.0);
        downward.advance(0.016, &config);
        assert!(
            downward.y > 120.0,
            "downward dismissal must continue below the release point, got {}",
            downward.y
        );
        let mut upward = DeckDismissal::new(0, -80.0, -800.0);
        upward.advance(0.016, &config);
        assert!(
            upward.y < -80.0,
            "upward dismissal must continue above the release point, got {}",
            upward.y
        );
        // A slow drag dismissed by distance alone must also fly away rather
        // than spring back toward the deck center.
        let mut slow_down = DeckDismissal::new(0, 120.0, 0.0);
        slow_down.advance(0.016, &config);
        assert!(slow_down.y > 120.0);
        let mut slow_up = DeckDismissal::new(0, -120.0, 0.0);
        slow_up.advance(0.016, &config);
        assert!(slow_up.y < -120.0);
    }

    #[test]
    fn header_tracks_active_card_with_visibility() {
        let config = DeckConfig::default();
        assert!(deck_header_pose(0.5, &config).visible);
        let hidden = DeckConfig {
            header_height: 0.0,
            ..config
        };
        assert!(!deck_header_pose(0.5, &hidden).visible);
    }
}
