// Pure-math gradient alpha-mask helpers for REQ-443 (scroll-edge fade).
//
// This is the math slice only. It exposes two total, deterministic,
// side-effect-free helpers for a future Vello clip/paint path:
//
//   * `edge_fade_alpha` — a smooth 0 -> 1 ramp over `fade_len`, used to fade a
//     scrolled surface in from a clipped edge.
//   * `mask_alpha_at` — the combined mask opacity at a point inside a rect,
//     the product of the per-edge fades for the edges flagged as masked.
//
// No Vello scene, clip, gradient, or paint wiring is included here. Until a
// production consumer lands, the helpers are exercised only by the unit tests
// in this module, so silence `dead_code` for non-test builds.
#![allow(dead_code)] // clip/paint wiring pending; only tests consume this today

/// Map a scalar to a finite, non-negative value. NaN is treated as `0.0` (the
/// neutral value), matching the other pure-math slices in this directory;
/// `+inf` saturates to `f32::MAX` and `-inf` / negatives collapse to `0.0`.
fn nonneg_finite(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, f32::MAX)
    }
}

/// Opacity of a fade-in ramp at `distance_from_edge` pixels inward from an
/// edge, in `0..=1`.
///
/// The alpha is `0.0` right at the edge (`distance_from_edge == 0`), rises
/// along a smoothstep curve, and reaches a fully opaque `1.0` at or beyond
/// `fade_len`. This is the inverse of an inner-shadow falloff: the mask makes
/// the surface transparent at the edge and opaque once clear of it.
/// `fade_len <= 0` degenerates to a hard step: `0.0` exactly at the edge,
/// `1.0` everywhere past it.
///
/// Total and finite-safe: negative distances are treated as being at the edge,
/// non-finite inputs are mapped to finite values by `nonneg_finite`, and the
/// result is always clamped to `0..=1`.
pub(crate) fn edge_fade_alpha(distance_from_edge: f32, fade_len: f32) -> f32 {
    let distance = nonneg_finite(distance_from_edge);
    let fade = nonneg_finite(fade_len);
    if fade <= 0.0 {
        return if distance == 0.0 { 0.0 } else { 1.0 };
    }
    let t = (distance / fade).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)).clamp(0.0, 1.0)
}

/// Bit flags selecting which rectangle edges contribute to the mask.
pub(crate) mod edge {
    pub(crate) const TOP: u8 = 1;
    pub(crate) const BOTTOM: u8 = 2;
    pub(crate) const LEFT: u8 = 4;
    pub(crate) const RIGHT: u8 = 8;
}

/// Combined alpha-mask opacity at the point `(x, y)` inside a rectangle
/// spanning `[0, width] x [0, height]`, in `0..=1`.
///
/// Each set bit in `edges` (see [`edge`]) contributes the fade for its edge:
/// top uses the distance from `y = 0`, bottom from `y = height`, left from
/// `x = 0`, and right from `x = width`. The active per-edge alphas are
/// multiplied together, so a point near two masked edges is faded by both.
/// `edges == 0` selects no fades and yields a fully opaque `1.0` (the empty
/// product).
///
/// Total, finite-safe, and deterministic: coordinates and dimensions are
/// mapped to finite non-negative values first, non-finite `fade` is handled by
/// [`edge_fade_alpha`], and unknown flag bits are ignored. The result is always
/// finite and clamped to `0..=1`.
pub(crate) fn mask_alpha_at(x: f32, y: f32, width: f32, height: f32, fade: f32, edges: u8) -> f32 {
    let x = nonneg_finite(x);
    let y = nonneg_finite(y);
    let width = nonneg_finite(width);
    let height = nonneg_finite(height);

    let mut alpha = 1.0;
    if edges & edge::TOP != 0 {
        alpha *= edge_fade_alpha(y, fade);
    }
    if edges & edge::BOTTOM != 0 {
        alpha *= edge_fade_alpha(height - y, fade);
    }
    if edges & edge::LEFT != 0 {
        alpha *= edge_fade_alpha(x, fade);
    }
    if edges & edge::RIGHT != 0 {
        alpha *= edge_fade_alpha(width - x, fade);
    }
    alpha.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    /// PIN (REQ-443): the edge fade is exactly 0 at the edge, exactly 1 at and
    /// past `fade_len`, and a true smoothstep midpoint (0.5) in between, rising
    /// monotonically. Neutering the ramp (e.g. a constant alpha) fails this pin.
    #[test]
    fn edge_fade_endpoints_and_smoothstep() {
        let fade = 8.0;
        assert_eq!(edge_fade_alpha(0.0, fade), 0.0);
        assert_eq!(edge_fade_alpha(fade, fade), 1.0);
        assert_eq!(edge_fade_alpha(fade * 2.0, fade), 1.0);
        assert!((edge_fade_alpha(fade / 2.0, fade) - 0.5).abs() < EPS);

        let mut previous = -EPS;
        for distance in [0.0, 1.0, 2.0, 4.0, 6.0, 7.0, 8.0] {
            let alpha = edge_fade_alpha(distance, fade);
            assert!(
                alpha >= previous - EPS,
                "alpha must not decrease: d={distance}, a={alpha}, prev={previous}"
            );
            assert!((0.0..=1.0).contains(&alpha), "alpha out of [0,1]: {alpha}");
            previous = alpha;
        }
    }

    /// PIN (REQ-443): center is fully opaque with all edges active, a point on
    /// a masked edge is fully transparent, and a point on an edge that is not
    /// flagged stays fully opaque.
    #[test]
    fn mask_center_masked_edge_and_unmasked_edge() {
        let (width, height, fade) = (100.0, 100.0, 10.0);
        let all = edge::TOP | edge::BOTTOM | edge::LEFT | edge::RIGHT;

        // Center is at least `fade` away from every edge -> fully opaque.
        assert_eq!(mask_alpha_at(50.0, 50.0, width, height, fade, all), 1.0);

        // On the top edge with TOP masked -> fully transparent.
        assert_eq!(mask_alpha_at(50.0, 0.0, width, height, fade, all), 0.0);
        // On the left edge with LEFT masked -> fully transparent.
        assert_eq!(mask_alpha_at(0.0, 50.0, width, height, fade, all), 0.0);

        // On the top edge with only RIGHT flagged (top unmasked) -> opaque,
        // because the point is far from the right edge too.
        assert_eq!(
            mask_alpha_at(50.0, 0.0, width, height, fade, edge::RIGHT),
            1.0
        );
        // No flags at all -> empty product, fully opaque even at a corner.
        assert_eq!(mask_alpha_at(0.0, 0.0, width, height, fade, 0), 1.0);
    }

    /// PIN (REQ-443): only the flagged edges contribute, and active alphas are
    /// multiplied (not min/summed). Adding a flag that masks the current point
    /// drops its alpha; a corner near two masked edges is faded by both.
    #[test]
    fn mask_respects_flags_and_multiplies_edges() {
        let (width, height, fade) = (100.0, 100.0, 10.0);

        // Bottom edge: masked by BOTTOM, unaffected by TOP alone.
        assert_eq!(
            mask_alpha_at(50.0, 100.0, width, height, fade, edge::BOTTOM),
            0.0
        );
        assert_eq!(
            mask_alpha_at(50.0, 100.0, width, height, fade, edge::TOP),
            1.0
        );
        // Right edge: masked by RIGHT, unaffected by LEFT alone.
        assert_eq!(
            mask_alpha_at(100.0, 50.0, width, height, fade, edge::RIGHT),
            0.0
        );
        assert_eq!(
            mask_alpha_at(100.0, 50.0, width, height, fade, edge::LEFT),
            1.0
        );

        // Near the top-left corner, top+left both fade. The product must be
        // strictly smaller than either single-edge alpha.
        let corner = mask_alpha_at(2.0, 2.0, width, height, fade, edge::TOP | edge::LEFT);
        let top_only = mask_alpha_at(2.0, 2.0, width, height, fade, edge::TOP);
        let left_only = mask_alpha_at(2.0, 2.0, width, height, fade, edge::LEFT);
        assert!((top_only - edge_fade_alpha(2.0, fade)).abs() < EPS);
        assert!((left_only - edge_fade_alpha(2.0, fade)).abs() < EPS);
        assert!(corner < top_only, "product must fade below a single edge");
        assert!((corner - top_only * left_only).abs() < EPS);
    }

    /// PIN (REQ-443): both helpers stay finite and within `0..=1` for every
    /// finite input, and non-finite inputs are neutralized rather than
    /// propagated. A zero fade is a hard step.
    #[test]
    fn helpers_are_bounded_and_finite_safe() {
        let coords = [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -5.0,
            0.0,
            2.0,
            50.0,
            1000.0,
        ];
        let fades = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 10.0];

        for &fade in &fades {
            for &distance in &coords {
                let alpha = edge_fade_alpha(distance, fade);
                assert!(
                    alpha.is_finite() && (0.0..=1.0).contains(&alpha),
                    "edge alpha out of range: {alpha} at d={distance}, fade={fade}"
                );
            }
        }
        for &fade in &fades {
            for &x in &coords {
                for &y in &coords {
                    let alpha = mask_alpha_at(x, y, 100.0, 100.0, fade, 0b1111);
                    assert!(
                        alpha.is_finite() && (0.0..=1.0).contains(&alpha),
                        "mask alpha out of range: {alpha} at ({x}, {y}), fade={fade}"
                    );
                }
            }
        }

        // Zero fade is a hard step: 0 exactly at the edge, 1 past it.
        assert_eq!(edge_fade_alpha(0.0, 0.0), 0.0);
        assert_eq!(edge_fade_alpha(0.5, 0.0), 1.0);
        // Non-finite inputs are neutralized.
        assert_eq!(edge_fade_alpha(4.0, f32::NAN), 1.0);
        assert_eq!(edge_fade_alpha(f32::NAN, 8.0), 0.0);
        assert_eq!(edge_fade_alpha(f32::INFINITY, 8.0), 1.0);
        assert_eq!(edge_fade_alpha(f32::NEG_INFINITY, 8.0), 0.0);
    }
}
