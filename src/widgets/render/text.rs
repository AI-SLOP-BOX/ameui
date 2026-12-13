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

use std::borrow::Cow;
use vello::Scene;
use vello::kurbo::Affine;
use vello::peniko::{Color, ImageBrush};

// REQ-416 kinsoku binding lives in its own module to keep this file
// inside the 800-line budget; re-exported for the paint path below.
pub(crate) use super::kinsoku::kinsoku_bind;
// REQ-540 / REQ-414 pure text metrics live beside the renderer, re-exported so
// `render::text::tracking_px_to_em` keeps its callers in `measure.rs`.
pub(crate) use super::text_metrics::snap_text_viewport_to_lines;
#[cfg(test)]
pub(crate) use super::text_metrics::tracking_px_to_em;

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
        let box_w = (width * scale_factor).max(1.0);
        let box_h = (height * scale_factor).max(scaled_font_size);
        let font_family = self.font_family.clone();
        let gpu_decoration = self.gpu_text_decoration.clone();
        let default_rgba = [rgba.r, rgba.g, rgba.b, rgba.a];
        let decoration_active = paint.is_some_and(|p| p.is_active());
        let has_line_style = spans.iter().any(|s| {
            matches!(
                s.style,
                TextSpanStyle::Underline | TextSpanStyle::EmphasisUnderline | TextSpanStyle::Link
            )
        });
        let content_hash = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            signature.hash(&mut hasher);
            default_rgba.hash(&mut hasher);
            font_family.hash(&mut hasher);
            match ellipsize {
                None => 0u8.hash(&mut hasher),
                Some(Ellipsize::None) => 1u8.hash(&mut hasher),
                Some(Ellipsize::End(EllipsizeHeightLimit::Lines(n))) => {
                    2u8.hash(&mut hasher);
                    n.hash(&mut hasher);
                }
                Some(Ellipsize::End(EllipsizeHeightLimit::Height(h))) => {
                    3u8.hash(&mut hasher);
                    h.to_bits().hash(&mut hasher);
                }
            }
            hasher.finish()
        };
        let width_bits = box_w.to_bits();
        let size_bits = scaled_font_size.to_bits();
        if let Some(rid) = self.current_paint_retained_node {
            let cache_hit = self
                .retained_tree
                .cached_text_layout(rid)
                .is_some_and(|cached| {
                    cached.content_hash == content_hash
                        && cached.available_width_bits == width_bits
                        && cached.scaled_size_bits == size_bits
                        && cached.wrap_tag == wrap_tag as u8
                });
            if !cache_hit {
                let entry = build_parley_entry(
                    &mut self.parley_font_cx,
                    &mut self.parley_layout_cx,
                    spans,
                    font_family.as_deref(),
                    theme,
                    default_rgba,
                    scale_factor,
                    scaled_font_size,
                    physical_line_height,
                    box_w,
                    wrap,
                    ellipsize,
                );
                self.retained_tree.store_text_layout(
                    rid,
                    crate::retained_tree::CachedTextLayout {
                        content_hash,
                        available_width_bits: width_bits,
                        scaled_size_bits: size_bits,
                        wrap_tag: wrap_tag as u8,
                        max_lines: entry.max_lines,
                        layout: entry.layout,
                    },
                );
            }
            if let Some(cached) = self.retained_tree.cached_text_layout(rid) {
                if self.gpu_glyph_text
                    && !decoration_active
                    && !has_line_style
                    && gpu_glyph::paint(
                        scene,
                        &mut self.scale_cx,
                        &mut self.gpu_glyph_cache,
                        &cached.layout,
                        cached.max_lines,
                        scroll.horizontal,
                        scroll.vertical,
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
                let Some(image) = text_raster::rasterize_layout_pixels(
                    &mut self.scale_cx,
                    &cached.layout,
                    cached.max_lines,
                    scroll.horizontal,
                    scroll.vertical,
                    raster_width,
                    raster_height,
                    font_size,
                    scale_factor,
                    paint,
                    gpu_decoration.as_deref(),
                ) else {
                    return;
                };
                let _ = box_h;
                self.cache_and_draw_text_image(scene, image_key, image, x, y, scale_factor);
                return;
            }
        }
        let key = (
            format!("{signature}|w:{raster_width}|h:{raster_height}"),
            ((scaled_font_size as u32) << 4) | wrap_tag,
        );
        self.touch_text_buffer(&key);
        let Self {
            scale_cx,
            parley_font_cx,
            parley_layout_cx,
            text_buffers,
            gpu_glyph_cache,
            gpu_glyph_text,
            ..
        } = self;
        let entry = text_buffers.entry(key).or_insert_with(|| {
            build_parley_entry(
                parley_font_cx,
                parley_layout_cx,
                spans,
                font_family.as_deref(),
                theme,
                default_rgba,
                scale_factor,
                scaled_font_size,
                physical_line_height,
                box_w,
                wrap,
                ellipsize,
            )
        });
        if *gpu_glyph_text
            && !decoration_active
            && !has_line_style
            && gpu_glyph::paint(
                scene,
                scale_cx,
                gpu_glyph_cache,
                &entry.layout,
                entry.max_lines,
                scroll.horizontal,
                scroll.vertical,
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
        let Some(image) = text_raster::rasterize_layout_pixels(
            scale_cx,
            &entry.layout,
            entry.max_lines,
            scroll.horizontal,
            scroll.vertical,
            raster_width,
            raster_height,
            font_size,
            scale_factor,
            paint,
            gpu_decoration.as_deref(),
        ) else {
            return;
        };
        let _ = box_h;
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

#[allow(clippy::too_many_arguments)]
fn build_parley_layout_from_spans(
    font_cx: &mut parley::FontContext,
    layout_cx: &mut parley::LayoutContext<[u8; 4]>,
    spans: &[TextSpan],
    bound: &[Cow<'_, str>],
    font_family: Option<&str>,
    theme: Option<&Theme>,
    default_rgba: [u8; 4],
    scale_factor: f32,
    scaled_font_size: f32,
    physical_line_height: f32,
    max_width: f32,
    wrap: Wrap,
    suffix: Option<&str>,
) -> parley::Layout<[u8; 4]> {
    let mut full_text = String::new();
    for text in bound {
        full_text.push_str(text);
    }
    if let Some(suf) = suffix {
        full_text.push_str(suf);
    }
    let mut builder = layout_cx.ranged_builder(font_cx, &full_text, 1.0, true);
    builder.push_default(parley::style::FontFamily::named(
        font_family.unwrap_or(DEFAULT_UI_FONT_FAMILY),
    ));
    builder.push_default(parley::style::StyleProperty::FontSize(scaled_font_size));
    builder.push_default(parley::style::StyleProperty::LineHeight(
        parley::style::LineHeight::Absolute(physical_line_height),
    ));
    builder.push_default(parley::style::StyleProperty::Brush(default_rgba));
    match wrap {
        Wrap::None => {}
        Wrap::Word => {
            builder.push_default(parley::style::StyleProperty::OverflowWrap(
                parley::style::OverflowWrap::Normal,
            ));
        }
        Wrap::Glyph => {
            builder.push_default(parley::style::StyleProperty::WordBreak(
                parley::style::WordBreak::BreakAll,
            ));
        }
        Wrap::WordOrGlyph => {
            builder.push_default(parley::style::StyleProperty::OverflowWrap(
                parley::style::OverflowWrap::BreakWord,
            ));
        }
    }
    let mut cursor = 0usize;
    for (idx, (span, text)) in spans.iter().zip(bound.iter()).enumerate() {
        let mut len = text.len();
        if idx + 1 == spans.len()
            && let Some(suf) = suffix
        {
            len += suf.len();
        }
        if len > 0 {
            text_spans::push_span_styles(
                &mut builder,
                cursor..cursor + len,
                span,
                font_family,
                theme,
                default_rgba,
                scale_factor,
                scaled_font_size,
                physical_line_height,
            );
            cursor += len;
        }
    }
    let mut layout = builder.build(&full_text);
    let max_advance = match wrap {
        Wrap::None => None,
        _ => Some(max_width.max(1.0)),
    };
    layout.break_all_lines(max_advance);
    layout
}

#[allow(clippy::too_many_arguments)]
fn build_parley_entry(
    font_cx: &mut parley::FontContext,
    layout_cx: &mut parley::LayoutContext<[u8; 4]>,
    spans: &[TextSpan],
    font_family: Option<&str>,
    theme: Option<&Theme>,
    default_rgba: [u8; 4],
    scale_factor: f32,
    scaled_font_size: f32,
    physical_line_height: f32,
    max_width: f32,
    wrap: Wrap,
    ellipsize: Option<Ellipsize>,
) -> ParleyTextCacheEntry {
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
    let full_text_len: usize = bound.iter().map(|s| s.len()).sum();
    let layout = build_parley_layout_from_spans(
        font_cx,
        layout_cx,
        spans,
        &bound,
        font_family,
        theme,
        default_rgba,
        scale_factor,
        scaled_font_size,
        physical_line_height,
        max_width,
        wrap,
        None,
    );
    let Some(Ellipsize::End(limit)) = ellipsize else {
        return ParleyTextCacheEntry {
            layout,
            max_lines: None,
        };
    };
    let visible_lines = match limit {
        EllipsizeHeightLimit::Lines(n) => n.max(1),
        EllipsizeHeightLimit::Height(max_h) => {
            let count = layout
                .lines()
                .take_while(|line| line.metrics().block_max_coord <= max_h + 0.5)
                .count();
            count.max(1)
        }
    };
    let overflows = layout.len() > visible_lines
        || layout
            .get(visible_lines - 1)
            .is_some_and(|line| line.metrics().advance > max_width + 0.5);
    if !overflows || full_text_len == 0 {
        return ParleyTextCacheEntry {
            layout,
            max_lines: Some(visible_lines),
        };
    }

    let limit_end = layout
        .get(visible_lines - 1)
        .map_or(full_text_len, |line| line.text_range().end)
        .min(full_text_len);
    let mut full_text = String::with_capacity(full_text_len);
    for b in &bound { full_text.push_str(b); }
    let boundaries: Vec<usize> = full_text[..limit_end]
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(limit_end))
        .collect();
    let slice_spans = |byte_end: usize| -> (Vec<TextSpan>, Vec<Cow<'_, str>>) {
        let mut out_spans = Vec::new();
        let mut out_bound = Vec::new();
        let mut rem = byte_end;
        for (span, text) in spans.iter().zip(bound.iter()) {
            if rem == 0 {
                break;
            }
            if text.len() <= rem {
                out_spans.push(span.clone());
                out_bound.push(Cow::Borrowed(text.as_ref()));
                rem -= text.len();
            } else {
                let mut cut = rem;
                while cut > 0 && !text.is_char_boundary(cut) {
                    cut -= 1;
                }
                out_spans.push(span.clone());
                out_bound.push(Cow::Borrowed(&text.as_ref()[..cut]));
                rem = 0;
            }
        }
        if out_spans.is_empty()
            && let Some(first) = spans.first()
        {
            out_spans.push(first.clone());
            out_bound.push(Cow::Borrowed(""));
        }
        (out_spans, out_bound)
    };
    let mut fits = |byte_end: usize| -> bool {
        let (sub_spans, sub_bound) = slice_spans(byte_end);
        let candidate_layout = build_parley_layout_from_spans(
            font_cx,
            layout_cx,
            &sub_spans,
            &sub_bound,
            font_family,
            theme,
            default_rgba,
            scale_factor,
            scaled_font_size,
            physical_line_height,
            max_width,
            wrap,
            Some("…"),
        );
        candidate_layout.len() <= visible_lines
            && candidate_layout
                .lines()
                .all(|line| line.metrics().advance <= max_width + 0.5)
    };
    let mut lo = 0usize;
    let mut hi = boundaries.len().saturating_sub(1);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(boundaries[mid]) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let (sub_spans, sub_bound) = slice_spans(boundaries[lo]);
    let final_layout = build_parley_layout_from_spans(
        font_cx,
        layout_cx,
        &sub_spans,
        &sub_bound,
        font_family,
        theme,
        default_rgba,
        scale_factor,
        scaled_font_size,
        physical_line_height,
        max_width,
        wrap,
        Some("…"),
    );
    ParleyTextCacheEntry {
        layout: final_layout,
        max_lines: Some(visible_lines),
    }
}
