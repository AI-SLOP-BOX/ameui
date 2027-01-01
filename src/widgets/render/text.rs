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
#[path = "text_draw_tests.rs"]
mod text_draw_tests;

pub(crate) struct TextDrawRequest<'a> {
    pub scene: &'a mut Scene,
    pub text: &'a str,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
    pub color: Color,
    pub wrap: Wrap,
    pub line_height: Option<f32>,
    pub paint: Option<&'a TextPaintStyle>,
}

pub(crate) struct StyledTextDrawRequest<'a> {
    pub scene: &'a mut Scene,
    pub spans: &'a [TextSpan],
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
    pub color: Color,
    pub wrap: Wrap,
    pub scroll: Scroll,
    pub theme: Option<&'a Theme>,
    pub ellipsize: Option<Ellipsize>,
    pub line_height: Option<f32>,
    pub paint: Option<&'a TextPaintStyle>,
}

pub(crate) struct MarkdownDrawRequest<'a> {
    pub scene: &'a mut Scene,
    pub spans: &'a [TextSpan],
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
    pub theme: &'a Theme,
}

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
            let physical_line_height = scaled_font_size
                * crate::widgets::optical_typography::optical_line_height_multiplier(
                    crate::widgets::optical_typography::TextScriptProfile::Latin,
                );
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
                Some(i32::from(tracking_milli)),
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
            letter_spacing_milli: Some(i32::from(tracking_milli)),
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        }];
        // Ordinary labels should signal hidden overflow instead of silently
        // ending mid-word; scrollable editors use the separate non-ellipsized path.
        self.draw_styled_text_with_scroll(StyledTextDrawRequest {
            scene,
            spans: &spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            scroll: Scroll::default(),
            theme: None,
            ellipsize: Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                height * self.scale_factor,
            ))),
            line_height: None,
            paint: None,
        });
    }

    /// Paints text like `draw_text` but honors an explicit line-height override.
    pub(crate) fn draw_text_with_line_height(&mut self, req: TextDrawRequest<'_>) {
        let spans = [TextSpan {
            text: req.text.to_owned(),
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
        self.draw_styled_text_with_scroll(StyledTextDrawRequest {
            scene: req.scene,
            spans: &spans,
            x: req.x,
            y: req.y,
            width: req.width,
            height: req.height,
            font_size: req.font_size,
            color: req.color,
            wrap: req.wrap,
            scroll: Scroll::default(),
            theme: None,
            ellipsize: Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                req.height * self.scale_factor,
            ))),
            line_height: req.line_height,
            paint: None,
        });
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
        self.draw_styled_text_with_scroll(StyledTextDrawRequest {
            scene,
            spans: &spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            scroll,
            theme: None,
            ellipsize: None,
            line_height: None,
            paint: None,
        });
    }

    pub(crate) fn draw_markdown(&mut self, req: MarkdownDrawRequest<'_>) {
        self.draw_styled_text_with_scroll(StyledTextDrawRequest {
            scene: req.scene,
            spans: req.spans,
            x: req.x,
            y: req.y,
            width: req.width,
            height: req.height,
            font_size: req.font_size,
            color: req.theme.text,
            wrap: Wrap::WordOrGlyph,
            scroll: Scroll::default(),
            theme: Some(req.theme),
            ellipsize: Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                req.height * self.scale_factor,
            ))),
            line_height: None,
            paint: None,
        });
    }

    pub(crate) fn draw_styled_text_with_scroll(&mut self, req: StyledTextDrawRequest<'_>) {
        self.draw_styled_text_with_scroll_and_paint(req);
    }

    /// REQ-457 entry point: paint a plain label with gradient/stroke/shadow
    /// decorations applied per glyph pixel. Kept separate from the ordinary
    /// label path so all existing callers keep their byte-for-byte raster and
    /// cache behavior when no style is requested. Decorated `TextSized` views
    /// reach this path through `text_leaf::paint_text_or_progress`.
    pub(crate) fn draw_text_with_paint(&mut self, req: TextDrawRequest<'_>) {
        let spans = [TextSpan {
            text: req.text.to_owned(),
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
        self.draw_styled_text_with_scroll_and_paint(StyledTextDrawRequest {
            scene: req.scene,
            spans: &spans,
            x: req.x,
            y: req.y,
            width: req.width,
            height: req.height,
            font_size: req.font_size,
            color: req.color,
            wrap: req.wrap,
            scroll: Scroll::default(),
            theme: None,
            ellipsize: Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                req.height * self.scale_factor,
            ))),
            line_height: req.line_height,
            paint: req.paint,
        });
    }

    fn draw_styled_text_with_scroll_and_paint(&mut self, req: StyledTextDrawRequest<'_>) {
        let StyledTextDrawRequest {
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
            paint,
        } = req;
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
        let mut signature = text_spans::build_text_cache_signature(
            spans,
            self.font_family.as_deref(),
            theme,
            ellipsize,
            paint,
        );
        if let Some(line_height) = line_height {
            use std::fmt::Write as _;
            let _ = write!(signature, "|lh:{}", line_height.to_bits());
        }
        let scale_factor = self.scale_factor;
        // Text is rasterized into a physical-pixel image before being placed
        // in the vector scene. Keep its origin on the same physical pixel
        // grid so fractional logical layout changes do not make glyph edges
        // pulse between adjacent coverage patterns while scrolling.
        let x = snap_to_physical_pixel(x, scale_factor);
        let y = snap_to_physical_pixel(y, scale_factor);
        let scaled_font_size = (font_size * scale_factor).round().max(1.0);
        let default_line_height = scaled_font_size
            * crate::widgets::optical_typography::optical_line_height_multiplier(
                crate::widgets::optical_typography::TextScriptProfile::Latin,
            );
        let physical_line_height = line_height.map_or(default_line_height, |logical| {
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
                let spec = text_layout::ParleyLayoutSpec {
                    font_family: font_family.as_deref(),
                    theme,
                    default_rgba,
                    scale_factor,
                    scaled_font_size,
                    physical_line_height,
                    max_width: box_w,
                    wrap,
                };
                let entry = build_parley_entry(
                    &mut self.parley_font_cx,
                    &mut self.parley_layout_cx,
                    spans,
                    &spec,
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
                let effective_scroll_x = if matches!(wrap, Wrap::None) && cached.layout.is_rtl() {
                    scroll.horizontal - (box_w - cached.layout.width())
                } else {
                    scroll.horizontal
                };
                if self.gpu_glyph_text
                    && !decoration_active
                    && !has_line_style
                    && gpu_glyph::paint(gpu_glyph::GpuGlyphPaintArgs {
                        scene,
                        scale_cx: &mut self.scale_cx,
                        cache: &mut self.gpu_glyph_cache,
                        layout: &cached.layout,
                        max_lines: cached.max_lines,
                        scroll_x: effective_scroll_x,
                        scroll_y: scroll.vertical,
                        x,
                        y,
                        width,
                        height,
                        _color: color,
                        scale_factor,
                    })
                {
                    return;
                }
                let Some(image) = text_raster::rasterize_layout_pixels(
                    &mut self.scale_cx,
                    &text_raster::LayoutRasterRequest {
                        layout: &cached.layout,
                        max_lines: cached.max_lines,
                        scroll_x: effective_scroll_x,
                        scroll_y: scroll.vertical,
                        raster_width,
                        raster_height,
                        font_size,
                        scale_factor,
                        paint,
                        gpu_decoration: gpu_decoration.as_deref(),
                    },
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
            let spec = text_layout::ParleyLayoutSpec {
                font_family: font_family.as_deref(),
                theme,
                default_rgba,
                scale_factor,
                scaled_font_size,
                physical_line_height,
                max_width: box_w,
                wrap,
            };
            build_parley_entry(parley_font_cx, parley_layout_cx, spans, &spec, ellipsize)
        });
        let effective_scroll_x = if matches!(wrap, Wrap::None) && entry.layout.is_rtl() {
            scroll.horizontal - (box_w - entry.layout.width())
        } else {
            scroll.horizontal
        };
        if *gpu_glyph_text
            && !decoration_active
            && !has_line_style
            && gpu_glyph::paint(gpu_glyph::GpuGlyphPaintArgs {
                scene,
                scale_cx,
                cache: gpu_glyph_cache,
                layout: &entry.layout,
                max_lines: entry.max_lines,
                scroll_x: effective_scroll_x,
                scroll_y: scroll.vertical,
                x,
                y,
                width,
                height,
                _color: color,
                scale_factor,
            })
        {
            return;
        }
        let Some(image) = text_raster::rasterize_layout_pixels(
            scale_cx,
            &text_raster::LayoutRasterRequest {
                layout: &entry.layout,
                max_lines: entry.max_lines,
                scroll_x: effective_scroll_x,
                scroll_y: scroll.vertical,
                raster_width,
                raster_height,
                font_size,
                scale_factor,
                paint,
                gpu_decoration: gpu_decoration.as_deref(),
            },
        ) else {
            return;
        };
        let _ = box_h;
        self.cache_and_draw_text_image(scene, image_key, image, x, y, scale_factor);
    }
}

#[path = "text_layout.rs"]
mod text_layout;
use text_layout::build_parley_entry;
pub(crate) use text_layout::snap_to_physical_pixel;

#[cfg(test)]
mod line_height_cache_tests {
    use super::*;

    #[test]
    fn changing_line_height_splits_text_layout_and_image_cache_keys() {
        let mut renderer = WidgetRenderer::new();
        let theme = Theme::default();
        let mut scene = Scene::new();
        renderer.draw_text_with_line_height(TextDrawRequest {
            scene: &mut scene,
            text: "line height cache probe",
            x: 0.0,
            y: 0.0,
            width: 300.0,
            height: 60.0,
            font_size: 14.0,
            color: theme.text,
            wrap: Wrap::None,
            line_height: Some(20.0),
            paint: None,
        });
        let first_buffers = renderer.text_buffers.len();
        let first_images = renderer.text_images.len();
        renderer.draw_text_with_line_height(TextDrawRequest {
            scene: &mut scene,
            text: "line height cache probe",
            x: 0.0,
            y: 0.0,
            width: 300.0,
            height: 60.0,
            font_size: 14.0,
            color: theme.text,
            wrap: Wrap::None,
            line_height: Some(40.0),
            paint: None,
        });
        assert!(
            renderer.text_buffers.len() > first_buffers || renderer.text_images.len() > first_images,
            "a changed line height reused the previous layout/image cache entry"
        );
    }
}
