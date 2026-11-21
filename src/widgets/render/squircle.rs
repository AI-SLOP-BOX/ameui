// Pure-math helpers for REQ-441 (smooth corners / squircle).
//
// This is the math slice only. It exposes two total, side-effect-free helpers:
//   * `smooth_corner_radius` — turn a `0.0..=1.0` corner-smoothing factor into
//     the effective corner radius (1.0x at 0.0, ~1.3x at 1.0), matching the
//     "squircle corner radius" approximation used by Apple-style continuous
//     corner smoothing.
//   * `squircle_distance` — a signed superellipse field
//     `|x/half|^exponent + |y/half|^exponent - 1`, whose zero set is the
//     squircle boundary (`exponent = 4` is the canonical squircle; `2` is a
//     circle). Negative inside, positive outside.
//
// Wiring these into a real view tree / GPU paint path (Card, Surface,
// `.clip_shape`, a `corner_smoothing` property) is still pending. Until a
// production consumer lands, the helpers are exercised only by the unit tests
// in this module, so silence `dead_code` for non-test builds.
#![allow(dead_code)] // GPU/paint wiring pending; only tests consume this today

/// Effective corner radius for a continuous ("squircle") corner.
///
/// `smoothing` is clamped into `0.0..=1.0` and linearly interpolated:
/// `radius * (1.0 + 0.3 * smoothing)`. Thus `0.0` returns the original circular
/// radius and `1.0` returns `radius * 1.3`, the standard approximation for the
/// slightly larger radius a superellipse corner needs to look smooth.
///
/// Degenerate inputs collapse to `0.0` (a sharp corner): non-finite / negative
/// radius, and NaN smoothing. `+inf` smoothing saturates to `1.0`, `-inf` to
/// `0.0`. This keeps the helper total and prevents NaN/inf leaking into corner
/// geometry.
pub(crate) fn smooth_corner_radius(radius: f32, smoothing: f32) -> f32 {
    if !radius.is_finite() || radius < 0.0 {
        return 0.0;
    }
    let smoothing = if smoothing.is_nan() {
        0.0
    } else {
        smoothing.clamp(0.0, 1.0)
    };
    radius * (1.0 + 0.3 * smoothing)
}

/// Signed superellipse field for an axis-aligned square of half-extent `half`
/// centered at the origin: `(|x/half|^exponent + |y/half|^exponent) - 1.0`.
///
/// The zero set is the superellipse boundary; the value is negative inside and
/// positive outside. `exponent = 4` is the canonical squircle, `exponent = 2`
/// degenerates to a circle. This is a normalized *field* value, not a Euclidean
/// distance — callers can use its sign / relative magnitude for clipping or
/// antialiasing once the paint path is wired up.
///
/// Finite-safe: non-finite inputs, `half <= 0.0`, and `exponent <= 0.0`
/// collapse to `0.0` (neutral, on-boundary), and an overflowing field is
/// saturated to `f32::MAX` so NaN/inf never escape.
pub(crate) fn squircle_distance(x: f32, y: f32, half: f32, exponent: f32) -> f32 {
    if !x.is_finite()
        || !y.is_finite()
        || !half.is_finite()
        || !exponent.is_finite()
        || half <= 0.0
        || exponent <= 0.0
    {
        return 0.0;
    }
    let nx = (x / half).abs();
    let ny = (y / half).abs();
    let field = nx.powf(exponent) + ny.powf(exponent);
    (field - 1.0).clamp(-f32::MAX, f32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-4;

    /// PIN (REQ-441): smoothing is clamped to `0..=1` and grows the effective
    /// radius from 1.0x (smoothing 0) to 1.3x (smoothing 1). Neutering the
    /// formula to ignore smoothing (e.g. return `radius`) breaks every case
    /// except smoothing == 0.
    #[test]
    fn smooth_corner_radius_clamps_and_increases_radius() {
        let radius = 16.0;
        // Endpoints.
        assert!((smooth_corner_radius(radius, 0.0) - radius).abs() <= EPS);
        assert!((smooth_corner_radius(radius, 1.0) - radius * 1.3).abs() <= EPS);
        // Intermediate 0.6 factor (the REQ completion condition) -> 1.18x.
        assert!((smooth_corner_radius(radius, 0.6) - radius * 1.18).abs() <= EPS);
        // Clamping: below 0 behaves like 0, above 1 like 1, +inf like 1, NaN like 0.
        assert!((smooth_corner_radius(radius, -2.0) - radius).abs() <= EPS);
        assert!((smooth_corner_radius(radius, 2.0) - radius * 1.3).abs() <= EPS);
        assert!((smooth_corner_radius(radius, f32::INFINITY) - radius * 1.3).abs() <= EPS);
        assert!((smooth_corner_radius(radius, f32::NEG_INFINITY) - radius).abs() <= EPS);
        assert!((smooth_corner_radius(radius, f32::NAN) - radius).abs() <= EPS);
        // Strictly increasing across the valid range.
        let mut previous = smooth_corner_radius(radius, 0.0);
        for smoothing in [0.1_f32, 0.25, 0.5, 0.75, 0.9, 1.0] {
            let current = smooth_corner_radius(radius, smoothing);
            assert!(
                current > previous,
                "smooth_corner_radius must increase with smoothing: {current} <= {previous}"
            );
            previous = current;
        }
        // Degenerate radius collapses to a sharp corner.
        assert_eq!(smooth_corner_radius(-4.0, 0.5), 0.0);
        assert_eq!(smooth_corner_radius(f32::NAN, 0.5), 0.0);
        assert_eq!(smooth_corner_radius(f32::INFINITY, 0.5), 0.0);
    }

    /// PIN (REQ-441): the superellipse field is zero at the boundary, negative
    /// inside, and positive outside — independent of the exponent.
    #[test]
    fn squircle_distance_sign_at_axes_and_corner() {
        let h = 10.0;
        for exponent in [2.0_f32, 4.0, 8.0] {
            assert!(squircle_distance(h, 0.0, h, exponent).abs() <= EPS);
            assert!(squircle_distance(0.0, h, h, exponent).abs() <= EPS);
            assert!((squircle_distance(0.0, 0.0, h, exponent) + 1.0).abs() <= EPS);
            assert!((squircle_distance(h, h, h, exponent) - 1.0).abs() <= EPS);
        }
    }

    /// PIN (REQ-441): for a fixed point the field is monotone in the exponent —
    /// decreasing (deeper inside) for interior points near an axis/corner and
    /// increasing for exterior points. Neutering the exponent (e.g. ignoring
    /// it, or hard-coding a circle) collapses the progression and breaks these
    /// inequalities.
    #[test]
    fn squircle_distance_is_monotonic_in_exponent() {
        let h = 1.0;
        let exponents = [2.0_f32, 3.0, 4.0, 6.0, 8.0, 16.0];

        // Interior points (|p| < h): a higher exponent pushes the field down.
        for (x, y) in [(0.5_f32, 0.0_f32), (0.5, 0.5), (0.0, 0.8)] {
            let mut previous = squircle_distance(x, y, h, exponents[0]);
            for exponent in &exponents[1..] {
                let current = squircle_distance(x, y, h, *exponent);
                assert!(
                    current <= previous + EPS,
                    "interior ({x}, {y}) must be non-increasing in exponent: {current} > {previous} (n={exponent})"
                );
                previous = current;
            }
        }

        // Exterior points (|p| > h): a higher exponent pushes the field up.
        for (x, y) in [(2.0_f32, 0.0_f32), (1.5, 1.5), (0.0, 3.0)] {
            let mut previous = squircle_distance(x, y, h, exponents[0]);
            for exponent in &exponents[1..] {
                let current = squircle_distance(x, y, h, *exponent);
                assert!(
                    current >= previous - EPS,
                    "exterior ({x}, {y}) must be non-decreasing in exponent: {current} < {previous} (n={exponent})"
                );
                previous = current;
            }
        }
    }

    /// PIN (REQ-441): degenerate inputs never leak NaN/inf into the field, and
    /// an extreme exponent saturates instead of overflowing to infinity.
    #[test]
    fn squircle_distance_is_finite_safe() {
        assert_eq!(squircle_distance(f32::NAN, 0.0, 1.0, 4.0), 0.0);
        assert_eq!(squircle_distance(0.0, f32::INFINITY, 1.0, 4.0), 0.0);
        assert_eq!(squircle_distance(0.0, 0.0, 0.0, 4.0), 0.0);
        assert_eq!(squircle_distance(0.0, 0.0, -1.0, 4.0), 0.0);
        assert_eq!(squircle_distance(0.0, 0.0, 1.0, 0.0), 0.0);
        assert_eq!(squircle_distance(0.0, 0.0, f32::NAN, 4.0), 0.0);
        let extreme = squircle_distance(2.0, 2.0, 1.0, 1.0e6);
        assert!(extreme.is_finite(), "field must stay finite: {extreme}");
    }
}
