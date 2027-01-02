//! REQ-689: first-class vector glyph text rendering for Canvas slots via Parley + Vello.

use super::canvas::{CanvasBounds, CanvasContext, CanvasTextVAlign};
use super::canvas_text::canvas_text_system;

/// Horizontal alignment for vector text inside a canvas rect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CanvasTextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Styling options for `CanvasContext::draw_vector_text_in_rect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasTextStyle<'a> {
    pub font_size: f32,
    pub family: Option<&'a str>,
    pub align: CanvasTextAlign,
    pub valign: CanvasTextVAlign,
    pub multiline: bool,
    pub letter_spacing: f32,
    pub tabular_nums: bool,
    pub color: vello::peniko::Color,
}

impl<'a> Default for CanvasTextStyle<'a> {
    fn default() -> Self {
        Self {
            font_size: 13.0,
            family: None,
            align: CanvasTextAlign::Left,
            valign: CanvasTextVAlign::Top,
            multiline: false,
            letter_spacing: 0.0,
            tabular_nums: false,
            color: vello::peniko::Color::WHITE,
        }
    }
}

fn build_parley_layout(
    text: &str,
    max_width: Option<f32>,
    style: &CanvasTextStyle<'_>,
) -> Option<parley::Layout<[u8; 4]>> {
    if text.is_empty() || !style.font_size.is_finite() || style.font_size <= 0.0 {
        return None;
    }
    let mut sys = canvas_text_system()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let sys_ref = &mut *sys;
    let mut builder =
        sys_ref
            .parley_layout_cx
            .ranged_builder(&mut sys_ref.parley_font_cx, text, 1.0, true);
    if let Some(family_name) = style.family {
        builder.push_default(parley::style::FontFamily::named(family_name));
    } else {
        builder.push_default(parley::style::FontFamily::named(
            crate::widgets::DEFAULT_UI_FONT_FAMILY,
        ));
    }
    builder.push_default(parley::style::StyleProperty::FontSize(style.font_size));
    if style.letter_spacing.is_finite() && style.letter_spacing != 0.0 {
        builder.push_default(parley::style::StyleProperty::LetterSpacing(
            style.letter_spacing,
        ));
    }
    if style.tabular_nums {
        let features = [parley::style::FontFeature::new(
            parley::setting::Tag::from_bytes(*b"tnum"),
            1,
        )];
        builder.push_default(parley::style::StyleProperty::FontFeatures(
            parley::style::FontFeatures::List(std::borrow::Cow::Owned(features.to_vec())),
        ));
    }
    let mut layout = builder.build(text);
    let wrap_width = if style.multiline { max_width } else { None };
    let parley_align = match style.align {
        CanvasTextAlign::Left => parley::Alignment::Start,
        CanvasTextAlign::Center => parley::Alignment::Center,
        CanvasTextAlign::Right => parley::Alignment::End,
    };
    layout.set_alignment(parley_align, parley::AlignmentOptions::default());
    layout.break_all_lines(wrap_width);
    Some(layout)
}

/// Horizontal offset that aligns `content_width` inside `rect_width` for
/// single-line layouts, where Parley has no finite max-advance to align to.
fn horizontal_align_offset(
    rect_width: f64,
    content_width: f32,
    align: CanvasTextAlign,
    multiline: bool,
) -> f64 {
    if multiline {
        return 0.0;
    }
    let content = f64::from(content_width);
    match align {
        CanvasTextAlign::Left => 0.0,
        CanvasTextAlign::Center => (rect_width - content) * 0.5,
        CanvasTextAlign::Right => rect_width - content,
    }
}

fn draw_text_glyphs_into_scene(
    scene: &mut vello::Scene,
    text: &str,
    x: f64,
    y: f64,
    font_size: f32,
    color: vello::peniko::Color,
    family: Option<&str>,
) {
    if text.is_empty() || !font_size.is_finite() || font_size <= 0.0 {
        return;
    }
    let mut sys = canvas_text_system()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let sys_ref = &mut *sys;
    let line_height = font_size * 1.35;
    let mut builder =
        sys_ref
            .parley_layout_cx
            .ranged_builder(&mut sys_ref.parley_font_cx, text, 1.0, true);
    if let Some(family_name) = family {
        builder.push_default(parley::style::FontFamily::named(family_name));
    } else {
        builder.push_default(parley::style::FontFamily::named(
            crate::widgets::DEFAULT_UI_FONT_FAMILY,
        ));
    }
    builder.push_default(parley::style::StyleProperty::FontSize(font_size));
    builder.push_default(parley::style::StyleProperty::LineHeight(
        parley::style::LineHeight::Absolute(line_height),
    ));
    let mut layout = builder.build(text);
    layout.break_all_lines(None);

    let origin_x = x as f32;
    let origin_y = y as f32;
    for line in layout.lines() {
        for item in line.items() {
            let parley::PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let mut run_x = origin_x + glyph_run.offset();
            let run_y = origin_y + glyph_run.baseline();
            let run = glyph_run.run();
            let font = run.font();
            let vello_font = vello::peniko::FontData::new(font.data.clone(), font.index);
            let glyphs = glyph_run.glyphs().map(|glyph| {
                let gx = run_x + glyph.x;
                let gy = run_y - glyph.y;
                run_x += glyph.advance;
                vello::Glyph {
                    id: glyph.id,
                    x: gx,
                    y: gy,
                }
            });
            scene
                .draw_glyphs(&vello_font)
                .font_size(run.font_size())
                .brush(color)
                .draw(vello::peniko::Fill::NonZero, glyphs);
        }
    }
}

impl CanvasContext<'_> {
    /// Measures vector text in logical pixels using the exact same Parley
    /// layout configuration as [`Self::draw_vector_text_in_rect`].
    /// `style.font_size` and returned dimensions are in logical pixels
    /// (`family: None` resolves to [`crate::widgets::DEFAULT_UI_FONT_FAMILY`]).
    pub fn measure_vector_text(
        &self,
        text: &str,
        max_width: Option<f32>,
        style: &CanvasTextStyle<'_>,
    ) -> (f32, f32) {
        let Some(layout) = build_parley_layout(text, max_width, style) else {
            return (0.0, 0.0);
        };
        (layout.width(), layout.height())
    }

    /// Draws crisp resolution-independent vector glyphs directly into `scene`
    /// within the logical rect `(x, y, width, height)`.
    ///
    /// Coordinates and `style.font_size` are in logical pixels; `_bounds`
    /// (`scale_factor`) is not applied because Vello's scene transform already
    /// scales logical coordinates. `style.family: None` resolves to
    /// [`crate::widgets::DEFAULT_UI_FONT_FAMILY`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_vector_text_in_rect(
        &self,
        scene: &mut vello::Scene,
        _bounds: &CanvasBounds,
        text: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        style: &CanvasTextStyle<'_>,
    ) {
        let Some(layout) = build_parley_layout(text, Some(width.max(1.0) as f32), style) else {
            return;
        };
        let total_h = f64::from(layout.height());
        let y_offset = match style.valign {
            CanvasTextVAlign::Top => 0.0,
            CanvasTextVAlign::Center => (height - total_h) * 0.5,
            CanvasTextVAlign::Bottom => height - total_h,
        };
        let align_offset =
            horizontal_align_offset(width, layout.width(), style.align, style.multiline);
        let origin_x = (x + align_offset) as f32;
        let origin_y = (y + y_offset) as f32;

        for line in layout.lines() {
            for item in line.items() {
                let parley::PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let mut run_x = origin_x + glyph_run.offset();
                let run_y = origin_y + glyph_run.baseline();
                let run = glyph_run.run();
                let font = run.font();
                let vello_font = vello::peniko::FontData::new(font.data.clone(), font.index);
                let glyphs = glyph_run.glyphs().map(|glyph| {
                    let gx = run_x + glyph.x;
                    let gy = run_y - glyph.y;
                    run_x += glyph.advance;
                    vello::Glyph {
                        id: glyph.id,
                        x: gx,
                        y: gy,
                    }
                });
                scene
                    .draw_glyphs(&vello_font)
                    .font_size(run.font_size())
                    .brush(style.color)
                    .draw(vello::peniko::Fill::NonZero, glyphs);
            }
        }
    }

    /// Draws a single-line text run as vector glyph runs (`Scene::draw_glyphs`)
    /// using the same line-box positioning and font resolution as
    /// [`Self::draw_text`], so scenes retain font/glyph data for vector export.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_glyphs(
        &self,
        scene: &mut vello::Scene,
        _bounds: &CanvasBounds,
        text: &str,
        x: f64,
        y: f64,
        font_size: f32,
        color: vello::peniko::Color,
        family: Option<&str>,
    ) {
        draw_text_glyphs_into_scene(scene, text, x, y, font_size, color, family);
    }

    /// Vector glyph-run equivalent of [`Self::draw_text_clipped`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_glyphs_clipped(
        &self,
        scene: &mut vello::Scene,
        bounds: &CanvasBounds,
        text: &str,
        x: f64,
        y: f64,
        font_size: f32,
        color: vello::peniko::Color,
        family: Option<&str>,
        max_width: Option<f32>,
        ellipsis: bool,
    ) {
        let Some(max_w) = max_width else {
            self.draw_text_glyphs(scene, bounds, text, x, y, font_size, color, family);
            return;
        };
        if !max_w.is_finite() || max_w <= 0.0 {
            return;
        }
        let overflow = if ellipsis {
            crate::view::TextOverflow::Ellipsis
        } else {
            crate::view::TextOverflow::Clip
        };
        let fitted =
            self.elide_text_with_overflow(text, max_w, font_size, bounds, family, overflow);
        if fitted.is_empty() {
            return;
        }
        let line_height = f64::from(self.measure_text(&fitted, font_size, bounds, family).1)
            .max(f64::from(font_size) * 1.5);
        let clip_rect = vello::kurbo::Rect::new(x, y, x + f64::from(max_w), y + line_height);
        scene.push_clip_layer(
            vello::peniko::Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            &clip_rect,
        );
        self.draw_text_glyphs(scene, bounds, &fitted, x, y, font_size, color, family);
        scene.pop_layer();
    }

    /// Vector glyph-run equivalent of [`Self::draw_text_in_rect`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_glyphs_in_rect(
        &self,
        scene: &mut vello::Scene,
        bounds: &CanvasBounds,
        text: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        font_size: f32,
        color: vello::peniko::Color,
        family: Option<&str>,
        valign: super::canvas::CanvasTextVAlign,
    ) {
        self.draw_text_glyphs_in_rect_with_overflow(
            scene,
            bounds,
            text,
            x,
            y,
            width,
            height,
            font_size,
            color,
            family,
            valign,
            crate::view::TextOverflow::Ellipsis,
        );
    }

    /// Vector glyph-run equivalent of [`Self::draw_text_in_rect_with_overflow`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_glyphs_in_rect_with_overflow(
        &self,
        scene: &mut vello::Scene,
        bounds: &CanvasBounds,
        text: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        font_size: f32,
        color: vello::peniko::Color,
        family: Option<&str>,
        valign: super::canvas::CanvasTextVAlign,
        overflow: crate::view::TextOverflow,
    ) {
        let elided =
            self.elide_text_with_overflow(text, width as f32, font_size, bounds, family, overflow);
        if elided.is_empty() {
            return;
        }
        let line_height = f64::from(self.measure_text(&elided, font_size, bounds, family).1);
        let offset_y = match valign {
            super::canvas::CanvasTextVAlign::Top => 0.0,
            super::canvas::CanvasTextVAlign::Center => (height - line_height) / 2.0,
            super::canvas::CanvasTextVAlign::Bottom => height - line_height,
        };
        self.draw_text_glyphs(
            scene,
            bounds,
            &elided,
            x,
            y + offset_y,
            font_size,
            color,
            family,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_canvas_text_shapes_aligns_tabular_nums_and_emits_scene_glyphs() {
        let style = CanvasTextStyle {
            font_size: 14.0,
            align: CanvasTextAlign::Right,
            valign: CanvasTextVAlign::Center,
            multiline: true,
            letter_spacing: 0.5,
            tabular_nums: true,
            ..Default::default()
        };
        let layout = build_parley_layout("01:23:45", Some(160.0), &style).expect("layout builds");
        assert!(layout.width() > 0.0);
        assert!(layout.height() > 0.0);

        let mut scene = vello::Scene::new();
        let mut glyph_count = 0usize;
        for line in layout.lines() {
            for item in line.items() {
                if let parley::PositionedLayoutItem::GlyphRun(glyph_run) = item {
                    let run = glyph_run.run();
                    let font = run.font();
                    let vello_font = vello::peniko::FontData::new(font.data.clone(), font.index);
                    let mut rx = glyph_run.offset();
                    let ry = glyph_run.baseline();
                    let glyphs = glyph_run
                        .glyphs()
                        .map(|g| {
                            glyph_count += 1;
                            let out = vello::Glyph {
                                id: g.id,
                                x: rx + g.x,
                                y: ry - g.y,
                            };
                            rx += g.advance;
                            out
                        })
                        .collect::<Vec<_>>();
                    scene
                        .draw_glyphs(&vello_font)
                        .font_size(run.font_size())
                        .brush(style.color)
                        .draw(vello::peniko::Fill::NonZero, glyphs.into_iter());
                }
            }
        }
        assert_eq!(glyph_count, 8);
    }

    #[test]
    fn vector_text_none_family_matches_default_ui_font_family() {
        let none_style = CanvasTextStyle {
            font_size: 14.0,
            family: None,
            ..Default::default()
        };
        let explicit_style = CanvasTextStyle {
            font_size: 14.0,
            family: Some(crate::widgets::DEFAULT_UI_FONT_FAMILY),
            ..Default::default()
        };
        let a = build_parley_layout("Mixer Channel 01", Some(240.0), &none_style)
            .expect("none family builds");
        let b = build_parley_layout("Mixer Channel 01", Some(240.0), &explicit_style)
            .expect("default family builds");
        assert!((a.width() - b.width()).abs() < 0.01);
        assert!((a.height() - b.height()).abs() < 0.01);
    }

    fn first_run_offset(layout: &parley::Layout<[u8; 4]>) -> f32 {
        layout
            .lines()
            .flat_map(|line| line.items())
            .find_map(|item| match item {
                parley::PositionedLayoutItem::GlyphRun(run) => Some(run.offset()),
                _ => None,
            })
            .expect("glyph run")
    }

    #[test]
    fn multiline_alignment_is_applied_when_lines_are_broken() {
        let centered = CanvasTextStyle {
            font_size: 14.0,
            align: CanvasTextAlign::Center,
            multiline: true,
            ..Default::default()
        };
        let left = CanvasTextStyle {
            align: CanvasTextAlign::Left,
            ..centered
        };
        let centered_layout =
            build_parley_layout("Hi", Some(200.0), &centered).expect("center layout");
        let left_layout = build_parley_layout("Hi", Some(200.0), &left).expect("left layout");
        assert!(
            first_run_offset(&centered_layout) > first_run_offset(&left_layout) + 1.0,
            "center={} left={}",
            first_run_offset(&centered_layout),
            first_run_offset(&left_layout)
        );
    }

    #[test]
    fn single_line_rect_alignment_offsets_within_width() {
        assert_eq!(
            horizontal_align_offset(100.0, 40.0, CanvasTextAlign::Left, false),
            0.0
        );
        assert_eq!(
            horizontal_align_offset(100.0, 40.0, CanvasTextAlign::Center, false),
            30.0
        );
        assert_eq!(
            horizontal_align_offset(100.0, 40.0, CanvasTextAlign::Right, false),
            60.0
        );
        assert_eq!(
            horizontal_align_offset(100.0, 40.0, CanvasTextAlign::Right, true),
            0.0
        );
    }

    #[test]
    fn draw_text_glyphs_emits_vector_glyphs_without_images() {
        let mut scene = vello::Scene::new();
        draw_text_glyphs_into_scene(
            &mut scene,
            "Track 01",
            8.0,
            10.0,
            13.0,
            vello::peniko::Color::WHITE,
            None,
        );
        let enc = scene.encoding();
        assert!(!enc.draw_tags.is_empty() || !enc.path_data.is_empty());
        assert!(!enc.resources.patches.is_empty());
    }
}
