use super::*;

#[test]
fn vertical_stack_text_uses_available_width_instead_of_ellipsizing_intrinsic_width() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-vstack-text-width-{}.ame",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"
app TextWidthMeasure {
  window { title: "Text width" size: 900, 600 min_size: 320, 240 }
  view {
    Padding(20) {
      VStack(spacing: 8) {
        Title("Layer inventory")
        Caption("A long caption should use the available stack width")
      }
    }
  }
}

"#,
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "900x600",
            "--assert-width-range",
            "Layer inventory=700,900",
            "--assert-width-range",
            "A long caption should use the available stack width=700,900",
            "--output",
            "summary",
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
}

#[test]
fn conditional_text_after_action_uses_the_current_viewport_width() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-dynamic-text-width-{}.ame",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"
app DynamicTextWidth {
  window { title: "Dynamic text width" size: 900, 600 min_size: 320, 240 }
  state submitted: Bool = false;
  state username: String = "SuperDeveloper";
  view {
    Padding(20) {
      VStack(spacing: 8) {
        Button("Register", action: register)
        If(submitted) { Text("User: {username}") }
      }
    }
  }
  action register { submitted = true; }
}
"#,
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "900x600",
            "--click",
            "Register",
            "--assert-text-contains",
            "User: SuperDeveloper",
            "--max-clipped-text-pixels",
            "0",
            "--output",
            "summary",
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
}

#[test]
fn nested_modal_card_shrink_wraps_text_and_stays_centered() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-nested-modal-{}.ame",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"
app NestedModalMeasure {
  window { title: "Nested modal" size: 800, 600 min_size: 320, 240 }
  view {
    Overlay {
      Text("Main dashboard background")
      Overlay {
        Card { Text("Outer confirmation dialog") }
        Card { Text("Inner error dialog title") }
      }
    }
  }
}
"#,
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "800x600",
            "--assert-text",
            "Inner error dialog title",
            "--max-clipped-text-pixels",
            "0",
            "--output",
            "json",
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
    let nodes = report["report"]["nodes"].as_array().unwrap();
    let inner_text = nodes
        .iter()
        .find(|node| node["label"] == "Inner error dialog title")
        .unwrap();
    let bounds = inner_text["geometry"]["bounds"].as_array().unwrap();
    let (x, y, width, height) = (
        bounds[0].as_f64().unwrap(),
        bounds[1].as_f64().unwrap(),
        bounds[2].as_f64().unwrap(),
        bounds[3].as_f64().unwrap(),
    );
    assert!(width > 100.0, "modal text collapsed to {width}px");
    assert!(height < 40.0, "single-line modal text grew to {height}px");
    assert!((x + width / 2.0 - 400.0).abs() < 1.0);
    assert!((y + height / 2.0 - 314.0).abs() < 1.0);
}

#[test]
fn badge_keeps_its_child_and_places_a_compact_labeled_chip_at_the_child_corner() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-badge-layout-{}.ame",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"
app BadgeLayout {
  window { title: "Badge layout" size: 600, 400 min_size: 320, 240 }
  action notify;
  view { Padding(24) { VStack(spacing: 8) { Badge("NEW") { Button("Notifications", action: notify) } } } }
}
"#,
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "600x400",
            "--assert-text",
            "Notifications",
            "--assert-text",
            "NEW",
            "--output",
            "json",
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
    let output: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let nodes = output["report"]["nodes"].as_array().unwrap();
    let bounds = |node: &serde_json::Value| {
        node["geometry"]["bounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_f64().unwrap() as f32)
            .collect::<Vec<_>>()
    };
    let child = nodes
        .iter()
        .find(|node| node["label"] == "Notifications")
        .unwrap();
    let chip = nodes
        .iter()
        .find(|node| node["kind"] == "material" && node["accessibility_name"] == "NEW")
        .unwrap();
    let label = nodes.iter().find(|node| node["label"] == "NEW").unwrap();
    let child_bounds = bounds(child);
    let chip_bounds = bounds(chip);
    let label_bounds = bounds(label);
    assert!(child_bounds[2] > 0.0 && child_bounds[3] > 0.0);
    assert!(chip_bounds[0] > child_bounds[0]);
    assert!(chip_bounds[0] < child_bounds[0] + child_bounds[2]);
    assert!(chip_bounds[1] < child_bounds[1] + 8.0);
    assert!(chip_bounds[2] <= 64.0 && chip_bounds[3] <= 30.0);
    assert!(label_bounds[2] > 1.0 && label_bounds[3] > 1.0);
}

#[test]
fn measure_click_activates_a_labeled_navigation_item() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-navigation-click-{}.ame",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"
app NavigationClick {
  window { title: "Navigation click" size: 480, 240 min_size: 320, 200 }
  action navigate;
  view {
    NavigationItem("Library", width: 220, selected: true, group: "primary", key: "library", action: navigate) {
      Icon("home", 20)
    }
  }
}

"#,
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--click", "Library", "--output", "summary"])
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
    assert_eq!(report["clicks"][0]["label"], "Library");
    assert!(
        report["clicks"][0]["dispatch_and_rebuild_ms"]
            .as_f64()
            .is_some_and(|duration| duration >= 0.0)
    );
}

#[test]
fn measure_types_into_a_text_field_by_placeholder_without_echoing_input() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-text-input-{}.ame",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"
app TextInputMeasure {
  window { title: "Text input" size: 480, 240 min_size: 320, 200 }
  bind query: String = "";
  action query_changed;
  view { TextField(bind: query, "Search", action: query_changed) }
}
"#,
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--type", "Search=hello", "--output", "summary"])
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
    assert_eq!(report["typing"][0]["field"], "Search");
    assert_eq!(report["typing"][0]["inserted_characters"], 5);
    assert_eq!(report["typing"][0]["changed"], true);
    assert!(report.to_string().find("hello").is_none());
}

#[test]
fn ame_workspace_can_measure_full_window_content_without_a_width_cap() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-unbounded-workspace-{}.ame",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"
app UnboundedWorkspace {
  content_max_width: none;
  window { title: "Unbounded workspace" size: 1600, 900 min_size: 320, 240 }
  view {
    HStack(spacing: 0) { Spacer }
      .accessible(role: group, name: "Workspace canvas")
  }
}
"#,
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "1600x900",
            "--assert-width-range",
            "Workspace canvas=1500,1600",
            "--output",
            "summary",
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
    assert_eq!(report["passed"], true);
    assert_eq!(
        report["viewports"][0]["size_range_assertions"][0]["actual"],
        1552.0
    );
}

#[test]
fn ame_variable_height_rows_keep_exact_geometry_in_the_headless_renderer() {
    let source = r#"
app VariableRows {
  window { title: "Variable rows" size: 320, 180 min_size: 320, 180 }
  record Row { id: Int; label: String; height: Int; }
  bind rows: List<Row> = [];
  view { ForEach(rows, row, key: id, height: 50, row_height: 24, row_height_field: height, overscan: 0) { Text(row.label) } }
}
"#;
    let mut runtime = compile("variable_rows_headless.ame", source).unwrap();
    runtime
        .set_binding(
            "rows",
            ame_ui::lang::Value::List(
                [(1, 15), (2, 35), (3, 10), (4, 40)]
                    .into_iter()
                    .map(|(id, height)| {
                        ame_ui::lang::Value::Record(std::collections::BTreeMap::from([
                            ("id".to_owned(), ame_ui::lang::Value::Int(id)),
                            (
                                "label".to_owned(),
                                ame_ui::lang::Value::String(format!("Row {id}")),
                            ),
                            ("height".to_owned(), ame_ui::lang::Value::Int(height)),
                        ]))
                    })
                    .collect(),
            ),
        )
        .unwrap();
    let harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 320,
            height: 180,
        },
    )
    .unwrap();
    fn find_list(node: &ame_ui::view::ViewNode) -> Option<&ame_ui::view::ViewNode> {
        if matches!(node.kind, ame_ui::view::ViewKind::VirtualList { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_list)
    }
    let list = find_list(&harness.tree().root).expect("windowed ForEach lowers to VirtualList");
    assert_eq!(list.children.len(), 2);
    let first = harness.layout_metrics(list.children[0].id).unwrap().bounds;
    let second = harness.layout_metrics(list.children[1].id).unwrap().bounds;
    assert!((first[3] - 15.0).abs() < 0.1);
    assert!((second[1] - first[1] - 15.0).abs() < 0.1);
    assert!((second[3] - 35.0).abs() < 0.1);
}

#[test]
fn ame_shared_tree_can_be_measured_and_clicked_without_a_window() {
    let runtime = compile("counter.ame", COUNTER).unwrap();
    let mut harness = UiTestHarness::new_with_scale_factor(
        runtime,
        Viewport {
            width: 800,
            height: 600,
        },
        2.0,
    )
    .unwrap();
    let button = harness.find_button("Add").expect(".ame button is present");
    let measured = harness.layout_metrics(button).unwrap().bounds;
    let hit_bounds = harness.button_bounds(button).unwrap();
    for (actual, expected) in measured.into_iter().zip(hit_bounds) {
        assert!(
            (actual - expected).abs() < 0.01,
            "measurement {actual} != painted hit bound {expected}"
        );
    }
    let report = harness.measurement_report().unwrap();
    assert_eq!(report.viewport, [800, 600]);
    assert_eq!(report.scale_factor, 2.0);
    let reported_button = report.nodes.iter().find(|node| node.id == button).unwrap();
    assert_eq!(reported_button.kind, "button");
    assert!(reported_button.label.as_deref().unwrap().contains("Add"));
    assert_eq!(reported_button.geometry.unwrap().bounds, hit_bounds);
    assert!(harness.click_button(button).unwrap());
    assert_eq!(
        harness.app().state("count"),
        Some(&ame_ui::lang::Value::Int(1))
    );
}

#[test]
fn animated_visibility_can_be_measured_without_opening_a_window() {
    let mut harness = UiTestHarness::new(
        compile("animated_visibility.ame", ANIMATED_VISIBILITY).unwrap(),
        Viewport {
            width: 640,
            height: 360,
        },
    )
    .unwrap();
    let control = harness
        .find_button("Playback controls")
        .expect("hidden control remains in the tree");
    let reveal = harness.find_button("Reveal").unwrap();
    let reveal_bounds_when_hidden = harness.layout_metrics(reveal).unwrap().bounds;
    let bounds_when_hidden = harness
        .layout_metrics(control)
        .expect("hidden control keeps layout geometry")
        .bounds;
    assert!(harness.button_bounds(control).is_none());
    assert_eq!(
        harness
            .visual_mass_metrics(control)
            .unwrap()
            .contributing_pixels,
        0,
        "a fully hidden control should not paint"
    );

    harness
        .app_mut()
        .set_binding("controls_visible", ame_ui::lang::Value::Bool(true))
        .unwrap();
    harness.refresh().unwrap();
    assert!(harness.button_bounds(control).is_some());
    harness
        .advance_animation_time(std::time::Duration::from_millis(120))
        .unwrap();
    let halfway = harness.visual_mass_metrics(control).unwrap();
    let bounds_halfway = harness.layout_metrics(control).unwrap().bounds;
    assert!(halfway.contributing_pixels > 0);

    harness
        .advance_animation_time(std::time::Duration::from_millis(120))
        .unwrap();
    let bounds_when_visible = harness.layout_metrics(control).unwrap().bounds;
    let reveal_bounds_when_visible = harness.layout_metrics(reveal).unwrap().bounds;
    assert!((bounds_when_hidden[1] - bounds_when_visible[1] - 12.0).abs() < 0.01);
    assert!(
        bounds_when_hidden[1] > bounds_halfway[1] && bounds_halfway[1] > bounds_when_visible[1],
        "hidden {bounds_when_hidden:?}, halfway {bounds_halfway:?}, visible {bounds_when_visible:?}"
    );
    assert_eq!(reveal_bounds_when_hidden, reveal_bounds_when_visible);
    assert!(harness.visual_mass_metrics(control).unwrap().contrast_mass > halfway.contrast_mass);
}

#[test]
fn measure_command_checks_animated_visibility_motion_without_opening_a_window() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-visibility-motion-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, ANIMATED_VISIBILITY).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--action",
            "reveal_controls",
            "--sample-ms",
            "0",
            "--sample-ms",
            "120",
            "--sample-ms",
            "240",
            "--sample-ms",
            "300",
            "--track",
            "Playback controls",
            "--assert-motion",
            "Playback controls",
            "--assert-settled",
            "Playback controls",
            "--output",
            "summary",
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
    assert_eq!(report["passed"], true);
    let samples = report["viewports"].as_array().unwrap();
    assert_eq!(samples.len(), 4);
    let offsets = samples
        .iter()
        .map(|sample| {
            sample["tracked_nodes"][0]["visual_bounds"][1]
                .as_f64()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(offsets[0] > offsets[1], "{offsets:?}");
    assert!(offsets[1] > offsets[2], "{offsets:?}");
    assert_eq!(offsets[2], offsets[3]);
    assert!(samples.iter().all(|sample| {
        sample["motion_assertions"][0]["moved"] == true
            && sample["settled_assertions"][0]["settled"] == true
    }));
}

#[test]
fn measure_command_checks_yureru_style_navigation_stays_anchored_during_selection() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-stable-navigation-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, STABLE_NAV_SELECTION).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "480x300",
            "--click",
            "Select Library",
            "--sample-ms",
            "0",
            "--sample-ms",
            "80",
            "--sample-ms",
            "160",
            "--sample-ms",
            "220",
            "--assert-stationary",
            "⌂",
            "--assert-stationary",
            "Library",
            "--assert-visual-aligned-y",
            "⌂::Library",
            "--output",
            "summary",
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
    assert_eq!(report["clicks"][0]["label"], "Select Library");
    assert_eq!(report["passed"], true);
    let viewports = report["viewports"].as_array().unwrap();
    assert_eq!(viewports.len(), 4);
    for viewport in viewports {
        let stationary = viewport["stationary_assertions"].as_array().unwrap();
        assert_eq!(stationary.len(), 2);
        assert!(stationary.iter().all(|assertion| {
            assertion["stationary"] == true
                && assertion["max_displacement_from_first_sample"] == 0.0
        }));
        let alignment = viewport["visual_alignment_assertions"].as_array().unwrap();
        assert_eq!(alignment.len(), 1);
        assert_eq!(alignment[0]["aligned"], true);
    }
}

