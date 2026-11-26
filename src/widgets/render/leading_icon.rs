//! Paints a TextField's leading icon inside the same rounded field, aligned
//! with the first text pixel. Shared pure geometry lives in `view::controls`.

use super::*;

/// Paints the declared built-in icon and returns the width reserved for it.
/// Returns `0.0` when the field has no leading icon, so callers keep the
/// historical `x + 12.0` layout byte-for-byte.
pub(super) fn paint_leading_icon(
    renderer: &mut WidgetRenderer,
    scene: &mut Scene,
    node: &ViewNode,
    x: f32,
    y: f32,
    height: f32,
    theme: &Theme,
) -> f32 {
    let Some(name) = (match &node.kind {
        ViewKind::TextField {
            leading_icon: Some(icon),
            ..
        } => Some(icon.as_str()),
        _ => None,
    }) else {
        renderer.leading_icon_by_identity.remove(&node.identity);
        return 0.0;
    };
    renderer
        .leading_icon_by_identity
        .insert(node.identity.clone(), name.to_owned());
    let icon_size = 16u32;
    let image = crate::icons::svg_tinted(name, icon_size, theme.secondary_text.to_rgba8().to_u8_array())
        .and_then(|source| {
            renderer
                .svg_rasterizer
                .rasterize(
                    &source,
                    icon_size,
                    icon_size,
                    crate::view::ImageFit::Contain,
                )
                .ok()
        });
    if let Some(image) = image {
        let transform = Affine::translate((
            f64::from(x + 12.0),
            f64::from(y + (height - icon_size as f32) * 0.5),
        )) * Affine::scale(1.0 / f64::from(renderer.scale_factor));
        scene.draw_image(&ImageBrush::new(image), transform);
    }
    crate::view::LEADING_ICON_WIDTH
}
