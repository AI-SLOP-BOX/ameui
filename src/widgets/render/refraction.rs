// Pure-math refraction-offset primitives for REQ-364 (SDF Liquid Glass
// refraction / chromatic aberration).
//
// This is an algorithm slice: the GPU pass that will actually sample the
// backdrop with these UV offsets is not wired up yet. Until a production
// consumer lands, the helpers below are only exercised by the unit tests in
// this module, so silence `dead_code` for non-test builds.
#![allow(dead_code)]

/// Maximum UV-space displacement (as a fraction of the sampled texture) that
/// any single refraction sample may produce. Bounding this keeps an extreme
/// strength or a degenerate surface normal from sampling far outside the
/// source image.
const MAX_UV_DISPLACEMENT: f32 = 0.05;

/// Replace non-finite values with zero so a NaN or ∞ in a normal, a strength,
/// or a dispersion can never propagate into a returned offset.
fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// UV offset for a single refraction sample derived from a 2D surface normal.
///
/// The returned vector points along `normal` (normalized to unit length, so
/// the result is independent of the normal's magnitude) and has magnitude
/// `strength * MAX_UV_DISPLACEMENT`. `strength` is clamped to `[0, 1]`, which
/// bounds the result to a disc of radius `MAX_UV_DISPLACEMENT`. A zero normal,
/// zero strength, or any non-finite input yields `(0.0, 0.0)`.
pub(crate) fn refract_uv_offset(normal: (f32, f32), strength: f32) -> (f32, f32) {
    let nx = finite_or_zero(normal.0);
    let ny = finite_or_zero(normal.1);
    let strength = finite_or_zero(strength).clamp(0.0, 1.0);

    let len = nx.hypot(ny);
    if len == 0.0 || !len.is_finite() || strength == 0.0 {
        return (0.0, 0.0);
    }

    // Normalize first, then scale. Dividing component-wise avoids forming a
    // huge reciprocal that could overflow when the normal is very small.
    let ux = nx / len;
    let uy = ny / len;
    let scale = strength * MAX_UV_DISPLACEMENT;
    (ux * scale, uy * scale)
}

/// Per-channel UV offsets for RGB backdrop sampling with chromatic
/// aberration. The returned array is `[R, G, B]`: green is the unshifted
/// reference sample at `(0, 0)`, while red and blue are displaced equally in
/// opposite directions along the refraction direction by `dispersion`
/// fraction of the base offset (clamped to `[0, 1]`).
///
/// Consequently `R == -B` component-wise, separation grows with `dispersion`,
/// `dispersion == 0` collapses all three channels to zero, and every offset is
/// bounded by `MAX_UV_DISPLACEMENT`. Non-finite inputs are treated as zero.
pub(crate) fn chromatic_uv_offsets(
    normal: (f32, f32),
    strength: f32,
    dispersion: f32,
) -> [(f32, f32); 3] {
    let (base_x, base_y) = refract_uv_offset(normal, strength);
    let dispersion = finite_or_zero(dispersion).clamp(0.0, 1.0);
    let spread_x = base_x * dispersion;
    let spread_y = base_y * dispersion;
    [
        (spread_x, spread_y),   // R
        (0.0, 0.0),             // G (reference)
        (-spread_x, -spread_y), // B
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-6;

    /// PIN (REQ-364): the refraction offset must follow the surface normal
    /// (direction), scale with strength, and stay bounded regardless of the
    /// normal's magnitude or how extreme the strength is. Neutering the core
    /// `refract_uv_offset` (e.g. returning a constant zero vector) breaks the
    /// direction, strength-scaling, and boundedness assertions here.
    #[test]
    fn refraction_offset_follows_normal_and_is_bounded() {
        // Axis normals: offset is purely along the normal at full strength and
        // reaches (but never exceeds) the maximum displacement.
        let (ox, oy) = refract_uv_offset((1.0, 0.0), 1.0);
        assert!(
            ox > 0.0 && oy == 0.0,
            "expected +X offset, got ({ox}, {oy})"
        );
        assert!((ox - MAX_UV_DISPLACEMENT).abs() < EPS, "ox = {ox}");
        assert!(ox <= MAX_UV_DISPLACEMENT + EPS);

        let (ox, oy) = refract_uv_offset((0.0, 1.0), 1.0);
        assert!(
            oy > 0.0 && ox == 0.0,
            "expected +Y offset, got ({ox}, {oy})"
        );
        assert!((oy - MAX_UV_DISPLACEMENT).abs() < EPS, "oy = {oy}");

        // Diagonal normal: equal components, parallel to (1, 1), bounded.
        let (dx, dy) = refract_uv_offset((1.0, 1.0), 1.0);
        assert!((dx - dy).abs() < EPS, "diagonal should have dx == dy");
        assert!(dx > 0.0);
        assert!(dx.hypot(dy) <= MAX_UV_DISPLACEMENT + EPS);

        // Half strength yields half the offset.
        let half = refract_uv_offset((1.0, 0.0), 0.5);
        assert!((half.0 - MAX_UV_DISPLACEMENT / 2.0).abs() < EPS);
        assert!(half.1.abs() < EPS);

        // Bounded even for a huge (non-unit) normal and strength — both are
        // normalized/clamped, so the result still lies inside the disc.
        let (bx, by) = refract_uv_offset((1e9, -1e9), 1e6);
        assert!(bx.is_finite() && by.is_finite());
        assert!(bx.hypot(by) <= MAX_UV_DISPLACEMENT + EPS);

        // Zero strength or zero normal produces no offset.
        assert_eq!(refract_uv_offset((1.0, 0.0), 0.0), (0.0, 0.0));
        assert_eq!(refract_uv_offset((0.0, 0.0), 1.0), (0.0, 0.0));

        // Finite-safe: NaN / ∞ in either input never leaks a non-finite offset.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for o in [
                refract_uv_offset((bad, 1.0), 1.0),
                refract_uv_offset((1.0, bad), 1.0),
                refract_uv_offset((1.0, 0.0), bad),
            ] {
                assert!(
                    o.0.is_finite() && o.1.is_finite(),
                    "non-finite output: {o:?}"
                );
            }
        }
    }

    /// PIN (REQ-364): chromatic offsets must keep green as the unshifted
    /// reference, spread red and blue symmetrically about it along the
    /// refraction direction, grow with dispersion, collapse at zero
    /// dispersion, and remain bounded/finite. Neutering `chromatic_uv_offsets`
    /// (e.g. returning three zero vectors) breaks the separation and symmetry
    /// assertions here.
    #[test]
    fn chromatic_offsets_separate_rgb_symmetrically() {
        let [r, g, b] = chromatic_uv_offsets((1.0, 0.0), 1.0, 0.5);
        assert_eq!(g, (0.0, 0.0), "green is the unshifted reference");
        assert!(
            (r.0 + b.0).abs() < EPS && (r.1 + b.1).abs() < EPS,
            "R and B must be mirror images about green: {r:?}, {b:?}"
        );
        assert!(r.0 > 0.0 && b.0 < 0.0, "R/B separate along the normal");

        // Separation grows with dispersion.
        let [r_small, _, b_small] = chromatic_uv_offsets((1.0, 0.0), 1.0, 0.25);
        assert!(r_small.0 < r.0 && r_small.0 > 0.0);
        assert!(b_small.0 > b.0 && b_small.0 < 0.0);

        // Zero dispersion collapses every channel to zero.
        let zero = chromatic_uv_offsets((1.0, 0.0), 1.0, 0.0);
        assert_eq!(zero, [(0.0, 0.0), (0.0, 0.0), (0.0, 0.0)]);

        // Bounded and finite even for pathological inputs (all clamped).
        for (x, y) in chromatic_uv_offsets((1e9, 1e9), 1e9, 1e9) {
            assert!(x.is_finite() && y.is_finite());
            assert!(x.abs() <= MAX_UV_DISPLACEMENT + EPS);
            assert!(y.abs() <= MAX_UV_DISPLACEMENT + EPS);
        }
        let bad = chromatic_uv_offsets((f32::NAN, 1.0), f32::INFINITY, f32::NAN);
        for (x, y) in bad {
            assert!(
                x.is_finite() && y.is_finite(),
                "non-finite output: ({x}, {y})"
            );
        }
    }
}
