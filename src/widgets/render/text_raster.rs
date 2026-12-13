use super::super::*;
use crate::text_style::TextPaintStyle;
use std::sync::Arc;
use vello::Scene;
use vello::kurbo::Affine;
use vello::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat};

#[allow(clippy::too_many_arguments)]
pub(super) fn rasterize_layout_pixels(
    scale_cx: &mut swash::scale::ScaleContext,
    layout: &parley::Layout<[u8; 4]>,
    max_lines: Option<usize>,
    scroll_x: f32,
    scroll_y: f32,
    raster_width: u32,
    raster_height: u32,
    font_size: f32,
    scale_factor: f32,
    paint: Option<&TextPaintStyle>,
    gpu_decoration: Option<&crate::core::text_decoration_gpu::GpuDecorationHook>,
) -> Option<ImageData> {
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
            &mut pixels,
            &ink,
            raster_width,
            raster_height,
            font_size,
            scale_factor,
            gradient.as_ref(),
            stroke,
            shadow,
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
