use super::super::*;
use crate::text_style::TextPaintStyle;
use cosmic_text::{Buffer, Color as TextColor, FontSystem, SwashCache};
use std::sync::Arc;
use vello::Scene;
use vello::kurbo::Affine;
use vello::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat};

#[allow(clippy::too_many_arguments)]
pub(super) fn rasterize_buffer_pixels(
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    buffer: &mut Buffer,
    raster_width: u32,
    raster_height: u32,
    rgba: [u8; 4],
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
    // Inked device-pixel samples `(rgba_offset, coverage, x, y)` for the
    // gradient ink-box mapping and stroke/shadow dilation.
    let mut ink: Vec<(usize, u8, u32, u32)> = Vec::new();
    buffer.draw(
        font_system,
        swash_cache,
        TextColor::rgba(rgba[0], rgba[1], rgba[2], rgba[3]),
        |pixel_x, pixel_y, glyph_width, glyph_height, pixel_color| {
            let [r, g, b, a] = pixel_color.as_rgba();
            for dy in 0..glyph_height {
                for dx in 0..glyph_width {
                    let target_x = pixel_x + dx as i32;
                    let target_y = pixel_y + dy as i32;
                    if target_x < 0
                        || target_y < 0
                        || target_x >= raster_width as i32
                        || target_y >= raster_height as i32
                    {
                        continue;
                    }
                    let offset =
                        (target_y as usize * raster_width as usize + target_x as usize) * 4;
                    if has_gradient {
                        // Gradient fill needs the completed ink box before
                        // it can map x to a stop, so defer these writes.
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
            // REQ-507: share the byte/entry LRU policy used by the raster and
            // SVG caches instead of maintaining a private eviction loop here.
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
