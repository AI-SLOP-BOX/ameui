//! Radial / pie-menu item geometry (REQ-459).
//!
//! A radial menu lays its items out on a circle around a center point, and a
//! flick gesture selects whichever item the release direction points at. All
//! four operations below are pure numeric transforms: item angles, item
//! positions on the circle, a flick delta -> direction angle, and a direction
//! angle -> nearest item index. Keeping them stateless lets the math stay on
//! the host side without any view-tree or renderer state.
//!
//! This is the pure geometry slice only. The `PieMenu` DSL node, its view
//! variants, the Vello paint path, and the pointer/flick input wiring are all
//! pending, so nothing in the renderer consults these functions yet; only the
//! unit tests below do.
#![allow(dead_code)] // View / paint / input wiring pending; tests consume this today

use std::f32::consts::{FRAC_PI_2, TAU};

/// Evenly spaced item angles in radians, starting at `-PI/2` (the top of the
/// circle in screen coordinates, where positive Y points down).
///
/// For `count` items the slot width is `TAU / count`, so item `i` sits at
/// `-PI/2 + i * TAU / count`. Semantics:
/// - `count == 0` yields an empty vector (no division by zero).
/// - `count == 1` yields a single item at `-PI/2`.
/// - The result is deterministic and contains only finite values for any
///   finite `count`; no state or rounding is shared between calls.
pub(crate) fn pie_item_angles(count: usize) -> Vec<f32> {
    if count == 0 {
        return Vec::new();
    }
    let step = TAU / count as f32;
    let start = -FRAC_PI_2;
    (0..count).map(|i| start + i as f32 * step).collect()
}

/// Position of an item placed at `angle` on a circle of `radius` around
/// `(cx, cy)`, using screen coordinates (positive Y down).
///
/// This is the exact inverse of the layout used by [`pie_item_angles`]: an
/// item at `-PI/2` lands at `(cx, cy - radius)` (the top), one at `0` lands at
/// `(cx + radius, cy)` (the right), and so on. Semantics:
/// - If the center is non-finite, fails closed to `(0.0, 0.0)`.
/// - If the center is finite but the radius or angle is non-finite, returns
///   the center unchanged (a degenerate, zero-length placement).
/// - Otherwise computes `cx + radius * cos(angle), cy + radius * sin(angle)`.
pub(crate) fn pie_item_position(cx: f32, cy: f32, radius: f32, angle: f32) -> (f32, f32) {
    if !cx.is_finite() || !cy.is_finite() {
        return (0.0, 0.0);
    }
    if !radius.is_finite() || !angle.is_finite() {
        return (cx, cy);
    }
    (cx + radius * angle.cos(), cy + radius * angle.sin())
}

/// Direction angle in radians of a flick delta `(dx, dy)`, in the same
/// screen-space convention as [`pie_item_angles`] / [`pie_item_position`].
///
/// A flick "up" has a negative `dy` and maps to `-PI/2` (the top item), a
/// flick "right" has a positive `dx` and maps to `0`, and so on. This is
/// `atan2(dy, dx)`, so feeding it the delta from a point on the circle back
/// through to its item recovers that item's angle. Semantics:
/// - A zero delta yields `0.0` (the right direction), matching `atan2(0, 0)`.
/// - Non-finite input fails closed to `0.0`, never producing NaN.
pub(crate) fn direction_to_angle(dx: f32, dy: f32) -> f32 {
    if !dx.is_finite() || !dy.is_finite() {
        return 0.0;
    }
    dy.atan2(dx)
}

/// Index of the item whose angle is nearest to `angle`, for `count` evenly
/// spaced items laid out by [`pie_item_angles`].
///
/// The offset from the first item direction is reduced into `[0, TAU)` and
/// rounded to the nearest slot. The final modulo folds a round-up at the far
/// end of the circle back to index `0`, so the seam between the last and
/// first items wraps correctly. Item boundaries are the halfway points
/// between adjacent item angles; a direction exactly on a boundary rounds
/// toward the higher index (`f32::round` is half-away-from-zero). Semantics:
/// - `count == 0` (no items) returns `0`.
/// - A non-finite `angle` fails closed to `0`.
/// - `count == 1` always returns `0`.
pub(crate) fn angle_to_index(angle: f32, count: usize) -> usize {
    if count == 0 || !angle.is_finite() {
        return 0;
    }
    let step = TAU / count as f32;
    let offset = (angle + FRAC_PI_2).rem_euclid(TAU);
    let slot = (offset / step).round() as usize;
    slot % count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    /// PIN (REQ-459): four items sit at the cardinal directions. With positive
    /// Y down, `-PI/2` is top, `0` is right, `PI/2` is bottom, `PI` is left.
    #[test]
    fn four_items_at_cardinal_directions() {
        let angles = pie_item_angles(4);
        assert_eq!(angles.len(), 4);
        assert!(approx(angles[0], -FRAC_PI_2), "top: {}", angles[0]);
        assert!(approx(angles[1], 0.0), "right: {}", angles[1]);
        assert!(approx(angles[2], FRAC_PI_2), "bottom: {}", angles[2]);
        assert!(
            approx(angles[3], std::f32::consts::PI),
            "left: {}",
            angles[3]
        );
    }

    /// PIN (REQ-459): item positions lie exactly on the requested circle at
    /// the cardinal angles, a fixed radius from the center.
    #[test]
    fn item_position_lies_on_circle() {
        let (cx, cy, r) = (100.0_f32, 100.0_f32, 50.0_f32);
        let top = pie_item_position(cx, cy, r, -FRAC_PI_2);
        let right = pie_item_position(cx, cy, r, 0.0);
        let bottom = pie_item_position(cx, cy, r, FRAC_PI_2);
        let left = pie_item_position(cx, cy, r, std::f32::consts::PI);
        assert!(approx(top.0, cx) && approx(top.1, cy - r), "top: {top:?}");
        assert!(
            approx(right.0, cx + r) && approx(right.1, cy),
            "right: {right:?}"
        );
        assert!(
            approx(bottom.0, cx) && approx(bottom.1, cy + r),
            "bottom: {bottom:?}"
        );
        assert!(
            approx(left.0, cx - r) && approx(left.1, cy),
            "left: {left:?}"
        );
    }

    /// PIN (REQ-459): a flick delta maps to the nearest item sector. The four
    /// cardinal flicks pick their matching items, and a right-leaning diagonal
    /// picks the right item (closer to `0` than to `-PI/2`).
    #[test]
    fn direction_maps_to_nearest_sector() {
        assert!(approx(direction_to_angle(0.0, -10.0), -FRAC_PI_2));
        assert_eq!(angle_to_index(direction_to_angle(0.0, -10.0), 4), 0);
        assert_eq!(angle_to_index(direction_to_angle(10.0, 0.0), 4), 1);
        assert_eq!(angle_to_index(direction_to_angle(0.0, 10.0), 4), 2);
        assert_eq!(angle_to_index(direction_to_angle(-10.0, 0.0), 4), 3);
        assert_eq!(angle_to_index(direction_to_angle(12.0, -6.0), 4), 1);
    }

    /// PIN (REQ-459): the seam between the last item (left, `PI`) and the first
    /// item (top, `-PI/2`) wraps around. Just above the seam resolves to index
    /// 0; just below it resolves to index 3 — not a clamped or negative index.
    #[test]
    fn angle_to_index_wraps_at_seam() {
        let seam = -(FRAC_PI_2 + std::f32::consts::FRAC_PI_4); // -3PI/4, between top and left
        assert_eq!(angle_to_index(seam + 0.01, 4), 0);
        assert_eq!(angle_to_index(seam - 0.01, 4), 3);
        // A full turn lands back on the same item as the base direction.
        assert_eq!(
            angle_to_index(-FRAC_PI_2, 4),
            angle_to_index(-FRAC_PI_2 + TAU, 4)
        );
    }

    /// PIN (REQ-459): degenerate counts and non-finite inputs fail closed and
    /// stay deterministic (no NaN, no out-of-range indices).
    #[test]
    fn degenerate_counts_and_non_finite_inputs() {
        assert!(pie_item_angles(0).is_empty());
        assert_eq!(pie_item_angles(1), vec![-FRAC_PI_2]);
        assert_eq!(angle_to_index(0.0, 0), 0);
        assert_eq!(angle_to_index(0.0, 1), 0);
        assert_eq!(angle_to_index(std::f32::consts::PI, 1), 0);

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(direction_to_angle(bad, 0.0), 0.0);
            assert_eq!(direction_to_angle(0.0, bad), 0.0);
            assert_eq!(angle_to_index(bad, 4), 0);
            assert_eq!(pie_item_position(bad, 1.0, 2.0, 0.0), (0.0, 0.0));
            assert_eq!(pie_item_position(1.0, bad, 2.0, 0.0), (0.0, 0.0));
            assert_eq!(pie_item_position(1.0, 2.0, bad, 0.0), (1.0, 2.0));
            assert_eq!(pie_item_position(1.0, 2.0, 3.0, bad), (1.0, 2.0));
        }
    }
}
