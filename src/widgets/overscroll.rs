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
}
