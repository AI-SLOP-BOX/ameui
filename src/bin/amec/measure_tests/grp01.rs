use super::*;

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

