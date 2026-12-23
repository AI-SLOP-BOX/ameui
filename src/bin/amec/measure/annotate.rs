//! Renders bounding-box annotations from `HeadlessMeasurementReport::nodes`
//! onto a copy of the snapshot PNG (`amec measure --annotate PATH`, #607).

use std::path::Path;

use ame_ui::testing::HeadlessMeasurementReport;
use image::{Rgba, RgbaImage};

/// Return a deterministic accent color per node kind so nested widgets stay readable.
fn color_for_kind(kind: &str) -> Rgba<u8> {
    match kind {
        "button" | "icon_button" => Rgba([239, 68, 68, 255]),
        "text_field" | "text_area" | "select" => Rgba([59, 130, 246, 255]),
        "text" | "caption" | "title" | "label" => Rgba([16, 185, 129, 255]),
        "scroll_view" | "virtual_list" => Rgba([245, 158, 11, 255]),
        _ => Rgba([139, 92, 246, 255]),
    }
}

/// Draw a 1px axis-aligned rectangle outline clipped to `image` bounds.
fn draw_rect_outline(image: &mut RgbaImage, bounds: [f32; 4], scale: f32, color: Rgba<u8>) {
    let w = image.width() as i32;
    let h = image.height() as i32;
    if w <= 0 || h <= 0 || !scale.is_finite() || scale <= 0.0 {
        return;
    }
    let [bx, by, bw, bh] = bounds;
    if bw <= 0.0 || bh <= 0.0 {
        return;
    }
    let x0 = (bx * scale).floor() as i32;
    let y0 = (by * scale).floor() as i32;
    let x1 = ((bx + bw) * scale).ceil() as i32 - 1;
    let y1 = ((by + bh) * scale).ceil() as i32 - 1;
    if x1 < 0 || y1 < 0 || x0 >= w || y0 >= h {
        return;
    }
    let cx0 = x0.clamp(0, w - 1);
    let cy0 = y0.clamp(0, h - 1);
    let cx1 = x1.clamp(0, w - 1);
    let cy1 = y1.clamp(0, h - 1);
    for x in cx0..=cx1 {
        if y0 >= 0 && y0 < h {
            image.put_pixel(x as u32, y0 as u32, color);
        }
        if y1 >= 0 && y1 < h {
            image.put_pixel(x as u32, y1 as u32, color);
        }
    }
    for y in cy0..=cy1 {
        if x0 >= 0 && x0 < w {
            image.put_pixel(x0 as u32, y as u32, color);
        }
        if x1 >= 0 && x1 < w {
            image.put_pixel(x1 as u32, y as u32, color);
        }
    }
}

/// Overlay bounding boxes for every measured node in `report` onto a clone of
/// `image`, write the PNG to `output_path`, and return the JSON summary entry.
pub(super) fn write_annotated_overlay(
    image: &RgbaImage,
    report: &HeadlessMeasurementReport,
    scale: f32,
    output_path: &Path,
) -> Result<serde_json::Value, String> {
    let mut overlay = image.clone();
    let mut annotated_nodes = 0usize;
    for node in &report.nodes {
        let Some(geom) = node.geometry.as_ref() else {
            continue;
        };
        if geom.bounds[2] <= 0.0 || geom.bounds[3] <= 0.0 {
            continue;
        }
        draw_rect_outline(&mut overlay, geom.bounds, scale, color_for_kind(&node.kind));
        annotated_nodes += 1;
    }
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    overlay
        .save(output_path)
        .map_err(|error| format!("{}: {error}", output_path.display()))?;
    Ok(serde_json::json!({
        "kind": "annotate_overlay",
        "path": output_path.display().to_string(),
        "annotated_nodes": annotated_nodes,
        "scale_factor": scale,
        "passed": true,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_rect_outline_draws_perimeter_and_clips_out_of_bounds() {
        let mut img = RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 255]));
        let red = Rgba([255, 0, 0, 255]);
        draw_rect_outline(&mut img, [2.0, 2.0, 4.0, 4.0], 1.0, red);
        assert_eq!(*img.get_pixel(2, 2), red);
        assert_eq!(*img.get_pixel(5, 2), red);
        assert_eq!(*img.get_pixel(2, 5), red);
        assert_eq!(*img.get_pixel(5, 5), red);
        // Interior stays untouched.
        assert_eq!(*img.get_pixel(3, 3), Rgba([0, 0, 0, 255]));

        // Out-of-bounds rect clips without panicking.
        let blue = Rgba([0, 0, 255, 255]);
        draw_rect_outline(&mut img, [-5.0, -5.0, 8.0, 8.0], 1.0, blue);
        assert_eq!(*img.get_pixel(2, 2), blue);
        assert_eq!(*img.get_pixel(0, 2), blue);
    }

    #[test]
    fn color_for_kind_distinguishes_controls_and_inputs() {
        assert_ne!(color_for_kind("button"), color_for_kind("text_field"));
        assert_ne!(color_for_kind("text"), color_for_kind("scroll_view"));
    }
}
