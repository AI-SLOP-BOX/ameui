use super::*;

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
