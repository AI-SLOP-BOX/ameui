use super::*;
use crate::widgets::render::text_ink_center::ink_centered_origin;

// REQ-506: route every paint run through the pure text-engine selection before
// the ad-hoc font-profile script shaping. Kept as a sibling source file so this
// renderer stays within the 800-line budget.
#[path = "../../text_engine_paint.rs"]
pub(crate) mod text_engine_paint;
#[path = "text_raster.rs"]
mod text_raster;
#[path = "text_spans.rs"]
mod text_spans;

use crate::text_style::TextPaintStyle;

use cosmic_text::{Buffer, Ellipsize, EllipsizeHeightLimit, Metrics, Scroll, Shaping, Wrap};
use std::borrow::Cow;
use vello::Scene;
use vello::kurbo::Affine;
use vello::peniko::{Color, ImageBrush};

// REQ-416 kinsoku binding lives in its own module to keep this file
// inside the 800-line budget; re-exported for the paint path below.
pub(crate) use super::kinsoku::kinsoku_bind;
// REQ-540 / REQ-414 pure text metrics live beside the renderer, re-exported so
// `render::text::tracking_px_to_em` keeps its callers in `measure.rs`.
pub(crate) use super::text_metrics::{snap_text_viewport_to_lines, tracking_px_to_em};

#[cfg(test)]
#[path = "req540_tests.rs"]
mod req540_tests;

impl WidgetRenderer {
    /// Test accessor: raster width of the cached text image whose text
    /// contains `needle`, to verify labels are ellipsized to control width.
    #[cfg(test)]
    pub(crate) fn text_raster_width_containing(&self, needle: &str) -> Option<u32> {
        self.text_images
            .keys()
            .find(|key| key.text.contains(needle))
            .map(|key| key.width)
    }

    /// Test accessor for REQ-457: copy the rasterized RGBA pixels of the cached
    /// text image whose cache signature contains `marker`. The paint style is
    /// encoded in that signature, so the same label can be looked up in its
    /// plain, gradient, and stroked forms independently.
    #[cfg(test)]
    pub(crate) fn text_raster_rgba(&self, marker: &str) -> Option<(u32, u32, Vec<u8>)> {
        let (_, image) = self
            .text_images
            .iter()
            .find(|(key, _)| key.text.contains(marker))?;
        Some((image.width, image.height, image.data.data().to_vec()))
    }

    /// Opt `draw_text` into glyph-ink centering (used by centered button labels).
    pub fn set_text_ink_centering(&mut self, enabled: bool) {
        self.center_text_ink = enabled;
    }

    /// Install the GPU decoration pass used by real frames. Pure/headless
    /// renderers keep the CPU reference path.
    pub fn set_gpu_text_decoration(
        &mut self,
        hook: Option<std::sync::Arc<crate::core::text_decoration_gpu::GpuDecorationHook>>,
    ) {
        self.gpu_text_decoration = hook;
    }

    /// Whether this renderer decorates text on the GPU.
    pub fn has_gpu_text_decoration(&self) -> bool {
        self.gpu_text_decoration.is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_text(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
    ) {
        let (x, y) = if self.center_text_ink && height > font_size * 1.2 {
            let delta = self.text_ink_center_delta(text, font_size, width, height);
            ink_centered_origin([x, y], delta, self.scale_factor).into()
        } else {
            (x, y)
        };
        let tracking_milli = crate::view::tracking_for_font_size(font_size);
        let ellipsize = Some(Ellipsize::End(EllipsizeHeightLimit::Height(
            height * self.scale_factor,
        )));
        if !self.gpu_glyph_text && self.font_profile.is_none() {
            let scale_factor = self.scale_factor;
            let snapped_x = snap_to_physical_pixel(x, scale_factor);
            let snapped_y = snap_to_physical_pixel(y, scale_factor);
            let scaled_font_size = (font_size * scale_factor).round().max(1.0);
            let physical_line_height = scaled_font_size * 1.35;
            let rgba = color.to_rgba8();
            let raster_width = (width * scale_factor).ceil().max(1.0) as u32;
            let raster_height = (height * scale_factor).ceil().max(physical_line_height) as u32;
            let wrap_key = match wrap {
                Wrap::None => 0,
                Wrap::Glyph => 1,
                Wrap::Word => 2,
                Wrap::WordOrGlyph => 3,
            };
            let signature = text_spans::build_plain_text_cache_signature(
                text,
                Some(tracking_milli),
                self.font_family.as_deref(),
                ellipsize,
            );
            let scroll = Scroll::default();
            let image_key_ref = TextImageKeyRef {
                text: &signature,
                font_size: scaled_font_size as u32,
                width: raster_width,
                height: raster_height,
                color: [rgba.r, rgba.g, rgba.b, rgba.a],
                wrap: wrap_key,
                scroll_line: scroll.line,
                scroll_vertical: scroll.vertical.to_bits(),
                scroll_horizontal: scroll.horizontal.to_bits(),
            };
            if let Some(image) = self
                .text_images
                .get(&image_key_ref as &dyn TextImageKeyLookup)
                .cloned()
            {
                self.text_image_clock = self.text_image_clock.wrapping_add(1);
                if let Some(used_at) = self
                    .text_image_recency
                    .get_mut(&image_key_ref as &dyn TextImageKeyLookup)
                {
                    *used_at = self.text_image_clock;
                } else {
                    self.text_image_recency.insert(
                        TextImageKey {
                            text: signature,
                            font_size: scaled_font_size as u32,
                            width: raster_width,
                            height: raster_height,
                            color: [rgba.r, rgba.g, rgba.b, rgba.a],
                            wrap: wrap_key,
                            scroll_line: scroll.line,
                            scroll_vertical: scroll.vertical.to_bits(),
                            scroll_horizontal: scroll.horizontal.to_bits(),
                        },
                        self.text_image_clock,
                    );
                }
                scene.draw_image(
                    &ImageBrush::new(image).with_quality(vello::peniko::ImageQuality::Medium),
                    Affine::translate((f64::from(snapped_x), f64::from(snapped_y)))
                        * Affine::scale(1.0 / f64::from(scale_factor)),
                );
                return;
            }
        }
        let spans = [TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Plain,
            role: None,
            target: None,
            letter_spacing: None,
            letter_spacing_milli: Some(tracking_milli),
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        }];
        // Ordinary labels should signal hidden overflow instead of silently
        // ending mid-word; scrollable editors use the separate non-ellipsized path.
        self.draw_styled_text_with_scroll(
            scene,
            &spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            Scroll::default(),
            None,
            Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                height * self.scale_factor,
            ))),
            None,
        );
    }

    /// Paints text like `draw_text` but honors an explicit line-height override.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_text_with_line_height(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        line_height: Option<f32>,
        wrap: Wrap,
    ) {
        let spans = [TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Plain,
            role: None,
            target: None,
            letter_spacing: None,
            letter_spacing_milli: None,
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        }];
        self.draw_styled_text_with_scroll(
            scene,
            &spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            Scroll::default(),
            None,
            Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                height * self.scale_factor,
            ))),
            line_height,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_text_with_scroll(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
        scroll: Scroll,
    ) {
        let spans = [TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Plain,
            role: None,
            target: None,
            letter_spacing: None,
            letter_spacing_milli: None,
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        }];
        self.draw_styled_text_with_scroll(
            scene, &spans, x, y, width, height, font_size, color, wrap, scroll, None, None, None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_markdown(
        &mut self,
        scene: &mut Scene,
        spans: &[TextSpan],
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        theme: &Theme,
    ) {
        self.draw_styled_text_with_scroll(
            scene,
            spans,
            x,
            y,
            width,
            height,
            font_size,
            theme.text,
            Wrap::WordOrGlyph,
            Scroll::default(),
            Some(theme),
            Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                height * self.scale_factor,
            ))),
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_styled_text_with_scroll(
        &mut self,
        scene: &mut Scene,
        spans: &[TextSpan],
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
        scroll: Scroll,
        theme: Option<&Theme>,
        ellipsize: Option<Ellipsize>,
        line_height: Option<f32>,
    ) {
        self.draw_styled_text_with_scroll_and_paint(
            scene,
            spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            scroll,
            theme,
            ellipsize,
            line_height,
            None,
        );
    }

    /// REQ-457 entry point: paint a plain label with gradient/stroke/shadow
    /// decorations applied per glyph pixel. Kept separate from the ordinary
    /// label path so all existing callers keep their byte-for-byte raster and
    /// cache behavior when no style is requested. Decorated `TextSized` views
    /// reach this path through `text_leaf::paint_text_or_progress`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_text_with_paint(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
        paint: &TextPaintStyle,
    ) {
        let spans = [TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Plain,
            role: None,
            target: None,
            letter_spacing: None,
            letter_spacing_milli: None,
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        }];
        self.draw_styled_text_with_scroll_and_paint(
            scene,
            &spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            Scroll::default(),
            None,
            Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                height * self.scale_factor,
            ))),
            None,
            Some(paint),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_styled_text_with_scroll_and_paint(
        &mut self,
        scene: &mut Scene,
        spans: &[TextSpan],
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
        scroll: Scroll,
        theme: Option<&Theme>,
        ellipsize: Option<Ellipsize>,
        line_height: Option<f32>,
        paint: Option<&TextPaintStyle>,
    ) {
        // REQ-506: every paint run first passes through `text_engine` — its
        // mixed_layout supplies script-aware runs and `select` resolves the one
        // backend. Mixed Japanese+Latin / RTL runs arrive pre-split at the
        // engine's byte boundaries; pure LTR-Latin is cloned unchanged.
        let script_spans = text_engine_paint::script_aware_spans(spans);
        let spans = script_spans.as_ref();
        let profiled_spans = self
            .font_profile
            .as_ref()
            .map(|profile| font_profile_spans(spans, profile));
        let spans = profiled_spans.as_deref().unwrap_or(spans);
        let signature = text_spans::build_text_cache_signature(
            spans,
            self.font_family.as_deref(),
            theme,
            ellipsize,
            paint,
        );
        let scale_factor = self.scale_factor;
        // Text is rasterized into a physical-pixel image before being placed
        // in the vector scene. Keep its origin on the same physical pixel
        // grid so fractional logical layout changes do not make glyph edges
        // pulse between adjacent coverage patterns while scrolling.
        let x = snap_to_physical_pixel(x, scale_factor);
        let y = snap_to_physical_pixel(y, scale_factor);
        let scaled_font_size = (font_size * scale_factor).round().max(1.0);
        let physical_line_height = line_height.map_or(scaled_font_size * 1.35, |logical| {
            (logical * scale_factor).max(1.0)
        });
        let rgba = color.to_rgba8();
        let raster_width = (width * scale_factor).ceil().max(1.0) as u32;
        let raster_height = (height * scale_factor).ceil().max(physical_line_height) as u32;
        let wrap_key = match wrap {
            Wrap::None => 0,
            Wrap::Glyph => 1,
            Wrap::Word => 2,
            Wrap::WordOrGlyph => 3,
        };
        let allow_cpu_image_cache = !self.gpu_glyph_text
            || paint.is_some_and(|paint| paint.is_active())
            || spans.iter().any(|s| {
                matches!(
                    s.style,
                    TextSpanStyle::Underline
                        | TextSpanStyle::EmphasisUnderline
                        | TextSpanStyle::Link
                )
            });
        if allow_cpu_image_cache {
            let image_key_ref = TextImageKeyRef {
                text: &signature,
                font_size: scaled_font_size as u32,
                width: raster_width,
                height: raster_height,
                color: [rgba.r, rgba.g, rgba.b, rgba.a],
                wrap: wrap_key,
                scroll_line: scroll.line,
                scroll_vertical: scroll.vertical.to_bits(),
                scroll_horizontal: scroll.horizontal.to_bits(),
            };
            if let Some(image) = self
                .text_images
                .get(&image_key_ref as &dyn TextImageKeyLookup)
                .cloned()
            {
                self.text_image_clock = self.text_image_clock.wrapping_add(1);
                if let Some(used_at) = self
                    .text_image_recency
                    .get_mut(&image_key_ref as &dyn TextImageKeyLookup)
                {
                    *used_at = self.text_image_clock;
                } else {
                    self.text_image_recency.insert(
                        TextImageKey {
                            text: signature,
                            font_size: scaled_font_size as u32,
                            width: raster_width,
                            height: raster_height,
                            color: [rgba.r, rgba.g, rgba.b, rgba.a],
                            wrap: wrap_key,
                            scroll_line: scroll.line,
                            scroll_vertical: scroll.vertical.to_bits(),
                            scroll_horizontal: scroll.horizontal.to_bits(),
                        },
                        self.text_image_clock,
                    );
                }
                scene.draw_image(
                    &ImageBrush::new(image).with_quality(vello::peniko::ImageQuality::Medium),
                    Affine::translate((f64::from(x), f64::from(y)))
                        * Affine::scale(1.0 / f64::from(scale_factor)),
                );
                return;
            }
        }
        let image_key = TextImageKey {
            text: signature.clone(),
            font_size: scaled_font_size as u32,
            width: raster_width,
            height: raster_height,
            color: [rgba.r, rgba.g, rgba.b, rgba.a],
            wrap: wrap_key,
            scroll_line: scroll.line,
            scroll_vertical: scroll.vertical.to_bits(),
            scroll_horizontal: scroll.horizontal.to_bits(),
        };
        let wrap_tag: u32 = match wrap {
            Wrap::None => 1,
            Wrap::Word => 2,
            Wrap::Glyph => 3,
            Wrap::WordOrGlyph => 4,
        };
        let key = (signature, ((scaled_font_size as u32) << 4) | wrap_tag);
        self.touch_text_buffer(&key);
        let font_family = self.font_family.clone();
        let gpu_decoration = self.gpu_text_decoration.clone();
        let Self {
            font_system,
            swash_cache,
            text_buffers,
            gpu_glyph_cache,
            gpu_glyph_text,
            ..
        } = self;
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(
                font_system,
                Metrics::new(scaled_font_size, physical_line_height),
            );
            let default_attrs = ui_font_attrs_with(font_family.as_deref());
            // REQ-416: for wrapped text, glue prohibited Japanese line-start
            // characters to their predecessor so UAX #14 cannot break before
            // them. The joiner is zero-width and invisible.
            let apply_kinsoku = !matches!(wrap, Wrap::None);
            let bound: Vec<Cow<'_, str>> = spans
                .iter()
                .map(|span| {
                    if apply_kinsoku {
                        kinsoku_bind(&span.text)
                    } else {
                        Cow::Borrowed(span.text.as_str())
                    }
                })
                .collect();
            let rich_spans = spans
                .iter()
                .zip(bound.iter())
                .map(|(span, text)| {
                    (
                        text.as_ref(),
                        text_spans::attrs_for_span(
                            span,
                            font_family.as_deref(),
                            theme,
                            scale_factor,
                            scaled_font_size,
                        ),
                    )
                })
                .collect::<Vec<_>>();
            buffer.set_rich_text(rich_spans, &default_attrs, Shaping::Advanced, None);
            buffer
        });
        buffer.set_size(
            Some((width * scale_factor).max(1.0)),
            Some((height * scale_factor).max(scaled_font_size)),
        );
        buffer.set_wrap(wrap);
        buffer.set_ellipsize(ellipsize.unwrap_or(Ellipsize::None));
        buffer.set_scroll(scroll);
        let decoration_active = paint.is_some_and(|p| p.is_active());
        let has_line_style = spans.iter().any(|s| {
            matches!(
                s.style,
                TextSpanStyle::Underline | TextSpanStyle::EmphasisUnderline | TextSpanStyle::Link
            )
        });
        if *gpu_glyph_text
            && !decoration_active
            && !has_line_style
            && gpu_glyph::paint(
                scene,
                font_system,
                swash_cache,
                gpu_glyph_cache,
                buffer,
                x,
                y,
                width,
                height,
                color,
                scale_factor,
            )
        {
            return;
        }
        let Some(image) = text_raster::rasterize_buffer_pixels(
            font_system,
            swash_cache,
            buffer,
            raster_width,
            raster_height,
            [rgba.r, rgba.g, rgba.b, rgba.a],
            font_size,
            scale_factor,
            paint,
            gpu_decoration.as_deref(),
        ) else {
            return;
        };
        self.cache_and_draw_text_image(scene, image_key, image, x, y, scale_factor);
    }
}

pub(crate) fn snap_to_physical_pixel(logical: f32, scale_factor: f32) -> f32 {
    if logical.is_finite() && scale_factor.is_finite() && scale_factor > 0.0 {
        (logical * scale_factor).round() / scale_factor
    } else {
        logical
    }
}
