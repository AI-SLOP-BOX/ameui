//! REQ-452: magnetic snap of a dragged point against painted element bounds.

use super::magnetic_snap::{alignment_guides, snap_coord};
use super::*;

type SnapGuideSegment = (f32, f32, f32, f32);

impl WidgetRenderer {
    /// Snap a dragged point to the edges/centers of cards painted in the most
    /// recent frame, and return the alignment guide segments that fired.
    /// `threshold` is in logical pixels on both axes.
    pub fn snap_drag_point(
        &self,
        x: f32,
        y: f32,
        threshold: f32,
    ) -> (f32, f32, Vec<SnapGuideSegment>) {
        let mut x_targets = Vec::new();
        let mut y_targets = Vec::new();
        for card in &self.card_bounds {
            x_targets.extend([card.x, card.x + card.width / 2.0, card.x + card.width]);
            y_targets.extend([card.y, card.y + card.height / 2.0, card.y + card.height]);
        }
        let snapped_x = snap_coord(x, &x_targets, threshold).map_or(x, |(value, _)| value);
        let snapped_y = snap_coord(y, &y_targets, threshold).map_or(y, |(value, _)| value);

        let mut guides = Vec::new();
        for card in &self.card_bounds {
            guides.extend(alignment_guides(
                [x, y, 1.0, 1.0],
                [card.x, card.y, card.width, card.height],
                threshold,
            ));
        }
        (snapped_x, snapped_y, guides)
    }
}
