//! Helpers for compositing host-supplied PNG images into `Canvas("<id>")` slots during `amec measure`.

use std::path::PathBuf;

/// Parses `--canvas-image ID=PATH.png` into `(canvas_id, image_path)`.
pub(crate) fn parse_canvas_image_spec(raw: &str) -> Result<(String, PathBuf), String> {
    let (id, path) = raw
        .split_once('=')
        .ok_or_else(|| format!("--canvas-image must be ID=PATH (got `{raw}`)"))?;
    let id = id.trim();
    let path = path.trim();
    if id.is_empty() {
        return Err("--canvas-image ID cannot be empty".into());
    }
    if path.is_empty() {
        return Err("--canvas-image PATH cannot be empty".into());
    }
    Ok((id.to_owned(), PathBuf::from(path)))
}

/// Loads each `(canvas_id, path)` image as RGBA8.
pub(crate) fn load_canvas_images(
    specs: &[(String, PathBuf)],
) -> Result<Vec<(String, image::RgbaImage)>, String> {
    let mut loaded = Vec::with_capacity(specs.len());
    for (id, path) in specs {
        let img = image::open(path)
            .map_err(|error| format!("--canvas-image `{id}` ({}): {error}", path.display()))?
            .to_rgba8();
        loaded.push((id.clone(), img));
    }
    Ok(loaded)
}

/// Alpha-over composites `src` into `dst` at `(dst_x, dst_y)`, clipping safely to `dst` bounds.
pub(crate) fn blit_rgba_alpha_over(
    dst: &mut image::RgbaImage,
    src: &image::RgbaImage,
    dst_x: i64,
    dst_y: i64,
) {
    let dw = dst.width() as i64;
    let dh = dst.height() as i64;
    let sw = src.width() as i64;
    let sh = src.height() as i64;
    for sy in 0..sh {
        let ty = dst_y + sy;
        if ty < 0 || ty >= dh {
            continue;
        }
        for sx in 0..sw {
            let tx = dst_x + sx;
            if tx < 0 || tx >= dw {
                continue;
            }
            let sp = src.get_pixel(sx as u32, sy as u32).0;
            let sa = f32::from(sp[3]) / 255.0;
            if sa <= 0.0 {
                continue;
            }
            if sa >= 1.0 {
                dst.put_pixel(tx as u32, ty as u32, image::Rgba(sp));
                continue;
            }
            let dp = dst.get_pixel(tx as u32, ty as u32).0;
            let inv = 1.0 - sa;
            let blend = |s: u8, d: u8| -> u8 {
                (f32::from(s) * sa + f32::from(d) * inv)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            let out_a = (sa + (f32::from(dp[3]) / 255.0) * inv).clamp(0.0, 1.0);
            dst.put_pixel(
                tx as u32,
                ty as u32,
                image::Rgba([
                    blend(sp[0], dp[0]),
                    blend(sp[1], dp[1]),
                    blend(sp[2], dp[2]),
                    (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }
}

/// Composites all supplied canvas images onto `snapshot` using resolved `Canvas` layout bounds.
/// Returns a list of canvas IDs that could not be found in the view tree.
pub(crate) fn composite_canvas_images<A: ame_ui::app::App>(
    snapshot: &mut image::RgbaImage,
    harness: &ame_ui::testing::UiTestHarness<A>,
    scale: f32,
    canvas_images: &[(String, image::RgbaImage)],
) -> Vec<String> {
    let eff_scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let mut missing = Vec::new();
    for (id, src) in canvas_images {
        let Ok(bounds) = ame_ui::testing::resolve_canvas_bounds_any(harness, id) else {
            missing.push(id.clone());
            continue;
        };
        let [x, y, w, h] = bounds;
        if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
            missing.push(id.clone());
            continue;
        }
        let dst_x = (x * eff_scale).round() as i64;
        let dst_y = (y * eff_scale).round() as i64;
        let dst_w = (w * eff_scale).round().max(0.0) as u32;
        let dst_h = (h * eff_scale).round().max(0.0) as u32;
        if dst_w == 0 || dst_h == 0 {
            continue;
        }
        let fitted = if src.width() == dst_w && src.height() == dst_h {
            src.clone()
        } else {
            image::imageops::resize(src, dst_w, dst_h, image::imageops::FilterType::Triangle)
        };
        blit_rgba_alpha_over(snapshot, &fitted, dst_x, dst_y);
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_canvas_image_spec_validates_id_and_path() {
        let (id, path) = parse_canvas_image_spec("kagari.viewport=out/vp.png").unwrap();
        assert_eq!(id, "kagari.viewport");
        assert_eq!(path, PathBuf::from("out/vp.png"));
        assert!(parse_canvas_image_spec("missing_equals.png").is_err());
        assert!(parse_canvas_image_spec("=out.png").is_err());
        assert!(parse_canvas_image_spec("id=").is_err());
    }

    #[test]
    fn blit_rgba_alpha_over_clips_and_blends() {
        let mut dst = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
        let src = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 128]));
        blit_rgba_alpha_over(&mut dst, &src, 2, 2);
        // Outside blit stays untouched black.
        assert_eq!(dst.get_pixel(0, 0).0, [0, 0, 0, 255]);
        // Inside blit is alpha-blended red over black (~128).
        let p = dst.get_pixel(2, 2).0;
        assert!(p[0] > 120 && p[0] < 136);
        assert_eq!(p[1], 0);
        assert_eq!(p[3], 255);
    }
}
