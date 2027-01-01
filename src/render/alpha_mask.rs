//! REQ-443 — pure rectangular gradient alpha-mask profile.
//!
//! This is the algorithm slice only: a declarative [`MaskRect`] policy plus
//! total, deterministic, side-effect-free helpers that turn it into a
//! per-pixel alpha ramp. No Vello scene, clip, gradient or paint wiring lives
//! here — the renderer adapter that consumes the profile is
//! `widgets/render/mask_apply.rs`.
//!
//! The profile is a smoothstep `0 -> 1` fade inward from each selected edge;
//! the per-pixel alpha is the *product* of the active edge fades, so a corner
//! near two masked edges is darker than either mid-edge. That product is what
//! makes the pins discriminating: a `min`-based or single-axis implementation
//! cannot reproduce it.

/// Bit flags selecting which rectangle edges fade (REQ-443).
pub mod edge {
    pub const TOP: u8 = 1;
    pub const BOTTOM: u8 = 2;
    pub const LEFT: u8 = 4;
    pub const RIGHT: u8 = 8;
    /// All four edges, i.e. a soft fade on every side of the subtree.
    pub const ALL: u8 = TOP | BOTTOM | LEFT | RIGHT;
}

/// Declarative alpha-mask policy for a recorded rectangle (REQ-443).
///
/// `fade` is the gradient length in pixels measured inward from each flagged
/// edge. `edges` is a bitmask of [`edge`] flags; unknown bits are ignored and
/// `edges == 0` is a no-op (fully opaque). Dimensions are `u32` because they
/// address recorded pixel buffers; a zero-sized rectangle yields an empty
/// profile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaskRect {
    pub width: u32,
    pub height: u32,
    pub fade: f32,
    pub edges: u8,
}

impl MaskRect {
    /// Build a policy, normalizing the fade length to a finite non-negative
    /// value at construction time so consumers never observe NaN/inf.
    pub fn new(width: u32, height: u32, fade: f32, edges: u8) -> Self {
        Self {
            width,
            height,
            fade: nonneg_finite(fade),
            edges,
        }
    }

    /// Fade all four edges — the ScrollView "soft fade at scroll edges" case.
    pub fn all_edges(width: u32, height: u32, fade: f32) -> Self {
        Self::new(width, height, fade, edge::ALL)
    }

    /// Fade only the two horizontal edges (top + bottom).
    pub fn vertical(width: u32, height: u32, fade: f32) -> Self {
        Self::new(width, height, fade, edge::TOP | edge::BOTTOM)
    }

    /// Fade only the two vertical edges (left + right).
    pub fn horizontal(width: u32, height: u32, fade: f32) -> Self {
        Self::new(width, height, fade, edge::LEFT | edge::RIGHT)
    }

    /// A no-op policy: no edges flagged, so every pixel stays fully opaque.
    pub fn opaque(width: u32, height: u32) -> Self {
        Self::new(width, height, 0.0, 0)
    }
}

/// Map a scalar to a finite, non-negative value. NaN is treated as `0.0` (the
/// neutral value); `+inf` saturates to `f32::MAX` and negatives collapse to
/// `0.0`, matching the other pure-math slices in this crate.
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
/// `0.0` exactly at the edge, rising along a smoothstep curve to `1.0` at or
/// beyond `fade_len`. A non-positive fade degenerates to a hard step: `0.0`
/// exactly at the edge, `1.0` everywhere past it. Total and finite-safe.
pub fn edge_fade_alpha(distance_from_edge: f32, fade_len: f32) -> f32 {
    let distance = nonneg_finite(distance_from_edge);
    let fade = nonneg_finite(fade_len);
    if fade <= 0.0 {
        return if distance == 0.0 { 0.0 } else { 1.0 };
    }
    let t = (distance / fade).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)).clamp(0.0, 1.0)
}

/// Combined mask alpha at pixel `(x, y)` inside `mask`, in `0..=1`.
///
/// Distances are measured from the rectangle's outer edges using the pixel's
/// integer coordinate: the left/top edge is distance `0`, and the right/bottom
/// edge pixel at `x == width - 1` / `y == height - 1` is also distance `0`.
/// Each flagged edge contributes its
/// fade and the active alphas are multiplied, so a near-corner pixel is faded
/// by both of its nearby edges. Coordinates outside the rectangle still yield
/// a finite value in `0..=1` (distances clamp inside [`edge_fade_alpha`]).
pub fn alpha_at(x: u32, y: u32, mask: &MaskRect) -> f32 {
    let width = mask.width as f32;
    let height = mask.height as f32;
    let x = x as f32;
    let y = y as f32;

    let mut alpha = 1.0;
    if mask.edges & edge::TOP != 0 {
        alpha *= edge_fade_alpha(y, mask.fade);
    }
    if mask.edges & edge::BOTTOM != 0 {
        alpha *= edge_fade_alpha(height - 1.0 - y, mask.fade);
    }
    if mask.edges & edge::LEFT != 0 {
        alpha *= edge_fade_alpha(x, mask.fade);
    }
    if mask.edges & edge::RIGHT != 0 {
        alpha *= edge_fade_alpha(width - 1.0 - x, mask.fade);
    }
    alpha.clamp(0.0, 1.0)
}

/// Separable 1D edge profiles `(x_profile, y_profile)`.
///
/// `alpha_at(x, y)` is exactly `x_profile[x] * y_profile[y]`: each flagged
/// edge is a function of one coordinate only. Computing the ramp once per row
/// and once per column turns `width * height` smoothstep evaluations into
/// `width + height`, which matters for 4K scenes and stacked scroll views.
pub fn separable_profiles(mask: &MaskRect) -> (Vec<f32>, Vec<f32>) {
    let x_profile = (0..mask.width)
        .map(|x| {
            let mut a = 1.0;
            if mask.edges & edge::LEFT != 0 {
                a *= edge_fade_alpha(x as f32, mask.fade);
            }
            if mask.edges & edge::RIGHT != 0 {
                a *= edge_fade_alpha(mask.width as f32 - 1.0 - x as f32, mask.fade);
            }
            a.clamp(0.0, 1.0)
        })
        .collect();
    let y_profile = (0..mask.height)
        .map(|y| {
            let mut a = 1.0;
            if mask.edges & edge::TOP != 0 {
                a *= edge_fade_alpha(y as f32, mask.fade);
            }
            if mask.edges & edge::BOTTOM != 0 {
                a *= edge_fade_alpha(mask.height as f32 - 1.0 - y as f32, mask.fade);
            }
            a.clamp(0.0, 1.0)
        })
        .collect();
    (x_profile, y_profile)
}

/// Full row-major per-pixel alpha profile for `mask`, length
/// `width * height`. Suitable for applying to a recorded RGBA scene buffer.
pub fn alpha_profile(mask: &MaskRect) -> Vec<f32> {
    if mask.width == 0 || mask.height == 0 {
        return Vec::new();
    }
    let (xs, ys) = separable_profiles(mask);
    let mut profile = Vec::with_capacity(xs.len().saturating_mul(ys.len()));
    for y in ys {
        for x in &xs {
            profile.push(y * x);
        }
    }
    profile
}

/// Maximum pixel count allocated by [`try_alpha_profile`] (16M pixels).
pub const MAX_ALPHA_PROFILE_PIXELS: usize = 16 * 1024 * 1024;

/// Bounded variant of [`alpha_profile`] that returns `None` instead of
/// attempting to allocate more than [`MAX_ALPHA_PROFILE_PIXELS`] floats.
pub fn try_alpha_profile(mask: &MaskRect) -> Option<Vec<f32>> {
    let pixels =
        usize::try_from(u64::from(mask.width).checked_mul(u64::from(mask.height))?).ok()?;
    if pixels > MAX_ALPHA_PROFILE_PIXELS {
        return None;
    }
    Some(alpha_profile(mask))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    /// PIN (REQ-443): the ramp is exactly 0 at the edge, exactly 1 at and past
    /// `fade`, and a true smoothstep 0.5 at the midpoint, rising monotonically.
    #[test]
    fn edge_ramp_is_smoothstep_and_monotonic() {
        let fade = 10.0;
        assert_eq!(edge_fade_alpha(0.0, fade), 0.0);
        assert_eq!(edge_fade_alpha(fade, fade), 1.0);
        assert_eq!(edge_fade_alpha(fade * 2.0, fade), 1.0);
        assert!((edge_fade_alpha(fade / 2.0, fade) - 0.5).abs() < EPS);
        let mut previous = -EPS;
        for d in [0.0, 1.0, 2.0, 5.0, 8.0, 10.0] {
            let a = edge_fade_alpha(d, fade);
            assert!(a >= previous - EPS, "alpha must not drop: d={d}, a={a}");
            assert!((0.0..=1.0).contains(&a));
            previous = a;
        }
    }

    #[test]
    fn right_and_bottom_edge_pixels_are_transparent() {
        let right = MaskRect::new(20, 20, 0.0, edge::RIGHT);
        assert_eq!(alpha_at(19, 10, &right), 0.0);
        assert_eq!(separable_profiles(&right).0[19], 0.0);
        let bottom = MaskRect::new(20, 20, 0.0, edge::BOTTOM);
        assert_eq!(alpha_at(10, 19, &bottom), 0.0);
        assert_eq!(separable_profiles(&bottom).1[19], 0.0);
        let all = MaskRect::all_edges(20, 20, 10.0);
        assert_eq!(alpha_at(19, 10, &all), 0.0);
        assert_eq!(alpha_at(10, 19, &all), 0.0);
        assert_eq!(alpha_at(19, 19, &all), 0.0);
    }

    /// PIN (REQ-443): the profile is opaque at the center, transparent on a
    /// flagged edge, and a corner fades below either single mid-edge (the
    /// product rule). Neutering the fade or using `min` fails this pin.
    #[test]
    fn profile_center_edge_and_corner_product() {
        let mask = MaskRect::all_edges(40, 40, 10.0);
        let center = alpha_at(20, 20, &mask);
        let left = alpha_at(0, 20, &mask);
        let top = alpha_at(20, 0, &mask);
        let corner = alpha_at(2, 2, &mask);
        assert_eq!(center, 1.0, "center must be fully opaque");
        assert_eq!(left, 0.0, "flagged left edge must be transparent");
        assert_eq!(top, 0.0, "flagged top edge must be transparent");
        assert!(corner < left + 0.5 && corner < top + 0.5);
        let left_only = alpha_at(2, 2, &MaskRect::new(40, 40, 10.0, edge::LEFT));
        assert!(
            (corner - left_only * left_only).abs() < EPS,
            "corner must be the product of both fades"
        );
        assert!(
            corner < left_only,
            "two-edge corner must fade below one edge"
        );
    }

    /// PIN (REQ-443): only flagged edges fade, and an empty policy is a no-op.
    #[test]
    fn profile_honors_flags_and_empty_policy() {
        let (w, h, fade) = (40, 40, 10.0);
        // `horizontal` fades the left/right (vertical) edges, not top/bottom.
        assert_eq!(alpha_at(0, 20, &MaskRect::horizontal(w, h, fade)), 0.0);
        assert_eq!(alpha_at(20, 0, &MaskRect::horizontal(w, h, fade)), 1.0);
        // `vertical` fades the top/bottom edges, not left/right.
        assert_eq!(alpha_at(20, 0, &MaskRect::vertical(w, h, fade)), 0.0);
        assert_eq!(alpha_at(0, 20, &MaskRect::vertical(w, h, fade)), 1.0);
        let opaque = MaskRect::opaque(w, h);
        assert!(alpha_profile(&opaque).iter().all(|a| *a == 1.0));
        assert_eq!(alpha_profile(&MaskRect::all_edges(3, 2, 2.0)).len(), 6);
    }

    /// PIN (REQ-443): every emitted alpha is finite and inside `0..=1`, even
    /// for non-finite fades and oversized/undersized rectangles.
    #[test]
    fn profile_is_bounded_and_finite_safe() {
        for fade in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 8.0] {
            let mask = MaskRect::all_edges(12, 12, fade);
            for a in alpha_profile(&mask) {
                assert!(
                    a.is_finite() && (0.0..=1.0).contains(&a),
                    "alpha={a}, fade={fade}"
                );
            }
        }
        let empty = alpha_profile(&MaskRect::all_edges(0, 9, 4.0));
        assert!(empty.is_empty());
    }
}

#[cfg(test)]
mod separable_tests {
    use super::*;

    #[test]
    fn separable_profiles_match_alpha_at_for_every_edge_combination() {
        for edges in 0..16 {
            let mask = MaskRect::new(17, 13, 5.0, edges);
            let (xs, ys) = separable_profiles(&mask);
            for y in 0..mask.height {
                for x in 0..mask.width {
                    let expected = alpha_at(x, y, &mask);
                    let actual = xs[x as usize] * ys[y as usize];
                    assert!(
                        (expected - actual).abs() < 1e-6,
                        "edges={edges} x={x} y={y}: {expected} != {actual}"
                    );
                }
            }
        }
    }

    #[test]
    fn try_alpha_profile_rejects_oversized_rect() {
        assert!(try_alpha_profile(&MaskRect::all_edges(4, 4, 2.0)).is_some());
        assert!(try_alpha_profile(&MaskRect::all_edges(5000, 5000, 10.0)).is_none());
    }
}
