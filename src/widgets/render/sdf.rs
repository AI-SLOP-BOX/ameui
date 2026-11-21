// Pure-math signed distance field (SDF) primitives for REQ-362.
//
// This is an algorithm slice: the GPU rendering pipeline that will actually
// evaluate these fields (the real REQ-362 goal) is not wired up yet. Until a
// production consumer lands, the helpers below are only exercised by the unit
// tests in this module, so silence `dead_code` for non-test builds.
#![allow(dead_code)]

/// Signed distance to a 2D axis-aligned box with rounded corners.
///
/// `p` is the query point, `half` the box half-extents, and `radius` the corner
/// radius. The radius is clamped to `[0, min(half)]` so degenerate inputs still
/// produce a valid (sharp-cornered) box.
///
/// Formula (Inigo Quilez): with `q = abs(p) - (half - radius)`,
/// `sdf = length(max(q, 0)) + min(max(q.x, q.y), 0) - radius`.
pub(crate) fn sd_rounded_box(p: [f32; 2], half: [f32; 2], radius: f32) -> f32 {
    let radius = radius.min(half[0].min(half[1])).max(0.0);
    let qx = p[0].abs() - (half[0] - radius);
    let qy = p[1].abs() - (half[1] - radius);
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    let inside = qx.max(qy).min(0.0);
    outside + inside - radius
}

/// Polynomial smooth minimum of two SDF samples (a "smooth union" operator).
///
/// With `h = clamp(1/2 + (b - a) / (2k), 0, 1)`,
/// `smin = lerp(b, a, h) - k * h * (1 - h)`.
///
/// Properties (for `k > 0`): the result is always `<= min(a, b)` (bounded by
/// `min(a, b) - k/4`), equals `min(a, b)` once `|a - b| >= k`, and is `C1`
/// continuous at `a == b`. For `k <= 0` it degenerates to a plain `min`.
pub(crate) fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    let blend = b + h * (a - b); // lerp(b, a, h)
    blend - k * h * (1.0 - h)
}

/// Boolean union of two SDFs: `min(a, b)`.
pub(crate) fn sdf_union(a: f32, b: f32) -> f32 {
    a.min(b)
}

/// Boolean subtraction of `b` from `a`: `max(a, -b)`.
pub(crate) fn sdf_subtract(a: f32, b: f32) -> f32 {
    a.max(-b)
}

/// Boolean intersection of two SDFs: `max(a, b)`.
pub(crate) fn sdf_intersect(a: f32, b: f32) -> f32 {
    a.max(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-362): the smooth union must be bounded above by the hard min,
    /// collapse to the hard min outside the smoothing band, be monotone in the
    /// smoothing radius `k`, and stay C1 continuous where `a == b`. Neutering
    /// `smin` to a plain `min` breaks the strict bound and the C1 property.
    #[test]
    fn sdf_smooth_union_is_bounded_and_c1_at_equal_distances() {
        const EPS: f32 = 1e-4;

        // Bounded above by the hard min (allowing float round-off), with the
        // maximum softening k/4 reached exactly at a == b.
        for a in [-8.0_f32, -1.0, 0.0, 2.5, 7.0] {
            for b in [-8.0_f32, -1.0, 0.0, 2.5, 7.0] {
                for k in [0.25_f32, 1.0, 3.0] {
                    let value = smin(a, b, k);
                    assert!(
                        value <= a.min(b) + EPS,
                        "smin({a}, {b}, {k}) = {value} exceeds min = {}",
                        a.min(b)
                    );
                    if (a - b).abs() <= EPS {
                        assert!(
                            (value - (a - k / 4.0)).abs() <= EPS,
                            "smin at a == b should be a - k/4"
                        );
                    }
                }
            }
        }

        // k > 0 must be strictly softer than the hard min where it matters.
        assert!(smin(0.0, 0.0, 1.0) < 0.0);

        // Equals the hard min once |a - b| >= k.
        assert_eq!(smin(0.0, 10.0, 1.0), 0.0);
        assert_eq!(smin(10.0, 0.0, 1.0), 0.0);
        assert_eq!(smin(-3.0, 5.0, 2.0), -3.0);
        assert_eq!(smin(5.0, -3.0, 2.0), -3.0);

        // k <= 0 degenerates to a plain min.
        assert_eq!(smin(3.0, 7.0, 0.0), 3.0);
        assert_eq!(smin(3.0, 7.0, -1.0), 3.0);

        // Monotone in k: a larger smoothing radius never raises the result.
        for (a, b) in [(0.0_f32, 0.0_f32), (0.0, 1.0), (-2.0, 3.0), (4.0, -1.0)] {
            let mut previous = smin(a, b, 0.25);
            for k in [0.5_f32, 1.0, 2.0, 5.0, 20.0] {
                let current = smin(a, b, k);
                assert!(
                    current <= previous + EPS,
                    "smin({a}, {b}, k) must be non-increasing in k: {current} > {previous}"
                );
                previous = current;
            }
        }

        // C1 at a == b: one-sided finite-difference derivatives agree and both
        // approach 0.5 (the average of the two branches' gradients).
        let (a, b, k, step) = (5.0_f32, 5.0_f32, 2.0_f32, 1e-3_f32);
        let left = (smin(a, b, k) - smin(a - step, b, k)) / step;
        let right = (smin(a + step, b, k) - smin(a, b, k)) / step;
        assert!(
            (left - right).abs() < 0.01,
            "smin is not C1 at a == b: left = {left}, right = {right}"
        );
        assert!(
            (left - 0.5).abs() < 0.01 && (right - 0.5).abs() < 0.01,
            "smin derivative at a == b should be 0.5: left = {left}, right = {right}"
        );
    }

    #[test]
    fn sdf_boolean_operators_and_rounded_box_are_correct() {
        // Boolean operators (sign convention: negative = inside).
        assert_eq!(sdf_union(-2.0, 3.0), -2.0);
        assert_eq!(sdf_union(4.0, -1.0), -1.0);
        assert_eq!(sdf_union(3.0, -2.0), sdf_union(-2.0, 3.0));

        assert_eq!(sdf_intersect(-2.0, 3.0), 3.0);
        assert_eq!(sdf_intersect(-4.0, -1.0), -1.0);
        assert_eq!(sdf_intersect(3.0, -2.0), sdf_intersect(-2.0, 3.0));

        // A - B: points inside B are carved out (positive result), points that
        // are inside A but outside B stay inside.
        assert_eq!(sdf_subtract(-1.0, -2.0), 2.0);
        assert_eq!(sdf_subtract(-3.0, 2.0), -2.0);

        // Rounded box: center sits one unit in (min half-extent), a face point
        // sits one unit out; radius 0 reduces to a sharp box.
        let center = sd_rounded_box([0.0, 0.0], [2.0, 1.0], 0.5);
        assert!((center - (-1.0)).abs() < 1e-5, "center = {center}");
        let face = sd_rounded_box([3.0, 0.0], [2.0, 1.0], 0.5);
        assert!((face - 1.0).abs() < 1e-5, "face = {face}");
        let sharp = sd_rounded_box([3.0, 0.0], [2.0, 1.0], 0.0);
        assert!((sharp - 1.0).abs() < 1e-5, "sharp box = {sharp}");
        // Corner rounding pulls the field inward relative to a sharp corner.
        let rounded_corner = sd_rounded_box([2.0, 1.0], [2.0, 1.0], 0.5);
        let sharp_corner = sd_rounded_box([2.0, 1.0], [2.0, 1.0], 0.0);
        assert!(rounded_corner > sharp_corner);
    }
}
