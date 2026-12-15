// Pure descriptors + pixel math for REQ-457 (gradient text fill / text stroke
// and drop shadow). This module holds no renderer state and no Vello scene
// code: it only describes *what* to paint and computes deterministic RGBA for
// a single glyph pixel. The Vello/cosmic-text hook that consumes it lives in
// `widgets/render/text.rs`.
//
// The math primitives (`gradient_stop_color`, `stroke_outline_width`,
// `shadow_offset`) are shared with `render::text_decoration`; this module adds
// the geometry/descriptor layer and the per-pixel mapping used by the raster
// path. Non-test builds only consume these through the renderer, so `dead_code`
// is silenced for the descriptor variants that a given caller does not use.
#![allow(dead_code)]

use crate::text_decoration::{gradient_stop_color, shadow_offset, stroke_outline_width};

/// How a gradient's normalized position `t` is derived from a pixel's location.
///
/// * `Linear` uses the horizontal position inside the glyph ink box (`0` at the
///   leftmost inked pixel, `1` at the rightmost). This is the mode pinned by the
///   offscreen REQ-457 test: the left/right glyph pixels take the exact end-stop
///   colors.
/// * `Radial` uses the distance from the raster centre normalized by half the
///   raster width, giving a concentric falloff.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum GradientGeometry {
    #[default]
    Linear,
    Radial,
}

/// A gradient fill: ordered `(position, [r, g, b, a])` stops plus geometry.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GradientFill {
    pub geometry: GradientGeometry,
    pub stops: Vec<(f32, [u8; 4])>,
}

impl GradientFill {
    /// Build a two-stop horizontal gradient from two RGBA endpoint colors.
    pub(crate) fn linear(left: [u8; 4], right: [u8; 4]) -> Self {
        Self {
            geometry: GradientGeometry::Linear,
            stops: vec![(0.0, left), (1.0, right)],
        }
    }
}

/// An outline painted around the glyph coverage mask. `width_px` is in logical
/// pixels; it is converted to a device-pixel radius by `outline_radius`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StrokeStyle {
    pub color: [u8; 4],
    pub width_px: f32,
}

/// A hard (unblurred) drop shadow. The offset is limited by `shadow_offset`
/// so a shadow can never detach from its glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadowStyle {
    pub color: [u8; 4],
    pub offset: (f32, f32),
}

/// Full text paint decoration state. `None` fields mean "use the plain paint",
/// so a default value is a no-op and keeps the original raster path byte-for-byte.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TextPaintStyle {
    pub gradient: Option<GradientFill>,
    pub stroke: Option<StrokeStyle>,
    pub shadow: Option<ShadowStyle>,
}

impl TextPaintStyle {
    pub(crate) fn is_active(&self) -> bool {
        self.gradient.is_some() || self.stroke.is_some() || self.shadow.is_some()
    }

    /// Stable suffix appended to the text raster cache key. Two paints that
    /// would produce different pixels MUST produce different signatures,
    /// otherwise a cached plain raster could be reused for a styled draw and
    /// the styling would silently disappear.
    pub(crate) fn cache_signature(&self) -> String {
        let mut out = String::from("|paint:");
        match &self.gradient {
            None => out.push_str("solid;"),
            Some(gradient) => {
                out.push_str(match gradient.geometry {
                    GradientGeometry::Linear => "g:linear:",
                    GradientGeometry::Radial => "g:radial:",
                });
                for (position, color) in &gradient.stops {
                    out.push_str(&format!("{:?}{:?},", position.to_bits(), color,));
                }
                out.push(';');
            }
        }
        match self.stroke {
            None => out.push_str("s:none;"),
            Some(stroke) => out.push_str(&format!(
                "s:{:?},{:?},{:?};",
                stroke.color,
                stroke.width_px.to_bits(),
                stroke.width_px.is_nan(),
            )),
        }
        match self.shadow {
            None => out.push_str("h:none;"),
            Some(shadow) => out.push_str(&format!(
                "h:{:?},{:?},{:?};",
                shadow.color,
                shadow.offset.0.to_bits(),
                shadow.offset.1.to_bits(),
            )),
        }
        out
    }
}

/// Exact RGB endpoint color of a gradient at normalized position `t`. Kept as
/// a thin wrapper so callers do not depend on the shared math module directly.
pub(crate) fn gradient_rgb(stops: &[(f32, [u8; 4])], t: f32) -> [u8; 3] {
    let color = gradient_stop_color(stops, t);
    [color[0], color[1], color[2]]
}

/// Device-pixel outline radius derived from a stroke style. The width is first
/// scaled and clamped to half the em box (via `stroke_outline_width`), then
/// halved and rounded to whole pixels. The `1..=8` cap keeps the dilation loop
/// bounded even for intentionally oversized strokes.
pub(crate) fn outline_radius(stroke: StrokeStyle, font_size: f32, scale: f32) -> i32 {
    let width = stroke_outline_width(font_size, stroke.width_px, scale);
    let radius = (width * 0.5).round() as i32;
    radius.clamp(1, 8)
}

/// Shadow offset in device pixels, finite and blur-bounded by the stroke width
/// (a shadow may not be displaced further than the outline it sits inside).
pub(crate) fn shadow_pixel_offset(shadow: ShadowStyle, font_size: f32, scale: f32) -> (i32, i32) {
    let bound = stroke_outline_width(font_size, 8.0, scale).max(1.0);
    let (dx, dy) = shadow_offset(shadow.offset, bound);
    (dx.round() as i32, dy.round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-457): a linear gradient's endpoint colors are reproduced
    /// exactly at `t == 0` and `t == 1`, with a distinct midpoint. This is the
    /// pure-math half of the offscreen pixel pin in `render/text.rs`.
    #[test]
    fn gradient_rgb_pins_endpoints_and_midpoint() {
        let gradient = GradientFill::linear([255, 0, 0, 255], [0, 0, 255, 255]);
        assert_eq!(gradient_rgb(&gradient.stops, 0.0), [255, 0, 0]);
        assert_eq!(gradient_rgb(&gradient.stops, 1.0), [0, 0, 255]);
        assert_eq!(gradient_rgb(&gradient.stops, 0.5), [128, 0, 128]);
        assert_eq!(gradient_rgb(&gradient.stops, f32::NAN), [255, 0, 0]);
    }

    /// PIN (REQ-457): stroke radius grows with device scale but never escapes
    /// the half-em / 8px bounds, and is always at least one pixel.
    #[test]
    fn outline_radius_scales_then_clamps() {
        let stroke = StrokeStyle {
            color: [0, 0, 0, 255],
            width_px: 2.0,
        };
        assert_eq!(outline_radius(stroke, 16.0, 1.0), 1);
        assert_eq!(outline_radius(stroke, 16.0, 2.0), 2);
        let huge = StrokeStyle {
            color: [0, 0, 0, 255],
            width_px: 1000.0,
        };
        assert_eq!(outline_radius(huge, 16.0, 1.0), 4); // half-em cap
        assert_eq!(outline_radius(huge, 200.0, 1.0), 8); // hard 8px cap
        assert_eq!(outline_radius(stroke, 16.0, f32::NAN), 1);
    }

    /// PIN (REQ-457): distinct paint styles produce distinct cache signatures,
    /// so a styled draw can never reuse a cached plain raster.
    #[test]
    fn cache_signature_separates_plain_gradient_and_stroke() {
        let plain = TextPaintStyle::default();
        let gradient = TextPaintStyle {
            gradient: Some(GradientFill::linear([255, 0, 0, 255], [0, 0, 255, 255])),
            ..Default::default()
        };
        let stroke = TextPaintStyle {
            stroke: Some(StrokeStyle {
                color: [0, 0, 0, 255],
                width_px: 2.0,
            }),
            ..Default::default()
        };
        assert!(!plain.is_active());
        assert!(gradient.is_active());
        assert!(stroke.is_active());
        assert_ne!(plain.cache_signature(), gradient.cache_signature());
        assert_ne!(plain.cache_signature(), stroke.cache_signature());
        assert_ne!(gradient.cache_signature(), stroke.cache_signature());
        assert_eq!(gradient.cache_signature(), gradient.cache_signature());
    }
}

/// Offscreen measurement pins (REQ-457): rasterize a label through the real
/// text-paint hook and compare the resulting device pixels. These are the
/// discriminating completion-condition tests — they fail if the gradient or
/// stroke is dropped, or if a styled draw reuses the plain cached raster.
#[cfg(test)]
mod offscreen_pins {
    use super::*;
    use crate::widgets::WidgetRenderer;
    use crate::widgets::Wrap;
    use vello::Scene;
    use vello::peniko::Color;

    const LABEL: &str = "GradientStrokePin";

    fn raster(marker: &str, paint: &TextPaintStyle) -> (u32, u32, Vec<u8>) {
        let mut renderer = WidgetRenderer::new();
        renderer.draw_text_with_paint(crate::widgets::TextDrawRequest {
            scene: &mut Scene::new(),
            text: LABEL,
            x: 1.0,
            y: 1.0,
            width: 180.0,
            height: 28.0,
            font_size: 16.0,
            color: Color::from_rgb8(30, 30, 30),
            wrap: Wrap::None,
            line_height: None,
            paint: Some(paint),
        });
        renderer
            .text_raster_rgba(marker)
            .expect("text raster cached")
    }

    fn ink(raster: &(u32, u32, Vec<u8>)) -> Vec<(u32, [u8; 4])> {
        let (w, h, data) = raster;
        (0..*h)
            .flat_map(|y| {
                (0..*w).filter_map(move |x| {
                    let o = ((y * w + x) * 4) as usize;
                    (data[o + 3] > 0).then(|| (x, [data[o], data[o + 1], data[o + 2], data[o + 3]]))
                })
            })
            .collect()
    }

    /// PIN (REQ-457): with a linear `foreground_gradient`, the leftmost and
    /// rightmost inked glyph pixels take the exact end-stop RGB colors, while
    /// plain text keeps its flat base color.
    #[test]
    fn gradient_text_paint_pins_end_stops_and_differs_from_plain() {
        let plain = ink(&raster(LABEL, &TextPaintStyle::default()));
        let style = TextPaintStyle {
            gradient: Some(GradientFill::linear([255, 0, 0, 255], [0, 0, 255, 255])),
            ..Default::default()
        };
        let styled = ink(&raster(&style.cache_signature(), &style));
        assert!(
            !plain.is_empty() && !styled.is_empty(),
            "glyphs must rasterize"
        );
        let left = styled.iter().min_by_key(|(x, _)| *x).unwrap().1;
        let right = styled.iter().max_by_key(|(x, _)| *x).unwrap().1;
        assert_eq!((left[0], left[1], left[2]), (255, 0, 0));
        assert_eq!((right[0], right[1], right[2]), (0, 0, 255));
        assert!(
            plain
                .iter()
                .all(|(_, c)| c[0] == 30 && c[1] == 30 && c[2] == 30)
        );
    }

    /// PIN (REQ-457): `text_stroke` dilates coverage into new outline pixels
    /// with the stroke color, so its raster differs from plain text pixels.
    #[test]
    fn stroke_text_paint_differs_from_plain_pixels() {
        let plain = ink(&raster(LABEL, &TextPaintStyle::default()));
        let style = TextPaintStyle {
            stroke: Some(StrokeStyle {
                color: [0, 0, 0, 255],
                width_px: 3.0,
            }),
            ..Default::default()
        };
        let styled = ink(&raster(&style.cache_signature(), &style));
        assert!(
            styled.len() > plain.len(),
            "stroke must dilate glyph coverage"
        );
        assert!(
            styled
                .iter()
                .any(|(_, c)| c[0] == 0 && c[1] == 0 && c[2] == 0)
        );
    }
}
