//! Rubber-band marquee multi-select: pure geometry slice (REQ-464).
//!
//! In a layer / asset list, dragging out a rectangle selects every item whose
//! bounds overlap that rectangle. This module holds only the deterministic,
//! finite-safe geometry primitives for that behaviour:
//!
//! - [`normalize_rect`] turns the two corners of a drag into a canonical
//!   rectangle, independent of drag direction.
//! - [`rects_intersect`] is the overlap predicate between two rectangles.
//! - [`marquee_select`] turns a marquee plus a list of item rectangles into the
//!   ordered indices of the overlapping items.
//!
//! Rectangles use the crate-wide `[x, y, width, height]` convention. The two
//! arguments to [`normalize_rect`] are corner *points* `(x, y)`; its result is
//! a `[x, y, width, height]` rectangle with non-negative extents.
//!
//! This is the geometry-only slice: the pointer-drag FSM, the selection-set
//! update, and the paint path that draws the rubber band are all pending.
//! Nothing in the renderer consults these helpers yet — only the unit tests
//! below do.
#![allow(dead_code)] // pointer/selection/paint wiring pending; tests consume this today

/// Canonicalize the two corners of a drag into `[x, y, width, height]`.
///
/// The drag may start at any corner and end at any opposite corner: the result
/// is always the axis-aligned box spanning both points, with the top-left as
/// `(x, y)` and non-negative `width`/`height`. Both diagonals of the same
/// rectangle therefore normalize to an identical result, which is what makes
/// rubber-band selection direction-independent.
///
/// Finite-safe: if any coordinate is non-finite (NaN or an infinity) the
/// function fails closed and returns a degenerate `[0.0, 0.0, 0.0, 0.0]`.
/// Such a rectangle never intersects anything (see [`rects_intersect`]).
///
/// This is a pure function: no state, no rounding, no mutation of inputs.
pub(crate) fn normalize_rect(x0: f32, y0: f32, x1: f32, y1: f32) -> [f32; 4] {
    if ![x0, y0, x1, y1].into_iter().all(f32::is_finite) {
        return [0.0; 4];
    }
    let left = x0.min(x1);
    let top = y0.min(y1);
    [left, top, x0.max(x1) - left, y0.max(y1) - top]
}

/// Whether two `[x, y, width, height]` rectangles overlap.
///
/// Semantics:
/// - The intersection requires *strictly positive* overlap on both axes:
///   `a.x < b.x + b.w`, `b.x < a.x + a.w`, and likewise for `y`/`height`.
///   Rectangles that merely touch at an edge or corner do **not** intersect.
/// - Degenerate rectangles (width or height `<= 0`) fail closed: they have no
///   area and never intersect, so a marquee produced by a click without a drag
///   selects nothing.
/// - Any non-finite coordinate fails closed (`false`) before any math, so NaN
///   and infinities can never produce a spurious selection.
///
/// This is a pure function: no state, no rounding, no mutation of inputs.
pub(crate) fn rects_intersect(a: [f32; 4], b: [f32; 4]) -> bool {
    if !a.iter().chain(b.iter()).all(|v| v.is_finite())
        || a[2] <= 0.0
        || a[3] <= 0.0
        || b[2] <= 0.0
        || b[3] <= 0.0
    {
        return false;
    }
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// Indices of the items overlapping `marquee`, in input order.
///
/// Both `marquee` and each entry of `items` are `[x, y, width, height]`
/// rectangles. Indices are pushed in ascending order (the iteration order of
/// `items`), so the result is deterministic regardless of any downstream
/// set/hash ordering. An item is included exactly when [`rects_intersect`]
/// reports an overlap, so non-finite item geometry is skipped rather than
/// selected.
///
/// Finite-safe: a non-finite or degenerate marquee selects nothing (an empty
/// `Vec`). This is a pure function: no state, no mutation of inputs.
pub(crate) fn marquee_select(marquee: [f32; 4], items: &[[f32; 4]]) -> Vec<usize> {
    let mut selected = Vec::new();
    for (index, &item) in items.iter().enumerate() {
        if rects_intersect(marquee, item) {
            selected.push(index);
        }
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-464): dragging the same rectangle from any of its four corners
    /// normalizes to the identical `[x, y, width, height]` box. Also covers a
    /// box in negative coordinate space and the non-finite fail-closed path.
    #[test]
    fn normalize_from_any_corner() {
        let expected = [10.0_f32, 20.0, 30.0, 40.0];
        assert_eq!(normalize_rect(10.0, 20.0, 40.0, 60.0), expected, "TL -> BR");
        assert_eq!(normalize_rect(40.0, 60.0, 10.0, 20.0), expected, "BR -> TL");
        assert_eq!(normalize_rect(40.0, 20.0, 10.0, 60.0), expected, "TR -> BL");
        assert_eq!(normalize_rect(10.0, 60.0, 40.0, 20.0), expected, "BL -> TR");

        assert_eq!(
            normalize_rect(-5.0, -5.0, 5.0, 5.0),
            [-5.0, -5.0, 10.0, 10.0],
            "negative coordinates"
        );

        // A zero-size drag is a degenerate, non-intersecting rectangle.
        assert_eq!(normalize_rect(7.0, 9.0, 7.0, 9.0), [7.0, 9.0, 0.0, 0.0]);

        for nan in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(normalize_rect(nan, 0.0, 1.0, 1.0), [0.0; 4]);
            assert_eq!(normalize_rect(0.0, nan, 1.0, 1.0), [0.0; 4]);
            assert_eq!(normalize_rect(0.0, 0.0, nan, 1.0), [0.0; 4]);
            assert_eq!(normalize_rect(0.0, 0.0, 1.0, nan), [0.0; 4]);
        }
    }

    /// PIN (REQ-464): genuine overlap is true, disjoint boxes are false, and
    /// the boundary cases (edge touch, zero area, non-finite geometry) fail
    /// closed so a marquee cannot accidentally select an item.
    #[test]
    fn intersect_overlap_vs_disjoint() {
        let a = [0.0_f32, 0.0, 10.0, 10.0];
        assert!(
            rects_intersect(a, [5.0, 5.0, 10.0, 10.0]),
            "partial overlap"
        );
        assert!(
            rects_intersect(a, [2.0, 2.0, 3.0, 3.0]),
            "item inside marquee"
        );
        assert!(rects_intersect(a, a), "identical boxes overlap");

        assert!(!rects_intersect(a, [10.0, 0.0, 5.0, 5.0]), "touching edge");
        assert!(!rects_intersect(a, [11.0, 11.0, 5.0, 5.0]), "disjoint");
        assert!(!rects_intersect(a, [0.0, 0.0, 0.0, 10.0]), "zero width");
        assert!(!rects_intersect(a, [0.0, 0.0, 10.0, 0.0]), "zero height");
        assert!(
            !rects_intersect(a, [f32::NAN, 0.0, 5.0, 5.0]),
            "NaN geometry"
        );
        assert!(
            !rects_intersect(a, [f32::INFINITY, 0.0, 5.0, 5.0]),
            "infinite geometry"
        );
    }

    /// PIN (REQ-464): a marquee selects exactly the items it overlaps, in
    /// input order, and a degenerate (click-without-drag) marquee selects
    /// nothing even when it sits inside an item.
    #[test]
    fn marquee_selects_intersecting_items_only() {
        let items = [
            [0.0_f32, 0.0, 10.0, 10.0], // 0: overlapped
            [20.0, 20.0, 5.0, 5.0],     // 1: far away
            [9.0, 9.0, 10.0, 10.0],     // 2: overlapped at a corner
            [5.0, 6.0, 2.0, 2.0],       // 3: fully inside
            [50.0, 0.0, 5.0, 5.0],      // 4: disjoint
        ];
        // Marquee [5, 5, 10, 10] spans x=5..15, y=5..15.
        let marquee = normalize_rect(15.0, 15.0, 5.0, 5.0);
        assert_eq!(marquee_select(marquee, &items), vec![0, 2, 3]);

        // A click (zero-area marquee) inside item 0 selects nothing.
        assert!(marquee_select(normalize_rect(6.0, 6.0, 6.0, 6.0), &items).is_empty());

        // A non-finite marquee fails closed to an empty selection.
        assert!(marquee_select([0.0, 0.0, f32::NAN, 10.0], &items).is_empty());

        // Empty input yields an empty selection.
        assert!(marquee_select(marquee, &[]).is_empty());
    }
}
