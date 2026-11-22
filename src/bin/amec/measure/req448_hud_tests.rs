//! Live unit pins for the REQ-448 `amec measure --inspect` JSON payload.
//! Registered from `measure_helpers.rs` so these actually run with `cargo test`.

use super::*;
use ame_ui::inspect_hud::GPU_TIMING_HEADLESS_PROXY;

/// Synthetic headless report with painted bounds deliberately different from
/// layout bounds, so a builder that measures layout boxes cannot pass.
fn report() -> serde_json::Value {
    serde_json::json!({
        "nodes": [
            {
                "id": 1,
                "identity": { "segments": [] },
                "kind": "VStack",
                "label": "root",
                "geometry": { "bounds": [0.0, 0.0, 400.0, 300.0] },
                "visual_bounds": [0.0, 0.0, 400.0, 300.0]
            },
            {
                "id": 2,
                "identity": { "segments": [{ "kind": "slot", "value": 0 }] },
                "kind": "Padding",
                "label": "first",
                "geometry": { "bounds": [0.0, 0.0, 400.0, 300.0] },
                "visual_bounds": [10.0, 20.0, 100.0, 40.0]
            },
            {
                "id": 3,
                "identity": { "segments": [{ "kind": "slot", "value": 1 }] },
                "kind": "Padding",
                "label": "second",
                "geometry": { "bounds": [0.0, 0.0, 400.0, 300.0] },
                "visual_bounds": [150.0, 20.0, 100.0, 40.0]
            }
        ]
    })
}

fn budget() -> serde_json::Value {
    serde_json::json!({
        "budget_ms": 16.0,
        "max_ms": 8.0,
        "passed": true,
        "scope": "CPU wall time from the existing headless measurement report"
    })
}

fn node_at<'a>(hud: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
    hud["distances"]
        .as_array()
        .expect("distances must be an array")
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("missing distance entry for {id}: {hud}"))
}

#[test]
fn req448_cli_hud_exposes_painted_parent_insets_neighbor_gaps_and_timing() {
    let frame_budget = budget();
    let timing = hud_frame_timing(&frame_budget, None);
    let hud = build_inspect_hud(&report(), &frame_budget, &timing);

    assert_eq!(hud["enabled"], true);
    assert_eq!(hud["hud_source"], ame_ui::inspect_hud::INSPECT_HUD_SOURCE);
    assert_eq!(
        hud["painted"], false,
        "builder must not paint a new overlay"
    );
    assert_eq!(
        hud["distances"].as_array().map(Vec::len),
        Some(3),
        "every painted node needs a distance record: {hud}"
    );

    let first = node_at(&hud, "2");
    let insets = &first["parent_insets_px"];
    assert_eq!(insets["left"], 10.0, "left inset: {insets}");
    assert_eq!(insets["top"], 20.0, "top inset: {insets}");
    assert_eq!(insets["right"], 290.0, "right inset: {insets}");
    assert_eq!(insets["bottom"], 240.0, "bottom inset: {insets}");
    assert_eq!(
        first["nearest_neighbor_gaps_px"]["right"], 40.0,
        "edge-to-edge gap to the second node: {first}"
    );
    let second = node_at(&hud, "3");
    assert_eq!(
        second["nearest_neighbor_gaps_px"]["left"], 40.0,
        "neighbour gap must be symmetric: {second}"
    );

    let frame_timing = &hud["frame_timing"];
    assert_eq!(
        frame_timing["fps"], 125.0,
        "fps derived from 8 ms: {frame_timing}"
    );
    assert_eq!(
        frame_timing["gpu_frame_time_ms"], 8.0,
        "frame time from existing measurement: {frame_timing}"
    );
    assert_eq!(frame_timing["budget_ms"], 16.0);
    assert_eq!(frame_timing["timing_source"], "headless_measurement_report");
    assert_eq!(frame_timing["gpu_timing_source"], GPU_TIMING_HEADLESS_PROXY);
}

#[test]
fn req448_cli_frame_timing_uses_frames_summary_fps_when_available() {
    let timing = hud_frame_timing(&budget(), Some(&serde_json::json!({ "fps": 60 })));
    assert_eq!(timing.fps, 60.0);
    assert_eq!(timing.gpu_frame_time_ms, 8.0);
    assert!(timing.measured);
}

#[test]
fn req448_cli_frame_timing_is_honest_when_no_frame_was_measured() {
    let budget = serde_json::json!({ "budget_ms": null, "max_ms": 0.0 });
    let timing = hud_frame_timing(&budget, None);
    assert_eq!(timing.fps, 60.0, "nominal display refresh budget");
    assert_eq!(timing.gpu_frame_time_ms, 0.0, "no invented GPU time");
    assert!(!timing.measured, "must not claim an observation");
    assert_eq!(
        timing.gpu_timing_source,
        ame_ui::inspect_hud::GPU_TIMING_NOT_MEASURED
    );
}

#[test]
fn req448_cli_hud_is_null_when_inspect_is_disabled() {
    let frame_budget = budget();
    let timing = hud_frame_timing(&frame_budget, None);
    let value = hud_or_null(false, || -> serde_json::Value {
        panic!("HUD builder must not run when inspect is disabled")
    });
    assert_eq!(value, serde_json::Value::Null);
    let enabled = hud_or_null(true, || {
        build_inspect_hud(&report(), &frame_budget, &timing)
    });
    assert!(
        enabled["distances"]
            .as_array()
            .is_some_and(|nodes| !nodes.is_empty())
    );
    assert!(enabled["frame_timing"].is_object());
}

#[test]
fn req448_aggregate_hud_carries_distances_and_timing_for_each_report() {
    let frame_budget = budget();
    let timing = hud_frame_timing(&frame_budget, None);
    let reports = vec![serde_json::json!({ "report": report() })];
    let hud = build_aggregate_inspect_hud(&reports, &frame_budget, &timing);
    assert_eq!(hud["distances"].as_array().map(Vec::len), Some(3));
    assert_eq!(hud["frame_timing"]["fps"], 125.0);
    assert_eq!(
        hud["per_report"][0]["distances"].as_array().map(Vec::len),
        Some(3)
    );
}
