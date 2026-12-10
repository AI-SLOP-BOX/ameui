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
        .expect("canvas text system lock must not be poisoned");
    let sys_ref = &mut *sys;
    let mut builder =
        sys_ref
            .parley_layout_cx
            .ranged_builder(&mut sys_ref.parley_font_cx, text, 1.0, true);
    if let Some(family_name) = style.family {
        builder.push_default(parley::style::FontFamily::named(family_name));
    } else {
        builder.push_default(parley::style::FontFamily::named("sans-serif"));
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
    layout.break_all_lines(wrap_width);
    let parley_align = match style.align {
        CanvasTextAlign::Left => parley::Alignment::Start,
        CanvasTextAlign::Center => parley::Alignment::Center,
        CanvasTextAlign::Right => parley::Alignment::End,
    };
    layout.align(parley_align, parley::AlignmentOptions::default());
    Some(layout)
}

impl CanvasContext<'_> {
    /// Measures vector text in logical pixels using the exact same Parley
    /// layout configuration as [`Self::draw_vector_text_in_rect`].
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
        let origin_x = x as f32;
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
}
