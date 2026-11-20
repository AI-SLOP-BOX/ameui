use super::*;

#[test]
fn responsive_shell_reflows_and_settles_at_desktop_widths_and_scales() {
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/responsive_shell.ame");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(source)
        .args([
            "--viewport",
            "960x900",
            "--viewport",
            "1440x900",
            "--scale",
            "1",
            "--scale",
            "2",
            "--action",
            "toggle_sidebar",
            "--sample-ms",
            "0",
            "--sample-ms",
            "120",
            "--sample-ms",
            "240",
            "--sample-ms",
            "360",
            "--assert-motion",
            "Navigation sidebar",
            "--assert-settled",
            "Navigation sidebar",
            "--assert-motion",
            "Workspace",
            "--assert-settled",
            "Workspace",
            "--max-overflows",
            "0",
            "--max-clipped-text-pixels",
            "0",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["passed"], true);
    assert_eq!(report["all_viewports_within_minimum_window_size"], true);
    let reports = report["viewports"].as_array().unwrap();
    assert_eq!(reports.len(), 16, "2 widths × 2 scales × 4 time samples");
    for sample in reports {
        assert_eq!(sample["layout_overflows"], 0);
        assert_eq!(sample["clipped_text_pixels"], 0);
        assert_eq!(sample["within_minimum_window_size"], true);
        assert!(
            sample["motion_assertions"]
                .as_array()
                .unwrap()
                .iter()
                .all(|assertion| assertion["moved"] == true)
        );
        assert!(
            sample["settled_assertions"]
                .as_array()
                .unwrap()
                .iter()
                .all(|assertion| assertion["settled"] == true)
        );
    }
}

#[test]
fn measure_command_asserts_overflow_for_a_labeled_subtree() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-overflow-assertion-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, OVERFLOW_ASSERTION).unwrap();
    let measure = |label: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
            .arg("measure")
            .arg(&path)
            .args([
                "--viewport",
                "480x300",
                "--assert-no-overflow",
                label,
                "--output",
                "summary",
            ])
            .output()
            .unwrap()
    };

    let overflow = measure("library");
    assert!(!overflow.status.success());
    let overflow_report: serde_json::Value = serde_json::from_slice(&overflow.stdout).unwrap();
    assert_eq!(overflow_report["passed"], false);
    let assertion = &overflow_report["viewports"][0]["overflow_assertions"][0];
    assert_eq!(assertion["label"], "library");
    assert_eq!(assertion["passed"], false);
    assert_eq!(assertion["overflowing_descendants"][0]["overflow_x"], 260.0);

    let safe = measure("safe");
    std::fs::remove_file(path).unwrap();
    assert!(
        safe.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&safe.stderr),
        String::from_utf8_lossy(&safe.stdout)
    );
    let safe_report: serde_json::Value = serde_json::from_slice(&safe.stdout).unwrap();
    assert_eq!(safe_report["passed"], true);
    assert_eq!(
        safe_report["viewports"][0]["overflow_assertions"][0]["no_overflow"],
        true
    );
}

#[test]
fn measure_command_asserts_paint_clipping_for_a_labeled_subtree() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-paint-clip-assertion-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, PAINT_CLIP_ASSERTION).unwrap();
    let measure = |label: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
            .arg("measure")
            .arg(&path)
            .args([
                "--viewport",
                "480x300",
                "--assert-no-clip",
                label,
                "--output",
                "summary",
            ])
            .output()
            .unwrap()
    };

    let clipped = measure("Clipped");
    assert!(
        !clipped.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&clipped.stderr),
        String::from_utf8_lossy(&clipped.stdout)
    );
    assert!(
        !clipped.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&clipped.stderr)
    );
    let clipped_report: serde_json::Value = serde_json::from_slice(&clipped.stdout).unwrap();
    assert_eq!(clipped_report["passed"], false);
    let assertion = &clipped_report["viewports"][0]["paint_clip_assertions"][0];
    assert_eq!(assertion["label"], "Clipped");
    assert_eq!(assertion["passed"], false);
    assert_eq!(
        assertion["clipped_descendants"].as_array().unwrap().len(),
        1
    );
    assert_ne!(
        assertion["clipped_descendants"][0]["bounds"],
        assertion["clipped_descendants"][0]["visible_bounds"]
    );

    let safe = measure("Safe");
    std::fs::remove_file(path).unwrap();
    assert!(
        safe.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&safe.stderr),
        String::from_utf8_lossy(&safe.stdout)
    );
    let safe_report: serde_json::Value = serde_json::from_slice(&safe.stdout).unwrap();
    assert_eq!(safe_report["passed"], true);
    assert_eq!(
        safe_report["viewports"][0]["paint_clip_assertions"][0]["passed"],
        true
    );
}

#[test]
fn measurement_reports_alignment_container_through_sizing_wrappers() {
    use ame_ui::view::View;

    let viewport = Viewport {
        width: 640,
        height: 360,
    };
    let mut harness = UiTestHarness::from_view_factory(
        || View::Frame {
            width: Some(640),
            height: Some(360),
            child: Box::new(View::HStack(vec![View::Frame {
                width: Some(100),
                height: Some(40),
                child: Box::new(View::Text("Anchor target".to_owned())),
            }])),
        },
        viewport,
        1.0,
    )
    .unwrap();

    let report = harness.measurement_report().unwrap();
    let target = report
        .nodes
        .iter()
        .find(|node| node.label.as_deref() == Some("Anchor target"))
        .and_then(|node| node.geometry)
        .expect("target text should have geometry");
    let direct_parent = target.parent_bounds.expect("frame parent is measured");
    let alignment_reference = target
        .alignment_reference_bounds
        .expect("nearest HStack alignment container is measured");

    assert!(direct_parent[2] <= 100.0);
    assert!(
        (alignment_reference[2] - viewport.width as f32).abs() < 1.0,
        "alignment reference: {alignment_reference:?}"
    );
    assert_ne!(target.parent_center_delta, target.alignment_center_delta);
    assert!(!target.is_centered_in_alignment_reference(0.5));
    assert!(target.alignment_center_delta.unwrap()[0].abs() > 200.0);
}

#[test]
fn ame_drop_target_acceptance_and_preview_reach_the_shared_tree() {
    use ame_ui::view::{DropAccept, DropPreview, ViewKind, ViewNode};

    fn find_drop_target(node: &ViewNode) -> Option<&ViewNode> {
        matches!(node.kind, ViewKind::DropTarget { .. })
            .then_some(node)
            .or_else(|| node.children.iter().find_map(find_drop_target))
    }

    let mut harness = UiTestHarness::new(
        compile("typed-drop-zone.ame", TYPED_DROP_ZONE).unwrap(),
        Viewport {
            width: 640,
            height: 480,
        },
    )
    .unwrap();
    let target = find_drop_target(&harness.tree().root).expect("drop target is lowered");
    assert!(matches!(
        &target.kind,
        ViewKind::DropTarget { accepts, preview, .. }
            if accepts == &[DropAccept::Image, DropAccept::Video]
                && *preview == DropPreview::Highlight
    ));
    assert!(
        harness
            .measurement_report()
            .unwrap()
            .nodes
            .iter()
            .any(|node| node.kind == "drop_target")
    );
}

#[test]
fn ame_dock_space_updates_serialized_layout_and_emits_change_action() {
    let runtime = compile("dock-space.ame", DOCK_SPACE).unwrap();
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 720,
            height: 480,
        },
    )
    .unwrap();

    let button = harness.find_button("Inspector").expect("dock tab exists");
    let bounds = harness.button_bounds(button).unwrap();
    assert!(
        harness
            .click(
                f64::from(bounds[0] + bounds[2] * 0.5),
                f64::from(bounds[1] + bounds[3] * 0.5),
            )
            .unwrap()
            .is_some()
    );

    let Some(ame_ui::lang::Value::String(serialized)) = harness.app().state("workspace") else {
        panic!("DockSpace keeps its layout in the declared String state");
    };
    let layout = ame_ui::DockLayout::from_json(serialized).unwrap();
    assert!(matches!(
        layout.root(),
        ame_ui::DockNode::Tabs { active, .. } if active == "inspector"
    ));
    let action = harness.app_mut().take_pending_event().unwrap();
    assert_eq!(action.name, "workspace_changed");
    assert!(matches!(
        action.value,
        Some(ame_ui::event::ActionValue::Text(_))
    ));
}

#[test]
fn ame_dock_space_uses_inline_topology_only_when_saved_layout_is_empty() {
    use ame_ui::view::{ViewKind, ViewNode};

    fn split_ratios(node: &ViewNode, ratios: &mut Vec<f32>) {
        if let ViewKind::SplitPane { ratio, .. } = &node.kind {
            ratios.push(*ratio);
        }
        for child in &node.children {
            split_ratios(child, ratios);
        }
    }

    let runtime = compile("inline-dock-space.ame", INLINE_DOCK_SPACE).unwrap();
    let harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 720,
            height: 480,
        },
    )
    .unwrap();
    let mut ratios = Vec::new();
    split_ratios(&harness.tree().root, &mut ratios);
    assert_eq!(ratios.len(), 1);
    assert!((ratios[0] - 0.64).abs() < 0.001);

    let saved_layout = r#"{"version":1,"root":{"type":"tabs","id":"saved_tabs","panels":["scene","inspector"],"active":"inspector"}}"#;
    let restored_source = INLINE_DOCK_SPACE.replace(
        "state workspace: String = \"\";",
        &format!(
            "state workspace: String = \"{}\";",
            saved_layout.replace('"', "\\\"")
        ),
    );
    let runtime = compile("restored-dock-space.ame", &restored_source).unwrap();
    let harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 720,
            height: 480,
        },
    )
    .unwrap();
    ratios.clear();
    split_ratios(&harness.tree().root, &mut ratios);
    assert!(ratios.is_empty(), "saved topology must override `initial`");
    assert!(harness.find_button("Inspector").is_some());
}

#[test]
fn ame_dock_space_rejects_initial_layouts_with_undeclared_panel_ids() {
    let invalid = DOCK_SPACE.replace(
        "\\\"scene\\\",\\\"inspector\\\"",
        "\\\"scene\\\",\\\"missing\\\"",
    );
    let error = compile("invalid-dock-space.ame", &invalid).unwrap_err();
    assert!(
        error
            .message
            .contains("panel view `missing` was not supplied"),
        "{error}"
    );
}

#[test]
fn ame_dock_space_applies_pointer_tab_drop_to_layout_state() {
    use ame_ui::view::{ViewKind, ViewNode};

    fn find_drag_source(node: &ViewNode, payload: &str) -> Option<ame_ui::view::ViewId> {
        (matches!(&node.kind, ViewKind::DragSource { payload: value, .. } if value == payload))
            .then_some(node.id)
            .or_else(|| {
                node.children
                    .iter()
                    .find_map(|child| find_drag_source(child, payload))
            })
    }

    fn find_drop_target(node: &ViewNode, suffix: &str) -> Option<ame_ui::view::ViewId> {
        matches!(&node.kind, ViewKind::DropTarget { action_id, .. } if action_id.ends_with(suffix))
            .then_some(node.id)
            .or_else(|| {
                node.children
                    .iter()
                    .find_map(|child| find_drop_target(child, suffix))
            })
    }

    let runtime = compile("split-dock-space.ame", SPLIT_DOCK_SPACE).unwrap();
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 720,
            height: 480,
        },
    )
    .unwrap();
    let source = find_drag_source(&harness.tree().root, "ame.dock.panel.scene")
        .expect("scene tab is draggable");
    let target = find_drop_target(&harness.tree().root, "|drop|inspector_tabs")
        .expect("inspector tab group is a drop target");
    let target_bounds = harness.layout_metrics(target).unwrap().bounds;
    assert!(
        harness
            .drag_and_drop(
                source,
                f64::from(target_bounds[0] + target_bounds[2] * 0.5),
                f64::from(target_bounds[1] + target_bounds[3] * 0.5),
            )
            .unwrap()
    );

    let Some(ame_ui::lang::Value::String(serialized)) = harness.app().state("workspace") else {
        panic!("DockSpace keeps its layout in the declared String state");
    };
    let layout = ame_ui::DockLayout::from_json(serialized).unwrap();
    assert!(
        matches!(
            layout.root(),
            ame_ui::DockNode::Tabs { id, panels, active }
                if id == "inspector_tabs" && panels == &["inspector", "scene"] && active == "scene"
        ),
        "unexpected dock result: {layout:?}"
    );
    assert_eq!(
        harness.app_mut().take_pending_event().unwrap().name,
        "workspace_changed"
    );
}

#[test]
fn ame_dock_space_updates_split_ratio_through_its_named_action() {
    use ame_ui::{
        app::App,
        event::{ActionValue, AmeEvent},
        view::{ViewKind, ViewNode},
    };

    fn find_split_action(node: &ViewNode) -> Option<(ame_ui::view::ViewId, String)> {
        if let ViewKind::SplitPane {
            action_id: Some(action_id),
            ..
        } = &node.kind
        {
            return Some((node.id, action_id.clone()));
        }
        node.children.iter().find_map(find_split_action)
    }

    let runtime = compile("split-dock-space.ame", SPLIT_DOCK_SPACE).unwrap();
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 720,
            height: 480,
        },
    )
    .unwrap();
    let (target, action_id) = find_split_action(&harness.tree().root)
        .expect("split view carries its serialized layout action ID");
    harness.app_mut().on_event(&AmeEvent::ActionInvoked {
        target,
        action_id,
        value: Some(ActionValue::Number(0.62)),
    });

    let Some(ame_ui::lang::Value::String(serialized)) = harness.app().state("workspace") else {
        panic!("DockSpace keeps its layout in the declared String state");
    };
    let layout = ame_ui::DockLayout::from_json(serialized).unwrap();
    assert!(matches!(
        layout.root(),
        ame_ui::DockNode::Split { ratio, .. } if (*ratio - 0.62).abs() < 0.001
    ));
    assert_eq!(
        harness.app_mut().take_pending_event().unwrap().name,
        "workspace_changed"
    );
}

#[test]
fn scrolling_updates_reported_painted_bounds_and_clips() {
    use ame_ui::view::{ButtonView, View};
    let mut harness = UiTestHarness::from_view_factory(
        || View::ScrollView {
            height: 100,
            follow_bottom: false,
            scroll_to: None,
            id: None,
            children: vec![
                View::Frame {
                    width: None,
                    height: Some(300),
                    child: Box::new(View::Spacer),
                },
                View::Button(ButtonView::new("Bottom")),
            ],
        },
        Viewport {
            width: 420,
            height: 360,
        },
        1.0,
    )
    .unwrap();
    let button = harness.find_button("Bottom").unwrap();
    let before = harness.measurement_report().unwrap();
    let before_y = before
        .nodes
        .iter()
        .find(|node| node.id == button)
        .unwrap()
        .geometry
        .unwrap()
        .bounds[1];
    assert!(before.paint_clips.iter().any(|clip| clip.node == button));
    assert!(harness.scroll_at(80.0, 48.0, 0.0, -220.0).unwrap());
    let after = harness.measurement_report().unwrap();
    let after_y = after
        .nodes
        .iter()
        .find(|node| node.id == button)
        .unwrap()
        .geometry
        .unwrap()
        .bounds[1];
    assert!(
        after_y < before_y - 100.0,
        "before={before_y}, after={after_y}"
    );
    assert_eq!(
        after
            .nodes
            .iter()
            .find(|node| node.id == button)
            .unwrap()
            .geometry
            .unwrap()
            .bounds,
        harness.button_bounds(button).unwrap()
    );
}

#[test]
fn text_raster_measurement_detects_glyphs_cut_off_by_a_narrow_box() {
    use ame_ui::view::View;
    for scale in [1.0, 2.0] {
        let mut harness = UiTestHarness::from_view_factory(
            || {
                View::VStack(vec![
                    View::SelectableText("長い文字列 This text is much wider than its box".into())
                        .frame(Some(36), Some(30)),
                    View::Text("OK".into()),
                ])
            },
            Viewport {
                width: 420,
                height: 300,
            },
            scale,
        )
        .unwrap();
        let report = harness.measurement_report().unwrap();
        let narrow = report
            .nodes
            .iter()
            .find(|node| node.kind == "selectable_text")
            .unwrap()
            .id;
        let short = report
            .nodes
            .iter()
            .find(|node| node.label.as_deref() == Some("OK"))
            .unwrap()
            .id;
        let clipped = report
            .text_rasters
            .iter()
            .find(|item| item.node == narrow)
            .unwrap();
        let visible = report
            .text_rasters
            .iter()
            .find(|item| item.node == short)
            .unwrap();
        assert!(clipped.clipped_pixels > 0, "{clipped:?}");
        assert!(clipped.clipped_bounds_px.is_some(), "{clipped:?}");
        assert!(clipped.ink_pixels > clipped.clipped_pixels);
        assert_eq!(visible.clipped_pixels, 0, "{visible:?}");
        assert_eq!(visible.clipped_bounds_px, None, "{visible:?}");
        let visible_center_delta = visible.parent_center_delta_px.unwrap();
        assert!(
            visible_center_delta[0] < -5.0,
            "left-aligned short text should have its ink center left of the parent center: {visible:?}"
        );
    }
}

#[test]
fn measure_command_outputs_json_for_an_ame_app() {
    let path = std::env::temp_dir().join(format!("ameui-measure-{}.ame", std::process::id()));
    std::fs::write(&path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--width",
            "800",
            "--height",
            "600",
            "--scale",
            "2",
            "--action",
            "increment",
            "--scroll",
            "40,40,0,-30",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["report"]["viewport"], serde_json::json!([800, 600]));
    assert_eq!(report["report"]["scale_factor"], 2.0);
    assert!(report["report"]["nodes"].as_array().unwrap().len() > 1);
    assert_eq!(report["actions"][0]["action"], "increment");
    assert!(report["actions"][0]["dispatch_ms"].as_f64().unwrap() >= 0.0);
    assert_eq!(report["scrolls"][0]["consumed"], false);
    assert!(
        report["report"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["label"].as_str() == Some("Count: 1"))
    );
    assert!(
        report["report"]["text_rasters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|measure| {
                !measure["ink_centroid_px"].is_null()
                    && !measure["parent_center_delta_px"].is_null()
            })
    );
    assert!(
        report["headless_build_layout_and_record_ms"]
            .as_f64()
            .unwrap()
            >= 0.0
    );
}

#[test]
fn measure_json_reports_resolved_adaptive_grid_constraints() {
    let path = std::env::temp_dir().join(format!("ameui-grid-metrics-{}.ame", std::process::id()));
    std::fs::write(&path, ADAPTIVE_GRID).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--width", "900", "--height", "420"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let grid = report["report"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|node| node.get("adaptive_grid").filter(|value| !value.is_null()))
        .expect("adaptive grid should expose resolved metrics");
    assert_eq!(grid["available_width"], 852.0);
    assert_eq!(grid["columns"], 4);
    assert_eq!(grid["item_width"], 160.0);
    assert_eq!(grid["used_width"], 676.0);
    assert_eq!(grid["trailing_space"], 176.0);
    assert_eq!(grid["exceeds_available_width"], false);
}

