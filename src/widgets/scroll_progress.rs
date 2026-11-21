//! Scroll-driven progress computation (REQ-428).
//!
//! Scroll-driven animations want a scalar in `0.0..=1.0` derived from a
//! `ScrollView`'s pixel offset, then a way to map that progress onto a
//! concrete property (header height, blur radius, title opacity, parallax
//! translation, ...). Both operations are pure numeric transforms so the
//! per-frame math stays on the host side without any view-tree or renderer
//! state.
//!
//! This is the pure progress-computation slice only. The `.scroll_driven(...)`
//! modifier in `.ame`/`View`, the `ScrollView` offset plumbing, and the paint
//! binding for transform / opacity / bounds are all pending, so nothing in
//! the renderer consults these functions yet; only the unit tests below do.
#![allow(dead_code)] // renderer / ScrollView binding pending; tests consume this today

/// Normalized scroll progress of `offset` within `[start, end]`.
///
/// Semantics:
/// - `start == end` is degenerate and yields `0.0` (a zero-length scroll
///   range has no progress to report).
/// - The result is always clamped to `0.0..=1.0`: values at or below `start`
///   give `0.0`, values at or above `end` give `1.0`.
/// - Reversed ranges (`end < start`) are supported naturally: progress moves
///   from `0.0` at `start` toward `1.0` at `end`, regardless of direction.
/// - Any non-finite input (NaN or either infinity) fails closed to `0.0`, so
///   an invalid scroll offset can never produce a meaningful animation value.
/// - The interpolation is computed in `f64` so large-but-finite `f32`
///   endpoints cannot overflow to `inf` and poison the result with NaN.
///
/// This is a pure function: no state, no rendering, no view-tree mutation.
pub(crate) fn scroll_progress(offset: f32, start: f32, end: f32) -> f32 {
    if !offset.is_finite() || !start.is_finite() || !end.is_finite() || start == end {
        return 0.0;
    }
    let t = (f64::from(offset) - f64::from(start)) / (f64::from(end) - f64::from(start));
    t.clamp(0.0, 1.0) as f32
}

/// Remap a normalized `t` from the `from` band onto the `to` band, clamped.
///
/// This is the second half of a scroll-driven animation: take the `0..=1`
/// progress from [`scroll_progress`] and turn it into a concrete property
/// value, e.g. `remap_progress(p, (0.0, 1.0), (64.0, 24.0))` shrinks a header
/// from 64px to 24px as the user scrolls.
///
/// Semantics:
/// - `t` is first clamped into the `from` band, so out-of-band progress
///   saturates at the corresponding `to` endpoint instead of extrapolating.
/// - Both bands may be reversed (`from.0 > from.1` and/or `to.0 > to.1`);
///   the mapping still runs from the first endpoint to the second.
/// - A degenerate `from` band (`from.0 == from.1`) has no extent and yields
///   `to.0`.
/// - Any non-finite input fails closed to `0.0`.
/// - Computation happens in `f64` to avoid `f32` overflow at extreme values.
///
/// This is a pure function, mirroring [`scroll_progress`].
pub(crate) fn remap_progress(t: f32, from: (f32, f32), to: (f32, f32)) -> f32 {
    if !t.is_finite()
        || !from.0.is_finite()
        || !from.1.is_finite()
        || !to.0.is_finite()
        || !to.1.is_finite()
    {
        return 0.0;
    }
    if from.0 == from.1 {
        return to.0;
    }

    let t = f64::from(t);
    let (from_start, from_end) = (f64::from(from.0), f64::from(from.1));
    let (to_start, to_end) = (f64::from(to.0), f64::from(to.1));

    // Clamp into the (possibly reversed) source band, then normalize.
    let clamped = t.clamp(from_start.min(from_end), from_start.max(from_end));
    let local = (clamped - from_start) / (from_end - from_start);
    let mapped = to_start + local * (to_end - to_start);

    // `local` is in 0..=1, so `mapped` already lies between the `to`
    // endpoints; clamp once more for float-rounding safety at the extremes.
    mapped.clamp(to_start.min(to_end), to_start.max(to_end)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-428): an offset exactly halfway through the range maps to
    /// 0.5 — the core linear-progress contract.
    #[test]
    fn midpoint_maps_to_half() {
        assert_eq!(scroll_progress(5.0, 0.0, 10.0), 0.5);
        assert_eq!(scroll_progress(-5.0, -10.0, 0.0), 0.5);
    }

    /// PIN (REQ-428): offsets below `start` and above `end` saturate rather
    /// than extrapolating past the 0..=1 band.
    #[test]
    fn out_of_range_clamps() {
        assert_eq!(scroll_progress(-3.0, 0.0, 10.0), 0.0);
        assert_eq!(scroll_progress(0.0, 0.0, 10.0), 0.0);
        assert_eq!(scroll_progress(13.0, 0.0, 10.0), 1.0);
        assert_eq!(scroll_progress(10.0, 0.0, 10.0), 1.0);
    }

    /// PIN (REQ-428): a zero-length range is degenerate and reports 0.0,
    /// never NaN (which would arise from a 0/0 division).
    #[test]
    fn degenerate_range_is_zero() {
        assert_eq!(scroll_progress(5.0, 5.0, 5.0), 0.0);
        assert_eq!(scroll_progress(0.0, 0.0, 0.0), 0.0);
        assert!(!scroll_progress(5.0, 5.0, 5.0).is_nan());
    }

    /// PIN (REQ-428): NaN and both infinities fail closed to 0.0, whether the
    /// bad value is the offset or one of the bounds.
    #[test]
    fn non_finite_inputs_fail_closed() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(scroll_progress(bad, 0.0, 10.0), 0.0);
            assert_eq!(scroll_progress(5.0, bad, 10.0), 0.0);
            assert_eq!(scroll_progress(5.0, 0.0, bad), 0.0);
        }
    }

    /// PIN (REQ-428): progress from `start` toward `end` is well-defined even
    /// when the endpoints are given in reverse order.
    #[test]
    fn reversed_range_is_supported() {
        assert_eq!(scroll_progress(100.0, 100.0, 0.0), 0.0);
        assert_eq!(scroll_progress(50.0, 100.0, 0.0), 0.5);
        assert_eq!(scroll_progress(0.0, 100.0, 0.0), 1.0);
    }

    /// PIN (REQ-428): remapping carries midpoint progress to the midpoint of
    /// the target band (e.g. header height 64px -> 24px at p=0.5 is 44px).
    #[test]
    fn remap_maps_band_linearly() {
        assert_eq!(remap_progress(0.5, (0.0, 1.0), (100.0, 200.0)), 150.0);
        assert_eq!(remap_progress(0.5, (0.0, 1.0), (64.0, 24.0)), 44.0);
        assert_eq!(remap_progress(1.0, (0.0, 1.0), (10.0, 20.0)), 20.0);
    }

    /// PIN (REQ-428): out-of-band `t` saturates at the matching `to`
    /// endpoint instead of extrapolating a header past its target size.
    #[test]
    fn remap_clamps_input() {
        assert_eq!(remap_progress(-2.0, (0.0, 1.0), (64.0, 24.0)), 64.0);
        assert_eq!(remap_progress(3.0, (0.0, 1.0), (64.0, 24.0)), 24.0);
    }

    /// PIN (REQ-428): a degenerate source band yields `to.0`, and non-finite
    /// inputs fail closed to 0.0.
    #[test]
    fn remap_degenerate_and_non_finite() {
        assert_eq!(remap_progress(0.5, (7.0, 7.0), (64.0, 24.0)), 64.0);
        assert_eq!(remap_progress(f32::NAN, (0.0, 1.0), (64.0, 24.0)), 0.0);
        assert_eq!(remap_progress(0.5, (0.0, f32::INFINITY), (64.0, 24.0)), 0.0);
        assert_eq!(remap_progress(0.5, (0.0, 1.0), (f32::NAN, 24.0)), 0.0);
    }

    /// PIN (REQ-428): reversed source and target bands still interpolate
    /// from the first endpoint to the second.
    #[test]
    fn remap_reversed_bands() {
        assert_eq!(remap_progress(1.0, (1.0, 0.0), (24.0, 64.0)), 24.0);
        assert_eq!(remap_progress(0.5, (1.0, 0.0), (24.0, 64.0)), 44.0);
        assert_eq!(remap_progress(0.0, (1.0, 0.0), (24.0, 64.0)), 64.0);
    }
}
