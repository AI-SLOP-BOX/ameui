use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PixelRect {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct ResolvedMask {
    pub(crate) spec: String,
    pub(crate) kind: &'static str,
    pub(crate) requested: [f64; 4],
    pub(crate) clipped: Option<PixelRect>,
    pub(crate) empty: bool,
    pub(crate) out_of_bounds: bool,
    pub(crate) partially_out_of_bounds: bool,
    pub(crate) missing_target: bool,
}

pub(crate) struct MaskedComparison {
    pub(crate) total_pixels: u64,
    pub(crate) masked_pixels: u64,
    pub(crate) compared_pixels: u64,
    pub(crate) changed_pixels: u64,
    pub(crate) changed_ratio: f64,
    pub(crate) bounds: Option<[u32; 4]>,
    pub(crate) diff_image: image::RgbaImage,
    pub(crate) diagnostics: Vec<String>,
    pub(crate) excluded_regions: Vec<serde_json::Value>,
}

pub(crate) fn parse_rect_spec(raw: &str) -> Option<[f64; 4]> {
    let trimmed = raw.trim();
    let body = trimmed.strip_prefix("rect:").unwrap_or(trimmed);
    let parts: Vec<&str> = body.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        return None;
    }
    let x = parts[0].parse::<f64>().ok()?;
    let y = parts[1].parse::<f64>().ok()?;
    let w = parts[2].parse::<f64>().ok()?;
    let h = parts[3].parse::<f64>().ok()?;
    if [x, y, w, h].into_iter().all(f64::is_finite) {
        Some([x, y, w, h])
    } else {
        None
    }
}

fn clip_rect(requested: [f64; 4], img_w: u32, img_h: u32) -> (Option<PixelRect>, bool, bool, bool) {
    let [rx, ry, rw, rh] = requested;
    if rw <= 0.0 || rh <= 0.0 {
        return (None, true, false, false);
    }
    let x1 = rx;
    let y1 = ry;
    let x2 = rx + rw;
    let y2 = ry + rh;
    let max_x = f64::from(img_w);
    let max_y = f64::from(img_h);

    if x2 <= 0.0 || y2 <= 0.0 || x1 >= max_x || y1 >= max_y {
        return (None, false, true, false);
    }

    let partial = x1 < 0.0 || y1 < 0.0 || x2 > max_x || y2 > max_y;
    let cx1 = x1.max(0.0).floor() as u32;
    let cy1 = y1.max(0.0).floor() as u32;
    let cx2 = x2.min(max_x).ceil() as u32;
    let cy2 = y2.min(max_y).ceil() as u32;
    let cw = cx2.saturating_sub(cx1);
    let ch = cy2.saturating_sub(cy1);
    if cw == 0 || ch == 0 {
        return (None, true, false, partial);
    }
    (
        Some(PixelRect {
            x: cx1,
            y: cy1,
            width: cw,
            height: ch,
        }),
        false,
        false,
        partial,
    )
}

pub(crate) fn resolve_masks(
    specs: &[String],
    report: Option<&ame_ui::testing::HeadlessMeasurementReport>,
    scale: f32,
    img_w: u32,
    img_h: u32,
) -> Result<Vec<ResolvedMask>, String> {
    let mut out = Vec::with_capacity(specs.len());
    for spec in specs {
        if let Some([lx, ly, lw, lh]) = parse_rect_spec(spec) {
            let factor = if spec.trim().starts_with("rect:") || report.is_none() {
                1.0
            } else {
                f64::from(scale)
            };
            let requested = [lx * factor, ly * factor, lw * factor, lh * factor];
            let (clipped, empty, out_of_bounds, partially_out_of_bounds) =
                clip_rect(requested, img_w, img_h);
            out.push(ResolvedMask {
                spec: spec.clone(),
                kind: "rect",
                requested,
                clipped,
                empty,
                out_of_bounds,
                partially_out_of_bounds,
                missing_target: false,
            });
            continue;
        }

        let Some(rep) = report else {
            return Err(format!(
                "mask `{spec}` is not a `rect:X,Y,W,H` coordinate and requires `--ame FILE.ame` or `amec measure` to resolve a target selector"
            ));
        };

        let target_label = spec.trim();
        let matched: Vec<_> = rep
            .nodes
            .iter()
            .filter(|n| {
                n.label.as_deref() == Some(target_label)
                    || n.accessibility_name.as_deref() == Some(target_label)
            })
            .collect();
        if matched.is_empty() {
            out.push(ResolvedMask {
                spec: spec.clone(),
                kind: "selector",
                requested: [0.0, 0.0, 0.0, 0.0],
                clipped: None,
                empty: true,
                out_of_bounds: false,
                partially_out_of_bounds: false,
                missing_target: true,
            });
            continue;
        }

        for node in matched {
            let bounds = node
                .visual_bounds
                .or_else(|| node.geometry.as_ref().map(|g| g.bounds))
                .unwrap_or([0.0, 0.0, 0.0, 0.0]);
            let factor = if node.visual_bounds.is_some() {
                1.0
            } else {
                f64::from(scale)
            };
            let requested = [
                f64::from(bounds[0]) * factor,
                f64::from(bounds[1]) * factor,
                f64::from(bounds[2]) * factor,
                f64::from(bounds[3]) * factor,
            ];
            let (clipped, empty, out_of_bounds, partially_out_of_bounds) =
                clip_rect(requested, img_w, img_h);
            out.push(ResolvedMask {
                spec: spec.clone(),
                kind: "selector",
                requested,
                clipped,
                empty,
                out_of_bounds,
                partially_out_of_bounds,
                missing_target: false,
            });
        }
    }
    Ok(out)
}

fn rects_overlap(a: &PixelRect, b: &PixelRect) -> bool {
    let ax2 = a.x.saturating_add(a.width);
    let ay2 = a.y.saturating_add(a.height);
    let bx2 = b.x.saturating_add(b.width);
    let by2 = b.y.saturating_add(b.height);
    a.x < bx2 && b.x < ax2 && a.y < by2 && b.y < ay2
}

pub(crate) fn compare_images_with_masks(
    expected: &image::RgbaImage,
    actual: &image::RgbaImage,
    per_channel_threshold: u8,
    ignore_alpha: bool,
    masks: &[ResolvedMask],
) -> Result<MaskedComparison, String> {
    if expected.dimensions() != actual.dimensions() {
        return Err(format!(
            "snapshot sizes differ: {:?} vs {:?}",
            expected.dimensions(),
            actual.dimensions()
        ));
    }
    let (width, height) = expected.dimensions();
    let total_pixels = u64::from(width) * u64::from(height);
    let total_pixels_usize = usize::try_from(total_pixels)
        .map_err(|_| format!("snapshot dimensions {width}x{height} exceed addressable memory"))?;
    let mut masked_map = vec![false; total_pixels_usize];

    let mut diagnostics = Vec::new();
    let mut excluded_regions = Vec::with_capacity(masks.len());
    let mut active_rects: Vec<(usize, &PixelRect)> = Vec::new();

    for (idx, mask) in masks.iter().enumerate() {
        let mut status = "ok";
        if mask.missing_target {
            status = "missing_target";
            diagnostics.push(format!(
                "missing_target: `{}` matched no UI node",
                mask.spec
            ));
        } else if mask.empty {
            status = "empty";
            diagnostics.push(format!("empty: `{}` has zero area", mask.spec));
        } else if mask.out_of_bounds {
            status = "out_of_bounds";
            diagnostics.push(format!(
                "out_of_bounds: `{}` lies completely outside {}x{}",
                mask.spec, width, height
            ));
        } else if mask.partially_out_of_bounds {
            status = "partially_out_of_bounds";
            diagnostics.push(format!(
                "partially_out_of_bounds: `{}` extends outside {}x{} and was clamped",
                mask.spec, width, height
            ));
        }

        let mut region_pixels = 0u64;
        if let Some(rect) = mask.clipped.as_ref() {
            for (prev_idx, prev_rect) in &active_rects {
                if rects_overlap(prev_rect, rect) {
                    diagnostics.push(format!(
                        "overlapping: mask #{idx} (`{}`) overlaps mask #{prev_idx} (`{}`)",
                        mask.spec, masks[*prev_idx].spec
                    ));
                }
            }
            active_rects.push((idx, rect));
            for y in rect.y..rect.y.saturating_add(rect.height).min(height) {
                let row_off = (y as usize) * (width as usize);
                for x in rect.x..rect.x.saturating_add(rect.width).min(width) {
                    masked_map[row_off + (x as usize)] = true;
                    region_pixels += 1;
                }
            }
        }

        excluded_regions.push(serde_json::json!({
            "spec": mask.spec,
            "kind": mask.kind,
            "requested_rect": mask.requested,
            "clipped_rect": mask.clipped.as_ref().map(|r| [r.x, r.y, r.width, r.height]),
            "masked_pixels": region_pixels,
            "status": status,
        }));
    }

    let mut unique_diag = HashSet::new();
    diagnostics.retain(|d| unique_diag.insert(d.clone()));

    let mut masked_pixels = 0u64;
    let mut changed_pixels = 0u64;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, 0u32, 0u32);
    let mut diff_image = image::RgbaImage::new(width, height);
    let lanes = if ignore_alpha { 3 } else { 4 };

    for y in 0..height {
        let row_off = (y as usize) * (width as usize);
        for x in 0..width {
            if masked_map[row_off + (x as usize)] {
                masked_pixels += 1;
                diff_image.put_pixel(x, y, image::Rgba([40, 40, 60, 255]));
                continue;
            }
            let a = expected.get_pixel(x, y).0;
            let b = actual.get_pixel(x, y).0;
            let delta = (0..lanes).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
            if delta > per_channel_threshold {
                changed_pixels += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                diff_image.put_pixel(x, y, image::Rgba([255, 64, 64, 255]));
            } else {
                diff_image.put_pixel(x, y, image::Rgba([b[0] / 3, b[1] / 3, b[2] / 3, 255]));
            }
        }
    }

    let compared_pixels = total_pixels.saturating_sub(masked_pixels);
    let changed_ratio = if compared_pixels == 0 {
        0.0
    } else {
        changed_pixels as f64 / compared_pixels as f64
    };
    let bounds = if changed_pixels > 0 {
        Some([
            min_x,
            min_y,
            max_x.saturating_sub(min_x).saturating_add(1),
            max_y.saturating_sub(min_y).saturating_add(1),
        ])
    } else {
        None
    };

    Ok(MaskedComparison {
        total_pixels,
        masked_pixels,
        compared_pixels,
        changed_pixels,
        changed_ratio,
        bounds,
        diff_image,
        diagnostics,
        excluded_regions,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn measure_baseline_mask_ignores_dynamic_selector_region() {
        let dir = std::env::temp_dir().join(format!("amec-measure-mask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let baseline_path = dir.join("baseline.png");
        let ame_path = dir.join("clock.ame");

        let base_src = r#"
app VisualMaskProbe {
  window { title: "Visual mask probe" size: 320, 200 min_size: 240, 160 }
  theme dark;
  bind clock: String = "00:00:01:12";
  action play;
  view {
    VStack(spacing: 8) {
      Text("Preview")
      Text("{clock}")
      Button("Play", action: play)
    }
  }
}
"#;
        std::fs::write(&ame_path, base_src).unwrap();

        // Approve baseline with initial clock value.
        let rt1 = ame_ui::lang::compile("clock.ame", base_src).unwrap();
        crate::measure::run(
            ame_path.display().to_string(),
            base_src.to_owned(),
            rt1,
            1.0,
            vec![
                "--approve-baseline".into(),
                baseline_path.display().to_string(),
                "--output".into(),
                "quiet".into(),
            ],
        )
        .unwrap();

        // Change the clock binding; without mask it fails, with --mask it passes.
        let changed_src = base_src.replace("00:00:01:12", "99:59:59:99");
        let rt2 = ame_ui::lang::compile("clock.ame", &changed_src).unwrap();
        assert!(
            crate::measure::run(
                ame_path.display().to_string(),
                changed_src.clone(),
                rt2,
                1.0,
                vec![
                    "--baseline".into(),
                    baseline_path.display().to_string(),
                    "--output".into(),
                    "quiet".into(),
                ],
            )
            .is_err()
        );

        let rt3 = ame_ui::lang::compile("clock.ame", &changed_src).unwrap();
        let ok = crate::measure::run(
            ame_path.display().to_string(),
            changed_src,
            rt3,
            1.0,
            vec![
                "--baseline".into(),
                baseline_path.display().to_string(),
                "--mask".into(),
                "99:59:59:99".into(),
                "--output".into(),
                "quiet".into(),
            ],
        );
        assert!(ok.is_ok(), "expected masked baseline check to pass: {ok:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
