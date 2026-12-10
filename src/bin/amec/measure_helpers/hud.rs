/// REQ-448: turn the painted (`visual_bounds`) nodes of a headless report into
/// library HUD nodes. Layout boxes are intentionally ignored: spacing lines
/// must describe what was actually painted after presentation transforms.
fn hud_nodes_from_report(report: &serde_json::Value) -> Vec<ame_ui::inspect_hud::HudNode> {
    use ame_ui::inspect_hud::{HudNode, PaintedBounds};

    let Some(nodes) = report.get("nodes").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let identity_key = |value: &serde_json::Value| value.to_string();
    let parent_identity = |value: &serde_json::Value| -> Option<serde_json::Value> {
        let mut parent = value.clone();
        let segments = parent.get_mut("segments")?.as_array_mut()?;
        if segments.is_empty() {
            return None;
        }
        segments.pop();
        Some(parent)
    };
    let ids_by_identity: std::collections::HashMap<String, String> = nodes
        .iter()
        .filter_map(|node| {
            let identity = node.get("identity")?;
            let id = node
                .get("id")
                .and_then(serde_json::Value::as_u64)
                .map(|id| id.to_string())
                .unwrap_or_else(|| identity_key(identity));
            Some((identity_key(identity), id))
        })
        .collect();
    nodes
        .iter()
        .filter_map(|node| {
            let bounds = node.get("visual_bounds")?.as_array()?;
            let [x, y, width, height] = bounds.as_slice() else {
                return None;
            };
            let bounds = PaintedBounds::new(
                x.as_f64()? as f32,
                y.as_f64()? as f32,
                width.as_f64()? as f32,
                height.as_f64()? as f32,
            );
            let identity = node.get("identity");
            let parent_id = identity
                .and_then(parent_identity)
                .and_then(|parent| ids_by_identity.get(&identity_key(&parent)).cloned());
            Some(HudNode {
                id: node
                    .get("id")
                    .and_then(serde_json::Value::as_u64)
                    .map(|id| id.to_string())
                    .or_else(|| identity.map(identity_key))
                    .unwrap_or_default(),
                label: node
                    .get("label")
                    .and_then(serde_json::Value::as_str)
                    .or_else(|| node.get("kind").and_then(serde_json::Value::as_str))
                    .unwrap_or("node")
                    .to_owned(),
                bounds,
                parent_id,
            })
        })
        .collect()
}

/// Frame timing derived from the measurement data already present in the
/// report output. Headless runs have no GPU timestamp query, so the GPU field
/// carries a CPU wall-time proxy and says so in `gpu_timing_source`.
pub(super) fn hud_frame_timing(
    frame_budget: &serde_json::Value,
    frames_summary: Option<&serde_json::Value>,
) -> ame_ui::inspect_hud::FrameTiming {
    use ame_ui::inspect_hud::{FrameTiming, GPU_TIMING_HEADLESS_PROXY};

    let budget_ms = frame_budget["budget_ms"].as_f64();
    // A static `measure` run has no frame observation; fall back to a clearly
    // labelled nominal display-refresh budget instead of claiming a fake FPS.
    let Some(measured_ms) = frame_budget["max_ms"]
        .as_f64()
        .filter(|value| *value > 0.0 && value.is_finite())
    else {
        return FrameTiming::unmeasured_budget(budget_ms);
    };
    let fps = frames_summary
        .and_then(|summary| summary["fps"].as_f64())
        .filter(|value| *value > 0.0 && value.is_finite())
        .unwrap_or(0.0);
    FrameTiming::new(
        fps,
        measured_ms,
        measured_ms,
        measured_ms,
        budget_ms,
        "headless_measurement_report",
        GPU_TIMING_HEADLESS_PROXY,
    )
}

/// Gate the whole HUD payload on the inspect flag. Disabled mode must produce
/// `null` (absent) rather than a zeroed/empty metadata object.
pub(super) fn hud_or_null(
    enabled: bool,
    build: impl FnOnce() -> serde_json::Value,
) -> serde_json::Value {
    if enabled {
        build()
    } else {
        serde_json::Value::Null
    }
}

/// Build a report-only spacing/frame-budget HUD from a single serialized
/// `HeadlessMeasurementReport`. No new GPU painting is performed: every value
/// is derived from geometry that the existing measurement report already
/// contains. Margin/spacing values are the inset between a node's bounds and
/// its parent bounds, expressed in logical pixels (`[x, y, width, height]`).
pub(crate) fn build_inspect_hud(
    report: &serde_json::Value,
    frame_budget: &serde_json::Value,
    frame_timing: &ame_ui::inspect_hud::FrameTiming,
) -> serde_json::Value {
    let nodes = report.get("nodes").and_then(serde_json::Value::as_array);
    let total_nodes = nodes.map_or(0, Vec::len);
    let mut hud_nodes = Vec::new();
    let mut nodes_with_spacing = 0usize;
    if let Some(nodes) = nodes {
        for node in nodes.iter().take(512) {
            let geometry = node.get("geometry");
            let bounds = geometry.and_then(|geometry| geometry.get("bounds"));
            let parent_bounds = geometry.and_then(|geometry| geometry.get("parent_bounds"));
            let spacing = bounds.zip(parent_bounds).and_then(|(bounds, parent)| {
                let (bounds, parent) = (bounds.as_array()?, parent.as_array()?);
                if bounds.len() < 4 || parent.len() < 4 {
                    return None;
                }
                let number = |value: &serde_json::Value| value.as_f64().unwrap_or(0.0);
                let left = number(&bounds[0]) - number(&parent[0]);
                let top = number(&bounds[1]) - number(&parent[1]);
                let right = number(&parent[0]) + number(&parent[2])
                    - number(&bounds[0])
                    - number(&bounds[2]);
                let bottom = number(&parent[1]) + number(&parent[3])
                    - number(&bounds[1])
                    - number(&bounds[3]);
                Some(serde_json::json!({
                    "left": left,
                    "top": top,
                    "right": right,
                    "bottom": bottom,
                }))
            });
            if spacing.as_ref().is_some_and(|spacing| {
                ["left", "top", "right", "bottom"].iter().any(|key| {
                    spacing[key]
                        .as_f64()
                        .is_some_and(|value| value.abs() > 0.01)
                })
            }) {
                nodes_with_spacing += 1;
            }
            hud_nodes.push(serde_json::json!({
                "id": node.get("id").cloned().unwrap_or(serde_json::Value::Null),
                "label": node.get("label").cloned().unwrap_or(serde_json::Value::Null),
                "kind": node.get("kind").cloned().unwrap_or(serde_json::Value::Null),
                "bounds": bounds.cloned().unwrap_or(serde_json::Value::Null),
                "parent_bounds": parent_bounds.cloned().unwrap_or(serde_json::Value::Null),
                "spacing": spacing.unwrap_or(serde_json::Value::Null),
            }));
        }
    }
    // REQ-448: the library builder supplies inter-element distances and frame
    // timing. Legacy `spacing`/`frame_budget` fields remain for older clients.
    let painted_nodes = hud_nodes_from_report(report);
    let metadata = serde_json::to_value(
        ame_ui::inspect_hud::InspectHudMetadata::build(&painted_nodes, *frame_timing, None, true)
            .expect("inspect HUD metadata must exist when inspect mode is on"),
    )
    .unwrap_or(serde_json::Value::Null);
    serde_json::json!({
        "enabled": true,
        "source": "existing_measurement_report",
        "hud_source": ame_ui::inspect_hud::INSPECT_HUD_SOURCE,
        "overlay": "report_only",
        "painted": false,
        "node_count": total_nodes,
        "nodes_with_spacing": nodes_with_spacing,
        "nodes": hud_nodes,
        "distances": metadata["distances"],
        "frame_timing": metadata["frame_timing"],
        "frame_budget": frame_budget,
        "note": "report-only HUD data derived from the headless measurement report; no visual overlay is painted",
    })
}

/// Aggregate the per-viewport HUDs when a measurement spans multiple
/// viewports, scales, or animation samples.
pub(crate) fn build_aggregate_inspect_hud(
    reports: &[serde_json::Value],
    frame_budget: &serde_json::Value,
    frame_timing: &ame_ui::inspect_hud::FrameTiming,
) -> serde_json::Value {
    let per_report = reports
        .iter()
        .map(|report| build_inspect_hud(&report["report"], frame_budget, frame_timing))
        .collect::<Vec<_>>();
    let node_count = per_report
        .iter()
        .map(|hud| hud["node_count"].as_u64().unwrap_or(0))
        .sum::<u64>();
    let nodes_with_spacing = per_report
        .iter()
        .map(|hud| hud["nodes_with_spacing"].as_u64().unwrap_or(0))
        .sum::<u64>();
    serde_json::json!({
        "enabled": true,
        "source": "existing_measurement_report",
        "overlay": "report_only",
        "painted": false,
        "report_count": per_report.len(),
        "node_count": node_count,
        "nodes_with_spacing": nodes_with_spacing,
        "hud_source": ame_ui::inspect_hud::INSPECT_HUD_SOURCE,
        "distances": per_report
            .iter()
            .flat_map(|hud| {
                hud["distances"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>(),
        "frame_timing": serde_json::to_value(frame_timing).unwrap_or(serde_json::Value::Null),
        "per_report": per_report,
        "frame_budget": frame_budget,
        "note": "report-only HUD data derived from the headless measurement report; no visual overlay is painted",
    })
}
