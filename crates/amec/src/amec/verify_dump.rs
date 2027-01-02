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

fn evaluate_report(report: VerifyDumpReport) -> (serde_json::Value, Result<(), String>) {
    let VerifyDumpReport {
        viewport,
        nodes,
        overflows,
        paint_clips,
        text_rasters,
    } = report;
    let nodes_empty = nodes.is_empty();
    let nodes: Vec<ame_ui::testing::HeadlessNodeMeasurement> = nodes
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
    let overflow_count = overflows.len();
    let paint_clip_count = paint_clips.len();
    let clipped_text_pixels = text_rasters
        .iter()
        .fold(0u64, |acc, r| acc.saturating_add(r.clipped_pixels));
    let missing_glyphs = text_rasters
        .iter()
        .fold(0u64, |acc, r| acc.saturating_add(r.missing_glyphs));
    let quality = ame_ui::layout_quality::analyze(&nodes);
    let default_gap_count = quality.default_gap_overconstrained.len();
    let mut failure_reasons = Vec::new();
    if nodes_empty {
        failure_reasons.push("layout dump contains no nodes".to_owned());
    }
    if viewport[0] == 0 || viewport[1] == 0 {
        failure_reasons.push(format!(
            "layout dump viewport has zero dimension: {}x{}",
            viewport[0], viewport[1]
        ));
    }
    if overflow_count > 0 {
        failure_reasons.push(format!("{overflow_count} layout overflow(s)"));
    }
    if paint_clip_count > 0 {
        failure_reasons.push(format!("{paint_clip_count} paint clip(s)"));
    }
    if clipped_text_pixels > 0 {
        failure_reasons.push(format!("{clipped_text_pixels} clipped text pixel(s)"));
    }
    if missing_glyphs > 0 {
        failure_reasons.push(format!("{missing_glyphs} missing glyph(s)"));
    }
    if default_gap_count > 0 {
        failure_reasons.push(format!(
            "{default_gap_count} over-constrained default gap(s)"
        ));
    }
    let passed = failure_reasons.is_empty();
    let summary = serde_json::json!({
        "passed": passed,
        "viewport": viewport,
        "node_count": nodes.len(),
        "overflow_count": overflow_count,
        "paint_clip_count": paint_clip_count,
        "clipped_text_pixels": clipped_text_pixels,
        "missing_glyphs": missing_glyphs,
        "failure_reasons": failure_reasons,
        "layout_quality": quality,
    });
    let result = if passed {
        Ok(())
    } else {
        Err(format!(
            "layout dump failed verification: {}",
            failure_reasons.join("; ")
        ))
    };
    (summary, result)
}

pub(crate) fn run(path: &str) -> Result<(), String> {
    let raw = crate::io_guard::read_text_bounded(
        std::path::Path::new(path),
        crate::io_guard::MAX_TEXT_BYTES,
    )
    .map_err(|e| format!("failed to read `{path}`: {e}"))?;
    let report: VerifyDumpReport =
        serde_json::from_str(&raw).map_err(|e| format!("invalid layout dump `{path}`: {e}"))?;
    let (summary, result) = evaluate_report(report);
    println!(
        "{}",
        serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(raw: &str) -> VerifyDumpReport {
        serde_json::from_str(raw).expect("dump fixture parses")
    }

    #[test]
    fn empty_layout_dump_fails_with_reason() {
        let (summary, result) = evaluate_report(parse(r#"{"viewport":[1280,800]}"#));
        assert_eq!(summary["passed"], false);
        assert_eq!(summary["node_count"], 0);
        let err = result.expect_err("empty dump must not pass");
        assert!(err.contains("no nodes"), "{err}");
    }

    #[test]
    fn zero_viewport_fails_even_with_nodes() {
        let raw = r#"{
            "viewport": [0, 800],
            "nodes": [{
                "id": 1,
                "identity": {"segments": []},
                "kind": "text",
                "label": "hello"
            }]
        }"#;
        let (summary, result) = evaluate_report(parse(raw));
        assert_eq!(summary["passed"], false);
        assert_eq!(summary["node_count"], 1);
        let err = result.expect_err("zero viewport must not pass");
        assert!(err.contains("zero dimension"), "{err}");
    }

    #[test]
    fn valid_layout_dump_passes() {
        let raw = r#"{
            "viewport": [800, 600],
            "nodes": [{
                "id": 1,
                "identity": {"segments": []},
                "kind": "text",
                "label": "hello"
            }]
        }"#;
        let (summary, result) = evaluate_report(parse(raw));
        assert_eq!(summary["passed"], true);
        assert!(result.is_ok());
    }

    #[test]
    fn text_raster_totals_saturate_instead_of_overflowing() {
        let raw = r#"{
            "viewport": [800, 600],
            "nodes": [{
                "id": 1,
                "identity": {"segments": []},
                "kind": "text",
                "label": "hello"
            }],
            "text_rasters": [
                {
                    "node": 1,
                    "raster_size": [10, 10],
                    "ink_pixels": 1,
                    "clipped_pixels": 18446744073709551615,
                    "missing_glyphs": 18446744073709551615
                },
                {
                    "node": 1,
                    "raster_size": [10, 10],
                    "ink_pixels": 1,
                    "clipped_pixels": 10,
                    "missing_glyphs": 10
                }
            ]
        }"#;
        let (summary, result) = evaluate_report(parse(raw));
        assert_eq!(summary["clipped_text_pixels"], u64::MAX);
        assert_eq!(summary["missing_glyphs"], u64::MAX);
        let err = result.expect_err("clipped/overflowing rasters must fail");
        assert!(err.contains("clipped text pixel"), "{err}");
    }
}
