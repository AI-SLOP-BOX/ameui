use super::format_source;
use super::measure::{
    BoundsRequest, CenteringAxis, FocusRequest, OverlapRequest, SizeRangeRequest, StateRequest,
    TextMatchMode, TextRequest, bounds_assertions, expand_width_sweep, focus_assertions,
    layout_quality_assertions, motion_assertions, no_clip_assertions, no_overflow_assertions,
    no_overlap_assertions, settled_assertions, size_range_assertions, state_assertions,
    summarize_measurement_output, viewport_within_minimum_size, visible_text_assertions,
};
use ame_ui::app::Viewport;
use ame_ui::testing::{
    HeadlessMeasurementReport, HeadlessNodeMeasurement, LayoutMetrics, LayoutOverflow, PaintClip,
    TextRasterMeasurement,
};
use ame_ui::view::{NodePath, NodePathSegment, ViewId};
use std::collections::HashMap;

#[test]
fn formatter_preserves_the_compiled_view_tree_and_is_idempotent() {
    let source = r#"app FormatterRegression {
  window { title: "Formatter regression" size: 640, 480 min_size: 320, 240 }
  bind label: String = "literal";
  action noop {}
  view {
    VStack(spacing: 8) {
      Text(" braces {label} and // stay literal ") // } this brace is a comment
      Button("first\\nsecond", action: noop)
    }
  }
}
"#;
    let formatted = format_source(source);
    let original_tree = ame_ui::lang::compile("formatter.ame", source)
        .unwrap()
        .view_tree()
        .unwrap();
    let formatted_tree = ame_ui::lang::compile("formatter.ame", &formatted)
        .unwrap()
        .view_tree()
        .unwrap();

    assert_eq!(formatted_tree, original_tree);
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn width_sweep_includes_unaligned_maximum() {
    assert_eq!(
        expand_width_sweep("320:1000:240").unwrap(),
        [320, 560, 800, 1000]
    );
}

#[test]
fn width_sweep_rejects_invalid_or_excessive_ranges() {
    assert!(expand_width_sweep("0:100:10").is_err());
    assert!(expand_width_sweep("100:50:10").is_err());
    assert!(expand_width_sweep("1:32768:1").is_err());
    assert!(expand_width_sweep("320:1000:0").is_err());
}

#[test]
fn viewport_report_marks_sizes_below_the_native_window_minimum() {
    assert!(viewport_within_minimum_size(
        Viewport {
            width: 480,
            height: 360,
        },
        [480.0, 360.0]
    ));
    assert!(!viewport_within_minimum_size(
        Viewport {
            width: 320,
            height: 360,
        },
        [480.0, 360.0]
    ));
    assert!(!viewport_within_minimum_size(
        Viewport {
            width: 480,
            height: 300,
        },
        [480.0, 360.0]
    ));
}

#[test]
fn layout_quality_assertions_check_overflow_and_glyph_clipping_budgets() {
    let report = HeadlessMeasurementReport {
        viewport: [640, 480],
        scale_factor: 1.0,
        nodes: Vec::new(),
        overflows: vec![LayoutOverflow {
            parent: ViewId(0),
            node: ViewId(1),
            horizontal: true,
            vertical: false,
            overflow_x: 8.0,
            overflow_y: 0.0,
        }],
        paint_clips: Vec::new(),
        text_rasters: vec![TextRasterMeasurement {
            node: ViewId(1),
            raster_size: [20, 10],
            ink_pixels: 90,
            clipped_pixels: 7,
            clipped_bounds_px: Some([1, 0, 0, 2]),
            ink_centroid_px: None,
            ink_center_delta_px: None,
            parent_center_delta_px: None,
        }],
    };

    let (_, overflow_passed, text_clip_passed) =
        layout_quality_assertions(&report, Some(1), Some(7));
    assert!(overflow_passed && text_clip_passed);

    let (_, overflow_passed, text_clip_passed) =
        layout_quality_assertions(&report, Some(0), Some(6));
    assert!(!overflow_passed && !text_clip_passed);
}

#[test]
fn visible_text_assertions_match_visible_or_accessible_labels() {
    let report = HeadlessMeasurementReport {
        viewport: [640, 480],
        scale_factor: 1.0,
        nodes: vec![HeadlessNodeMeasurement {
            id: ViewId(1),
            identity: NodePath {
                segments: vec![NodePathSegment::Slot(0)],
            },
            kind: "text".to_owned(),
            label: Some("Saved".to_owned()),
            accessibility_name: None,
            geometry: None,
            visual_bounds: None,
            animation: None,
            animation_progress: None,
            hover_action: None,
            adaptive_grid: None,
        }],
        overflows: Vec::new(),
        paint_clips: Vec::new(),
        text_rasters: Vec::new(),
    };

    let (assertions, passed) = visible_text_assertions(
        &report,
        &[TextRequest {
            expected: "Saved".to_owned(),
            match_mode: TextMatchMode::Exact,
        }],
    );
    assert!(passed);
    assert_eq!(assertions[0]["found_count"], 1);

    let expected_focus = report.nodes[0].identity.clone();
    let (focus_results, focus_passed) = focus_assertions(
        &report,
        Some(&expected_focus),
        &[FocusRequest {
            label: "Saved".to_owned(),
        }],
    );
    assert!(focus_passed);
    assert_eq!(focus_results[0]["passed"], true);
    let (_, focus_passed) = focus_assertions(
        &report,
        None,
        &[FocusRequest {
            label: "Saved".to_owned(),
        }],
    );
    assert!(!focus_passed);

    let (_, passed) = visible_text_assertions(
        &report,
        &[TextRequest {
            expected: "Save failed".to_owned(),
            match_mode: TextMatchMode::Exact,
        }],
    );
    assert!(!passed);

    let (contains_assertions, passed) = visible_text_assertions(
        &report,
        &[TextRequest {
            expected: "ave".to_owned(),
            match_mode: TextMatchMode::Contains,
        }],
    );
    assert!(passed);
    assert_eq!(contains_assertions[0]["match"], "contains");

    let (_, passed) = visible_text_assertions(
        &report,
        &[TextRequest {
            expected: "Save failed".to_owned(),
            match_mode: TextMatchMode::Contains,
        }],
    );
    assert!(!passed);
}

#[test]
fn state_assertions_compare_typed_json_without_echoing_sensitive_values() {
    let values = HashMap::from([
        ("count".to_owned(), Some(serde_json::json!(3))),
        ("secret".to_owned(), Some(serde_json::json!("do not print"))),
    ]);
    let requests = [
        StateRequest {
            name: "count".to_owned(),
            expected: serde_json::json!(3),
        },
        StateRequest {
            name: "secret".to_owned(),
            expected: serde_json::json!("wrong"),
        },
        StateRequest {
            name: "missing".to_owned(),
            expected: serde_json::Value::Null,
        },
    ];
    let (assertions, passed) = state_assertions(&values, &requests);
    assert!(!passed);
    assert_eq!(assertions[0]["passed"], true);
    assert_eq!(assertions[1]["found"], true);
    assert_eq!(assertions[1]["matched"], false);
    assert_eq!(assertions[2]["found"], false);
    let serialized = serde_json::to_string(&assertions).unwrap();
    assert!(!serialized.contains("do not print"));
    assert!(!serialized.contains("wrong"));
}

#[test]
fn no_overflow_assertion_checks_descendants_and_rejects_missing_labels() {
    let report = HeadlessMeasurementReport {
        viewport: [640, 480],
        scale_factor: 1.0,
        nodes: vec![
            HeadlessNodeMeasurement {
                id: ViewId(1),
                identity: NodePath {
                    segments: vec![NodePathSegment::Slot(0)],
                },
                kind: "selection_item".to_owned(),
                label: Some("SelectionItem".to_owned()),
                accessibility_name: Some("Library".to_owned()),
                geometry: None,
                visual_bounds: None,
                animation: None,
                animation_progress: None,
                hover_action: None,
                adaptive_grid: None,
            },
            HeadlessNodeMeasurement {
                id: ViewId(2),
                identity: NodePath {
                    segments: vec![NodePathSegment::Slot(0), NodePathSegment::Slot(0)],
                },
                kind: "frame".to_owned(),
                label: Some("Frame".to_owned()),
                accessibility_name: None,
                geometry: None,
                visual_bounds: None,
                animation: None,
                animation_progress: None,
                hover_action: None,
                adaptive_grid: None,
            },
        ],
        overflows: vec![LayoutOverflow {
            parent: ViewId(1),
            node: ViewId(2),
            horizontal: true,
            vertical: false,
            overflow_x: 12.0,
            overflow_y: 0.0,
        }],
        paint_clips: Vec::new(),
        text_rasters: Vec::new(),
    };

    let (assertions, passed) = no_overflow_assertions(&report, &["library".to_owned()]);
    assert!(!passed);
    assert_eq!(assertions[0]["passed"], false);
    assert_eq!(assertions[0]["overflowing_descendants"][0]["node"], 2);

    let (assertions, passed) = no_overflow_assertions(&report, &["Missing".to_owned()]);
    assert!(!passed);
    assert_eq!(assertions[0]["found"], false);
}

#[test]
fn no_clip_assertion_checks_descendants_and_rejects_missing_labels() {
    let report = HeadlessMeasurementReport {
        viewport: [640, 480],
        scale_factor: 1.0,
        nodes: vec![
            HeadlessNodeMeasurement {
                id: ViewId(1),
                identity: NodePath {
                    segments: vec![NodePathSegment::Slot(0)],
                },
                kind: "scroll_view".to_owned(),
                label: Some("Library".to_owned()),
                accessibility_name: None,
                geometry: None,
                visual_bounds: None,
                animation: None,
                animation_progress: None,
                hover_action: None,
                adaptive_grid: None,
            },
            HeadlessNodeMeasurement {
                id: ViewId(2),
                identity: NodePath {
                    segments: vec![NodePathSegment::Slot(0), NodePathSegment::Slot(0)],
                },
                kind: "text".to_owned(),
                label: Some("Track".to_owned()),
                accessibility_name: None,
                geometry: None,
                visual_bounds: None,
                animation: None,
                animation_progress: None,
                hover_action: None,
                adaptive_grid: None,
            },
        ],
        overflows: Vec::new(),
        paint_clips: vec![PaintClip {
            node: ViewId(2),
            bounds: [0.0, 90.0, 120.0, 30.0],
            visible_bounds: [0.0, 90.0, 120.0, 10.0],
        }],
        text_rasters: Vec::new(),
    };

    let (assertions, passed) = no_clip_assertions(&report, &["Library".to_owned()]);
    assert!(!passed);
    assert_eq!(assertions[0]["passed"], false);
    assert_eq!(assertions[0]["clipped_descendants"][0]["label"], "Track");

    let (assertions, passed) = no_clip_assertions(&report, &["Missing".to_owned()]);
    assert!(!passed);
    assert_eq!(assertions[0]["found"], false);
}

#[test]
fn no_overlap_assertion_reports_collision_bounds_and_tolerance() {
    let node = |id, label: &str, bounds| HeadlessNodeMeasurement {
        id: ViewId(id),
        identity: NodePath {
            segments: vec![NodePathSegment::Slot(id as u32)],
        },
        kind: "frame".to_owned(),
        label: Some(label.to_owned()),
        accessibility_name: None,
        geometry: Some(LayoutMetrics {
            bounds,
            center: [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5],
            parent_bounds: None,
            parent_center_delta: None,
            alignment_reference_bounds: None,
            alignment_center_delta: None,
        }),
        visual_bounds: None,
        animation: None,
        animation_progress: None,
        hover_action: None,
        adaptive_grid: None,
    };
    let report = HeadlessMeasurementReport {
        viewport: [640, 480],
        scale_factor: 1.0,
        nodes: vec![
            node(1, "Sidebar", [0.0, 0.0, 180.0, 300.0]),
            node(2, "Content", [180.0, 0.0, 420.0, 300.0]),
            node(3, "Overlay", [160.0, 20.0, 100.0, 100.0]),
        ],
        overflows: Vec::new(),
        paint_clips: Vec::new(),
        text_rasters: Vec::new(),
    };
    let requests = [
        OverlapRequest {
            first_label: "Sidebar".to_owned(),
            second_label: "Content".to_owned(),
        },
        OverlapRequest {
            first_label: "Sidebar".to_owned(),
            second_label: "Overlay".to_owned(),
        },
    ];

    let (assertions, passed) = no_overlap_assertions(&report, &requests, 0.0);
    assert!(!passed);
    assert_eq!(assertions[0]["passed"], true);
    assert_eq!(
        assertions[0]["intersection_size"],
        serde_json::json!([0.0, 300.0])
    );
    assert_eq!(assertions[1]["overlaps"], true);
    assert_eq!(
        assertions[1]["intersection_size"],
        serde_json::json!([20.0, 100.0])
    );

    let (assertions, passed) = no_overlap_assertions(
        &report,
        &[OverlapRequest {
            first_label: "Missing".to_owned(),
            second_label: "Content".to_owned(),
        }],
        0.0,
    );
    assert!(!passed);
    assert_eq!(assertions[0]["found"], false);
}

#[test]
fn absolute_bounds_assertion_checks_all_edges_and_requires_unique_labels() {
    let report = HeadlessMeasurementReport {
        viewport: [640, 480],
        scale_factor: 1.0,
        nodes: vec![HeadlessNodeMeasurement {
            id: ViewId(1),
            identity: NodePath {
                segments: vec![NodePathSegment::Slot(0)],
            },
            kind: "frame".to_owned(),
            label: Some("Inspector".to_owned()),
            accessibility_name: None,
            geometry: Some(LayoutMetrics {
                bounds: [24.0, 40.0, 280.0, 320.0],
                center: [164.0, 200.0],
                parent_bounds: None,
                parent_center_delta: None,
                alignment_reference_bounds: None,
                alignment_center_delta: None,
            }),
            visual_bounds: None,
            animation: None,
            animation_progress: None,
            hover_action: None,
            adaptive_grid: None,
        }],
        overflows: Vec::new(),
        paint_clips: Vec::new(),
        text_rasters: Vec::new(),
    };
    let request = BoundsRequest {
        label: "Inspector".to_owned(),
        expected: [25.0, 40.5, 280.0, 320.0],
    };

    let (assertions, passed) = bounds_assertions(&report, &[request], 1.0);
    assert!(passed);
    assert_eq!(
        assertions[0]["delta"],
        serde_json::json!([-1.0, -0.5, 0.0, 0.0])
    );

    let mut ambiguous_report = report.clone();
    ambiguous_report
        .nodes
        .push(ambiguous_report.nodes[0].clone());
    let (assertions, passed) = bounds_assertions(
        &ambiguous_report,
        &[BoundsRequest {
            label: "Inspector".to_owned(),
            expected: [24.0, 40.0, 280.0, 320.0],
        }],
        1.0,
    );
    assert!(!passed);
    assert_eq!(assertions[0]["found_count"], 2);

    let (assertions, passed) = bounds_assertions(
        &report,
        &[BoundsRequest {
            label: "Inspector".to_owned(),
            expected: [24.0, 40.0, 280.0, 300.0],
        }],
        1.0,
    );
    assert!(!passed);
    assert_eq!(assertions[0]["passed"], false);

    let (assertions, passed) = bounds_assertions(
        &report,
        &[BoundsRequest {
            label: "Missing".to_owned(),
            expected: [0.0; 4],
        }],
        1.0,
    );
    assert!(!passed);
    assert_eq!(assertions[0]["found"], false);
}

#[test]
fn responsive_size_range_assertion_checks_unique_measured_dimensions() {
    let report = HeadlessMeasurementReport {
        viewport: [640, 480],
        scale_factor: 1.0,
        nodes: vec![HeadlessNodeMeasurement {
            id: ViewId(1),
            identity: NodePath {
                segments: vec![NodePathSegment::Slot(0)],
            },
            kind: "frame".to_owned(),
            label: Some("Sidebar".to_owned()),
            accessibility_name: None,
            geometry: Some(LayoutMetrics {
                bounds: [0.0, 0.0, 240.0, 320.0],
                center: [120.0, 160.0],
                parent_bounds: None,
                parent_center_delta: None,
                alignment_reference_bounds: None,
                alignment_center_delta: None,
            }),
            visual_bounds: None,
            animation: None,
            animation_progress: None,
            hover_action: None,
            adaptive_grid: None,
        }],
        overflows: Vec::new(),
        paint_clips: Vec::new(),
        text_rasters: Vec::new(),
    };
    let (assertions, passed) = size_range_assertions(
        &report,
        &[SizeRangeRequest {
            label: "Sidebar".to_owned(),
            axis: CenteringAxis::Horizontal,
            minimum: 220.0,
            maximum: 260.0,
        }],
    );
    assert!(passed);
    assert_eq!(assertions[0]["actual"], 240.0);

    let (assertions, passed) = size_range_assertions(
        &report,
        &[SizeRangeRequest {
            label: "Sidebar".to_owned(),
            axis: CenteringAxis::Vertical,
            minimum: 321.0,
            maximum: 400.0,
        }],
    );
    assert!(!passed);
    assert_eq!(assertions[0]["passed"], false);

    let (assertions, passed) = size_range_assertions(
        &report,
        &[SizeRangeRequest {
            label: "Missing".to_owned(),
            axis: CenteringAxis::Horizontal,
            minimum: 1.0,
            maximum: 400.0,
        }],
    );
    assert!(!passed);
    assert_eq!(assertions[0]["found"], false);
}

#[test]
fn measurement_summary_keeps_viewport_offsets_and_assertion_results() {
    let report = serde_json::json!({
        "viewport": [800, 600],
        "scale_factor": 1.0,
        "nodes": [
            {
                "id": 6,
                "kind": "frame",
                "label": "Player panel",
                "geometry": {"bounds": [20.0, 30.0, 300.0, 200.0]}
            },
            {
                "id": 7,
                "kind": "button",
                "label": "Play",
                "geometry": {
                    "bounds": [20.0, 210.0, 50.0, 40.0],
                    "parent_center_delta": [1.0, -2.0],
                    "alignment_center_delta": [0.0, 0.0]
                }
            }
        ],
        "overflows": [{
            "parent": 6,
            "node": 7,
            "horizontal": false,
            "vertical": true,
            "overflow_x": 0.0,
            "overflow_y": 20.0
        }],
        "text_rasters": [{"clipped_pixels": 3}]
    });
    let output = serde_json::json!({
        "compile_ms": 1.0,
        "window_constraints": { "min_size": [320.0, 240.0] },
        "headless_build_layout_and_record_ms": 5.0,
        "headless_frame_max_ms": 5.0,
        "headless_frame_budget_ms": 10.0,
        "headless_frame_budget_passed": true,
        "initial_build_layout_record_ms": 4.0,
        "timing_scope": "CPU only",
        "overflow_budget_passed": true,
        "overflow_assertions_passed": true,
        "bounds_assertions_passed": true,
        "paint_clip_assertions_passed": true,
        "overlap_assertions_passed": true,
        "gap_assertions_passed": true,
        "text_clip_budget_passed": true,
        "click_dispatch_budget_passed": true,
        "clicks": [
            {"dispatch_and_rebuild_ms": 0.2},
            {"dispatch_and_rebuild_ms": 0.4},
            {"dispatch_and_rebuild_ms": 0.3},
            {"dispatch_and_rebuild_ms": 0.8}
        ],
        "reports": [{
            "viewport": [800, 600],
            "within_minimum_window_size": true,
            "scale_factor": 1.0,
            "initial_build_layout_record_ms": 4.0,
            "diagnostics_ms": 2.0,
            "visual_regression": null,
            "center_assertions": [{"label": "Play", "centered": true}],
            "bounds_assertions": [{"label": "Play", "passed": true, "delta": [0.0, 0.0, 0.0, 0.0]}],
            "alignment_assertions": [],
            "visual_alignment_assertions": [{"aligned": true, "passed": true, "centroid_delta_px": [0.0, 0.5]}],
            "ink_center_assertions": [],
            "visual_center_assertions": [{"label": "Play", "centered": true, "center_delta_px": [0.5, -0.25]}],
            "report": report
        }]
    });

    let summary = summarize_measurement_output(&output);
    assert_eq!(summary["passed"], true);
    assert_eq!(
        summary["window_constraints"]["min_size"],
        serde_json::json!([320.0, 240.0])
    );
    assert_eq!(summary["all_viewports_within_minimum_window_size"], true);
    assert_eq!(summary["timing"]["headless_frame_max_ms"], 5.0);
    assert_eq!(summary["timing"]["initial_build_layout_record_max_ms"], 4.0);
    assert_eq!(summary["timing"]["click_dispatch_ms"]["sample_count"], 4);
    assert_eq!(summary["timing"]["click_dispatch_ms"]["p50_ms"], 0.35);
    assert_eq!(summary["timing"]["click_dispatch_ms"]["p95_ms"], 0.8);
    assert_eq!(summary["timing"]["click_dispatch_ms"]["max_ms"], 0.8);
    let mut no_clicks = output.clone();
    no_clicks["clicks"] = serde_json::json!([]);
    let no_click_summary = summarize_measurement_output(&no_clicks);
    assert_eq!(
        no_click_summary["timing"]["click_dispatch_ms"]["sample_count"],
        0
    );
    assert!(no_click_summary["timing"]["click_dispatch_ms"]["p50_ms"].is_null());
    assert_eq!(summary["viewports"][0]["node_count"], 2);
    assert_eq!(summary["viewports"][0]["clipped_text_pixels"], 3);
    assert_eq!(summary["viewports"][0]["layout_overflows"], 1);
    assert_eq!(
        summary["viewports"][0]["overflow_details"][0],
        serde_json::json!({
            "node": 7,
            "label": "Play",
            "kind": "button",
            "bounds": [20.0, 210.0, 50.0, 40.0],
            "parent": {
                "node": 6,
                "label": "Player panel",
                "kind": "frame",
                "bounds": [20.0, 30.0, 300.0, 200.0]
            },
            "horizontal": false,
            "vertical": true,
            "overflow_x": 0.0,
            "overflow_y": 20.0,
            "unit": "logical_pixels"
        })
    );
    assert_eq!(
        summary["viewports"][0]["center_assertions"][0]["centered"],
        true
    );
    assert_eq!(
        summary["viewports"][0]["bounds_assertions"][0]["passed"],
        true
    );
    assert_eq!(
        summary["viewports"][0]["visual_center_assertions"][0]["center_delta_px"],
        serde_json::json!([0.5, -0.25])
    );
    assert_eq!(
        summary["viewports"][0]["visual_alignment_assertions"][0]["centroid_delta_px"],
        serde_json::json!([0.0, 0.5])
    );
    assert_eq!(
        summary["viewports"][0]["largest_parent_center_offsets"][0]["label"],
        "Play"
    );
    assert_eq!(
        summary["viewports"][0]["largest_alignment_reference_center_offsets"][0]["delta"],
        serde_json::json!([0.0, 0.0])
    );

    let mut animated = output.clone();
    let report = animated["reports"][0]["report"].clone();
    animated["reports"][0]["animation_samples"] = serde_json::json!([{
        "time_ms": 80,
        "frame_ms": 1.25,
        "frame": {
            "report": report,
            "diagnostics_ms": 2.0,
            "visual_regression": null,
            "center_assertions": [],
            "alignment_assertions": [],
            "visual_alignment_assertions": [],
            "ink_center_assertions": [],
            "visual_center_assertions": [],
            "ink_layout_center_assertions": [],
            "layout_assertions": [],
            "text_clip_assertions": []
        }
    }]);
    let animated_summary = summarize_measurement_output(&animated);
    assert_eq!(
        animated_summary["timing"]["initial_build_layout_record_max_ms"],
        4.0
    );
    assert_eq!(animated_summary["viewports"][0]["frame_ms"], 1.25);

    let mut failed = output.clone();
    failed["reports"][0]["center_assertions"][0]["centered"] = serde_json::json!(false);
    assert_eq!(summarize_measurement_output(&failed)["passed"], false);

    let mut failed_visual_center = output.clone();
    failed_visual_center["reports"][0]["visual_center_assertions"][0] = serde_json::json!({
        "centered": true,
        "centered_in_layout": false,
        "passed": false,
        "reference": "nearest_layout_container",
    });
    assert_eq!(
        summarize_measurement_output(&failed_visual_center)["passed"],
        false
    );

    let mut failed_visual_alignment = output.clone();
    failed_visual_alignment["reports"][0]["visual_alignment_assertions"][0]["passed"] =
        serde_json::json!(false);
    failed_visual_alignment["reports"][0]["visual_alignment_assertions"][0]["aligned"] =
        serde_json::json!(false);
    assert_eq!(
        summarize_measurement_output(&failed_visual_alignment)["passed"],
        false
    );

    let mut failed_alignment = serde_json::json!({"reports": [{
        "viewport": [800, 600], "scale_factor": 1.0, "diagnostics_ms": 2.0,
        "visual_regression": null, "center_assertions": [],
        "alignment_assertions": [{"aligned": false}], "ink_center_assertions": [],
        "report": {"viewport": [800, 600], "scale_factor": 1.0,
            "nodes": [], "overflows": [], "text_rasters": []}
    }]});
    failed_alignment["overflow_budget_passed"] = serde_json::json!(true);
    failed_alignment["text_clip_budget_passed"] = serde_json::json!(true);
    failed_alignment["click_dispatch_budget_passed"] = serde_json::json!(true);
    assert_eq!(
        summarize_measurement_output(&failed_alignment)["passed"],
        false
    );

    let mut failed_frame_budget = output.clone();
    failed_frame_budget["headless_frame_budget_passed"] = serde_json::json!(false);
    assert_eq!(
        summarize_measurement_output(&failed_frame_budget)["passed"],
        false
    );
}

#[test]
fn motion_assertion_requires_a_real_change_to_center_or_bounds() {
    let sample = |x: f64, width: f64| {
        serde_json::json!({"frame": {"report": {"nodes": [{
            "label": "Panel",
            "geometry": {"bounds": [x, 10.0, width, 20.0], "center": [x + width / 2.0, 20.0]}
        }]}}})
    };
    let labels = vec!["Panel".to_owned()];
    let (still, still_matches) =
        motion_assertions(&[sample(10.0, 100.0), sample(10.4, 100.0)], &labels, 1.0);
    assert!(!still_matches);
    assert_eq!(still[0]["moved"], false);

    let (resized, resized_matches) =
        motion_assertions(&[sample(10.0, 100.0), sample(10.0, 104.0)], &labels, 1.0);
    assert!(resized_matches);
    assert_eq!(resized[0]["moved"], true);
    assert_eq!(resized[0]["max_bounds_delta"], 4.0);
}

#[test]
fn settled_assertion_checks_the_last_two_samples_only() {
    let sample = |x: f64| {
        serde_json::json!({"frame": {"report": {"nodes": [{
            "label": "Panel",
            "geometry": {"bounds": [x, 10.0, 100.0, 20.0], "center": [x + 50.0, 20.0]}
        }]}}})
    };
    let labels = vec!["Panel".to_owned()];
    let (settled, matches) =
        settled_assertions(&[sample(10.0), sample(20.0), sample(20.4)], &labels, 1.0);
    assert!(matches);
    assert_eq!(settled[0]["settled"], true);
    assert!(
        (settled[0]["last_sample_center_displacement"]
            .as_f64()
            .unwrap()
            - 0.4)
            .abs()
            < 0.0001
    );

    let (_, still_moving) =
        settled_assertions(&[sample(10.0), sample(20.0), sample(30.0)], &labels, 1.0);
    assert!(!still_moving);
}
