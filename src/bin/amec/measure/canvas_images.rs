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
        let (width, height, raw) = crate::visual::decode_rgba_sized(path)
            .map_err(|error| format!("--canvas-image `{id}` ({}): {error}", path.display()))?;
        let img = image::RgbaImage::from_raw(width, height, raw).ok_or_else(|| {
            format!(
                "--canvas-image `{id}` ({}): decoded buffer size mismatch",
                path.display()
            )
        })?;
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
        composite_one(snapshot, src, [x, y, w, h], eff_scale);
    }
    missing
}

/// Composites one canvas image clipped to the visible snapshot intersection so
/// oversized off-screen layout bounds never allocate an unbounded resize buffer.
fn composite_one(
    snapshot: &mut image::RgbaImage,
    src: &image::RgbaImage,
    [x, y, w, h]: [f32; 4],
    eff_scale: f32,
) {
    let dst_x = (x * eff_scale).round() as i64;
    let dst_y = (y * eff_scale).round() as i64;
    let dst_w = (w * eff_scale).round().max(0.0) as i64;
    let dst_h = (h * eff_scale).round().max(0.0) as i64;
    if dst_w == 0 || dst_h == 0 || src.width() == 0 || src.height() == 0 {
        return;
    }
    let snap_w = i64::from(snapshot.width());
    let snap_h = i64::from(snapshot.height());
    let vis_x0 = dst_x.max(0);
    let vis_y0 = dst_y.max(0);
    let vis_x1 = dst_x.saturating_add(dst_w).min(snap_w);
    let vis_y1 = dst_y.saturating_add(dst_h).min(snap_h);
    if vis_x1 <= vis_x0 || vis_y1 <= vis_y0 {
        return;
    }
    let vis_w = (vis_x1 - vis_x0) as u64;
    let vis_h = (vis_y1 - vis_y0) as u64;
    if vis_w > u64::from(crate::visual::MAX_IMAGE_DIMENSION)
        || vis_h > u64::from(crate::visual::MAX_IMAGE_DIMENSION)
        || vis_w.saturating_mul(vis_h) > crate::visual::MAX_IMAGE_PIXELS
    {
        return;
    }
    let (vis_w, vis_h) = (vis_w as u32, vis_h as u32);
    let src_w = src.width() as f64;
    let src_h = src.height() as f64;
    let sx0 = (((vis_x0 - dst_x) as f64) * src_w / dst_w as f64).floor() as u32;
    let sy0 = (((vis_y0 - dst_y) as f64) * src_h / dst_h as f64).floor() as u32;
    let sx1 = ((((vis_x1 - dst_x) as f64) * src_w / dst_w as f64).ceil() as u32)
        .clamp(sx0 + 1, src.width());
    let sy1 = ((((vis_y1 - dst_y) as f64) * src_h / dst_h as f64).ceil() as u32)
        .clamp(sy0 + 1, src.height());
    let (sw, sh) = (sx1 - sx0, sy1 - sy0);
    let cropped = image::imageops::crop_imm(src, sx0, sy0, sw, sh).to_image();
    let fitted = if sw == vis_w && sh == vis_h {
        cropped
    } else {
        image::imageops::resize(&cropped, vis_w, vis_h, image::imageops::FilterType::Triangle)
    };
    blit_rgba_alpha_over(snapshot, &fitted, vis_x0, vis_y0);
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

    #[test]
    fn composite_one_caps_huge_layout_bounds_to_snapshot_visible_area() {
        let mut snapshot = image::RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 255]));
        let src = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]));
        composite_one(&mut snapshot, &src, [0.0, 0.0, 1_000_000.0, 1_000_000.0], 1.0);
        assert_eq!(snapshot.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(snapshot.get_pixel(63, 63).0, [255, 0, 0, 255]);
    }

    #[test]
    fn composite_one_clips_partially_visible_canvas() {
        let mut snapshot = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
        let src = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 255, 0, 255]));
        composite_one(&mut snapshot, &src, [2.0, 2.0, 4.0, 4.0], 1.0);
        assert_eq!(snapshot.get_pixel(1, 1).0, [0, 0, 0, 255]);
        assert_eq!(snapshot.get_pixel(2, 2).0, [0, 255, 0, 255]);
        assert_eq!(snapshot.get_pixel(3, 3).0, [0, 255, 0, 255]);
    }

    #[test]
    fn load_canvas_images_rejects_oversized_dimensions() {
        let path = std::env::temp_dir().join(format!(
            "amec-canvas-image-oversized-{}.png",
            std::process::id()
        ));
        let image = image::RgbaImage::from_pixel(8193, 1, image::Rgba([0, 0, 0, 255]));
        image.save(&path).unwrap();
        let specs = vec![("huge".to_owned(), path.clone())];
        let err = load_canvas_images(&specs).unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert!(err.contains("huge"), "unexpected error: {err}");
    }
}
