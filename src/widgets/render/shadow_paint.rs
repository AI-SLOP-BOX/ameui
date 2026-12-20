// Vello adapter for REQ-449. The deterministic parameter math lives in
// `inner_shadow.rs`; this module only turns bands/layers into scene operations.
use super::inner_shadow::{inner_shadow_bands, soft_shadow_layers};
use super::*;
use crate::view::{InnerShadowSpec, SoftShadowSpec};

/// Number of concentric inset strokes used to synthesize the soft falloff.
const INNER_SHADOW_LAYERS: usize = 8;

/// Paint the Key Light + Ambient Light layers behind a surface. Both are
/// neutral black; their opacity comes from the spec. Drawn before the card
/// fill so only the blurred halo remains visible outside the border.
pub(super) fn paint_soft_shadow(
    scene: &mut Scene,
    spec: &SoftShadowSpec,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
) {
    let layers = soft_shadow_layers(
        spec.key_offset,
        spec.key_blur,
        spec.key_alpha,
        spec.ambient_blur,
        spec.ambient_alpha,
    );
    for layer in layers {
        if layer.alpha == 0 || layer.blur <= 0.0 {
            continue;
        }
        let rect = Rect::new(
            f64::from(x) + layer.dx,
            f64::from(y) + layer.dy,
            f64::from(x + width) + layer.dx,
            f64::from(y + height) + layer.dy,
        );
        scene.draw_blurred_rounded_rect(
            Affine::IDENTITY,
            rect,
            Color::from_rgba8(0, 0, 0, layer.alpha),
            f64::from(radius.max(0.0)),
            layer.blur,
        );
    }
}

/// Paint an inset shadow as concentric rounded-rect strokes, painted after the
/// surface fill and before children so the darkened band sits inside the
/// border without tinting content. Each band uses the side-specific inset
/// computed by the pure scheduler, which is what makes the offset directional.
pub(super) fn paint_inner_shadow(
    scene: &mut Scene,
    spec: &InnerShadowSpec,
    rect: [f32; 4],
    radius: f32,
    smoothing: f32,
) {
    let [x, y, width, height] = rect;
    let color = super::card_hover_color(Some(&spec.color)).unwrap_or(Color::from_rgb8(0, 0, 0));
    let rgba = color.to_rgba8();
    for band in inner_shadow_bands(spec.blur, spec.offset, INNER_SHADOW_LAYERS) {
        if band.alpha <= 0.0 {
            continue;
        }
        let left = x + band.left;
        let top = y + band.top;
        let right = x + width - band.right;
        let bottom = y + height - band.bottom;
        if !(left < right && top < bottom) {
            continue;
        }
        let shrink = band.left.min(band.top).min(band.right).min(band.bottom);
        let path = super::squircle::smooth_rounded_rect_path(
            f64::from(left),
            f64::from(top),
            f64::from(right),
            f64::from(bottom),
            f64::from((radius - shrink).max(0.0)),
            smoothing,
        );
        let alpha = (f64::from(band.alpha) * f64::from(rgba.a))
            .round()
            .clamp(0.0, 255.0) as u8;
        scene.stroke(
            &vello::kurbo::Stroke::new(f64::from(band.width)),
            Affine::IDENTITY,
            Color::from_rgba8(rgba.r, rgba.g, rgba.b, alpha),
            None,
            &path,
        );
    }
}
