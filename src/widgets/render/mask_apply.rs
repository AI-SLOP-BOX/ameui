//! REQ-443 renderer-level gradient alpha-mask application.
//!
//! The pure profile lives in [`crate::alpha_mask`]; this module is the adapter
//! that applies it to a *recorded scene*: a flat RGBA8 pixel buffer such as the
//! one returned by `crate::widgets::render_scene_offscreen`. Each pixel's alpha
//! is multiplied by the mask alpha at its coordinate, so flagged edges fade to
//! transparent while the interior of the subtree is untouched.
//!
//! Shader/layer integration (a Vello clip or gradient paint on the scene graph)
//! is deliberately out of scope for this slice — see the residual in the task
//! report. Until a host/renderer call site lands, the functions here are only
//! consumed by the pinned unit tests below.

// Integration into the GPU scene graph is pending; tests consume this today.
#![allow(dead_code)]

use crate::alpha_mask::{MaskRect, alpha_profile};

/// Apply a gradient alpha mask to a recorded RGBA8 scene buffer in place.
///
/// `pixels` is row-major, tightly packed RGBA8 (4 bytes per pixel), as
/// produced by an offscreen scene capture. `width`/`height` are the buffer's
/// pixel dimensions. The mask is applied by multiplying channel 3 (alpha) of
/// every pixel by `crate::alpha_mask::alpha_at(x, y, &effective_mask)`.
///
/// The operation is a no-op when the buffer is too small, the rectangle is
/// zero-sized, or the policy flags no edges. If `mask` dimensions differ from
/// the buffer dimensions the fade/edge policy is rebased onto the buffer, so a
/// single policy can be reused across differently sized captures.
pub(crate) fn apply_alpha_mask_to_rgba(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    mask: &MaskRect,
) {
    if width == 0 || height == 0 || mask.edges == 0 {
        return;
    }
    let needed = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if pixels.len() < needed {
        return;
    }
    let effective = if mask.width != width || mask.height != height {
        MaskRect::new(width, height, mask.fade, mask.edges)
    } else {
        *mask
    };
    let profile = alpha_profile(&effective);
    for (pixel, alpha) in pixels[..needed]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(profile)
    {
        let scaled = f32::from(pixel[3]) * alpha;
        pixel[3] = scaled.round().clamp(0.0, 255.0) as u8;
    }
}

/// Read back the alpha byte at `(x, y)` from a recorded RGBA8 scene buffer.
/// Returns `0` for out-of-bounds coordinates so probes cannot panic.
pub(crate) fn recorded_alpha_at(pixels: &[u8], width: u32, x: u32, y: u32) -> u8 {
    if x >= width {
        return 0;
    }
    let index = ((y as usize) * (width as usize) + (x as usize)) * 4 + 3;
    pixels.get(index).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alpha_mask::edge;

    const W: u32 = 40;
    const H: u32 = 40;

    /// A fully opaque white scene — the simplest "recorded" surface. Any alpha
    /// variation after masking therefore comes from the mask itself.
    fn opaque_scene() -> Vec<u8> {
        vec![255u8; (W as usize) * (H as usize) * 4]
    }

    fn alpha(pixels: &[u8], x: u32, y: u32) -> u8 {
        recorded_alpha_at(pixels, W, x, y)
    }

    /// PIN (REQ-443): masked edge pixels fade relative to the center of the
    /// recorded scene. Each flagged edge starts transparent and rises toward
    /// the opaque interior; the center is untouched. A no-op application, an
    /// inverted ramp, or a mask that only touches one axis fails this pin.
    #[test]
    fn masked_edge_pixels_fade_relative_to_center() {
        let mask = MaskRect::all_edges(W, H, 10.0);
        let mut scene = opaque_scene();
        apply_alpha_mask_to_rgba(&mut scene, W, H, &mask);

        let center = alpha(&scene, W / 2, H / 2);
        assert_eq!(center, 255, "interior must stay fully opaque: {center}");

        let edges = [
            ("left", alpha(&scene, 0, H / 2)),
            ("right", alpha(&scene, W - 1, H / 2)),
            ("top", alpha(&scene, W / 2, 0)),
            ("bottom", alpha(&scene, W / 2, H - 1)),
        ];
        for (name, a) in edges {
            assert!(a < 80, "{name} edge must fade out, got alpha={a}");
            assert!(
                center - a >= 170,
                "{name} edge must fade vs center: {a} vs {center}"
            );
        }

        // The fade rises monotonically inward on the mid-height scanline from
        // both edges up to the center.
        let mut previous = 0;
        for x in 0..=W / 2 {
            let a = alpha(&scene, x, H / 2);
            assert!(
                a >= previous,
                "left fade must not drop: x={x}, a={a}, prev={previous}"
            );
            previous = a;
        }
        let mut previous = 0;
        for x in (W / 2..W).rev() {
            let a = alpha(&scene, x, H / 2);
            assert!(
                a >= previous,
                "right fade must not drop: x={x}, a={a}, prev={previous}"
            );
            previous = a;
        }
    }

    /// PIN (REQ-443): a near-corner pixel is faded by both adjacent edges, so
    /// it is strictly more transparent than a mid-edge pixel. A `min`-based
    /// combination (or dropping one axis) fails this pin.
    #[test]
    fn masked_corner_fades_more_than_midedge() {
        let mut scene = opaque_scene();
        apply_alpha_mask_to_rgba(&mut scene, W, H, &MaskRect::all_edges(W, H, 12.0));
        let corner = alpha(&scene, 2, 2);
        let midedge = alpha(&scene, 2, H / 2);
        assert!(
            corner < midedge,
            "corner must be more transparent than a single mid-edge: corner={corner}, mid={midedge}"
        );
        let expected = (f32::from(alpha(&scene, 2, H / 2)) * f32::from(alpha(&scene, W / 2, 2))
            / 255.0)
            .round() as u8;
        assert!(
            corner.abs_diff(expected) <= 2,
            "corner alpha must equal the product of the two edge fades: {corner} vs {expected}"
        );
    }

    /// PIN (REQ-443): flags are honored (a horizontal-only mask leaves the
    /// left/right edges opaque), and a no-edge policy is a true no-op.
    #[test]
    fn masked_flags_and_noop_policy() {
        let mut horizontal = opaque_scene();
        apply_alpha_mask_to_rgba(
            &mut horizontal,
            W,
            H,
            &MaskRect::new(W, H, 10.0, edge::TOP | edge::BOTTOM),
        );
        assert_eq!(alpha(&horizontal, W / 2, 0), 0, "top must fade");
        // The last pixel is 1px in from the outer bottom edge, so its alpha is
        // small but nonzero (smoothstep at distance 1 over a 10px fade).
        assert!(alpha(&horizontal, W / 2, H - 1) < 20, "bottom must fade");
        assert_eq!(alpha(&horizontal, 0, H / 2), 255, "left must stay opaque");
        assert_eq!(
            alpha(&horizontal, W - 1, H / 2),
            255,
            "right must stay opaque"
        );

        let mut untouched = opaque_scene();
        let before = untouched.clone();
        apply_alpha_mask_to_rgba(&mut untouched, W, H, &MaskRect::opaque(W, H));
        assert_eq!(untouched, before, "empty-edge policy must not touch pixels");
        // A buffer that cannot hold the whole scene is left untouched instead
        // of panicking or applying a partial mask.
        let short_len = (W as usize) * (H as usize) * 4 - 4;
        apply_alpha_mask_to_rgba(
            &mut untouched[..short_len],
            W,
            H,
            &MaskRect::all_edges(W, H, 10.0),
        );
        assert_eq!(untouched, before, "undersized buffer must be a no-op");
    }

    /// PIN (REQ-443): a longer fade lowers alpha further from the edge, so the
    /// gradient length is actually consulted rather than ignored.
    #[test]
    fn masked_fade_length_controls_gradient_width() {
        let mut short = opaque_scene();
        let mut long = opaque_scene();
        apply_alpha_mask_to_rgba(&mut short, W, H, &MaskRect::all_edges(W, H, 5.0));
        apply_alpha_mask_to_rgba(&mut long, W, H, &MaskRect::all_edges(W, H, 15.0));
        let probe = 4;
        assert!(
            alpha(&long, probe, H / 2) < alpha(&short, probe, H / 2),
            "longer fade must darken pixels further from the edge: \
             long={} short={}",
            alpha(&long, probe, H / 2),
            alpha(&short, probe, H / 2)
        );
        // Both still recover to fully opaque by the center.
        assert_eq!(alpha(&long, W / 2, H / 2), 255);
    }
}
