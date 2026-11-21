// Pure-math inner-shadow parameter helpers for REQ-449 (inner shadow + two-layer
// physical soft shadow).
//
// This is the math slice only. It exposes two total, deterministic,
// side-effect-free helpers for a future Vello paint path:
//
//   * `inner_shadow_insets` — how far the inset-shadow band reaches inward
//     from each of the four edges, derived from `blur` and the `offset`.
//   * `inner_shadow_alpha` — the shadow's opacity at a given inward distance
//     from an edge, a smooth 1 -> 0 falloff over `blur`.
//
// No Vello scene, clip, gradient, or paint wiring is included here. Until a
// production consumer lands, the helpers are exercised only by the unit tests
// in this module, so silence `dead_code` for non-test builds.
#![allow(dead_code)] // Vello paint wiring pending; only tests consume this today

/// Map a scalar to a finite, non-negative value, saturating overflow at the
/// largest representable f32. NaN is treated as `0.0` (the neutral value),
/// matching the other pure-math slices in this directory; `+inf` saturates to
/// `f32::MAX` and `-inf` / negatives collapse to `0.0`.
fn nonneg_finite(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, f32::MAX)
    }
}

/// How far the inner-shadow band reaches inward from each edge, returned as
/// `(left, top, right, bottom)` in pixels.
///
/// An inset shadow is cast by the "hole" in the surface: a positive x offset
/// moves the hole right, so the visible band grows on the **left** edge and
/// shrinks on the right (likewise for y / top-bottom). Blur spreads the band
/// equally in all four directions, so each side is `blur ± offset`, clamped to
/// `>= 0`. An offset larger than the blur simply makes the opposite edge's
/// band vanish.
///
/// All results are finite and non-negative. Non-finite inputs are treated as
/// zero (neutral); a finite sum that overflows saturates at `f32::MAX`.
pub(crate) fn inner_shadow_insets(blur: f32, offset_x: f32, offset_y: f32) -> [f32; 4] {
    let blur = if blur.is_finite() { blur.max(0.0) } else { 0.0 };
    let offset_x = if offset_x.is_finite() { offset_x } else { 0.0 };
    let offset_y = if offset_y.is_finite() { offset_y } else { 0.0 };

    [
        nonneg_finite(blur + offset_x), // left
        nonneg_finite(blur + offset_y), // top
        nonneg_finite(blur - offset_x), // right
        nonneg_finite(blur - offset_y), // bottom
    ]
}

/// Inner-shadow opacity at `distance` pixels inward from an edge, in `0..=1`.
///
/// The shadow is strongest right at the edge (`distance == 0` -> `1.0`), fades
/// along a smoothstep curve over `blur`, and is fully gone at `distance >=
/// blur` (`0.0`). `blur <= 0` degenerates to a hard step: full opacity only
/// exactly at the edge.
///
/// Total and finite-safe: negative distances are treated as being at the
/// edge, non-finite inputs yield `0.0` (no influence), and the result is
/// always clamped to `0..=1`.
pub(crate) fn inner_shadow_alpha(distance: f32, blur: f32) -> f32 {
    if !distance.is_finite() || !blur.is_finite() {
        return 0.0;
    }
    let distance = distance.max(0.0);
    let blur = blur.max(0.0);
    if blur <= 0.0 {
        return if distance == 0.0 { 1.0 } else { 0.0 };
    }
    let t = (distance / blur).clamp(0.0, 1.0);
    (1.0 - t * t * (3.0 - 2.0 * t)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    /// PIN (REQ-449): a positive offset shifts the band, so the leading edges
    /// (left/top) reach further in than the trailing edges (right/bottom) by
    /// exactly the offset amount. A symmetric-only implementation that ignores
    /// the offset fails this pin.
    #[test]
    fn inner_shadow_insets_are_asymmetric_for_positive_offsets() {
        let [left, top, right, bottom] = inner_shadow_insets(8.0, 3.0, 5.0);
        assert!((left - 11.0).abs() < EPS, "left = {left}");
        assert!((top - 13.0).abs() < EPS, "top = {top}");
        assert!((right - 5.0).abs() < EPS, "right = {right}");
        assert!((bottom - 3.0).abs() < EPS, "bottom = {bottom}");
        assert!(left > right, "positive x offset must widen the left band");
        assert!(top > bottom, "positive y offset must widen the top band");
        assert!((left - right - 6.0).abs() < EPS, "x offset span");
        assert!((top - bottom - 10.0).abs() < EPS, "y offset span");
    }

    /// PIN (REQ-449): blur alone adds the same spread to all four edges, and
    /// increasing blur grows each side by the same delta.
    #[test]
    fn inner_shadow_blur_adds_symmetric_spread() {
        assert_eq!(inner_shadow_insets(6.0, 0.0, 0.0), [6.0; 4]);
        let base = inner_shadow_insets(6.0, 0.0, 0.0);
        let more = inner_shadow_insets(10.0, 0.0, 0.0);
        for side in 0..4 {
            assert!(
                (more[side] - base[side] - 4.0).abs() < EPS,
                "side {side}: {} -> {}",
                base[side],
                more[side]
            );
        }
    }

    /// PIN (REQ-449): offsets larger than the blur collapse the trailing
    /// insets to zero, and no input (including NaN/inf) can produce a negative
    /// or non-finite inset.
    #[test]
    fn inner_shadow_insets_clamp_to_nonnegative_finite() {
        assert_eq!(
            inner_shadow_insets(4.0, 10.0, -10.0),
            [14.0, 0.0, 0.0, 14.0]
        );
        for blur in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0] {
            for offset_x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                for offset_y in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                    let insets = inner_shadow_insets(blur, offset_x, offset_y);
                    for value in insets {
                        assert!(
                            value.is_finite() && value >= 0.0,
                            "inset out of range: {value} from ({blur}, {offset_x}, {offset_y})"
                        );
                    }
                }
            }
        }
    }

    /// PIN (REQ-449): alpha is strongest exactly at the edge and strictly
    /// decreases with distance, reaching zero at the blur radius. Neutering
    /// the falloff (e.g. a constant alpha) fails this pin.
    #[test]
    fn inner_shadow_alpha_decreases_with_distance() {
        let blur = 12.0;
        let mut previous = f32::INFINITY;
        for distance in [0.0, 1.0, 3.0, 6.0, 9.0, 11.0, 12.0] {
            let alpha = inner_shadow_alpha(distance, blur);
            assert!(
                alpha < previous,
                "alpha must strictly decrease: d={distance}, a={alpha}, prev={previous}"
            );
            assert!((0.0..=1.0).contains(&alpha), "alpha out of [0,1]: {alpha}");
            previous = alpha;
        }
        assert_eq!(inner_shadow_alpha(0.0, blur), 1.0);
        assert_eq!(inner_shadow_alpha(blur, blur), 0.0);
        assert_eq!(inner_shadow_alpha(blur * 2.0, blur), 0.0);
    }

    /// PIN (REQ-449): alpha stays in [0,1] for every finite input, non-finite
    /// inputs yield the neutral 0.0, and a zero blur is a hard edge.
    #[test]
    fn inner_shadow_alpha_is_bounded_and_finite_safe() {
        for blur in [-4.0_f32, 0.0, 0.5, 7.0, 100.0] {
            for distance in [-3.0_f32, 0.0, 0.25, 2.0, 50.0, 1000.0] {
                let alpha = inner_shadow_alpha(distance, blur);
                assert!(
                    alpha.is_finite() && (0.0..=1.0).contains(&alpha),
                    "alpha out of [0,1]: {alpha} at d={distance}, blur={blur}"
                );
            }
        }
        assert_eq!(inner_shadow_alpha(0.0, 0.0), 1.0);
        assert_eq!(inner_shadow_alpha(0.5, 0.0), 0.0);
        assert_eq!(inner_shadow_alpha(f32::NAN, 5.0), 0.0);
        assert_eq!(inner_shadow_alpha(1.0, f32::NAN), 0.0);
        assert_eq!(inner_shadow_alpha(f32::INFINITY, 5.0), 0.0);
        assert_eq!(inner_shadow_alpha(1.0, f32::INFINITY), 0.0);
    }
}
