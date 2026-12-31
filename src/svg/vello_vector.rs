//! REQ-710: GPU vector fast-path for simple SVG icons (solid fills and strokes)
//! using `vello::Scene`, with automatic fallback to `resvg` rasterization for
//! filters, masks, clips, gradients, patterns, embedded images, or text.

use resvg::usvg;
use vello::Scene;
use vello::kurbo::{Affine, BezPath, Cap, Join, Stroke};
use vello::peniko::{Brush, Color, Fill};

use crate::view::ImageFit;

/// Attempts to translate a parsed `usvg::Tree` into a pure vector `vello::Scene`
/// scaled to `(draw_w, draw_h)` in logical pixels. Returns `None` if any node
/// uses features outside the vector fast-path (filters, masks, clip paths,
/// non-normal blend modes, group opacity, gradients, patterns, text, or images).
pub(super) fn try_build_vector_scene(
    tree: &usvg::Tree,
    draw_w: f32,
    draw_h: f32,
    fit: ImageFit,
) -> Option<Scene> {
    let size = tree.size();
    if !draw_w.is_finite()
        || !draw_h.is_finite()
        || draw_w <= 0.0
        || draw_h <= 0.0
        || !size.width().is_finite()
        || !size.height().is_finite()
        || size.width() <= 0.0
        || size.height() <= 0.0
    {
        return None;
    }

    let sx = f64::from(draw_w) / f64::from(size.width());
    let sy = f64::from(draw_h) / f64::from(size.height());
    if !sx.is_finite() || !sy.is_finite() || sx <= 0.0 || sy <= 0.0 {
        return None;
    }
    let root_transform = match fit {
        ImageFit::Contain => {
            let scale = sx.min(sy);
            let tx = (f64::from(draw_w) - f64::from(size.width()) * scale) * 0.5;
            let ty = (f64::from(draw_h) - f64::from(size.height()) * scale) * 0.5;
            Affine::translate((tx, ty)) * Affine::scale(scale)
        }
        ImageFit::Cover => {
            let scale = sx.max(sy);
            let tx = (f64::from(draw_w) - f64::from(size.width()) * scale) * 0.5;
            let ty = (f64::from(draw_h) - f64::from(size.height()) * scale) * 0.5;
            Affine::translate((tx, ty)) * Affine::scale(scale)
        }
        ImageFit::Fill => Affine::scale_non_uniform(sx, sy),
    };

    let mut scene = Scene::new();
    let needs_cover_clip = matches!(fit, ImageFit::Cover);
    if needs_cover_clip {
        let clip_rect = vello::kurbo::Rect::new(0.0, 0.0, f64::from(draw_w), f64::from(draw_h));
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
    }
    let ok = visit_group(tree.root(), root_transform, &mut scene);
    if needs_cover_clip {
        scene.pop_layer();
    }
    if !ok {
        return None;
    }
    Some(scene)
}

fn visit_group(group: &usvg::Group, parent_transform: Affine, scene: &mut Scene) -> bool {
    if !group.filters().is_empty()
        || group.mask().is_some()
        || group.clip_path().is_some()
        || group.blend_mode() != usvg::BlendMode::Normal
        || (group.opacity().get() - 1.0).abs() > f32::EPSILON
    {
        return false;
    }

    let transform = parent_transform * usvg_to_kurbo_affine(group.transform());
    for child in group.children() {
        match child {
            usvg::Node::Group(sub) => {
                if !visit_group(sub, transform, scene) {
                    return false;
                }
            }
            usvg::Node::Path(path) => {
                if !paint_path(path, transform, scene) {
                    return false;
                }
            }
            usvg::Node::Image(_) | usvg::Node::Text(_) => return false,
        }
    }
    true
}

fn paint_path(path: &usvg::Path, transform: Affine, scene: &mut Scene) -> bool {
    if !path.is_visible() {
        return true;
    }
    let bez = usvg_path_to_bez(path.data());
    if bez.elements().is_empty() {
        return true;
    }
    match path.paint_order() {
        usvg::PaintOrder::FillAndStroke => {
            paint_fill(path.fill(), transform, &bez, scene)
                && paint_stroke(path.stroke(), transform, &bez, scene)
        }
        usvg::PaintOrder::StrokeAndFill => {
            paint_stroke(path.stroke(), transform, &bez, scene)
                && paint_fill(path.fill(), transform, &bez, scene)
        }
    }
}

fn paint_fill(
    fill: Option<&usvg::Fill>,
    transform: Affine,
    bez: &BezPath,
    scene: &mut Scene,
) -> bool {
    let Some(fill) = fill else {
        return true;
    };
    let Some(color) = solid_paint_color(fill.paint(), fill.opacity().get()) else {
        return false;
    };
    let rule = match fill.rule() {
        usvg::FillRule::NonZero => Fill::NonZero,
        usvg::FillRule::EvenOdd => Fill::EvenOdd,
    };
    scene.fill(rule, transform, &Brush::Solid(color), None, bez);
    true
}

fn paint_stroke(
    stroke: Option<&usvg::Stroke>,
    transform: Affine,
    bez: &BezPath,
    scene: &mut Scene,
) -> bool {
    let Some(stroke) = stroke else {
        return true;
    };
    let Some(color) = solid_paint_color(stroke.paint(), stroke.opacity().get()) else {
        return false;
    };
    let mut style = Stroke::new(f64::from(stroke.width().get()))
        .with_caps(match stroke.linecap() {
            usvg::LineCap::Butt => Cap::Butt,
            usvg::LineCap::Round => Cap::Round,
            usvg::LineCap::Square => Cap::Square,
        })
        .with_join(match stroke.linejoin() {
            usvg::LineJoin::Miter => Join::Miter,
            usvg::LineJoin::MiterClip => return false,
            usvg::LineJoin::Round => Join::Round,
            usvg::LineJoin::Bevel => Join::Bevel,
        })
        .with_miter_limit(f64::from(stroke.miterlimit().get()));
    if let Some(dasharray) = stroke.dasharray() {
        let dashes: Vec<f64> = dasharray.iter().map(|&d| f64::from(d)).collect();
        style = style.with_dashes(f64::from(stroke.dashoffset()), dashes);
    }
    scene.stroke(&style, transform, &Brush::Solid(color), None, bez);
    true
}

fn solid_paint_color(paint: &usvg::Paint, opacity: f32) -> Option<Color> {
    let usvg::Paint::Color(c) = paint else {
        return None;
    };
    let alpha = (255.0_f32 * opacity.clamp(0.0, 1.0)).round() as u8;
    Some(Color::from_rgba8(c.red, c.green, c.blue, alpha))
}

fn usvg_to_kurbo_affine(t: usvg::Transform) -> Affine {
    Affine::new([
        f64::from(t.sx),
        f64::from(t.ky),
        f64::from(t.kx),
        f64::from(t.sy),
        f64::from(t.tx),
        f64::from(t.ty),
    ])
}

fn usvg_path_to_bez(data: &usvg::tiny_skia_path::Path) -> BezPath {
    let mut bez = BezPath::new();
    for segment in data.segments() {
        match segment {
            usvg::tiny_skia_path::PathSegment::MoveTo(p) => {
                bez.move_to((f64::from(p.x), f64::from(p.y)));
            }
            usvg::tiny_skia_path::PathSegment::LineTo(p) => {
                bez.line_to((f64::from(p.x), f64::from(p.y)));
            }
            usvg::tiny_skia_path::PathSegment::QuadTo(p1, p2) => {
                bez.quad_to(
                    (f64::from(p1.x), f64::from(p1.y)),
                    (f64::from(p2.x), f64::from(p2.y)),
                );
            }
            usvg::tiny_skia_path::PathSegment::CubicTo(p1, p2, p3) => {
                bez.curve_to(
                    (f64::from(p1.x), f64::from(p1.y)),
                    (f64::from(p2.x), f64::from(p2.y)),
                    (f64::from(p3.x), f64::from(p3.y)),
                );
            }
            usvg::tiny_skia_path::PathSegment::Close => {
                bez.close_path();
            }
        }
    }
    bez
}
