use super::*;

#[test]
fn timeline_named_actions_match_schema_and_round_trip() {
    let runtime = crate::lang::compile(
        "timeline.ame",
        include_str!("../../../tests/fixtures/timeline_cli.ame"),
    )
    .unwrap();
    let tree = runtime.view_tree().unwrap();
    validate_schema(&tree);
    let json = serde_json::to_value(&tree).unwrap();
    let actions = &json["root"]["kind"]["value"]["interaction_actions"];
    assert_eq!(actions["scrub"], "report_scrub");
    assert_eq!(actions["marker_delete"], "report_delete");
    assert_eq!(serde_json::from_value::<ViewTree>(json).unwrap(), tree);
}

#[test]
fn timeline_beats_domain_tree_matches_schema_and_round_trips() {
    let tree = View::VStack(vec![
        View::Timeline(
            view::TimelineView::new(4.5, 60.0, 96)
                .beats_domain(6, 8)
                .header_indent(104)
                .zoom(96.0)
                .offset(4.0)
                .markers([view::TimelineMarker::new(6.0, "Verse")])
                .loop_region(3.0, 15.0)
                .selection(6.0, 12.0)
                .action_id("arranger.scrub"),
        ),
        View::Timeline(view::TimelineView::new(0.0, 60.0, 96).beats(120.0)),
    ])
    .build()
    .expect("timelines build")
    .tree;

    validate_schema(&tree);
    let json = serde_json::to_string(&tree).expect("tree serializes");
    let restored: ViewTree = serde_json::from_str(&json).expect("tree deserializes");
    assert_eq!(restored, tree);
    restored.validate().expect("tree invariants are valid");

    // The wire format tags the pure beat axis and keeps every navigation and
    // region field the host needs to rebuild the arrange view.
    let encoded = serde_json::to_value(&restored).expect("tree encodes");
    let kind = &encoded["root"]["children"][0]["kind"];
    assert_eq!(kind["type"], "timeline");
    let timeline = &kind["value"];
    assert_eq!(
        timeline["axis"],
        serde_json::json!({"type": "BeatsDomain", "numerator": 6, "denominator": 8})
    );
    assert_eq!(timeline["header_indent"], 104);
    assert_eq!(timeline["offset"], 4.0);
    assert_eq!(timeline["loop_region"], serde_json::json!([3.0, 15.0]));
    assert_eq!(timeline["selection"], serde_json::json!([6.0, 12.0]));
    let seconds_axis = &encoded["root"]["children"][1]["kind"]["value"];
    assert_eq!(seconds_axis["axis"]["type"], "Beats");
    assert_eq!(seconds_axis["axis"]["bpm"], 120.0);
}

#[test]
fn timeline_regions_exceeding_duration_clamp_instead_of_failing_build() {
    let tree = View::Timeline(
        view::TimelineView::new(2.0, 8.0, 64)
            .loop_region(4.0, 16.0)
            .selection(-2.0, 10.0),
    )
    .build()
    .expect("out-of-range regions clamp to 0..=duration")
    .tree;
    let encoded = serde_json::to_value(&tree).expect("tree encodes");
    let timeline = &encoded["root"]["kind"]["value"];
    assert_eq!(timeline["loop_region"], serde_json::json!([4.0, 8.0]));
    assert_eq!(timeline["selection"], serde_json::json!([0.0, 8.0]));
}

#[test]
fn command_palette_builds_matches_schema_and_round_trips() {
    let tree = View::CommandPalette(
        view::CommandPaletteView::new([
            view::CommandEntry::new("file.save", "Save Project").with_hint("⌘S"),
            view::CommandEntry::new("file.open", "Open Project…"),
        ])
        .action_id("palette.run")
        .placeholder("Search commands…"),
    )
    .build()
    .expect("palette builds")
    .tree;

    validate_schema(&tree);
    let json = serde_json::to_string(&tree).expect("tree serializes");
    let restored: ViewTree = serde_json::from_str(&json).expect("tree deserializes");
    assert_eq!(restored, tree);
    restored.validate().expect("tree invariants are valid");

    let encoded = serde_json::to_value(&restored).expect("tree encodes");
    let kind = &encoded["root"]["kind"];
    assert_eq!(kind["type"], "command_palette");
    let palette = &kind["value"];
    assert_eq!(palette["action_id"], "palette.run");
    assert_eq!(palette["placeholder"], "Search commands…");
    assert_eq!(palette["commands"][0]["id"], "file.save");
    assert_eq!(palette["commands"][0]["hint"], "⌘S");
    assert!(palette["commands"][1].get("hint").is_none());
}

#[test]
fn compute_diff_rows_pairs_replacements_and_round_trips() {
    let old = "fn main() {\n    let count = 0;\n}\n";
    let new = "fn main() {\n    let count = 1;\n    println!(\"{count}\");\n}\n";
    let rows = view::compute_diff_rows(old, new).expect("diff computes");
    assert_eq!(
        rows,
        vec![
            view::DiffRow::Equal {
                old_number: 1,
                new_number: 1,
                text: "fn main() {".to_owned()
            },
            view::DiffRow::Delete {
                old_number: 2,
                line: view::DiffLine {
                    text: "    let count = 0;".to_owned(),
                    highlights: Vec::new(),
                },
            },
            view::DiffRow::Insert {
                new_number: 2,
                line: view::DiffLine {
                    text: "    let count = 1;".to_owned(),
                    // Only the changed word ("1;") carries a highlight span.
                    highlights: vec![(16, 2)],
                },
            },
            view::DiffRow::Insert {
                new_number: 3,
                line: view::DiffLine {
                    text: "    println!(\"{count}\");".to_owned(),
                    highlights: Vec::new(),
                },
            },
            view::DiffRow::Equal {
                old_number: 3,
                new_number: 4,
                text: "}".to_owned()
            },
        ]
    );

    let tree = View::Diff(view::DiffView::new(rows.clone()).unified())
        .build()
        .expect("diff builds")
        .tree;
    validate_schema(&tree);
    let json = serde_json::to_string(&tree).expect("tree serializes");
    let restored: ViewTree = serde_json::from_str(&json).expect("tree deserializes");
    assert_eq!(restored, tree);

    assert!(
        view::compute_diff_rows(&"a\n".repeat(5001), "b").is_err(),
        "line-count limits must be enforced"
    );
}

#[test]
fn font_picker_builds_and_matches_schema() {
    let tree = View::FontPicker(view::FontPickerView::new("Helvetica").action_id("font_changed"))
        .build()
        .expect("font picker builds")
        .tree;
    validate_schema(&tree);
    tree.validate().expect("tree invariants are valid");
    let encoded = serde_json::to_value(&tree).expect("tree encodes");
    let kind = &encoded["root"]["kind"];
    assert_eq!(kind["type"], "font_picker");
    assert_eq!(kind["value"]["selected"], "Helvetica");
    assert_eq!(kind["value"]["action_id"], "font_changed");

    let oversized = View::FontPicker(view::FontPickerView::new("x".repeat(257))).build();
    assert!(
        matches!(oversized, Err(crate::view::ViewBuildError::InvalidTree(_))),
        "oversized family names are rejected"
    );
}

#[test]
fn gradient_css_round_trips_and_picker_matches_schema() {
    let stops = [
        view::GradientStop::new(0.0, "#FF6905"),
        view::GradientStop::new(100.0, "#30D158"),
    ];
    let css = view::format_gradient_css(90, &stops);
    assert_eq!(css, "linear-gradient(90deg, 0% #FF6905, 100% #30D158)");
    assert_eq!(view::parse_gradient_css(&css), Some((90, stops.to_vec())));
    assert_eq!(view::parse_gradient_css("linear-gradient(90deg)"), None);
    assert_eq!(
        view::parse_gradient_css("linear-gradient(90deg, 0% #FF6905)"),
        None,
        "single-stop gradients are rejected"
    );

    let tree = View::GradientPicker(
        view::GradientPickerView::new(stops)
            .angle(45)
            .action_id("gradient_changed"),
    )
    .build()
    .expect("gradient picker builds")
    .tree;
    validate_schema(&tree);
    tree.validate().expect("tree invariants are valid");
    let encoded = serde_json::to_value(&tree).expect("tree encodes");
    let value = &encoded["root"]["kind"]["value"];
    assert_eq!(value["angle"], 45);
    assert_eq!(value["stops"][0]["color"], "#FF6905");
}

#[test]
fn curve_json_round_trips_and_editor_matches_schema() {
    let points = [
        view::CurvePoint::new(0.0, 0.0),
        view::CurvePoint::new(0.35, 0.8),
        view::CurvePoint::new(1.0, 1.0),
    ];
    let json = view::format_curve_json(&points);
    assert_eq!(json, "[[0.000,0.000],[0.350,0.800],[1.000,1.000]]");
    assert_eq!(view::parse_curve_json(&json), Some(points.to_vec()));
    assert_eq!(
        view::parse_curve_json("[[0.1,0],[1,1]]"),
        None,
        "unpinned endpoints are rejected"
    );
    assert_eq!(view::parse_curve_json("[]"), None);

    let tree = View::CurveEditor(view::CurveEditorView::new(points).action_id("curve_changed"))
        .build()
        .expect("curve editor builds")
        .tree;
    validate_schema(&tree);
    tree.validate().expect("tree invariants are valid");
    let encoded = serde_json::to_value(&tree).expect("tree encodes");
    let value = &encoded["root"]["kind"]["value"];
    assert_eq!(value["points"].as_array().map(Vec::len), Some(3));
    assert_eq!(value["action_id"], "curve_changed");
}

#[test]
fn shared_tree_validation_rejects_invalid_gradient_and_curve_trees() {
    let gradient = View::GradientPicker(
        view::GradientPickerView::new([
            view::GradientStop::new(0.0, "#FF6905"),
            view::GradientStop::new(100.0, "#30D158"),
        ])
        .angle(45),
    )
    .build()
    .expect("gradient picker builds")
    .tree;
    gradient.validate().expect("built gradient validates");

    let mut single_stop = gradient.clone();
    let ViewKind::GradientPicker { stops, .. } = &mut single_stop.root.kind else {
        panic!("expected gradient picker");
    };
    stops.truncate(1);
    assert!(
        single_stop
            .validate()
            .unwrap_err()
            .contains("gradient picker")
    );

    let mut bad_angle = gradient.clone();
    let ViewKind::GradientPicker { angle, .. } = &mut bad_angle.root.kind else {
        panic!("expected gradient picker");
    };
    *angle = 360;
    assert!(
        bad_angle
            .validate()
            .unwrap_err()
            .contains("gradient picker")
    );

    let mut bad_position = gradient.clone();
    let ViewKind::GradientPicker { stops, .. } = &mut bad_position.root.kind else {
        panic!("expected gradient picker");
    };
    stops[0].position = 101.0;
    assert!(
        bad_position
            .validate()
            .unwrap_err()
            .contains("gradient picker")
    );

    let mut bad_color = gradient.clone();
    let ViewKind::GradientPicker { stops, .. } = &mut bad_color.root.kind else {
        panic!("expected gradient picker");
    };
    stops[0].color = "orange".to_owned();
    assert!(
        bad_color
            .validate()
            .unwrap_err()
            .contains("gradient picker")
    );

    let curve = View::CurveEditor(view::CurveEditorView::new([
        view::CurvePoint::new(0.0, 0.0),
        view::CurvePoint::new(1.0, 1.0),
    ]))
    .build()
    .expect("curve editor builds")
    .tree;
    curve.validate().expect("built curve validates");

    let mut unpinned = curve.clone();
    let ViewKind::CurveEditor { points, .. } = &mut unpinned.root.kind else {
        panic!("expected curve editor");
    };
    points[0].x = 0.1;
    assert!(unpinned.validate().unwrap_err().contains("curve editor"));

    let mut single_point = curve.clone();
    let ViewKind::CurveEditor { points, .. } = &mut single_point.root.kind else {
        panic!("expected curve editor");
    };
    points.truncate(1);
    assert!(
        single_point
            .validate()
            .unwrap_err()
            .contains("curve editor")
    );

    let mut out_of_range = curve.clone();
    let ViewKind::CurveEditor { points, .. } = &mut out_of_range.root.kind else {
        panic!("expected curve editor");
    };
    points[1].y = 1.5;
    assert!(
        out_of_range
            .validate()
            .unwrap_err()
            .contains("curve editor")
    );
}

#[test]
fn accessible_live_round_trips_through_the_wire() {
    let tree = View::accessible(
        View::Text("done".into()),
        view::AccessibilityRole::Status,
        "Rendering finished",
    )
    .with_live(view::AccessibilityLive::Assertive)
    .build()
    .expect("accessible builds")
    .tree;
    validate_schema(&tree);
    let encoded = serde_json::to_value(&tree).expect("tree encodes");
    assert_eq!(
        encoded["root"]["accessibility"]["live"],
        serde_json::json!("assertive")
    );
    let restored: ViewTree =
        serde_json::from_str(&serde_json::to_string(&tree).unwrap()).expect("tree deserializes");
    assert_eq!(restored, tree);
}

#[test]
fn compare_with_limits_sees_frame_width_change() {
    let a = View::Frame {
        width: Some(100),
        height: Some(20),
        animation: None,
        child: Box::new(View::Spacer),
    }
    .build()
    .expect("a")
    .tree;
    let b = View::Frame {
        width: Some(200),
        height: Some(20),
        animation: None,
        child: Box::new(View::Spacer),
    }
    .build()
    .expect("b")
    .tree;
    let (same, _) = a.compare_with_limits(Some(&b)).expect("compare");
    assert!(!same, "ViewKind::Frame width must be visible to compare");
}

#[test]
fn reading_order_alone_is_valid_accessibility_metadata() {
    let tree = View::Text("x".into())
        .with_reading_order(3)
        .build()
        .expect("reading order alone satisfies accessibility validation")
        .tree;
    tree.validate().expect("tree validates");
    let restored: ViewTree =
        serde_json::from_str(&serde_json::to_string(&tree).unwrap()).expect("tree deserializes");
    assert_eq!(restored, tree);
}

#[test]
fn validation_accepts_zero_size_fill_sentinels_and_rejects_oversized_media() {
    let base = View::Text("x".into()).build().expect("builds").tree;

    let mut image = base.clone();
    image.root.kind = ViewKind::Image {
        source: "data:image/png;base64,AA==".into(),
        width: 0,
        height: 16,
        fit: view::ImageFit::Contain,
        corner_radius: None,
        tint: None,
    };
    assert!(image.validate().is_ok(), "zero dimension means auto-size");

    let mut oversized_image = base.clone();
    oversized_image.root.kind = ViewKind::Image {
        source: "data:image/png;base64,AA==".into(),
        width: 4097,
        height: 16,
        fit: view::ImageFit::Contain,
        corner_radius: None,
        tint: None,
    };
    assert!(oversized_image.validate().unwrap_err().contains("image"));

    let mut scroll = base.clone();
    scroll.root.kind = ViewKind::ScrollView {
        height: 0,
        auto_height: false,
        follow_bottom: false,
        scroll_to: None,
        scrollbar: view::ScrollbarVisibility::Auto,
        observer: None,
    };
    assert!(scroll.validate().is_ok(), "zero height means fill");

    let mut oversized_scroll = base.clone();
    oversized_scroll.root.kind = ViewKind::ScrollView {
        height: 16_385,
        auto_height: false,
        follow_bottom: false,
        scroll_to: None,
        scrollbar: view::ScrollbarVisibility::Auto,
        observer: None,
    };
    assert!(
        oversized_scroll
            .validate()
            .unwrap_err()
            .contains("scroll view")
    );

    let mut horizontal = base.clone();
    horizontal.root.kind = ViewKind::HorizontalScrollView {
        width: 0,
        id: None,
        scroll_to: None,
        scrollbar: view::ScrollbarVisibility::Auto,
        observer: None,
    };
    assert!(horizontal.validate().is_ok(), "zero width means fill");

    let mut oversized_horizontal = base;
    oversized_horizontal.root.kind = ViewKind::HorizontalScrollView {
        width: 32_769,
        id: None,
        scroll_to: None,
        scrollbar: view::ScrollbarVisibility::Auto,
        observer: None,
    };
    assert!(
        oversized_horizontal
            .validate()
            .unwrap_err()
            .contains("horizontal scroll view")
    );
}

#[test]
fn validation_rejects_out_of_range_slider_style_and_text_debounce() {
    let slider = View::Slider(view::SliderView::new(0.5, 0.0, 1.0))
        .build()
        .expect("builds")
        .tree;

    let mut color = slider.clone();
    if let ViewKind::Slider { track_color, .. } = &mut color.root.kind {
        *track_color = Some("orange".into());
    }
    assert!(color.validate().unwrap_err().contains("slider style"));

    let mut thickness = slider.clone();
    if let ViewKind::Slider {
        track_thickness, ..
    } = &mut thickness.root.kind
    {
        *track_thickness = Some(40.0);
    }
    assert!(thickness.validate().unwrap_err().contains("slider style"));

    let mut height = slider;
    if let ViewKind::Slider { height, .. } = &mut height.root.kind {
        *height = Some(4.0);
    }
    assert!(height.validate().unwrap_err().contains("slider style"));

    let mut field = View::TextField(view::TextFieldView::new("v", "p"))
        .build()
        .expect("builds")
        .tree;
    if let ViewKind::TextField { debounce_ms, .. } = &mut field.root.kind {
        *debounce_ms = Some(5001);
    }
    assert!(field.validate().unwrap_err().contains("debounce"));
}

#[test]
fn diff_reports_accessibility_and_modifier_changes_as_updated() {
    let before = View::Text("x".into())
        .with_accessibility_name("before")
        .build()
        .expect("builds")
        .tree;
    let after = View::Text("x".into())
        .with_accessibility_name("after")
        .build()
        .expect("builds")
        .tree;
    let diff = before.diff(&after);
    assert_eq!(diff.changes.len(), 1);
    assert_eq!(diff.changes[0].kind, view::NodeChangeKind::Updated);
    assert_eq!(diff.changes[0].identity, before.root.identity);
}
