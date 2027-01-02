//! Headless CPU-vs-GPU text & emoji render parity probe for `amec measure`.
//!
//! Native windows enable `gpu_glyph_text = true` (`vello::Scene::draw_glyphs`),
//! while headless `UiTestHarness` defaults to `false` (CPU `ImageData` raster).
//! `--probe-render-parity` renders the exact same tree under both modes and
//! inspects the resulting PNG pixels per text-bearing node so silent blanking
//! (especially on emojis / mixed scripts) or baseline shifts are caught in CLI.

use ame_ui::testing::{HeadlessMeasurementReport, UiTestHarness};

fn is_emoji_char(ch: char) -> bool {
    let cp = ch as u32;
    (0x1F300..=0x1FAFF).contains(&cp)
        || (0x2600..=0x27BF).contains(&cp)
        || (0xFE00..=0xFE0F).contains(&cp)
}

fn is_text_render_kind(kind: &str) -> bool {
    matches!(
        kind,
        "text"
            | "text_sized"
            | "text_weighted"
            | "caption"
            | "title"
            | "button"
            | "selectable_text"
            | "markdown"
            | "text_field"
            | "text_area"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InkClassification {
    blank_in_gpu: bool,
    blank_in_cpu: bool,
    blank_in_both: bool,
}

fn classify_ink(cpu_ink: u64, gpu_ink: u64) -> InkClassification {
    InkClassification {
        blank_in_gpu: cpu_ink > 0 && gpu_ink == 0,
        blank_in_cpu: cpu_ink == 0 && gpu_ink > 0,
        blank_in_both: cpu_ink == 0 && gpu_ink == 0,
    }
}

fn channel_diff(a: [u8; 4], b: [u8; 4]) -> u8 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2]))
}

fn sample_local_bg(img: &image::RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> [u8; 4] {
    let corners = [
        img.get_pixel(x0, y0).0,
        img.get_pixel(x1.saturating_sub(1), y0).0,
        img.get_pixel(x0, y1.saturating_sub(1)).0,
        img.get_pixel(x1.saturating_sub(1), y1.saturating_sub(1)).0,
    ];
    let mut best = corners[0];
    let mut best_score = u32::MAX;
    for c in corners {
        let score: u32 = corners
            .iter()
            .map(|other| u32::from(channel_diff(c, *other)))
            .sum();
        if score < best_score {
            best_score = score;
            best = c;
        }
    }
    best
}

fn measure_ink_in_rect(
    img: &image::RgbaImage,
    bg: [u8; 4],
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) -> (u64, Option<[f64; 2]>) {
    let mut count = 0u64;
    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    for py in y0..y1 {
        for px in x0..x1 {
            let px_rgba = img.get_pixel(px, py).0;
            if channel_diff(px_rgba, bg) > 16 {
                count += 1;
                sum_x += f64::from(px);
                sum_y += f64::from(py);
            }
        }
    }
    let centroid = (count > 0).then(|| [sum_x / count as f64, sum_y / count as f64]);
    (count, centroid)
}

pub(super) fn probe_render_parity(
    harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>,
    report: &HeadlessMeasurementReport,
) -> serde_json::Value {
    let was_gpu = harness.gpu_glyph_text_enabled();
    harness.set_gpu_glyph_text(false);
    let cpu_res = harness.capture_snapshot();
    harness.set_gpu_glyph_text(true);
    let gpu_res = harness.capture_snapshot();
    harness.set_gpu_glyph_text(was_gpu);

    let (cpu_img, gpu_img) = match (cpu_res, gpu_res) {
        (Ok(cpu), Ok(gpu)) => (cpu, gpu),
        (cpu, gpu) => {
            let mut details = Vec::new();
            if let Err(err) = cpu {
                details.push(format!("cpu: {err}"));
            }
            if let Err(err) = gpu {
                details.push(format!("gpu: {err}"));
            }
            let message = if details.is_empty() {
                "failed to capture CPU and/or GPU snapshot".to_owned()
            } else {
                format!(
                    "failed to capture CPU and/or GPU snapshot ({})",
                    details.join("; ")
                )
            };
            return serde_json::json!({
                "kind": "render_parity",
                "passed": false,
                "error": message,
            });
        }
    };

    let img_w = cpu_img.width().min(gpu_img.width());
    let img_h = cpu_img.height().min(gpu_img.height());
    let scale = if report.scale_factor.is_finite() && report.scale_factor > 0.0 {
        f64::from(report.scale_factor)
    } else {
        1.0
    };

    let mut nodes_checked = 0usize;
    let mut blank_in_gpu = Vec::new();
    let mut blank_in_cpu = Vec::new();
    let mut blank_in_both = Vec::new();
    let mut centroid_mismatches = Vec::new();
    let mut emoji_nodes_checked = 0usize;
    let mut emoji_blank = Vec::new();

    for node in &report.nodes {
        let Some(label) = node.label.as_deref().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        if !is_text_render_kind(node.kind.as_str()) {
            continue;
        }
        let Some(geom) = node.geometry else {
            continue;
        };
        if geom.bounds[2] < 4.0 || geom.bounds[3] < 4.0 {
            continue;
        }
        let x0 = ((f64::from(geom.bounds[0]) * scale).floor().max(0.0) as u32).min(img_w);
        let y0 = ((f64::from(geom.bounds[1]) * scale).floor().max(0.0) as u32).min(img_h);
        let x1 = ((f64::from(geom.bounds[0] + geom.bounds[2]) * scale)
            .ceil()
            .max(0.0) as u32)
            .min(img_w);
        let y1 = ((f64::from(geom.bounds[1] + geom.bounds[3]) * scale)
            .ceil()
            .max(0.0) as u32)
            .min(img_h);
        if x1 <= x0 + 2 || y1 <= y0 + 2 {
            continue;
        }

        nodes_checked += 1;
        let bg = sample_local_bg(&cpu_img, x0, y0, x1, y1);
        let (cpu_ink, cpu_center) = measure_ink_in_rect(&cpu_img, bg, x0, y0, x1, y1);
        let (gpu_ink, gpu_center) = measure_ink_in_rect(&gpu_img, bg, x0, y0, x1, y1);

        let ink = classify_ink(cpu_ink, gpu_ink);
        if ink.blank_in_gpu {
            blank_in_gpu.push(serde_json::json!({
                "node": node.id.0,
                "label": label,
                "cpu_ink": cpu_ink,
            }));
        }
        if ink.blank_in_cpu {
            blank_in_cpu.push(serde_json::json!({
                "node": node.id.0,
                "label": label,
                "gpu_ink": gpu_ink,
            }));
        }
        if ink.blank_in_both {
            blank_in_both.push(serde_json::json!({
                "node": node.id.0,
                "label": label,
                "kind": node.kind,
            }));
        }
        if label.chars().any(is_emoji_char) {
            emoji_nodes_checked += 1;
            if cpu_ink == 0 || gpu_ink == 0 {
                emoji_blank.push(serde_json::json!({
                    "node": node.id.0,
                    "label": label,
                    "cpu_ink": cpu_ink,
                    "gpu_ink": gpu_ink,
                }));
            }
        }
        if let (Some(c_pt), Some(g_pt)) = (cpu_center, gpu_center) {
            let dx = (c_pt[0] - g_pt[0]).abs();
            let dy = (c_pt[1] - g_pt[1]).abs();
            let tol = 3.5 * scale;
            if dx > tol || dy > tol {
                centroid_mismatches.push(serde_json::json!({
                    "node": node.id.0,
                    "label": label,
                    "dx_px": dx,
                    "dy_px": dy,
                }));
            }
        }
    }

    let total_pixels = u64::from(img_w) * u64::from(img_h);
    let mut changed_pixels = 0u64;
    let mut exact_diff_pixels = 0u64;
    let mut max_channel_delta = 0u8;
    for py in 0..img_h {
        for px in 0..img_w {
            let delta = channel_diff(cpu_img.get_pixel(px, py).0, gpu_img.get_pixel(px, py).0);
            if delta > 0 {
                exact_diff_pixels += 1;
                max_channel_delta = max_channel_delta.max(delta);
            }
            if delta > 16 {
                changed_pixels += 1;
            }
        }
    }
    let changed_ratio = if total_pixels > 0 {
        changed_pixels as f64 / total_pixels as f64
    } else {
        0.0
    };

    let passed = nodes_checked > 0
        && blank_in_gpu.is_empty()
        && blank_in_cpu.is_empty()
        && blank_in_both.is_empty()
        && centroid_mismatches.is_empty()
        && emoji_blank.is_empty();
    serde_json::json!({
        "kind": "render_parity",
        "nodes_checked": nodes_checked,
        "blank_in_gpu_count": blank_in_gpu.len(),
        "blank_in_gpu": blank_in_gpu,
        "blank_in_cpu_count": blank_in_cpu.len(),
        "blank_in_cpu": blank_in_cpu,
        "blank_in_both_count": blank_in_both.len(),
        "blank_in_both": blank_in_both,
        "centroid_mismatch_count": centroid_mismatches.len(),
        "centroid_mismatches": centroid_mismatches,
        "emoji_nodes_checked": emoji_nodes_checked,
        "emoji_blank_count": emoji_blank.len(),
        "emoji_blank": emoji_blank,
        "cpu_vs_gpu_changed_pixels": changed_pixels,
        "cpu_vs_gpu_exact_diff_pixels": exact_diff_pixels,
        "cpu_vs_gpu_max_channel_delta": max_channel_delta,
        "cpu_vs_gpu_changed_ratio": changed_ratio,
        "passed": passed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_emoji_char_classifies_ranges() {
        assert!(is_emoji_char('😀'));
        assert!(is_emoji_char('🚀'));
        assert!(is_emoji_char('✓'));
        assert!(is_emoji_char('\u{FE0F}'));
        assert!(!is_emoji_char('A'));
        assert!(!is_emoji_char('あ'));
        assert!(!is_emoji_char(' '));
    }

    #[test]
    fn channel_diff_uses_max_rgb_delta() {
        assert_eq!(channel_diff([10, 20, 30, 0], [10, 20, 30, 255]), 0);
        assert_eq!(channel_diff([10, 20, 30, 255], [15, 50, 28, 255]), 30);
    }

    #[test]
    fn sample_local_bg_picks_majority_corner() {
        let bg = image::Rgba([240, 240, 240, 255]);
        let outlier = image::Rgba([0, 0, 0, 255]);
        let mut img = image::RgbaImage::from_pixel(4, 4, bg);
        img.put_pixel(3, 3, outlier);
        assert_eq!(sample_local_bg(&img, 0, 0, 4, 4), bg.0);
    }

    #[test]
    fn classify_ink_catches_cpu_only_and_both_blank_cases() {
        let blank_gpu = classify_ink(10, 0);
        assert!(blank_gpu.blank_in_gpu);
        assert!(!blank_gpu.blank_in_cpu);
        assert!(!blank_gpu.blank_in_both);

        let blank_cpu = classify_ink(0, 10);
        assert!(!blank_cpu.blank_in_gpu);
        assert!(blank_cpu.blank_in_cpu);
        assert!(!blank_cpu.blank_in_both);

        let both_blank = classify_ink(0, 0);
        assert!(!both_blank.blank_in_gpu);
        assert!(!both_blank.blank_in_cpu);
        assert!(both_blank.blank_in_both);

        let visible = classify_ink(5, 5);
        assert!(!visible.blank_in_gpu);
        assert!(!visible.blank_in_cpu);
        assert!(!visible.blank_in_both);
    }

    #[test]
    fn text_input_kinds_are_included_in_render_parity() {
        assert!(is_text_render_kind("text_field"));
        assert!(is_text_render_kind("text_area"));
        assert!(is_text_render_kind("text"));
        assert!(!is_text_render_kind("rect"));
    }

    #[test]
    fn measure_ink_in_rect_counts_and_computes_centroid() {
        let bg = image::Rgba([255, 255, 255, 255]);
        let ink = image::Rgba([0, 0, 0, 255]);
        let img_empty = image::RgbaImage::from_pixel(6, 6, bg);
        assert_eq!(measure_ink_in_rect(&img_empty, bg.0, 0, 0, 6, 6), (0, None));

        let mut img = image::RgbaImage::from_pixel(6, 6, bg);
        img.put_pixel(2, 1, ink);
        img.put_pixel(4, 3, ink);
        let (count, centroid) = measure_ink_in_rect(&img, bg.0, 0, 0, 6, 6);
        assert_eq!(count, 2);
        let center = centroid.expect("centroid should be present");
        assert!((center[0] - 3.0).abs() < 1e-9);
        assert!((center[1] - 2.0).abs() < 1e-9);
    }
}
