//! REQ-432 — Vello paint adapter for the pure path-morph algorithm.
//!
//! `crate::path_morph` owns the total, side-effect-free path parsing,
//! arc-length resampling, morph interpolation and trim-window math. This
//! module is the thin raster side: it turns the resulting polyline into a
//! stroked Vello `BezPath` inside a `Scene`, which the headless measurement
//! harness renders offscreen. No `View` kind and no `.ame` DSL declaration
//! live here — those stay residual for REQ-432.
//!
//! Keeping the raster step separate from the algorithm is what makes the
//! completion pin discriminating: every per-frame pixel difference can only
//! come from `progress` or `trim_end`, never from unrelated widget paint.

use crate::path_morph::{PathMorph, Point, TrimWindow};
use vello::Scene;
use vello::kurbo::{Affine, BezPath, Stroke};
use vello::peniko::Color;

/// Scene-space placement and stroke for one morphed polyline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorphPaintStyle {
    /// Added to every mapped point, in scene pixels.
    pub origin: (f64, f64),
    /// Path units -> scene pixels.
    pub scale: f64,
    /// Stroke width in scene pixels.
    pub stroke_width: f64,
    /// Stroke color.
    pub color: Color,
}

impl Default for MorphPaintStyle {
    fn default() -> Self {
        Self {
            origin: (0.0, 0.0),
            scale: 1.0,
            stroke_width: 2.0,
            color: Color::from_rgb8(255, 255, 255),
        }
    }
}

/// Map a path-space point into scene pixels.
fn map(point: Point, style: &MorphPaintStyle) -> (f64, f64) {
    (
        style.origin.0 + f64::from(point.x) * style.scale,
        style.origin.1 + f64::from(point.y) * style.scale,
    )
}

/// Convert path points into a Vello polyline (`MoveTo` + `LineTo` elements).
/// Vertex order is preserved exactly; the pure algorithm already resampled
/// by arc length, so no further geometry work happens here.
pub fn polyline_path(points: &[Point], style: &MorphPaintStyle) -> BezPath {
    let mut path = BezPath::new();
    if let Some(first) = points.first() {
        path.move_to(map(*first, style));
        for point in &points[1..] {
            path.line_to(map(*point, style));
        }
    }
    path
}

/// Stroke arbitrary path points into `scene`. Empty/degenerate point lists
/// produce no scene operations at all (the trimmed-away case).
pub fn paint_points(scene: &mut Scene, points: &[Point], style: &MorphPaintStyle) {
    let path = polyline_path(points, style);
    if path.elements().is_empty() {
        return;
    }
    scene.stroke(
        &Stroke::new(style.stroke_width.max(0.0)),
        Affine::IDENTITY,
        style.color,
        None,
        &path,
    );
}

/// REQ-432 raster entry point: interpolate (and optionally trim) a
/// `PathMorph` with the pure algorithm, then stroke the resulting polyline
/// into `scene`.
///
/// * `trim = None` draws `PathMorph::interpolated_points()`.
/// * `trim = Some(window)` draws `PathMorph::trimmed_points(window)`.
///
/// Every visual difference between frames is therefore attributable to
/// `progress` / `trim_end`, which is what the headless pixel pin compares.
pub fn paint_path_morph(
    scene: &mut Scene,
    morph: &PathMorph,
    trim: Option<&TrimWindow>,
    style: &MorphPaintStyle,
) {
    let points = match trim {
        Some(window) => morph.trimmed_points(window),
        None => morph.interpolated_points(),
    };
    paint_points(scene, &points, style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello::kurbo::PathEl;

    #[test]
    fn polyline_path_maps_and_preserves_vertex_order() {
        let style = MorphPaintStyle {
            origin: (10.0, 20.0),
            scale: 2.0,
            ..Default::default()
        };
        let path = polyline_path(
            &[
                Point::new(0.0, 0.0),
                Point::new(1.0, 2.0),
                Point::new(3.0, 4.0),
            ],
            &style,
        );
        let elements = path.elements();
        assert_eq!(elements.len(), 3);
        assert_eq!(elements[0], PathEl::MoveTo((10.0, 20.0).into()));
        assert_eq!(elements[1], PathEl::LineTo((12.0, 24.0).into()));
        assert_eq!(elements[2], PathEl::LineTo((16.0, 28.0).into()));
    }

    #[test]
    fn empty_points_emit_no_path_elements() {
        let path = polyline_path(&[], &MorphPaintStyle::default());
        assert!(path.elements().is_empty());
    }
}
