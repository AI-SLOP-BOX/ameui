use super::super::*;
use crate::text_style::TextPaintStyle;
use std::sync::Arc;
use vello::Scene;
use vello::kurbo::Affine;
use vello::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat};

pub(super) struct LayoutRasterRequest<'a> {
    pub(super) layout: &'a parley::Layout<[u8; 4]>,
    pub(super) max_lines: Option<usize>,
    pub(super) scroll_x: f32,
    pub(super) scroll_y: f32,
    pub(super) raster_width: u32,
    pub(super) raster_height: u32,
    pub(super) font_size: f32,
    pub(super) scale_factor: f32,
    pub(super) paint: Option<&'a TextPaintStyle>,
    pub(super) gpu_decoration: Option<&'a crate::core::text_decoration_gpu::GpuDecorationHook>,
}

pub(super) fn rasterize_layout_pixels(
    scale_cx: &mut swash::scale::ScaleContext,
    req: &LayoutRasterRequest<'_>,
) -> Option<ImageData> {
    let LayoutRasterRequest {
        layout,
        max_lines,
        scroll_x,
        scroll_y,
        raster_width,
        raster_height,
        font_size,
        scale_factor,
        paint,
        gpu_decoration,
    } = *req;
    if u64::from(raster_width).saturating_mul(u64::from(raster_height)) > 16 * 1024 * 1024 {
        return None;
    }
    let byte_len = (raster_width as usize)
        .checked_mul(raster_height as usize)
        .and_then(|pixels| pixels.checked_mul(4))?;
    let gradient = paint.and_then(|paint| paint.gradient.clone());
    let stroke = paint.and_then(|paint| paint.stroke);
    let shadow = paint.and_then(|paint| paint.shadow);
    let decoration_active = gradient.is_some() || stroke.is_some() || shadow.is_some();
    let has_gradient = gradient.is_some() && gpu_decoration.is_none();

    let mut pixels: Vec<u8> = vec![0; byte_len];
    let mut ink: Vec<(usize, u8, u32, u32)> = Vec::new();
    crate::parley_raster::for_each_layout_pixel(
        layout,
        scale_cx,
        scroll_x,
        scroll_y,
        max_lines,
        |target_x, target_y, [r, g, b, a]| {
            if target_x < 0
                || target_y < 0
                || target_x >= raster_width as i32
                || target_y >= raster_height as i32
            {
                return;
            }
            let offset = (target_y as usize * raster_width as usize + target_x as usize) * 4;
            if has_gradient {
                if a > 0 {
                    ink.push((offset, a, target_x as u32, target_y as u32));
                }
            } else {
                if a >= pixels[offset + 3] {
                    pixels[offset..offset + 4].copy_from_slice(&[r, g, b, a]);
                }
                if a > 0 {
                    ink.push((offset, a, target_x as u32, target_y as u32));
                }
            }
        },
    );
    if let Some(hook) = gpu_decoration.filter(|_| decoration_active) {
        let fallback = TextPaintStyle::default();
        let style = paint.unwrap_or(&fallback);
        if let Some(decorated) = hook.decorate(
            &pixels,
            raster_width,
            raster_height,
            style,
            font_size,
            scale_factor,
        ) {
            pixels = decorated;
        }
    } else {
        super::super::text_decoration_cpu::apply(
            super::super::text_decoration_cpu::CpuDecorationArgs {
                pixels: &mut pixels,
                ink: &ink,
                raster_width,
                raster_height,
                font_size,
                scale_factor,
                gradient: gradient.as_ref(),
                stroke,
                shadow,
            },
        );
    }

    Some(ImageData {
        data: Blob::new(Arc::new(pixels.into_boxed_slice())),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: raster_width,
        height: raster_height,
    })
}

impl WidgetRenderer {
    pub(super) fn cache_and_draw_text_image(
        &mut self,
        scene: &mut Scene,
        image_key: TextImageKey,
        image: ImageData,
        x: f32,
        y: f32,
        scale_factor: f32,
    ) {
        let image_bytes = (image.width as usize)
            .saturating_mul(image.height as usize)
            .saturating_mul(4);
        const TEXT_IMAGE_CACHE_LIMIT_BYTES: usize = 16 * 1024 * 1024;
        if image_bytes <= TEXT_IMAGE_CACHE_LIMIT_BYTES {
            if let Some(previous) = self.text_images.remove(&image_key) {
                self.text_image_recency.remove(&image_key);
                self.text_image_cache_bytes = self.text_image_cache_bytes.saturating_sub(
                    (previous.width as usize)
                        .saturating_mul(previous.height as usize)
                        .saturating_mul(4),
                );
            }
            let usage: Vec<_> = self
                .text_image_recency
                .iter()
                .map(|(key, stamp)| {
                    let bytes = self
                        .text_images
                        .get(key)
                        .map(|cached| {
                            (cached.width as usize)
                                .saturating_mul(cached.height as usize)
                                .saturating_mul(4)
                        })
                        .unwrap_or(0);
                    (key.clone(), bytes, *stamp)
                })
                .collect();
            let evicted = crate::memory_budget::evict_until_budget(
                &usage,
                crate::memory_budget::Budget {
                    max_bytes: TEXT_IMAGE_CACHE_LIMIT_BYTES,
                    max_entries: 512,
                },
                image_bytes,
            );
            for key in evicted {
                self.text_image_recency.remove(&key);
                if let Some(evicted_img) = self.text_images.remove(&key) {
                    self.text_image_cache_bytes = self.text_image_cache_bytes.saturating_sub(
                        (evicted_img.width as usize)
                            .saturating_mul(evicted_img.height as usize)
                            .saturating_mul(4),
                    );
                }
            }
            self.text_image_cache_bytes = self.text_image_cache_bytes.saturating_add(image_bytes);
            self.text_image_clock = self.text_image_clock.wrapping_add(1);
            self.text_image_recency
                .insert(image_key.clone(), self.text_image_clock);
            self.text_images.insert(image_key, image.clone());
        }
        scene.draw_image(
            &ImageBrush::new(image).with_quality(vello::peniko::ImageQuality::Medium),
            Affine::translate((f64::from(x), f64::from(y)))
                * Affine::scale(1.0 / f64::from(scale_factor)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32) -> ImageData {
        ImageData {
            data: Blob::new(Arc::new(
                vec![0u8; (width as usize) * (height as usize) * 4].into_boxed_slice(),
            )),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width,
            height,
        }
    }

    fn key() -> TextImageKey {
        TextImageKey {
            text: "same-label".to_owned(),
            font_size: 14,
            width: 4,
            height: 4,
            color: [255, 255, 255, 255],
            wrap: 0,
            scroll_line: 0,
            scroll_vertical: 0,
            scroll_horizontal: 0,
        }
    }

    #[test]
    fn replacing_a_cached_text_image_does_not_double_count_bytes() {
        let mut renderer = WidgetRenderer::new();
        let mut scene = Scene::new();
        let bytes = 4 * 4 * 4;
        renderer.cache_and_draw_text_image(&mut scene, key(), image(4, 4), 0.0, 0.0, 1.0);
        assert_eq!(renderer.text_image_cache_bytes, bytes);
        renderer.cache_and_draw_text_image(&mut scene, key(), image(4, 4), 0.0, 0.0, 1.0);
        assert_eq!(renderer.text_images.len(), 1);
        assert_eq!(renderer.text_image_cache_bytes, bytes);
        assert_eq!(renderer.text_image_recency.len(), 1);
    }
}
