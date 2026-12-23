use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    sync::Arc,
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
    font_cx: parley::FontContext,
    layout_cx: parley::LayoutContext<[u8; 4]>,
    scale_cx: swash::scale::ScaleContext,
    cache: HashMap<LabelCacheKey, Option<LabelRaster>>,
    order: VecDeque<LabelCacheKey>,
    #[cfg(test)]
    cache_hits: usize,
}

impl TextRasterizer {
    fn new() -> Self {
        let mut font_cx = parley::FontContext::default();
        // Guarantees glyph coverage even on hosts with no usable font database.
        font_cx
            .collection
            .register_fonts(FALLBACK_FONT.to_vec().into(), None);
        Self {
            font_cx,
            layout_cx: parley::LayoutContext::new(),
            scale_cx: swash::scale::ScaleContext::new(),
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
                font_cx,
                layout_cx,
                scale_cx,
                ..
            } = &mut *rasterizer;
            if u64::from(width).saturating_mul(u64::from(height)) > 16 * 1024 * 1024 {
                return None;
            }
            let mut builder = layout_cx.ranged_builder(font_cx, &text, 1.0, true);
            builder.push_default(parley::style::FontFamily::named(LABEL_FONT));
            builder.push_default(parley::style::StyleProperty::FontSize(size));
            builder.push_default(parley::style::StyleProperty::LineHeight(
                parley::style::LineHeight::Absolute(line_height),
            ));
            builder.push_default(parley::style::StyleProperty::Brush([
                rgba.r, rgba.g, rgba.b, rgba.a,
            ]));
            let mut layout = builder.build(&text);
            layout.break_all_lines(None);
            let pixels = crate::parley_raster::rasterize_layout_rgba(
                &layout, scale_cx, width, height, 0.0, 0.0, None,
            )?;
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
