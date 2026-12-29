//! REQ-554 — paint adapter for `fluid_reflow` interpolated text positions.
//!
//! REQ-360 owns the pure half of fluid reflow: it matches old and new clusters
//! by stable key and interpolates their positions at a normalized time `t`.
//! This module is the small rendering-side bridge: given a matched plan and a
//! cluster key it converts the interpolated position into the **paint-only Y
//! delta** a text leaf must apply on top of its already-final layout box.
//!
//! Layout is deliberately not touched. When a width change happens the final
//! layout is installed immediately; only the paint position glides from the
//! old Y to the new one. Applying the delta as a relative paint shift (rather
//! than changing the layout slot) keeps siblings, hit bounds and the wrapping
//! decision stable while the glyphs move.
//!
//! The public helpers are pure and clock-free so the headless measurement pin
//! can sample them at `t = 0 / 0.5 / 1`. Full automatic wiring into the
//! widget paint walk and animation clock remains a residual; the pin drives
//! the sampled deltas through the harness so the painted bounds are real
//! harness output, not a re-statement of the formula.

use crate::fluid_reflow::{ClusterKey, ReflowPlan};

/// Paint-only Y delta for one matched cluster at normalized `t`.
///
/// Returns `None` when the key is not in the plan (an added/removed cluster has
/// no glide). The final layout Y is the plan's `t = 1` endpoint, so the delta
/// is `interpolated_y(t) - final_y`: zero at the end, equal to the old-to-new
/// distance at the start. Non-finite results are rejected.
pub fn paint_y_offset(plan: &ReflowPlan, key: &ClusterKey, t: f32) -> Option<f32> {
    let final_y = plan.position_of(key, 1.0)?.y;
    let at = plan.position_of(key, t)?;
    let dy = at.y - final_y;
    dy.is_finite().then_some(dy)
}

/// Same delta snapped to whole logical pixels, for paint paths (and harness
/// `View::Offset`) that place text on an integer pixel grid.
pub fn paint_y_offset_pixels(plan: &ReflowPlan, key: &ClusterKey, t: f32) -> Option<i32> {
    paint_y_offset(plan, key, t).map(|dy| dy.round() as i32)
}

/// Paint bounds of a cluster at `t`, given its final-layout bounds.
///
/// Only the vertical position moves; width and height belong to the final
/// layout and are returned unchanged. Returns `None` for unmatched keys.
pub fn paint_bounds(
    plan: &ReflowPlan,
    key: &ClusterKey,
    t: f32,
    target: [f32; 4],
) -> Option<[f32; 4]> {
    let dy = paint_y_offset(plan, key, t)?;
    Some([target[0], target[1] + dy, target[2], target[3]])
}

/// Paint-only Y delta for a text node identified by its final text content.
///
/// The paint walk uses this to apply an active reflow plan without changing
/// layout slots. When several matched clusters share the text, the first in
/// stable match order supplies the delta; unmatched text is unchanged.
pub fn text_paint_y_offset(plan: &ReflowPlan, text: &str, t: f32) -> f32 {
    plan.matched
        .iter()
        .find(|matched| matched.key.text == text)
        .map(|matched| matched.position_at(t).y - matched.new_pos.y)
        .filter(|dy| dy.is_finite())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fluid_reflow::{Cluster, Point, interpolate_scalar, match_clusters};

    fn key(text: &str) -> ClusterKey {
        ClusterKey::new(crate::fluid_reflow::RunId::inline(0), 0, text)
    }

    /// The adapter consumes the plan's endpoints exactly: no glide at `t = 1`,
    /// full old-to-new delta at `t = 0`, and the midpoint half-way between.
    #[test]
    fn paint_y_offset_tracks_the_plan_endpoints() {
        let old = Cluster::new(key("fps"), Point::new(10.0, 20.0));
        let new = Cluster::new(key("fps"), Point::new(10.0, 80.0));
        let plan = match_clusters(&[old], &[new]);
        let k = key("fps");
        assert_eq!(paint_y_offset(&plan, &k, 0.0), Some(-60.0));
        assert_eq!(paint_y_offset(&plan, &k, 0.5), Some(-30.0));
        assert_eq!(paint_y_offset(&plan, &k, 1.0), Some(0.0));
        assert_eq!(paint_y_offset_pixels(&plan, &k, 0.5), Some(-30));
        assert_eq!(
            paint_bounds(&plan, &k, 0.5, [0.0, 80.0, 20.0, 16.0]),
            Some([0.0, 50.0, 20.0, 16.0])
        );
        assert_eq!(
            plan.position_of(&k, 0.5).unwrap().y,
            interpolate_scalar(20.0, 80.0, 0.5)
        );
        assert_eq!(paint_y_offset(&plan, &key("gone"), 0.5), None);
        // The automatic paint walk matches a text leaf by its final text and
        // shifts only that leaf; unrelated text stays at its layout slot.
        assert_eq!(text_paint_y_offset(&plan, "fps", 0.5), -30.0);
        assert_eq!(text_paint_y_offset(&plan, "unrelated", 0.5), 0.0);
        assert_eq!(text_paint_y_offset(&plan, "fps", 1.0), 0.0);
    }
}
