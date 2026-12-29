// Pure style-computation helpers for REQ-457 (gradient text fill / text
// stroke). This is the math slice only. It exposes three total, deterministic,
// side-effect-free helpers for a future Vello text-paint path:
//
//   * `gradient_stop_color` — RGBA interpolation along a normalized gradient
//     axis, with clamping before/after the end stops.
//   * `stroke_outline_width` — physical (device-pixel) text-stroke width,
//     bounded to a fraction of the scaled glyph em box.
//   * `shadow_offset` — a finite-safe, blur-bounded text-shadow offset.
//
// No Vello scene, paint, glyph-outline, or text-layout wiring is included here.
// Until a production consumer lands, the helpers are exercised only by the
// unit tests in this module, so silence `dead_code` for non-test builds.
#![allow(dead_code)] // text-paint wiring pending; only tests consume this today

/// Upper bound on stroke width as a fraction of the (scaled) font em box. A
/// stroke heavier than half an em buries the glyph's counters, so the physical
/// width is clamped to `font_size * scale * MAX_STROKE_EM_FRACTION`.
const MAX_STROKE_EM_FRACTION: f32 = 0.5;

/// Neutral result for a gradient with no stops: fully transparent black.
const TRANSPARENT: [u8; 4] = [0, 0, 0, 0];

/// Map a scalar to a finite, non-negative value. NaN is treated as `0.0` (the
/// neutral value), matching the other pure-math slices in this directory;
/// `+inf` saturates to `f32::MAX` and negatives collapse to `0.0`.
fn nonneg_finite(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, f32::MAX)
    }
}

/// Normalized-axis coordinate: NaN becomes `0.0`, all other values clamp into
/// `0..=1` (so `+inf -> 1` and `-inf -> 0`). The result is always finite.
fn finite_unit(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Linearly interpolate one 8-bit channel toward `to` by `f` (`0..=1`), rounding
/// to the nearest integer. The result stays in `0..=255` because both endpoints
/// are bytes and `f` is clamped.
fn lerp_channel(from: u8, to: u8, f: f32) -> u8 {
    let value = (from as f32) + ((to as f32) - (from as f32)) * f;
    value.round().clamp(0.0, 255.0) as u8
}

/// RGBA color of a linear gradient at normalized position `t`.
///
/// `stops` is a slice of `(position, [r, g, b, a])` pairs expected in ascending
/// position order (the canonical gradient-stop order). Behavior:
///
/// * `t` is clamped into `0..=1`; NaN is treated as `0.0`, so the result is
///   always finite. `t` before the first stop returns the first color; at or
///   after the last stop returns the last color.
/// * Between two stops, each RGBA channel is linearly interpolated and rounded
///   to the nearest byte. Duplicate/equal positions form a hard stop: the
///   later stop's color wins.
/// * Stop positions are normalized the same way as `t` for finite-safety.
///   A stop whose position is NaN or negative behaves as `0.0`, and `+inf` as
///   `1.0`.
/// * An empty stop list returns `TRANSPARENT`; a single stop returns it directly.
///
/// Deterministic: identical inputs always produce identical output, with no
/// state read or mutated. Unsorted stop lists still return a finite,
/// deterministic color (the first stop) instead of panicking.
pub(crate) fn gradient_stop_color(stops: &[(f32, [u8; 4])], t: f32) -> [u8; 4] {
    let Some(&(first_position, first_color)) = stops.first() else {
        return TRANSPARENT;
    };
    if stops.len() == 1 {
        return first_color;
    }

    let t = finite_unit(t);
    let first_position = finite_unit(first_position);
    // Strict `<` so a hard stop (duplicated end positions) falls through to the
    // segment search, where the later stop's color wins at that position.
    if t < first_position {
        return first_color;
    }
    let &(last_position, last_color) = stops.last().expect("len > 1");
    let last_position = finite_unit(last_position);
    if t >= last_position {
        return last_color;
    }

    for pair in stops.windows(2) {
        let (p0, c0) = (finite_unit(pair[0].0), pair[0].1);
        let (p1, c1) = (finite_unit(pair[1].0), pair[1].1);
        if t >= p0 && t < p1 {
            let span = p1 - p0;
            // A zero/negative span is a hard stop: the later color wins.
            let f = if span > 0.0 {
                ((t - p0) / span).clamp(0.0, 1.0)
            } else {
                1.0
            };
            return [
                lerp_channel(c0[0], c1[0], f),
                lerp_channel(c0[1], c1[1], f),
                lerp_channel(c0[2], c1[2], f),
                lerp_channel(c0[3], c1[3], f),
            ];
        }
    }

    // Only reachable for unsorted / fully degenerate stop lists.
    first_color
}

/// Physical (device-pixel) width of a text stroke.
///
/// `stroke_px` is the logical stroke width, multiplied by `scale` to get the
/// physical width. The result is then capped at half of the scaled em box
/// (`font_size * scale * MAX_STROKE_EM_FRACTION`) so a huge stroke cannot bury
/// the glyph. All inputs are mapped to finite, non-negative values first; NaN
/// is treated as `0.0` and negative values as `0.0`. A zero scale or font size
/// yields `0.0` (no room for a visible stroke), and the result is always finite.
pub(crate) fn stroke_outline_width(font_size: f32, stroke_px: f32, scale: f32) -> f32 {
    let font_size = nonneg_finite(font_size);
    let stroke_px = nonneg_finite(stroke_px);
    let scale = nonneg_finite(scale);
    let physical = nonneg_finite(stroke_px * scale);
    let max_width = nonneg_finite(font_size * scale * MAX_STROKE_EM_FRACTION);
    physical.min(max_width)
}

/// Finite-safe text-shadow offset, bounded by the blur radius on each axis.
///
/// A shadow displaced further than its own blur radius reads as a detached
/// copy rather than a soft shadow, so each component of `base` is clamped into
/// `[-blur, blur]`. Non-finite components of `base` collapse to `0.0`; a
/// non-finite `blur` is treated as `0.0` (NaN) or saturated to `f32::MAX`
/// (`+inf`). The returned pair is always finite.
pub(crate) fn shadow_offset(base: (f32, f32), blur: f32) -> (f32, f32) {
    let blur = nonneg_finite(blur);
    let clamp_axis = |value: f32| -> f32 {
        let value = if value.is_nan() {
            0.0
        } else {
            value.clamp(-f32::MAX, f32::MAX)
        };
        value.clamp(-blur, blur)
    };
    (clamp_axis(base.0), clamp_axis(base.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    #[test]
    fn gradient_middle_duplicate_stops_use_later_color() {
        let stops = [
            (0.0f32, [0, 0, 0, 255]),
            (0.5, [255, 0, 0, 255]),
            (0.5, [0, 255, 0, 255]),
            (1.0, [0, 0, 255, 255]),
        ];
        assert_eq!(gradient_stop_color(&stops, 0.5), [0, 255, 0, 255]);
    }

    /// PIN (REQ-457): gradient interpolation returns the exact end-stop colors
    /// at `t == 0` and `t == 1`, a true midpoint at `t == 0.5`, and correctly
    /// weighted channels at `t == 0.25` (including alpha). Clamping holds for
    /// out-of-range `t`, and non-finite `t` is finite-safe. Neutering the
    /// interpolation (e.g. always returning the first stop) fails the midpoint
    /// and weighted-channel checks.
    #[test]
    fn gradient_interpolates_endpoints_and_midpoint() {
        let stops: [(f32, [u8; 4]); 2] = [(0.0, [255, 0, 0, 255]), (1.0, [0, 0, 255, 255])];
        assert_eq!(gradient_stop_color(&stops, 0.0), [255, 0, 0, 255]);
        assert_eq!(gradient_stop_color(&stops, 1.0), [0, 0, 255, 255]);
        assert_eq!(gradient_stop_color(&stops, 0.5), [128, 0, 128, 255]);
        // Weighted interpolation: 255 * 0.25 = 63.75 -> 64; the red channel
        // falls to 255 - 63.75 = 191.25 -> 191.
        assert_eq!(gradient_stop_color(&stops, 0.25), [191, 0, 64, 255]);

        // Clamped before/after the end stops.
        assert_eq!(gradient_stop_color(&stops, -2.0), [255, 0, 0, 255]);
        assert_eq!(gradient_stop_color(&stops, 3.0), [0, 0, 255, 255]);
        // Finite-safe: NaN -> 0, +inf -> 1, -inf -> 0 (see finite_unit).
        assert_eq!(gradient_stop_color(&stops, f32::NAN), [255, 0, 0, 255]);
        assert_eq!(gradient_stop_color(&stops, f32::INFINITY), [0, 0, 255, 255]);
        assert_eq!(
            gradient_stop_color(&stops, f32::NEG_INFINITY),
            [255, 0, 0, 255]
        );
    }

    /// PIN (REQ-457): alpha interpolates on the same footing as RGB, and
    /// three-stop / degenerate-stop lists behave deterministically.
    #[test]
    fn gradient_interpolates_alpha_and_handles_degenerate_stops() {
        let fade: [(f32, [u8; 4]); 2] = [(0.25, [10, 20, 30, 0]), (0.75, [210, 220, 230, 255])];
        // t = 0.5 is the midpoint of the 0.25..=0.75 span.
        assert_eq!(gradient_stop_color(&fade, 0.5), [110, 120, 130, 128]);
        assert_eq!(gradient_stop_color(&fade, 0.1), [10, 20, 30, 0]);
        assert_eq!(gradient_stop_color(&fade, 0.9), [210, 220, 230, 255]);

        // Three stops: the middle stop is hit exactly at t = 0.5.
        let three: [(f32, [u8; 4]); 3] = [
            (0.0, [255, 0, 0, 255]),
            (0.5, [0, 255, 0, 255]),
            (1.0, [0, 0, 255, 255]),
        ];
        assert_eq!(gradient_stop_color(&three, 0.5), [0, 255, 0, 255]);
        assert_eq!(gradient_stop_color(&three, 0.25), [128, 128, 0, 255]);

        // Empty / single-stop / duplicate-position lists never panic.
        assert_eq!(gradient_stop_color(&[], 0.5), TRANSPARENT);
        let single: [(f32, [u8; 4]); 1] = [(0.4, [7, 8, 9, 10])];
        assert_eq!(gradient_stop_color(&single, 0.9), [7, 8, 9, 10]);
        let duplicate: [(f32, [u8; 4]); 2] = [(0.5, [1, 2, 3, 4]), (0.5, [9, 8, 7, 6])];
        assert_eq!(gradient_stop_color(&duplicate, 0.5), [9, 8, 7, 6]);

        // Non-finite stop positions are normalized, not propagated.
        let degenerate: [(f32, [u8; 4]); 2] =
            [(f32::NAN, [1, 1, 1, 255]), (f32::INFINITY, [2, 2, 2, 255])];
        let color = gradient_stop_color(&degenerate, 0.5);
        assert_eq!(color, [2, 2, 2, 255]);
    }

    /// PIN (REQ-457): stroke width scales with both the requested pixel width
    /// and the device scale, then clamps to half the scaled em box. Removing
    /// the clamp (or ignoring `scale`) fails this pin.
    #[test]
    fn stroke_width_scales_then_clamps_to_em_bounds() {
        // Baseline: within the cap, physical width is stroke_px * scale.
        assert!((stroke_outline_width(16.0, 2.0, 1.0) - 2.0).abs() < EPS);
        assert!((stroke_outline_width(16.0, 2.0, 2.0) - 4.0).abs() < EPS);
        // Doubling the scale doubles the physical width (still under the cap).
        assert!(
            (stroke_outline_width(16.0, 3.0, 2.0) - stroke_outline_width(16.0, 3.0, 1.0) * 2.0)
                .abs()
                < EPS
        );

        // Clamp: cap is font_size * scale * 0.5.
        assert!((stroke_outline_width(16.0, 100.0, 1.0) - 8.0).abs() < EPS);
        assert!((stroke_outline_width(16.0, 100.0, 2.0) - 16.0).abs() < EPS);
        assert!((stroke_outline_width(8.0, 5.0, 1.0) - 4.0).abs() < EPS);

        // Zero scale / font size leaves no room for a stroke.
        assert_eq!(stroke_outline_width(16.0, 3.0, 0.0), 0.0);
        assert_eq!(stroke_outline_width(0.0, 3.0, 1.0), 0.0);
    }

    /// PIN (REQ-457): stroke width is bounded and finite for every input,
    /// including NaN / infinities and absurd magnitudes.
    #[test]
    fn stroke_width_is_bounded_and_finite_safe() {
        for font_size in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -4.0, 0.0, 12.0] {
            for stroke_px in [
                f32::NAN,
                f32::INFINITY,
                f32::NEG_INFINITY,
                -2.0,
                5.0,
                1.0e30,
            ] {
                for scale in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 3.0] {
                    let width = stroke_outline_width(font_size, stroke_px, scale);
                    assert!(width.is_finite(), "non-finite width: {width}");
                    assert!(width >= 0.0, "negative width: {width}");
                }
            }
        }
    }

    /// PIN (REQ-457): each shadow-offset axis is clamped to +/- blur, keeping
    /// the direction (sign) of the base offset. Neutering the clamp fails this.
    #[test]
    fn shadow_offset_clamps_each_axis_to_blur() {
        let (x, y) = shadow_offset((10.0, -5.0), 3.0);
        assert!((x - 3.0).abs() < EPS, "x = {x}");
        assert!((y + 3.0).abs() < EPS, "y = {y}");

        // Within the blur radius the base offset passes through unchanged.
        assert_eq!(shadow_offset((1.5, -2.5), 4.0), (1.5, -2.5));
        // Zero blur collapses the offset to zero.
        assert_eq!(shadow_offset((7.0, -8.0), 0.0), (0.0, 0.0));
        // Determinism.
        assert_eq!(
            shadow_offset((1.25, -3.5), 2.0),
            shadow_offset((1.25, -3.5), 2.0)
        );
    }

    /// PIN (REQ-457): shadow offset is finite and blur-bounded even for
    /// non-finite inputs.
    #[test]
    fn shadow_offset_is_finite_and_bounded() {
        let bases = [
            (f32::NAN, f32::NAN),
            (f32::INFINITY, f32::NEG_INFINITY),
            (f32::NEG_INFINITY, f32::INFINITY),
            (1.0e30, -1.0e30),
            (2.0, -3.0),
        ];
        for blur in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -7.0, 0.0, 4.0] {
            let bound = nonneg_finite(blur);
            for &(bx, by) in &bases {
                let (x, y) = shadow_offset((bx, by), blur);
                assert!(
                    x.is_finite() && y.is_finite(),
                    "non-finite offset: ({x}, {y})"
                );
                assert!(x.abs() <= bound + EPS, "x out of bound: {x} > {bound}");
                assert!(y.abs() <= bound + EPS, "y out of bound: {y} > {bound}");
            }
        }
        assert_eq!(shadow_offset((f32::NAN, f32::INFINITY), 2.0), (0.0, 2.0));
    }
}
