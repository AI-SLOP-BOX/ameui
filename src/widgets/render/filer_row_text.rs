use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap,
};
use vello::{
    Scene,
    kurbo::Affine,
    peniko::{Blob, Color, ImageAlphaType, ImageBrush, ImageData, ImageFormat, ImageQuality},
};

use super::{MAX_LABEL_CHARS, cap_text};

const MIN_FONT_SIZE: f32 = 6.0;
const MAX_FONT_SIZE: f32 = 48.0;
/// Deterministic monospaced face for ink in the pin and tabular metadata.
const LABEL_FONT: &str = "Fira Mono";
const FALLBACK_FONT: &[u8] = include_bytes!("../../../tests/fixtures/fonts/FiraMono-Medium.ttf");
const LABEL_CACHE_LIMIT: usize = 256;

#[derive(Clone, PartialEq, Eq, Hash)]
struct LabelCacheKey {
    text: String,
    size_bits: u32,
    rgba: [u8; 4],
    max_width_bits: u32,
}

struct TextRasterizer {
    font_system: FontSystem,
    swash_cache: SwashCache,
    cache: HashMap<LabelCacheKey, Option<LabelRaster>>,
    order: VecDeque<LabelCacheKey>,
    #[cfg(test)]
    cache_hits: usize,
}

impl TextRasterizer {
    fn new() -> Self {
        let mut font_system = FontSystem::new();
        // Guarantees glyph coverage even on hosts with no usable font database.
        font_system.db_mut().load_font_data(FALLBACK_FONT.to_vec());
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            cache: HashMap::new(),
            order: VecDeque::new(),
            #[cfg(test)]
            cache_hits: 0,
        }
    }
}

thread_local! {
    static TEXT_RASTERIZER: RefCell<TextRasterizer> = RefCell::new(TextRasterizer::new());
}

/// A rasterized single-line label, already wrapped as a Vello image.
#[derive(Clone)]
pub(super) struct LabelRaster {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) image: ImageData,
}

/// Rasterize `text` into a small RGBA image, hitting a bounded thread-local
/// cache so scrolling file lists do not re-shape unchanged labels every frame.
pub(super) fn rasterize_label(
    text: &str,
    font_size: f32,
    color: Color,
    max_width: f32,
) -> Option<LabelRaster> {
    let text = cap_text(text, MAX_LABEL_CHARS);
    if text.is_empty() {
        return None;
    }
    let size = if font_size.is_finite() {
        font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
    } else {
        15.0
    };
    let max_width = if max_width.is_finite() {
        max_width.clamp(8.0, 2048.0)
    } else {
        256.0
    };
    let rgba = color.to_rgba8();
    let cache_key = LabelCacheKey {
        text: text.clone(),
        size_bits: size.to_bits(),
        rgba: [rgba.r, rgba.g, rgba.b, rgba.a],
        max_width_bits: max_width.to_bits(),
    };

    TEXT_RASTERIZER.with(|cell| {
        let mut rasterizer = cell.borrow_mut();
        if let Some(cached) = rasterizer.cache.get(&cache_key).cloned() {
            #[cfg(test)]
            {
                rasterizer.cache_hits += 1;
            }
            return cached;
        }

        // The face is monospaced, so 0.64em/char is a safe upper bound on advance.
        let estimate = text.chars().count() as f32 * size * 0.64 + 6.0;
        let width = estimate.max(8.0).min(max_width).ceil() as u32;
        let line_height = size * 1.45;
        let height = (line_height + 4.0).ceil().max(8.0) as u32;

        let result = {
            let TextRasterizer {
                font_system,
                swash_cache,
                ..
            } = &mut *rasterizer;
            let mut buffer = Buffer::new(font_system, Metrics::new(size, line_height));
            buffer.set_size(Some(width as f32), Some(height as f32));
            buffer.set_wrap(Wrap::None);
            let face = Attrs::new().family(Family::Name(LABEL_FONT));
            buffer.set_rich_text(
                [(text.as_str(), face)],
                &Attrs::new(),
                Shaping::Advanced,
                None,
            );

            if u64::from(width).saturating_mul(u64::from(height)) > 16 * 1024 * 1024 {
                return None;
            }
            let byte_len = (width as usize)
                .checked_mul(height as usize)
                .and_then(|p| p.checked_mul(4))?;
            let mut pixels = vec![0u8; byte_len];
            buffer.draw(
                font_system,
                swash_cache,
                TextColor::rgba(rgba.r, rgba.g, rgba.b, rgba.a),
                |pixel_x, pixel_y, glyph_width, glyph_height, pixel_color| {
                    let [r, g, b, a] = pixel_color.as_rgba();
                    for dy in 0..glyph_height {
                        for dx in 0..glyph_width {
                            let target_x = pixel_x + dx as i32;
                            let target_y = pixel_y + dy as i32;
                            if target_x < 0
                                || target_y < 0
                                || target_x >= width as i32
                                || target_y >= height as i32
                            {
                                continue;
                            }
                            let offset =
                                (target_y as usize * width as usize + target_x as usize) * 4;
                            if a >= pixels[offset + 3] {
                                pixels[offset..offset + 4].copy_from_slice(&[r, g, b, a]);
                            }
                        }
                    }
                },
            );
            if pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
                None
            } else {
                Some(LabelRaster {
                    width: width as f32,
                    height: height as f32,
                    image: ImageData {
                        data: Blob::new(Arc::new(pixels.into_boxed_slice())),
                        format: ImageFormat::Rgba8,
                        alpha_type: ImageAlphaType::Alpha,
                        width,
                        height,
                    },
                })
            }
        };

        if rasterizer.order.len() >= LABEL_CACHE_LIMIT
            && let Some(oldest) = rasterizer.order.pop_front()
        {
            rasterizer.cache.remove(&oldest);
        }
        rasterizer.order.push_back(cache_key.clone());
        rasterizer.cache.insert(cache_key, result.clone());
        result
    })
}

/// Place a raster with its top-left corner at `(x, y)`.
pub(super) fn draw_label(scene: &mut Scene, raster: LabelRaster, x: f64, y: f64) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    scene.draw_image(
        &ImageBrush::new(raster.image).with_quality(ImageQuality::Medium),
        Affine::translate((x, y)),
    );
}

/// Place a raster with its right edge at `right` (metadata columns).
pub(super) fn draw_label_right(scene: &mut Scene, raster: LabelRaster, right: f64, y: f64) {
    let x = right - f64::from(raster.width);
    draw_label(scene, raster, x, y);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_label_rasterization_hits_bounded_cache() {
        let before = TEXT_RASTERIZER.with(|cell| cell.borrow().cache_hits);
        let first = rasterize_label("cache_probe_file.rs", 14.0, Color::WHITE, 200.0);
        let second = rasterize_label("cache_probe_file.rs", 14.0, Color::WHITE, 200.0);
        let after = TEXT_RASTERIZER.with(|cell| cell.borrow().cache_hits);
        assert!(first.is_some() && second.is_some());
        assert!(after > before, "second rasterize_label call must hit cache");
    }
}
