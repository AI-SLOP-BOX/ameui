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
    // REQ-710: the field's leading icon is 16 logical pixels, but the raster
    // must be 16 * device pixels or the 1px strokes are resampled at 2x on
    // Retina and look washed out. The draw transform below already divides by
    // `scale_factor`, so a device-sized raster still occupies 16 logical px.
    let icon_size = 16u32;
    let icon_pixels = leading_icon_pixels(renderer.scale_factor);
    let rendered = crate::icons::svg_tinted(
        name,
        icon_pixels,
        theme.secondary_text.to_rgba8().to_u8_array(),
    )
    .and_then(|source| {
        renderer
            .svg_rasterizer
            .render_vector_or_raster(
                &source,
                icon_size as f32,
                icon_size as f32,
                renderer.scale_factor,
                crate::view::ImageFit::Contain,
                None,
                None,
            )
            .ok()
    });
    let ix = f64::from(x + 12.0);
    let iy = f64::from(y + (height - icon_size as f32) * 0.5);
    match rendered {
        Some(crate::svg::SvgVectorOrRaster::Vector(vscene)) => {
            scene.append(&vscene, Some(Affine::translate((ix, iy))));
        }
        Some(crate::svg::SvgVectorOrRaster::Raster(image)) => {
            let scale = if renderer.scale_factor.is_finite() && renderer.scale_factor > 0.0 {
                renderer.scale_factor
            } else {
                1.0
            };
            let transform = Affine::translate((ix, iy)) * Affine::scale(1.0 / f64::from(scale));
            scene.draw_image(
                &ImageBrush::new(image).with_quality(vello::peniko::ImageQuality::Medium),
                transform,
            );
        }
        None => {}
    }
    crate::view::LEADING_ICON_WIDTH
}

/// Device-pixel raster size for the 16 logical-pixel leading icon. Drawing it
/// at 16 * device pixels keeps hairline icon strokes from being resampled at
/// 2x on Retina (REQ-710).
pub(super) fn leading_icon_pixels(scale_factor: f32) -> u32 {
    ((16.0 * scale_factor).ceil() as u32).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leading_icon_rasters_at_device_scale() {
        assert_eq!(leading_icon_pixels(1.0), 16);
        assert_eq!(leading_icon_pixels(2.0), 32);
        assert_eq!(leading_icon_pixels(1.5), 24);
        assert_eq!(leading_icon_pixels(0.0), 1, "never ask for a 0px raster");
    }
}
