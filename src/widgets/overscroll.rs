//! Overscroll rubber-band restore + scroll snap points: pure math slice (REQ-451).
//!
//! When a scroll view is dragged past either edge, the content does not move
//! one-for-one with the pointer: it resists more the further it is pulled and
//! is strictly bounded by the viewport extent. On release the displacement
//! eases back to exactly `0.0`. With snapping enabled, a settled offset is
//! pulled onto the nearest child boundary within a threshold.
//!
//! This module holds only the deterministic, finite-safe math primitives for
//! that behaviour:
//!
//! - [`rubber_band_offset`] maps raw out-of-bounds displacement to a bounded,
//!   diminishing-resistance visual offset.
//! - [`restore_offset`] samples an eased return-to-zero curve at a timestamp,
//!   landing on exactly `0.0` at the deadline.
//! - [`nearest_snap_point`] picks the nearest snap coordinate within a threshold.
//! - [`carousel_card_snap_points`] computes center-aligned horizontal snap
//!   offsets for overlapping card carousels.
//! - [`carousel_depth_transform`] maps a card's distance from the viewport
//!   center to smooth `scale`, `opacity`, and `z_index` depth values.
//!
//! The renderer's scroll physics consults these helpers directly: touch drags
//! call [`rubber_band_offset`] at the edge, release captures the displacement
//! for [`restore_offset`], and a configured snap point is chosen with
//! [`nearest_snap_point`] before the scroll settles. The `.ame`
//! `snap_to_children` modifier is still pending; snapping is currently
//! configured through the renderer's headless/tooling entry point.

/// Diminishing-resistance constant used by live scroll edge handling.
pub(crate) const RUBBER_BAND_RESISTANCE: f32 = 0.55;

/// Deadline (in milliseconds) of the eased return-to-zero after release.
#[allow(dead_code)]
pub(crate) const RESTORE_DURATION_MS: u64 = 240;

/// Map a raw out-of-bounds scroll displacement to a bounded rubber-band offset.
///
/// Uses the classic diminishing-resistance curve (the same shape used by
/// iOS-style scroll views):
///
/// ```text
/// f(x) = (1 - 1 / (|x| * c / d + 1)) * d, with the sign of x restored
/// ```
///
/// where `x` is `overscroll`, `d` is `dimension` (the viewport extent) and `c`
/// is `resistance`. Semantics:
///
/// - The result has the same sign as `overscroll` (pulling past the top yields
///   a negative offset, past the bottom a positive one).
/// - It is strictly bounded by `dimension`: as the pull grows without limit
///   the offset approaches, but never reaches or exceeds, `dimension`.
/// - Resistance diminishes with distance: each equal increment of raw
///   overscroll produces a smaller increment of visual offset (the slope
///   `d² * c / (d + c|x|)²` decreases monotonically as `|x|` grows).
/// - `resistance == 0` yields `0.0` (a perfectly rigid edge); larger
///   resistance means a smaller offset for the same pull.
/// - Any non-finite input, or a non-positive `dimension`, fails closed to
///   `0.0`. A negative `resistance` is clamped to `0.0`.
///
/// The arithmetic is done in `f64` so large-but-finite `f32` inputs cannot
/// overflow the intermediate product; the final value is re-checked for
/// finiteness. This is a pure function: no state, no mutation of inputs.
pub(crate) fn rubber_band_offset(overscroll: f32, dimension: f32, resistance: f32) -> f32 {
    if !overscroll.is_finite()
        || !dimension.is_finite()
        || dimension <= 0.0
        || !resistance.is_finite()
    {
        return 0.0;
    }
    let resistance = resistance.max(0.0);
    let dimension = f64::from(dimension);
    let magnitude = f64::from(overscroll.abs());
    // (1 - 1/(|x|*c/d + 1)) * d  ->  in [0, d) for c >= 0, |x| >= 0.
    let bounded = (1.0 - 1.0 / (magnitude * f64::from(resistance) / dimension + 1.0)) * dimension;
    let result = bounded.copysign(f64::from(overscroll)) as f32;
    if result.is_finite() { result } else { 0.0 }
}

/// eased offset back toward `0.0` at `now_ms` after an elastic release.
///
/// The offset starts at `overscrolled` when `now_ms == start_ms` and follows an
/// ease-out cubic `(1 - t)³` where `t = elapsed / duration_ms`, so it decays
/// quickly at first and settles gently. Key guarantees:
///
/// - At the deadline (`now_ms >= start_ms + duration_ms`) the result is
///   **exactly** `0.0` (the deadline branch returns it directly, so float
///   rounding can never leave a tiny residual).
/// - `now_ms < start_ms` (via saturating subtraction) yields the full starting
///   offset; `duration_ms == 0` lands on `0.0` immediately.
/// - The sign of `overscrolled` is preserved until the value lands on `0.0`.
/// - A non-finite `overscrolled` fails closed to `0.0`. Elapsed time is
///   computed with saturating `u64` arithmetic and the ratio in `f64`, so
///   extreme timestamps cannot wrap or overflow.
///
/// This is a pure function: no state, no clock access, no mutation of inputs.
#[allow(dead_code)]
pub(crate) fn restore_offset(
    overscrolled: f32,
    now_ms: u64,
    start_ms: u64,
    duration_ms: u64,
) -> f32 {
    if !overscrolled.is_finite() {
        return 0.0;
    }
    let elapsed = now_ms.saturating_sub(start_ms);
    if elapsed >= duration_ms {
        // Includes duration_ms == 0. Return the exact zero, not an
        // underflowed epsilon from the eased curve.
        return 0.0;
    }
    // duration_ms > 0 here (elapsed < duration), so the division is defined.
    let t = elapsed as f64 / duration_ms as f64;
    let remaining = 1.0 - t; // in (0, 1]
    let eased = remaining * remaining * remaining; // ease-out cubic
    let value = (f64::from(overscrolled) * eased) as f32;
    if value.is_finite() { value } else { 0.0 }
}

/// Pick the snap point nearest to `offset` within `threshold`.
///
/// Returns the coordinate of the winning point itself (the position the caller
/// should settle on), or `None` when no point qualifies. Semantics:
///
/// - A candidate qualifies when `abs(point - offset) <= threshold` (the
///   boundary is inclusive). Among qualifying candidates the one with the
///   smallest distance wins.
/// - Ties resolve to the *earliest* entry in `points` (strict `<`, never
///   `<=`), so the result is deterministic and independent of iteration order.
/// - Non-finite points are skipped. A non-finite `offset`, a non-finite or
///   negative `threshold`, or an empty `points` slice yields `None`.
///
/// This is a pure function: no state, no rounding, no mutation of inputs.
pub(crate) fn nearest_snap_point(offset: f32, points: &[f32], threshold: f32) -> Option<f32> {
    if !offset.is_finite() || !threshold.is_finite() || threshold < 0.0 {
        return None;
    }
    let mut best: Option<(f32, f32)> = None; // (point, distance)
    for &point in points {
        if !point.is_finite() {
            continue;
        }
        let distance = (point - offset).abs();
        if distance > threshold {
            continue;
        }
        // Strict `<` keeps the first candidate on an exact tie.
        if best.is_none_or(|(_, best_distance)| distance < best_distance) {
            best = Some((point, distance));
        }
    }
    best.map(|(point, _)| point)
}

/// Visual depth transform for a card in a horizontal carousel based on its
/// distance from the viewport center.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(dead_code)]
pub(crate) struct CarouselDepthTransform {
    pub(crate) scale: f32,
    pub(crate) opacity: f32,
    pub(crate) z_index: i32,
}

/// Maximum `z_index` assigned to a card aligned exactly with the viewport center.
#[allow(dead_code)]
pub(crate) const CAROUSEL_MAX_Z_INDEX: i32 = 1000;

/// Compute center-aligned horizontal scroll snap offsets for a card carousel.
///
/// Positive `overlap` pulls adjacent cards closer together (reducing the stride
/// to `card_width - overlap`); negative `overlap` acts as a positive gap.
/// Returned offsets are clamped to the reachable scroll range `[0.0, max_offset]`.
///
/// Fails closed to an empty `Vec` when `item_count == 0`, any dimension is
/// non-finite, `card_width <= 0.0`, `viewport_width < 0.0`, or `overlap >= card_width`.
#[allow(dead_code)]
pub(crate) fn carousel_card_snap_points(
    item_count: usize,
    card_width: f32,
    overlap: f32,
    viewport_width: f32,
) -> Vec<f32> {
    if item_count == 0
        || !card_width.is_finite()
        || card_width <= 0.0
        || !overlap.is_finite()
        || !viewport_width.is_finite()
        || viewport_width < 0.0
    {
        return Vec::new();
    }
    let card_w = f64::from(card_width);
    let stride = card_w - f64::from(overlap);
    if !stride.is_finite() || stride <= 0.0 {
        return Vec::new();
    }
    let viewport_w = f64::from(viewport_width);
    let total_width = card_w + stride * (item_count - 1) as f64;
    let max_offset = (total_width - viewport_w).max(0.0);

    let mut points = Vec::with_capacity(item_count);
    for index in 0..item_count {
        let center_x = index as f64 * stride + card_w * 0.5;
        let offset = (center_x - viewport_w * 0.5).clamp(0.0, max_offset) as f32;
        if offset.is_finite() {
            points.push(offset);
        }
    }
    points
}

/// Compute `scale`, `opacity`, and `z_index` for a carousel card from its
/// horizontal center distance to the viewport center.
///
/// Distance is normalized by `falloff_distance` and clamped to `[0.0, 1.0]`.
/// `min_scale` and `min_opacity` are clamped to `[0.0, 1.0]`.
/// Any non-finite input or non-positive `falloff_distance` fails closed to a
/// neutral transform (`scale: 1.0, opacity: 1.0, z_index: 0`).
#[allow(dead_code)]
pub(crate) fn carousel_depth_transform(
    card_center_x: f32,
    viewport_center_x: f32,
    falloff_distance: f32,
    min_scale: f32,
    min_opacity: f32,
) -> CarouselDepthTransform {
    if !card_center_x.is_finite()
        || !viewport_center_x.is_finite()
        || !falloff_distance.is_finite()
        || falloff_distance <= 0.0
        || !min_scale.is_finite()
        || !min_opacity.is_finite()
    {
        return CarouselDepthTransform {
            scale: 1.0,
            opacity: 1.0,
            z_index: 0,
        };
    }
    let min_scale = f64::from(min_scale.clamp(0.0, 1.0));
    let min_opacity = f64::from(min_opacity.clamp(0.0, 1.0));
    let distance = (f64::from(card_center_x) - f64::from(viewport_center_x)).abs();
    let t = (distance / f64::from(falloff_distance)).clamp(0.0, 1.0);
    let closeness = 1.0 - t;
    let scale = (min_scale + (1.0 - min_scale) * closeness) as f32;
    let opacity = (min_opacity + (1.0 - min_opacity) * closeness) as f32;
    let z_index = (closeness * f64::from(CAROUSEL_MAX_Z_INDEX)).round() as i32;
    CarouselDepthTransform {
        scale: if scale.is_finite() { scale } else { 1.0 },
        opacity: if opacity.is_finite() { opacity } else { 1.0 },
        z_index,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-451): rubber-band resistance diminishes as the pull grows —
    /// equal increments of overscroll yield strictly smaller offset increments
    /// — and the result stays strictly bounded by the viewport dimension.
    #[test]
    fn rubber_band_diminishes_and_is_bounded() {
        let dimension = 100.0;
        let resistance = 0.55;
        let at_50 = rubber_band_offset(50.0, dimension, resistance);
        let at_100 = rubber_band_offset(100.0, dimension, resistance);
        let at_150 = rubber_band_offset(150.0, dimension, resistance);

        let first = at_100 - at_50;
        let second = at_150 - at_100;
        assert!(first > 0.0, "offset must grow with the pull: {first}");
        assert!(second > 0.0, "offset must grow with the pull: {second}");
        assert!(
            second < first,
            "resistance must diminish: first={first}, second={second}"
        );

        // Bounded by dimension even for an enormous pull.
        let huge = rubber_band_offset(1.0e9, dimension, resistance);
        assert!(
            huge > 0.0 && huge < dimension,
            "offset must be bounded by {dimension}, got {huge}"
        );

        // Sign is preserved; inputs fail closed.
        let negative = rubber_band_offset(-100.0, dimension, resistance);
        assert!(
            negative < 0.0 && negative.abs() == at_100,
            "negative pull must mirror positive: {negative} vs {at_100}"
        );
        assert_eq!(rubber_band_offset(f32::NAN, dimension, resistance), 0.0);
        assert_eq!(rubber_band_offset(100.0, 0.0, resistance), 0.0);
        assert_eq!(rubber_band_offset(100.0, dimension, f32::NAN), 0.0);
    }

    /// PIN (REQ-451): the restore is exactly the starting offset at t=0 and
    /// reaches exactly `0.0` at the deadline (and stays there afterwards).
    #[test]
    fn restore_reaches_zero_at_deadline() {
        let start = 37.0;
        // t = 0 -> full offset; a time before the start also yields full offset.
        assert_eq!(restore_offset(start, 100, 100, 200), start);
        assert_eq!(restore_offset(start, 50, 100, 200), start);

        // Between the endpoints the offset decays strictly inside (0, start).
        let mid = restore_offset(start, 150, 100, 200);
        assert!(mid > 0.0 && mid < start, "mid decay: {mid}");

        // Exactly at and after the deadline -> exactly zero.
        assert_eq!(restore_offset(start, 300, 100, 200), 0.0);
        assert_eq!(restore_offset(start, 500, 100, 200), 0.0);

        // Negative displacement keeps its sign until it lands on zero.
        let neg = restore_offset(-40.0, 150, 100, 200);
        assert!(neg < 0.0 && neg > -40.0, "negative decay: {neg}");
        assert_eq!(restore_offset(-40.0, 300, 100, 200), 0.0);

        // Degenerate duration and non-finite input fail closed.
        assert_eq!(restore_offset(start, 100, 100, 0), 0.0);
        assert_eq!(restore_offset(f32::NAN, 150, 100, 200), 0.0);
    }

    /// PIN (REQ-451): snapping picks the nearest point within the threshold,
    /// returns the point coordinate, and yields `None` outside the threshold.
    #[test]
    fn snap_picks_nearest_within_threshold_none_outside() {
        let points = [0.0_f32, 100.0, 200.0];
        assert_eq!(nearest_snap_point(96.0, &points, 10.0), Some(100.0));
        assert_eq!(nearest_snap_point(205.0, &points, 10.0), Some(200.0));
        // Inclusive boundary is a hit.
        assert_eq!(nearest_snap_point(110.0, &points, 10.0), Some(100.0));
        // Outside every threshold -> None.
        assert_eq!(nearest_snap_point(150.0, &points, 10.0), None);
        // The nearer of two qualifying points wins.
        assert_eq!(
            nearest_snap_point(140.0, &[100.0, 145.0], 50.0),
            Some(145.0)
        );
        // Exact tie -> earliest point.
        assert_eq!(nearest_snap_point(50.0, &[0.0, 100.0], 50.0), Some(0.0));
        // Non-finite points are skipped; bad inputs fail closed.
        assert_eq!(
            nearest_snap_point(96.0, &[f32::NAN, 100.0], 10.0),
            Some(100.0)
        );
        assert_eq!(nearest_snap_point(f32::NAN, &points, 10.0), None);
        assert_eq!(nearest_snap_point(96.0, &points, f32::NAN), None);
        assert_eq!(nearest_snap_point(96.0, &points, -1.0), None);
        assert_eq!(nearest_snap_point(96.0, &[], 10.0), None);
    }

    #[test]
    fn carousel_snap_points_support_overlap_and_clamp_to_range() {
        // 4 cards, width 200, overlap 40 (stride 160), viewport 300:
        // total width = 200 + 3 * 160 = 680, max_offset = 380.
        // centers = [100, 260, 420, 580], centered offsets = [-50, 110, 270, 430].
        // clamped = [0, 110, 270, 380].
        assert_eq!(
            carousel_card_snap_points(4, 200.0, 40.0, 300.0),
            vec![0.0, 110.0, 270.0, 380.0]
        );
        // Negative overlap acts as a gap (stride 220).
        assert_eq!(
            carousel_card_snap_points(3, 200.0, -20.0, 200.0),
            vec![0.0, 220.0, 440.0]
        );
        // Single card always snaps to 0.0.
        assert_eq!(carousel_card_snap_points(1, 180.0, 20.0, 300.0), vec![0.0]);
        // Degenerate or non-finite inputs fail closed.
        assert!(carousel_card_snap_points(0, 200.0, 40.0, 300.0).is_empty());
        assert!(carousel_card_snap_points(3, 200.0, 200.0, 300.0).is_empty());
        assert!(carousel_card_snap_points(3, 200.0, 250.0, 300.0).is_empty());
        assert!(carousel_card_snap_points(3, 0.0, 0.0, 300.0).is_empty());
        assert!(carousel_card_snap_points(3, f32::NAN, 0.0, 300.0).is_empty());
        assert!(carousel_card_snap_points(3, 200.0, f32::INFINITY, 300.0).is_empty());
        assert!(carousel_card_snap_points(3, 200.0, 0.0, -10.0).is_empty());
    }

    #[test]
    fn carousel_depth_transform_scales_fades_and_orders_by_center_distance() {
        let center = carousel_depth_transform(150.0, 150.0, 200.0, 0.8, 0.5);
        assert_eq!(center.scale, 1.0);
        assert_eq!(center.opacity, 1.0);
        assert_eq!(center.z_index, CAROUSEL_MAX_Z_INDEX);

        let left_mid = carousel_depth_transform(50.0, 150.0, 200.0, 0.8, 0.5);
        let right_mid = carousel_depth_transform(250.0, 150.0, 200.0, 0.8, 0.5);
        assert_eq!(left_mid, right_mid);
        assert!((left_mid.scale - 0.9).abs() < 1e-6);
        assert!((left_mid.opacity - 0.75).abs() < 1e-6);
        assert_eq!(left_mid.z_index, CAROUSEL_MAX_Z_INDEX / 2);

        let far = carousel_depth_transform(500.0, 150.0, 200.0, 0.8, 0.5);
        assert!((far.scale - 0.8).abs() < 1e-6);
        assert!((far.opacity - 0.5).abs() < 1e-6);
        assert_eq!(far.z_index, 0);

        assert!(center.z_index > left_mid.z_index && left_mid.z_index > far.z_index);

        // Non-finite or non-positive falloff fails closed to neutral values.
        let neutral = CarouselDepthTransform {
            scale: 1.0,
            opacity: 1.0,
            z_index: 0,
        };
        assert_eq!(
            carousel_depth_transform(100.0, 150.0, 0.0, 0.8, 0.5),
            neutral
        );
        assert_eq!(
            carousel_depth_transform(f32::NAN, 150.0, 200.0, 0.8, 0.5),
            neutral
        );
        assert_eq!(
            carousel_depth_transform(100.0, 150.0, 200.0, f32::NAN, 0.5),
            neutral
        );
    }
}
