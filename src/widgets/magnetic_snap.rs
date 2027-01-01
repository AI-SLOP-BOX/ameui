//! Magnetic snap + alignment guides: pure geometry slice (REQ-452).
//!
//! When a node is dragged near another node, a design-tool style snapping
//! system pulls the dragged coordinate onto the other node's edges and paints
//! thin alignment guides across the two boxes. This module holds only the
//! deterministic, finite-safe geometry primitives for that behaviour:
//!
//! - [`snap_coord`] picks the nearest snap target within a threshold.
//! - [`alignment_guides`] turns two rectangles into guide segments for the
//!   six classic alignment lines (left / center / right / top / middle / bottom).
//!
//! Rectangles use the crate-wide `[x, y, width, height]` convention. Guide
//! segments are `[x1, y1, x2, y2]` in the same coordinate space.
//!
//! The renderer wraps these helpers in `WidgetRenderer::snap_drag_point` /
//! `apply_magnetic_snap`: `.snap_to_others(threshold)` sets the threshold,
//! the drag-time override snaps the point, and the returned guide segments
//! are painted as thin alignment lines (`active_snap_guides`).
#![allow(dead_code)] // pure helpers consumed by renderer/tests

/// Snap `value` to the nearest entry of `targets` within `threshold`.
///
/// Returns `(snapped_coordinate, target_index)`, where the coordinate is the
/// target value itself (the position the caller should move to) and the index
/// identifies which entry of `targets` won.
///
/// Semantics:
/// - A candidate qualifies when `abs(target - value) <= threshold` (the
///   boundary is inclusive). Among qualifying candidates the one with the
///   smallest distance wins.
/// - Ties resolve to the *earliest* index in `targets` (`<`, never `<=`), so
///   the result is deterministic regardless of hash/map iteration order.
/// - Non-finite targets are skipped. A non-finite `value`, or a `threshold`
///   that is non-finite or negative, yields `None` (fail closed: there is no
///   meaningful snap to report).
/// - An empty `targets` slice yields `None`.
///
/// This is a pure function: no state, no rounding, no mutation of inputs.
pub(crate) fn snap_coord(value: f32, targets: &[f32], threshold: f32) -> Option<(f32, usize)> {
    if !value.is_finite() || !threshold.is_finite() || threshold < 0.0 {
        return None;
    }

    let mut best: Option<(f32, usize, f32)> = None; // (target, index, distance)
    for (index, &target) in targets.iter().enumerate() {
        if !target.is_finite() {
            continue;
        }
        let distance = (target - value).abs();
        if distance > threshold {
            continue;
        }
        // Strict `<` keeps the first candidate on an exact tie.
        if best.is_none_or(|(_, _, best_distance)| distance < best_distance) {
            best = Some((target, index, distance));
        }
    }

    best.map(|(target, index, _)| (target, index))
}

/// Guide segments for the alignment lines shared by rectangles `a` and `b`.
///
/// Each rectangle is `[x, y, width, height]`. For each of the six edge pairs
/// (left/left, center-x/center-x, right/right, top/top, center-y/center-y,
/// bottom/bottom) that match within `threshold`, one segment is emitted:
///
/// - Vertical edges (left / center-x / right) produce a vertical line at the
///   snapped coordinate, spanning from the higher box's top to the lower
///   box's bottom: `[gx, min(top), gx, max(bottom)]`.
/// - Horizontal edges (top / center-y / bottom) produce a horizontal line at
///   the snapped coordinate, spanning from the leftmost box's left to the
///   rightmost box's right: `[min(left), gy, max(right), gy]`.
///
/// Segments are always pushed in the fixed order above (left, center-x,
/// right, top, center-y, bottom), so the output is deterministic. Boxes that
/// are far apart on every axis yield an empty `Vec`, as do any inputs with
/// non-finite coordinates or an invalid threshold.
pub(crate) fn alignment_guides(
    a: [f32; 4],
    b: [f32; 4],
    threshold: f32,
) -> Vec<(f32, f32, f32, f32)> {
    // Fail closed on any non-finite geometry or threshold before doing math.
    if !a.iter().chain(b.iter()).all(|v| v.is_finite()) || !threshold.is_finite() || threshold < 0.0
    {
        return Vec::new();
    }

    let [ax, ay, aw, ah] = a;
    let [bx, by, bw, bh] = b;

    let a_left = ax;
    let a_center_x = ax + aw * 0.5;
    let a_right = ax + aw;
    let b_left = bx;
    let b_center_x = bx + bw * 0.5;
    let b_right = bx + bw;

    let a_top = ay;
    let a_middle_y = ay + ah * 0.5;
    let a_bottom = ay + ah;
    let b_top = by;
    let b_middle_y = by + bh * 0.5;
    let b_bottom = by + bh;

    let top = a_top.min(b_top);
    let bottom = a_bottom.max(b_bottom);
    let left = a_left.min(b_left);
    let right = a_right.max(b_right);

    let mut guides = Vec::new();

    // Vertical alignment lines: the guide sits at the shared x coordinate.
    for &edge_a in &[a_left, a_center_x, a_right] {
        if let Some((gx, _)) = snap_coord(edge_a, &[b_left, b_center_x, b_right], threshold) {
            guides.push((gx, top, gx, bottom));
        }
    }

    // Horizontal alignment lines: the guide sits at the shared y coordinate.
    for &edge_a in &[a_top, a_middle_y, a_bottom] {
        if let Some((gy, _)) = snap_coord(edge_a, &[b_top, b_middle_y, b_bottom], threshold) {
            guides.push((left, gy, right, gy));
        }
    }

    guides
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-452): a target exactly on the value wins with index 0, and a
    /// value within the threshold snaps to the target coordinate (not the
    /// original value). Also covers the inclusive boundary.
    #[test]
    fn snap_within_threshold_returns_nearest_target() {
        let targets = [10.0_f32, 20.0, 30.0];
        assert_eq!(snap_coord(20.0, &targets, 2.0), Some((20.0, 1)));
        assert_eq!(snap_coord(20.5, &targets, 1.0), Some((20.0, 1)));
        // Exactly at the threshold is a hit (inclusive).
        assert_eq!(snap_coord(22.0, &targets, 2.0), Some((20.0, 1)));
    }

    /// PIN (REQ-452): equidistant targets resolve to the earliest index, and
    /// non-finite values/targets/invalid thresholds fail closed.
    #[test]
    fn snap_ties_and_non_finite_inputs() {
        assert_eq!(snap_coord(15.0, &[10.0, 20.0], 10.0), Some((10.0, 0)));
        assert_eq!(snap_coord(5.0, &[f32::NAN, 10.0], 6.0), Some((10.0, 1)));
        assert_eq!(snap_coord(f32::NAN, &[10.0], 5.0), None);
        assert_eq!(snap_coord(10.0, &[10.0], f32::NAN), None);
        assert_eq!(snap_coord(10.0, &[10.0], -1.0), None);
        assert_eq!(snap_coord(10.0, &[], 5.0), None);
    }

    /// PIN (REQ-452): a value outside every threshold yields no snap.
    #[test]
    fn snap_outside_threshold_returns_none() {
        let targets = [10.0_f32, 20.0, 30.0];
        assert_eq!(snap_coord(25.0, &targets, 3.0), None);
        // A zero threshold only snaps exact matches; 20.5 matches none.
        assert_eq!(snap_coord(20.5, &targets, 0.0), None);
    }

    /// PIN (REQ-452): boxes that share edges emit guides for exactly those
    /// alignments, and each segment spans the union of the two boxes.
    #[test]
    fn guide_emitted_for_aligned_edges() {
        // Sharing the left edge (vertically apart): left/center/right x-edges
        // align into three vertical guides spanning y=0..30.
        let vertical = alignment_guides([0.0, 0.0, 10.0, 10.0], [0.0, 20.0, 10.0, 10.0], 0.5);
        assert_eq!(vertical.len(), 3, "left/center/right align: {vertical:?}");
        assert_eq!(vertical[0], (0.0, 0.0, 0.0, 30.0), "left guide");
        assert_eq!(vertical[2], (10.0, 0.0, 10.0, 30.0), "right guide");

        // Sharing the top edge (horizontally apart): top/middle/bottom y-edges
        // align into three horizontal guides spanning x=0..30.
        let horizontal = alignment_guides([0.0, 0.0, 10.0, 10.0], [20.0, 0.0, 10.0, 10.0], 0.5);
        assert_eq!(
            horizontal.len(),
            3,
            "top/middle/bottom align: {horizontal:?}"
        );
        assert_eq!(horizontal[0], (0.0, 0.0, 30.0, 0.0), "top guide");

        // Identical boxes align on all six edges.
        let all = alignment_guides([0.0, 0.0, 10.0, 10.0], [0.0, 0.0, 10.0, 10.0], 0.5);
        assert_eq!(all.len(), 6, "all six edges align: {all:?}");
    }

    /// PIN (REQ-452): rectangles with no edges within the threshold produce
    /// no guides, and non-finite geometry fails closed.
    #[test]
    fn no_guides_for_far_apart_rects() {
        let guides = alignment_guides([0.0, 0.0, 10.0, 10.0], [100.0, 100.0, 10.0, 10.0], 2.0);
        assert!(guides.is_empty(), "far-apart boxes: {guides:?}");
        assert!(
            alignment_guides([0.0, 0.0, 10.0, 10.0], [f32::NAN, 0.0, 10.0, 10.0], 2.0).is_empty()
        );
    }
}
