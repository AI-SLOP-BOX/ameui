use std::fs;

#[derive(serde::Deserialize)]
struct VerifyDumpReport {
    viewport: [u32; 2],
    #[serde(default)]
    nodes: Vec<VerifyDumpNode>,
    #[serde(default)]
    overflows: Vec<ame_ui::testing::LayoutOverflow>,
    #[serde(default)]
    paint_clips: Vec<ame_ui::testing::PaintClip>,
    #[serde(default)]
    text_rasters: Vec<ame_ui::testing::TextRasterMeasurement>,
}

#[derive(serde::Deserialize)]
struct VerifyDumpNode {
    id: ame_ui::view::ViewId,
    identity: ame_ui::view::NodePath,
    kind: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    accessibility_name: Option<String>,
    #[serde(default)]
    geometry: Option<ame_ui::testing::LayoutMetrics>,
    #[serde(default)]
    visual_bounds: Option<[f32; 4]>,
    #[serde(default)]
    text_baseline: Option<f32>,
    #[serde(default)]
    paint_centered: bool,
}

pub(crate) fn run(path: &str) -> Result<(), String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("failed to read `{path}`: {e}"))?;
    let report: VerifyDumpReport =
        serde_json::from_str(&raw).map_err(|e| format!("invalid layout dump `{path}`: {e}"))?;
    let nodes: Vec<ame_ui::testing::HeadlessNodeMeasurement> = report
        .nodes
        .into_iter()
        .map(|n| ame_ui::testing::HeadlessNodeMeasurement {
            id: n.id,
            identity: n.identity,
            kind: n.kind,
            label: n.label,
            accessibility_name: n.accessibility_name,
            geometry: n.geometry,
            visual_bounds: n.visual_bounds,
            animation: None,
            animation_progress: None,
            adaptive_grid: None,
            text_baseline: n.text_baseline,
            paint_centered: n.paint_centered,
            input_text: None,
        })
        .collect();
    let overflow_count = report.overflows.len();
    let paint_clip_count = report.paint_clips.len();
    let clipped_text_pixels: u64 = report.text_rasters.iter().map(|r| r.clipped_pixels).sum();
    let missing_glyphs: u64 = report.text_rasters.iter().map(|r| r.missing_glyphs).sum();
    let quality = ame_ui::layout_quality::analyze(&nodes);
    let default_gap_count = quality.default_gap_overconstrained.len();
    let passed = overflow_count == 0
        && paint_clip_count == 0
        && clipped_text_pixels == 0
        && missing_glyphs == 0
        && default_gap_count == 0;
    let summary = serde_json::json!({
        "passed": passed,
        "viewport": report.viewport,
        "overflow_count": overflow_count,
        "paint_clip_count": paint_clip_count,
        "clipped_text_pixels": clipped_text_pixels,
        "missing_glyphs": missing_glyphs,
        "layout_quality": quality,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?
    );
    if passed { Ok(()) } else { Err(String::new()) }
}
