use super::*;

// REQ-457: pure gradient/stroke descriptors and per-pixel paint math. The
// `#[path]` keeps the new source at `src/text_style.rs` (a top-level module)
// while limiting the declaration to this owned file.
#[path = "../../text_style.rs"]
pub(crate) mod text_style;

// REQ-506: route every paint run through the pure text-engine selection before
// the ad-hoc font-profile script shaping. Kept as a sibling source file so this
// renderer stays within the 800-line budget.
#[path = "../../text_engine_paint.rs"]
pub(crate) mod text_engine_paint;

use text_style::{
    GradientGeometry, TextPaintStyle, gradient_rgb, outline_radius, shadow_pixel_offset,
};

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Ellipsize, EllipsizeHeightLimit, Family, FeatureTag,
    FontFeatures, Metrics, Scroll, Shaping, Style as TextStyle, UnderlineStyle, Weight, Wrap,
};
use std::borrow::Cow;
use std::sync::Arc;
use vello::Scene;
use vello::kurbo::Affine;
use vello::peniko::ImageAlphaType;
use vello::peniko::{Blob, Color, ImageBrush, ImageData, ImageFormat};

/// Japanese prohibited line-start characters (kin-soku): closing brackets
/// and punctuation may not begin a wrapped line (REQ-416).
pub(crate) const KINSOKU_NO_LINE_START: &str = "、。，．：；？！）］｝〉》」』】〕";

/// REQ-540: AmeUI span tracking is in *physical pixels*, but cosmic-text's
/// `Attrs::letter_spacing` is in *EM*: `shape.rs` adds it to the EM-space
/// `x_advance` and the layout multiplies by the glyph font size. Passing a
/// pixel value straight through made 13px kana advance ~18.2px instead of
/// ~13.4px, so a five-character headline wrapped after three glyphs.
/// Neutral (zero) tracking stays exactly zero, including for hostile sizes.
pub(super) fn tracking_px_to_em(spacing_px: f32, font_size_px: f32) -> f32 {
    if spacing_px == 0.0 || !font_size_px.is_finite() || font_size_px <= 0.0 {
        return 0.0;
    }
    spacing_px / font_size_px
}

#[cfg(test)]
#[path = "req540_tests.rs"]
mod req540_tests;

/// Inserts a U+2060 WORD JOINER before each prohibited line-start character
/// so UAX #14 line breaking (unicode-linebreak, used by cosmic-text) cannot
/// place it at the start of a wrapped line. The joiner is zero-width and does
/// not affect rendering.
pub(crate) fn kinsoku_bind(text: &str) -> Cow<'_, str> {
    if !text.chars().any(|c| KINSOKU_NO_LINE_START.contains(c)) {
        return Cow::Borrowed(text);
    }
    const WORD_JOINER: char = '\u{2060}';
    let mut out = String::with_capacity(text.len() + 8);
    let mut previous = None;
    for c in text.chars() {
        if KINSOKU_NO_LINE_START.contains(c) && previous != Some(WORD_JOINER) {
            out.push(WORD_JOINER);
        }
        out.push(c);
        previous = Some(c);
    }
    Cow::Owned(out)
}

/// Snaps a multiline text viewport height down to a whole number of line
/// heights so the editor never paints a partial last line cut mid-glyph at
/// its bottom border (REQ-414). When less than one line fits, one full line
/// is kept.
pub(crate) fn snap_text_viewport_to_lines(height: f32, line_height: f32) -> f32 {
    if !line_height.is_finite() || line_height <= 0.0 || !height.is_finite() {
        return height;
    }
    let lines = (height / line_height).floor();
    if lines < 1.0 {
        line_height
    } else {
        lines * line_height
    }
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
    /// cache behavior when no style is requested. View-layer wiring is pending.
    #[allow(dead_code, clippy::too_many_arguments)]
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
        let spans = script_spans.as_slice();
        let profiled_spans = self
            .font_profile
            .as_ref()
            .map(|profile| font_profile_spans(spans, profile));
        let spans = profiled_spans.as_deref().unwrap_or(spans);
        let mut signature = markdown_cache_signature(spans);
        // `markdown_cache_signature` only keys whole-pixel tracking. Milli
        // tracking must also split both the raster and the shaping buffer, or
        // two spans differing only by -0.6px would reuse the first one's ink.
        if spans.iter().any(|span| span.letter_spacing_milli.is_some()) {
            signature.push_str("|milli:");
            for span in spans {
                signature.push_str(&format!(
                    "{},",
                    span.letter_spacing_milli.unwrap_or(0)
                ));
            }
        }
        if let Some(font) = self.font_family.as_deref() {
            signature.push_str("|font:");
            signature.push_str(font);
        }
        if let Some(theme) = theme {
            let accent = theme.accent.to_rgba8();
            let secondary = theme.secondary_text.to_rgba8();
            signature.push_str(&format!(
                "|theme:{},{},{},{}:{},{},{},{}",
                accent.r,
                accent.g,
                accent.b,
                accent.a,
                secondary.r,
                secondary.g,
                secondary.b,
                secondary.a,
            ));
        }
        if let Some(ellipsize) = ellipsize {
            // Text raster cache entries must distinguish clipping from each
            // ellipsis mode; otherwise a prior plain draw can hide the mode change.
            signature.push_str(&format!("|ellipsize:{ellipsize:?}"));
        }
        if let Some(paint) = paint.filter(|paint| paint.is_active()) {
            // REQ-457: a gradient/stroke/shadow draw must never reuse a plain
            // raster (or a differently-styled one) from the cache.
            signature.push_str(&paint.cache_signature());
        }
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
        if let Some(image) = self.text_images.get(&image_key).cloned() {
            self.text_image_clock = self.text_image_clock.wrapping_add(1);
            self.text_image_recency
                .insert(image_key.clone(), self.text_image_clock);
            scene.draw_image(
                &ImageBrush::new(image),
                Affine::translate((f64::from(x), f64::from(y)))
                    * Affine::scale(1.0 / f64::from(scale_factor)),
            );
            return;
        }
        let key = (signature, scaled_font_size as u32);
        self.touch_text_buffer(&key);
        let font_family = self.font_family.clone();
        let Self {
            font_system,
            swash_cache,
            text_buffers,
            ..
        } = self;
        fn attrs_for_span<'a>(
            span: &'a TextSpan,
            fallback_family: Option<&'a str>,
            theme: Option<&Theme>,
            scale_factor: f32,
            font_size: f32,
        ) -> Attrs<'a> {
            // Whole-pixel tracking keeps priority so existing trees shape
            // byte-for-byte; otherwise fall back to sub-pixel milli tracking.
            let spacing_px = span
                .letter_spacing
                .map(|v| v as f32)
                .or_else(|| span.letter_spacing_milli.map(|v| v as f32 / 1000.0))
                .unwrap_or(0.0)
                * scale_factor;
            let role_font_size = span.role.map(|role| match role {
                TextRole::Title => {
                    theme.map_or(font_size, |theme| theme.title_font_size * scale_factor)
                }
                TextRole::Caption => {
                    theme.map_or(font_size, |theme| theme.caption_font_size * scale_factor)
                }
                TextRole::Body | TextRole::Low | TextRole::Accent => font_size,
            });
            let run_font_size = role_font_size.unwrap_or(font_size)
                * f32::from(span.font_scale_per_mille.unwrap_or(1000))
                / 1000.0;
            let mut attrs = ui_font_attrs_with(span.font_family.as_deref().or(fallback_family))
                .letter_spacing(tracking_px_to_em(spacing_px, run_font_size));
            // REQ-442: pass `tnum` through to the shaper so a font that exposes
            // the feature paints equal-advance digits. Width normalization in
            // the measure path keeps columns stable even when it does not.
            // Residual: variable-font axes (`wght` / `wdth`) are not exposed by
            // this span API, so continuous axis interpolation is not wired;
            // `font_feature` is an OpenType feature tag, not an axis setter.
            if span.font_feature.as_deref() == Some("tnum") {
                let mut features = FontFeatures::new();
                features.enable(FeatureTag::new(b"tnum"));
                attrs = attrs.font_features(features);
            }
            if span.role.is_some() || span.font_scale_per_mille.is_some() {
                // Scale glyphs per script while retaining the shared line box,
                // so mixed Latin/CJK runs stay baseline-aligned.
                attrs = attrs.metrics(Metrics::new(
                    run_font_size,
                    role_font_size.unwrap_or(font_size) * 1.35,
                ));
            }
            if let (Some(role), Some(theme)) = (span.role, theme) {
                let color = match role {
                    TextRole::Body | TextRole::Title => theme.text,
                    TextRole::Caption => theme.secondary_text,
                    TextRole::Low => theme.placeholder_text,
                    TextRole::Accent => theme.accent,
                }
                .to_rgba8();
                attrs = attrs.color(TextColor::rgba(color.r, color.g, color.b, color.a));
            }
            match span.style {
                TextSpanStyle::Plain => {}
                TextSpanStyle::Medium => attrs = attrs.weight(Weight::MEDIUM),
                TextSpanStyle::Semibold => attrs = attrs.weight(Weight::SEMIBOLD),
                TextSpanStyle::Strong => attrs = attrs.weight(Weight::BOLD),
                TextSpanStyle::Emphasis => attrs = attrs.style(TextStyle::Italic),
                TextSpanStyle::Underline => attrs = attrs.underline(UnderlineStyle::Single),
                TextSpanStyle::EmphasisUnderline => {
                    attrs = attrs
                        .style(TextStyle::Italic)
                        .underline(UnderlineStyle::Single)
                }
                TextSpanStyle::Code => attrs = attrs.family(Family::Monospace),
                TextSpanStyle::Link => {
                    if let Some(theme) = theme {
                        let color = theme.accent.to_rgba8();
                        attrs = attrs
                            .color(TextColor::rgba(color.r, color.g, color.b, color.a))
                            .underline(UnderlineStyle::Single);
                    } else {
                        attrs = attrs.underline(UnderlineStyle::Single);
                    }
                }
            }
            if span.style == TextSpanStyle::Code
                && let Some(theme) = theme
            {
                let color = theme.secondary_text.to_rgba8();
                attrs = attrs.color(TextColor::rgba(color.r, color.g, color.b, color.a));
            }
            attrs
        }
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
                        attrs_for_span(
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
        // REQ-457: snapshot the style before destructuring `self`. A default
        // (all-`None`) style keeps the original plain raster byte-for-byte.
        let gradient = paint.and_then(|paint| paint.gradient.clone());
        let stroke = paint.and_then(|paint| paint.stroke);
        let shadow = paint.and_then(|paint| paint.shadow);
        let has_gradient = gradient.is_some();
        let mut pixels: Vec<u8> = vec![0; (raster_width * raster_height * 4) as usize];
        // Inked device-pixel samples `(rgba_offset, coverage, x, y)` for the
        // gradient ink-box mapping and stroke/shadow dilation.
        let mut ink: Vec<(usize, u8, u32, u32)> = Vec::new();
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
                            || target_x >= raster_width as i32
                            || target_y >= raster_height as i32
                        {
                            continue;
                        }
                        let offset =
                            ((target_y as u32 * raster_width + target_x as u32) * 4) as usize;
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
        // Drop shadow: offset ink copies behind the fill; the offset is bounded
        // by the stroke helper so the shadow never detaches from its glyph.
        if let Some(shadow) = shadow {
            let (dx, dy) = shadow_pixel_offset(shadow, font_size, scale_factor);
            for &(_, coverage, x, y) in &ink {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= raster_width as i32 || ny >= raster_height as i32 {
                    continue;
                }
                let target = ((ny as u32 * raster_width + nx as u32) * 4) as usize;
                let alpha = ((shadow.color[3] as u16 * coverage as u16) / 255) as u8;
                if alpha > pixels[target + 3] {
                    let c = shadow.color;
                    pixels[target..target + 4].copy_from_slice(&[c[0], c[1], c[2], alpha]);
                }
            }
        }
        // Stroke: dilate coverage into a bounded outline. Fill pixels keep
        // their color (coverage alpha >= stroke alpha); neighbours change.
        if let Some(stroke) = stroke {
            let radius = outline_radius(stroke, font_size, scale_factor);
            for &(_, coverage, x, y) in &ink {
                for sy in -radius..=radius {
                    for sx in -radius..=radius {
                        let nx = x as i32 + sx;
                        let ny = y as i32 + sy;
                        if nx < 0
                            || ny < 0
                            || nx >= raster_width as i32
                            || ny >= raster_height as i32
                        {
                            continue;
                        }
                        let target = ((ny as u32 * raster_width + nx as u32) * 4) as usize;
                        let alpha = ((stroke.color[3] as u16 * coverage as u16) / 255) as u8;
                        if alpha > pixels[target + 3] {
                            let c = stroke.color;
                            pixels[target..target + 4].copy_from_slice(&[c[0], c[1], c[2], alpha]);
                        }
                    }
                }
            }
        }
        // Gradient fill: a linear gradient uses the glyph ink box so the
        // left/right glyph pixels hit the exact end stops; radial uses distance
        // from the raster centre instead.
        if let Some(gradient) = gradient {
            let (min_x, max_x) = ink
                .iter()
                .map(|&(_, _, x, _)| x)
                .fold((u32::MAX, 0u32), |(lo, hi), x| (lo.min(x), hi.max(x)));
            let span = (max_x.saturating_sub(min_x)).max(1) as f32;
            let center_x = raster_width as f32 * 0.5;
            let center_y = raster_height as f32 * 0.5;
            let radial_max = (raster_width as f32 * 0.5).max(1.0);
            for &(offset, coverage, x, y) in &ink {
                let t = match gradient.geometry {
                    GradientGeometry::Linear => (x as f32 - min_x as f32) / span,
                    GradientGeometry::Radial => {
                        let dx = x as f32 - center_x;
                        let dy = y as f32 - center_y;
                        (dx * dx + dy * dy).sqrt() / radial_max
                    }
                };
                let [r, g, b] = gradient_rgb(&gradient.stops, t);
                if coverage >= pixels[offset + 3] {
                    pixels[offset..offset + 4].copy_from_slice(&[r, g, b, coverage]);
                }
            }
        }
        let image = ImageData {
            data: Blob::new(Arc::new(pixels.into_boxed_slice())),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: raster_width,
            height: raster_height,
        };
        let image_bytes = (raster_width as usize)
            .saturating_mul(raster_height as usize)
            .saturating_mul(4);
        const TEXT_IMAGE_CACHE_LIMIT_BYTES: usize = 16 * 1024 * 1024;
        if image_bytes <= TEXT_IMAGE_CACHE_LIMIT_BYTES {
            while self.text_image_cache_bytes.saturating_add(image_bytes)
                > TEXT_IMAGE_CACHE_LIMIT_BYTES
            {
                let Some(oldest) = self
                    .text_image_recency
                    .iter()
                    .min_by_key(|(_, used_at)| *used_at)
                    .map(|(key, _)| key.clone())
                else {
                    break;
                };
                self.text_image_recency.remove(&oldest);
                if self.text_images.remove(&oldest).is_some() {
                    self.text_image_cache_bytes = self.text_image_cache_bytes.saturating_sub(
                        (oldest.width as usize)
                            .saturating_mul(oldest.height as usize)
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
            &ImageBrush::new(image),
            Affine::translate((f64::from(x), f64::from(y)))
                * Affine::scale(1.0 / f64::from(scale_factor)),
        );
    }
}

pub(crate) fn snap_to_physical_pixel(logical: f32, scale_factor: f32) -> f32 {
    if logical.is_finite() && scale_factor.is_finite() && scale_factor > 0.0 {
        (logical * scale_factor).round() / scale_factor
    } else {
        logical
    }
}

/// Correct a text origin using the glyph ink centroid measured by
/// `TextRasterMeasurement::ink_center_delta_px`.
///
/// Layout boxes center the *advance box*, but glyph ink sits above/below it
/// depending on the script (CJK glyphs fill the em box differently from Latin
/// caps). Subtracting the measured delta makes the visible ink, not the
/// invisible advance box, sit at the center of its parent.
pub(crate) fn ink_centered_origin(
    origin: [f32; 2],
    ink_center_delta_px: Option<[f32; 2]>,
    scale_factor: f32,
) -> [f32; 2] {
    let Some([dx, dy]) = ink_center_delta_px else {
        return origin;
    };
    if !dx.is_finite() || !dy.is_finite() || !scale_factor.is_finite() || scale_factor <= 0.0 {
        return origin;
    }
    [
        snap_to_physical_pixel(origin[0] - dx / scale_factor, scale_factor),
        snap_to_physical_pixel(origin[1] - dy / scale_factor, scale_factor),
    ]
}

#[cfg(test)]
mod ink_center_tests {
    use super::*;

    #[test]
    fn measured_ink_offset_corrects_the_origin() {
        assert_eq!(
            ink_centered_origin([100.0, 50.0], Some([4.0, -6.0]), 2.0),
            [98.0, 53.0]
        );
    }

    #[test]
    fn missing_or_invalid_measurement_is_a_noop() {
        assert_eq!(ink_centered_origin([10.0, 20.0], None, 1.0), [10.0, 20.0]);
        assert_eq!(
            ink_centered_origin([10.0, 20.0], Some([f32::NAN, 0.0]), 1.0),
            [10.0, 20.0]
        );
    }
}
