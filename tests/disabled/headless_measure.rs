use ame_ui::{app::Viewport, lang::compile, testing::UiTestHarness};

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

const COUNTER: &str = r#"
app Counter {
  window { title: "Counter" size: 640, 480 min_size: 320, 240 }
  state count: Int = 0;
  view { VStack(spacing: 8) { Text("Count: {count}") Button("Add", action: increment) } }
  action increment { count = count + 1; }
}
"#;

const ADAPTIVE_GRID: &str = r#"
app AdaptiveGridMetrics {
  window { title: "Adaptive grid metrics" size: 900, 420 min_size: 320, 240 }
  view {
    AdaptiveGrid(min_item_width: 120, max_columns: 4, spacing: 12, max_item_width: 160) {
      Card { Text("One") }
      Card { Text("Two") }
      Card { Text("Three") }
      Card { Text("Four") }
      Card { Text("Five") }
    }
  }
}
"#;

const BALANCED_TRANSPORT: &str = r#"
app BalancedTransport {
  window { title: "Balanced transport" size: 1280, 800 min_size: 320, 240 }
  view { HStack(spacing: 0) { Spacer Text("Play") Spacer } }
}
"#;

const STABLE_NAV_SELECTION: &str = r#"
app StableNavigationSelection {
  window { title: "Stable navigation selection" size: 480, 300 min_size: 320, 240 }
  bind page: String = "Other";
  view {
    VStack(spacing: 4) {
      Button("Select Library", action: select_library)
      NavigationItem("Library", width: 240, selected: page == "Library", group: "primary", key: "library", action: show_library) {
        Text("⌂")
      }
    }
  }
  action select_library { page = "Library"; }
  action show_library;
}
"#;

const OVERFLOW_ASSERTION: &str = r#"
app OverflowAssertion {
  window { title: "Overflow assertion" size: 480, 300 min_size: 320, 240 }
  view {
    VStack(spacing: 4) {
      NavigationItem("Library", width: 240, selected: false, group: "primary", key: "library", action: show_library) {
        Text("⌂").frame(width: 280, height: 20)
      }
      NavigationItem("Safe", width: 240, selected: false, group: "primary", key: "safe", action: show_library) {
        Text("⌂")
      }
    }
  }
  action show_library;
}
"#;

const PAINT_CLIP_ASSERTION: &str = r#"
app PaintClipAssertion {
  window { title: "Paint clip assertion" size: 480, 300 min_size: 320, 240 }
  view {
    VStack(spacing: 8) {
      ScrollView(80) {
        VStack(spacing: 0) {
          Spacer.frame(height: 300)
          Text("Clipped")
        }
      }
      Text("Safe")
    }
  }
}
"#;

const ANIMATED_PANEL: &str = r#"
app AnimatedPanel {
  window { title: "Animated panel" size: 640, 360 min_size: 320, 240 }
  bind panel_offset: Int = -240;
  view {
    VStack(spacing: 8) {
      Button("Reveal", action: reveal)
      ZStack {
        Text("Base")
        Positioned(left: panel_offset, top: 0, width: 200, height: 240) {
          Text("Panel")
        }.animate(duration_ms: 240, easing: ease_out_cubic)
      }
    }
  }
  action reveal { panel_offset = 0; }
}
"#;

const OVERLAP_ANIMATION: &str = r#"
app OverlapAnimation {
  window { title: "Overlap animation" size: 640, 360 min_size: 320, 240 }
  bind panel_offset: Int = 240;
  view {
    VStack(spacing: 8) {
      Button("Reveal", action: reveal)
      HStack(spacing: 0) {
        Button("Base", action: stay).frame(width: 100, height: 100)
        Offset(x: panel_offset, y: 0) {
          Button("Panel", action: stay).frame(width: 100, height: 100)
        }.animate(duration_ms: 240, easing: linear)
      }
    }
  }
  action reveal { panel_offset = -50; }
  action stay;
}
"#;

const ANIMATED_OFFSET: &str = r#"
app AnimatedOffset {
  window { title: "Animated offset" size: 640, 360 min_size: 320, 240 }
  bind offset_x: Int = 0;
  view {
    VStack(spacing: 8) {
      Button("Move", action: move_item)
      Offset(x: offset_x, y: 12) {
        Text("Shifted").frame(width: 120, height: 32)
      }.animate(duration_ms: 200, easing: linear)
      Text("Flow anchor").frame(width: 120, height: 24)
    }
  }
  action move_item { offset_x = 100; }
}
"#;

const ANIMATED_SCALE: &str = r#"
app AnimatedScale {
  window { title: "Animated scale" size: 480, 320 min_size: 320, 240 }
  bind scale_factor: Float = 1.0;
  view {
    Card { Text("Scale probe") }
      .frame(width: 220, height: 72)
      .scale(scale_factor)
      .animate(preset: hover)
  }
  action enlarge { scale_factor = 1.25; }
}
"#;

const ANIMATED_VISIBILITY: &str = r#"
app HoverControls {
  window { title: "Hover controls" size: 640, 360 min_size: 320, 240 }
  bind controls_visible: Bool = false;
  view {
    VStack(spacing: 8) {
      Button("Reveal", action: reveal_controls)
      Button("Playback controls", action: reveal_controls)
        .frame(width: 220, height: 48)
        .animated_visibility(visible: controls_visible, duration_ms: 240, easing: linear, slide_y: 12)
    }
  }
  action reveal_controls { controls_visible = true; }
}
"#;

const SCALE_OVERLAP: &str = r#"
app ScaleOverlap {
  window { title: "Scale overlap" size: 480, 320 min_size: 320, 240 }
  bind scale_factor: Float = 1.0;
  action noop;
  view {
    HStack(spacing: 0) {
      Button("Base", action: noop).frame(width: 100, height: 100)
      Button("Panel", action: noop).frame(width: 100, height: 100).scale(scale_factor).animate(preset: hover)
    }
  }
  action enlarge { scale_factor = 3.0; }
}
"#;

const TYPED_DROP_ZONE: &str = r#"
app TypedDropZone {
  window { title: "Drop zone" size: 640, 480 min_size: 320, 240 }
  action import_image;
  view {
    DropTarget(action: import_image, accepts: [Image, Video], preview: highlight) {
      Text("Drop media")
    }
  }
}
"#;

const FOCUS_PANEL: &str = r#"
app FocusPanel {
  window { title: "Focus panel" size: 640, 360 min_size: 320, 240 }
  state panel_x: Int = -220;
  view {
    VStack(spacing: 8) {
      Button("Focus panel", action: reveal).on_focus(enter: reveal, exit: conceal)
      ZStack {
        Card { Text("Background") }.frame(width: 240, height: 160)
        Positioned(left: panel_x, top: 0, width: 200, height: 160) {
          Text("Panel")
        }.animate(duration_ms: 240, easing: ease_out_cubic)
      }
    }
  }
  action reveal { panel_x = 0; }
  action conceal { panel_x = -220; }
}
"#;

const DOCK_SPACE: &str = r#"
app DockSpaceSample {
  window { title: "Docking" size: 720, 480 min_size: 400, 280 }
  state workspace: String = "{\"version\":1,\"root\":{\"type\":\"tabs\",\"id\":\"main\",\"panels\":[\"scene\",\"inspector\"],\"active\":\"scene\"}}";
  action workspace_changed {}
  view {
    DockSpace(layout: workspace, action: workspace_changed) {
      DockPanel("scene", "Scene") { Text("Scene content") }
      DockPanel("inspector", "Inspector") { Text("Inspector content") }
    }
  }
}
"#;

const SPLIT_DOCK_SPACE: &str = r#"
app SplitDockSpaceSample {
  window { title: "Docking" size: 720, 480 min_size: 400, 280 }
  state workspace: String = "{\"version\":1,\"root\":{\"type\":\"split\",\"id\":\"root\",\"axis\":\"horizontal\",\"ratio\":0.5,\"first\":{\"type\":\"tabs\",\"id\":\"scene_tabs\",\"panels\":[\"scene\"],\"active\":\"scene\"},\"second\":{\"type\":\"tabs\",\"id\":\"inspector_tabs\",\"panels\":[\"inspector\"],\"active\":\"inspector\"}}}";
  action workspace_changed {}
  view {
    DockSpace(layout: workspace, action: workspace_changed) {
      DockPanel("scene", "Scene") { Text("Scene content") }
      DockPanel("inspector", "Inspector") { Text("Inspector content") }
    }
  }
}
"#;

const INLINE_DOCK_SPACE: &str = r#"
app InlineDockSpaceSample {
  window { title: "Docking" size: 720, 480 min_size: 400, 280 }
  state workspace: String = "";
  action workspace_changed {}
  view {
    DockSpace(layout: workspace, action: workspace_changed, initial: DockSplit(id: "root", axis: horizontal, ratio: 0.64) {
      DockTabs(id: "scene_tabs", active: "scene") { DockTab("scene") }
      DockTabs(id: "inspector_tabs", active: "inspector") { DockTab("inspector") }
    }) {
      DockPanel("scene", "Scene") { Text("Scene content") }
      DockPanel("inspector", "Inspector") { Text("Inspector content") }
    }
  }
}
"#;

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

#[test]
fn measure_command_samples_animated_geometry_after_an_action() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-animation-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, ANIMATED_PANEL).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x360",
            "--viewport",
            "800x360",
            "--click",
            "Reveal",
            "--sample-ms",
            "0",
            "--sample-ms",
            "120",
            "--sample-ms",
            "240",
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
    let reports = output["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(output["clicks"][0]["label"], "Reveal");
    assert!(
        output["clicks"][0]["dispatch_and_rebuild_ms"]
            .as_f64()
            .unwrap()
            >= 0.0
    );
    for viewport_report in reports {
        let samples = viewport_report["animation_samples"].as_array().unwrap();
        let panel_x = samples
            .iter()
            .map(|sample| {
                sample["frame"]["report"]["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|node| node["label"].as_str() == Some("Panel"))
                    .unwrap()["geometry"]["bounds"][0]
                    .as_f64()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(panel_x.len(), 3);
        assert!(panel_x[0] < panel_x[1], "{panel_x:?}");
        assert!(panel_x[1] > panel_x[0] && panel_x[1] < panel_x[2]);
        assert!((panel_x[2] - panel_x[0] - 240.0).abs() < 1.0, "{panel_x:?}");
        assert_eq!(
            samples
                .iter()
                .map(|sample| sample["time_ms"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [0, 120, 240]
        );
    }
}

#[test]
fn measure_command_checks_panel_collisions_at_each_animation_sample() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-overlap-assertion-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, OVERLAP_ANIMATION).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x360",
            "--action",
            "reveal",
            "--sample-ms",
            "0",
            "--sample-ms",
            "240",
            "--assert-no-overlap",
            "Base::Panel",
            "--output",
            "summary",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        !output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !output.stdout.is_empty(),
        "measure emitted no report: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["passed"], false);
    let samples = report["viewports"].as_array().unwrap();
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[0]["sample_ms"], 0);
    assert_eq!(
        samples[0]["overlap_assertions"][0]["passed"], true,
        "{}",
        report
    );
    assert_eq!(samples[1]["sample_ms"], 240);
    assert_eq!(samples[1]["overlap_assertions"][0]["overlaps"], true);
    assert_eq!(samples[1]["overlap_assertions"][0]["passed"], false);
}

#[test]
fn overlap_assertion_detects_scale_transforms_that_cross_layout_slots() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-scale-overlap-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, SCALE_OVERLAP).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--action",
            "enlarge",
            "--sample-ms",
            "0",
            "--sample-ms",
            "200",
            "--assert-no-overlap",
            "Base::Panel",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        !output.status.success(),
        "expected scaled buttons to overlap; stderr={} stdout={}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !output.stdout.is_empty(),
        "measure emitted no report: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let samples = report["viewports"].as_array().unwrap();
    assert_eq!(samples[0]["overlap_assertions"][0]["passed"], true);
    let overlap = &samples[1]["overlap_assertions"][0];
    assert_eq!(overlap["overlaps"], true);
    assert_eq!(
        overlap["coordinate_space"],
        "logical_pixels_after_presentation_transform"
    );
}

#[test]
fn measure_command_checks_design_spacing_at_each_animation_sample() {
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-gap-assertion-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, OVERLAP_ANIMATION).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x360",
            "--action",
            "reveal",
            "--sample-ms",
            "0",
            "--sample-ms",
            "240",
            "--assert-gap-x",
            "Base::Panel=277",
            "--gap-tolerance",
            "0.5",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();

    assert!(
        !output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["passed"], false);
    let samples = report["viewports"].as_array().unwrap();
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[0]["gap_assertions"][0]["actual_gap"], 277.0);
    assert_eq!(samples[0]["gap_assertions"][0]["passed"], true);
    assert_eq!(samples[1]["gap_assertions"][0]["actual_gap"], -13.0);
    assert_eq!(samples[1]["gap_assertions"][0]["passed"], false);
}

#[test]
fn measure_summary_tracks_node_bounds_and_motion_without_opening_a_window() {
    let path = std::env::temp_dir().join(format!("ameui-measure-track-{}.ame", std::process::id()));
    std::fs::write(&path, ANIMATED_OFFSET).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--action",
            "move_item",
            "--sample-ms",
            "50",
            "--sample-ms",
            "100",
            "--track",
            "Offset",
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
    let output: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output["tracked_labels"], serde_json::json!(["Offset"]));
    let samples = output["viewports"].as_array().unwrap();
    assert_eq!(samples.len(), 2);
    let first = &samples[0]["tracked_nodes"][0];
    let second = &samples[1]["tracked_nodes"][0];
    assert_eq!(first["label"], "Offset");
    assert!(first["bounds"][0].as_f64().unwrap() < second["bounds"][0].as_f64().unwrap());
    assert!(second["delta_from_previous_sample"][0].as_f64().unwrap() > 0.0);
}

#[test]
fn animated_offset_moves_view_hit_geometry_without_moving_flow_anchor() {
    let mut harness = UiTestHarness::new(
        compile("animated_offset.ame", ANIMATED_OFFSET).unwrap(),
        Viewport {
            width: 640,
            height: 360,
        },
    )
    .unwrap();
    let bounds = |harness: &mut UiTestHarness<_>, label: &str| {
        harness
            .measurement_report()
            .unwrap()
            .nodes
            .into_iter()
            .find(|node| node.label.as_deref() == Some(label))
            .and_then(|node| node.geometry)
            .unwrap()
            .bounds
    };
    let initial = bounds(&mut harness, "Shifted");
    let anchor_before = bounds(&mut harness, "Flow anchor");
    let button = harness.find_button("Move").unwrap();
    assert!(harness.click_button(button).unwrap());
    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    let middle = bounds(&mut harness, "Shifted");
    let anchor_middle = bounds(&mut harness, "Flow anchor");
    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    let final_bounds = bounds(&mut harness, "Shifted");
    let anchor_after = bounds(&mut harness, "Flow anchor");

    assert!(
        (middle[0] - initial[0] - 50.0).abs() < 1.0,
        "{initial:?} -> {middle:?}"
    );
    assert!(
        (final_bounds[0] - initial[0] - 100.0).abs() < 1.0,
        "{initial:?} -> {final_bounds:?}"
    );
    assert_eq!(anchor_before[1], anchor_middle[1]);
    assert_eq!(anchor_before[1], anchor_after[1]);
}

#[test]
fn ame_hover_actions_drive_stateful_motion_and_headless_measurement() {
    use ame_ui::{
        event::AmeEvent,
        lang::Value,
        view::{ViewKind, ViewNode},
    };
    use std::{cell::RefCell, rc::Rc};

    const HOVER_CARD: &str = r#"
app HoverCard {
  window { title: "Hover card" size: 640, 480 min_size: 320, 240 }
  bind control_offset: Int = -64;
  action reveal_controls { control_offset = 0; }
  action hide_controls { control_offset = -64; }
  view {
    Center {
      ZStack {
        Card { Text("Artwork") }
          .frame(width: 220, height: 140)
          .on_hover(enter: reveal_controls, exit: hide_controls, exit_delay_ms: 420)
        Positioned(left: control_offset, top: 0, width: 84, height: 40) {
          Text("Play")
        }.animate(duration_ms: 200, easing: ease_out_cubic)
      }
    }
  }
}
"#;

    fn find_hover(node: &ViewNode) -> Option<ame_ui::view::ViewId> {
        if matches!(node.kind, ViewKind::HoverAction { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_hover)
    }

    fn play_x(report: &ame_ui::testing::HeadlessMeasurementReport) -> f32 {
        report
            .nodes
            .iter()
            .find(|node| node.label.as_deref() == Some("Play"))
            .and_then(|node| node.geometry)
            .expect("Play text should be measured")
            .bounds[0]
    }

    struct EventCapture {
        runtime: ame_ui::lang::AmeRuntime,
        events: Rc<RefCell<Vec<String>>>,
    }
    impl ame_ui::app::App for EventCapture {
        fn view(&mut self) -> ame_ui::view::View {
            ame_ui::app::App::view(&mut self.runtime)
        }

        fn try_shared_view_tree_arc(
            &mut self,
        ) -> Result<Option<std::sync::Arc<ame_ui::view::ViewTree>>, String> {
            ame_ui::app::App::try_shared_view_tree_arc(&mut self.runtime)
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::ActionInvoked { action_id, .. } = event {
                self.events.borrow_mut().push(action_id.clone());
            }
            ame_ui::app::App::on_event(&mut self.runtime, event);
        }
    }

    let runtime = compile("hover_card.ame", HOVER_CARD).unwrap();
    let events = Rc::new(RefCell::new(Vec::new()));
    let app = EventCapture {
        runtime,
        events: Rc::clone(&events),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 640,
            height: 480,
        },
    )
    .unwrap();
    let hover_id = find_hover(&harness.tree().root).unwrap_or_else(|| {
        panic!(
            "missing hover wrapper in tree: {}",
            serde_json::to_string_pretty(harness.tree()).unwrap()
        )
    });
    let metrics = harness.layout_metrics(hover_id).unwrap();
    let initial_x = play_x(&harness.measurement_report().unwrap());
    let report = harness.measurement_report().unwrap();
    let positioned = report
        .nodes
        .iter()
        .find(|node| node.kind == "positioned")
        .expect("animated panel position should be reported");
    assert_eq!(
        positioned.animation,
        Some(ame_ui::view::AnimationSpec::new(
            200,
            ame_ui::view::Easing::EaseOutCubic
        ))
    );

    harness
        .move_pointer(
            f64::from(metrics.bounds[0] + metrics.bounds[2] / 2.0),
            f64::from(metrics.bounds[1] + metrics.bounds[3] / 2.0),
        )
        .unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(0))
    );
    assert_eq!(events.borrow().as_slice(), ["reveal_controls"]);

    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    let halfway_x = play_x(&harness.measurement_report().unwrap());
    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    let final_x = play_x(&harness.measurement_report().unwrap());
    assert_ne!(initial_x, halfway_x);
    assert_ne!(halfway_x, final_x);

    harness.pointer_leave().unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(0)),
        "pointer exit should wait for its configured grace period"
    );
    harness
        .advance_animation_time(std::time::Duration::from_millis(200))
        .unwrap();
    harness
        .move_pointer(
            f64::from(metrics.bounds[0] + metrics.bounds[2] / 2.0),
            f64::from(metrics.bounds[1] + metrics.bounds[3] / 2.0),
        )
        .unwrap();
    harness
        .advance_animation_time(std::time::Duration::from_millis(500))
        .unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(0)),
        "re-entering before the deadline should cancel the pending exit"
    );
    harness.pointer_leave().unwrap();
    harness
        .advance_animation_time(std::time::Duration::from_millis(419))
        .unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(0)),
        "the panel should remain open until the full delay elapses"
    );
    harness
        .advance_animation_time(std::time::Duration::from_millis(1))
        .unwrap();
    assert_eq!(
        harness.app().runtime.state("control_offset"),
        Some(&Value::Int(-64))
    );
    assert_eq!(
        events.borrow().as_slice(),
        ["reveal_controls", "hide_controls"]
    );

    let path = std::env::temp_dir().join(format!("ameui-measure-hover-{}.ame", std::process::id()));
    std::fs::write(&path, HOVER_CARD).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x480",
            "--pointer",
            "320,240",
            "--sample-ms",
            "0",
            "--sample-ms",
            "200",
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
    assert_eq!(output["pointer_moves"][0]["hover_changed"], true);
    let samples = output["reports"][0]["animation_samples"]
        .as_array()
        .unwrap();
    let sampled_x = samples
        .iter()
        .map(|sample| {
            sample["frame"]["report"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["label"].as_str() == Some("Play"))
                .unwrap()["geometry"]["bounds"][0]
                .as_f64()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(sampled_x[0] < sampled_x[1], "{sampled_x:?}");
}

#[test]
fn grouped_hover_actions_keep_a_revealed_panel_open_across_hit_regions() {
    use ame_ui::{
        lang::Value,
        view::{ViewKind, ViewNode},
    };

    const GROUPED_HOVER: &str = r#"
app GroupedHover {
  window { title: "Grouped hover" size: 480, 240 min_size: 320, 200 }
  state enter_count: Int = 0;
  state exit_count: Int = 0;
  action reveal { enter_count = enter_count + 1; }
  action conceal { exit_count = exit_count + 1; }
  view {
    HStack(spacing: 0) {
      Text("Edge trigger").frame(width: 80, height: 48)
        .on_hover(group: sidebar, enter: reveal, exit: conceal, exit_delay_ms: 420)
      Spacer.frame(width: 24, height: 48)
      Text("Panel body").frame(width: 160, height: 48)
        .on_hover(group: sidebar, enter: reveal, exit: conceal, exit_delay_ms: 420)
    }
  }
}
"#;

    fn hover_nodes(node: &ViewNode, output: &mut Vec<ame_ui::view::ViewId>) {
        if matches!(node.kind, ViewKind::HoverAction { .. }) {
            output.push(node.id);
        }
        for child in &node.children {
            hover_nodes(child, output);
        }
    }

    let runtime = compile("grouped_hover.ame", GROUPED_HOVER).unwrap();
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 480,
            height: 240,
        },
    )
    .unwrap();
    let mut ids = Vec::new();
    hover_nodes(&harness.tree().root, &mut ids);
    assert_eq!(ids.len(), 2);
    let trigger = harness.layout_metrics(ids[0]).unwrap().bounds;
    let panel = harness.layout_metrics(ids[1]).unwrap().bounds;
    let report = harness.measurement_report().unwrap();
    for id in &ids {
        let node = report.nodes.iter().find(|node| node.id == *id).unwrap();
        let hover = node
            .hover_action
            .as_ref()
            .expect("hover configuration should be visible to measurement tools");
        assert_eq!(hover.group_id.as_deref(), Some("sidebar"));
        assert_eq!(hover.exit_delay_ms, 420);
    }
    let center = |bounds: [f32; 4]| {
        (
            f64::from(bounds[0] + bounds[2] / 2.0),
            f64::from(bounds[1] + bounds[3] / 2.0),
        )
    };

    let (x, y) = center(trigger);
    harness.move_pointer(x, y).unwrap();
    assert_eq!(harness.app().state("enter_count"), Some(&Value::Int(1)));

    // Crossing a real gap schedules an exit. Entering the panel before the
    // grace period expires must cancel it without firing a second enter.
    harness
        .move_pointer(f64::from(trigger[0] + trigger[2] + 12.0), y)
        .unwrap();
    harness
        .advance_animation_time(std::time::Duration::from_millis(180))
        .unwrap();
    assert_eq!(harness.app().state("exit_count"), Some(&Value::Int(0)));
    let (x, y) = center(panel);
    harness.move_pointer(x, y).unwrap();
    assert_eq!(
        harness.app().state("enter_count"),
        Some(&Value::Int(1)),
        "crossing into a second wrapper in the same group must not re-enter"
    );
    assert_eq!(harness.app().state("exit_count"), Some(&Value::Int(0)));

    harness
        .advance_animation_time(std::time::Duration::from_millis(420))
        .unwrap();
    assert_eq!(
        harness.app().state("exit_count"),
        Some(&Value::Int(0)),
        "entering another hit region in the group must cancel the pending exit"
    );

    harness.pointer_leave().unwrap();
    harness
        .advance_animation_time(std::time::Duration::from_millis(420))
        .unwrap();
    assert_eq!(harness.app().state("exit_count"), Some(&Value::Int(1)));
}

#[test]
fn measure_command_can_sample_focus_driven_motion_without_a_window() {
    let path = std::env::temp_dir().join(format!("ameui-measure-focus-{}.ame", std::process::id()));
    std::fs::write(&path, FOCUS_PANEL).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x360",
            "--tab",
            "next",
            "--sample-ms",
            "0",
            "--sample-ms",
            "300",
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
    assert_eq!(output["focus_moves"][0]["focus_changed"], true);
    let samples = output["reports"][0]["animation_samples"]
        .as_array()
        .unwrap();
    let panel_x = samples
        .iter()
        .map(|sample| {
            sample["frame"]["report"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["label"].as_str() == Some("Panel"))
                .unwrap()["geometry"]["bounds"][0]
                .as_f64()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(panel_x[0] < panel_x[1], "{panel_x:?}");
}

#[test]
fn measure_command_reports_multiple_viewports_in_one_headless_run() {
    let path = std::env::temp_dir().join(format!("ameui-measure-multi-{}.ame", std::process::id()));
    std::fs::write(&path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--viewport", "800x600", "--viewport", "420x360"])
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
    let reports = report["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0]["viewport"], serde_json::json!([800, 600]));
    assert_eq!(reports[1]["viewport"], serde_json::json!([420, 360]));
    assert_eq!(
        reports[0]["report"]["nodes"].as_array().unwrap().len(),
        reports[1]["report"]["nodes"].as_array().unwrap().len()
    );
    assert_ne!(
        reports[0]["report"]["nodes"][0]["geometry"]["bounds"],
        reports[1]["report"]["nodes"][0]["geometry"]["bounds"],
        "resizing should change measured root geometry"
    );
}

#[test]
fn measure_command_asserts_layout_and_glyph_centering_across_viewports() {
    let path =
        std::env::temp_dir().join(format!("ameui-measure-center-{}.ame", std::process::id()));
    std::fs::write(&path, BALANCED_TRANSPORT).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "1280x800",
            "--viewport",
            "640x800",
            "--assert-centered",
            "Play",
            "--assert-ink-centered",
            "Play",
            "--ink-center-tolerance",
            "5",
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
    let reports = report["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    for viewport in reports {
        assert_eq!(viewport["center_assertions"][0]["centered"], true);
        assert_eq!(viewport["ink_center_assertions"][0]["centered"], true);
        assert_eq!(
            viewport["center_assertions"][0]["coordinate_space"],
            "logical_pixels"
        );
        assert_eq!(
            viewport["ink_center_assertions"][0]["coordinate_space"],
            "physical_pixels"
        );
    }
}

#[test]
fn measure_command_asserts_responsive_size_ranges_across_viewports() {
    const RESPONSIVE_PANEL: &str = r#"
app ResponsivePanelRange {
  window { title: "Responsive panel range" size: 800, 480 min_size: 320, 240 }
  fn panel_width(): Int { Clamp(ViewportWidth() / 2, 180, 320) }
  view {
    Card { Text("Inspector") }
      .frame(width: panel_width())
      .accessible(role: group, name: "Inspector panel")
  }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-size-range-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, RESPONSIVE_PANEL).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "480x360",
            "--viewport",
            "800x480",
            "--viewport",
            "1440x900",
            "--assert-width-range",
            "Inspector panel=180,320",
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
    let viewports = report["viewports"].as_array().unwrap();
    assert_eq!(viewports.len(), 3);
    let widths = viewports
        .iter()
        .map(|viewport| {
            let assertion = &viewport["size_range_assertions"][0];
            assert_eq!(assertion["dimension"], "width");
            assert_eq!(assertion["passed"], true);
            assertion["actual"].as_f64().unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(widths, [240.0, 320.0, 320.0]);

    let failed_path = std::env::temp_dir().join(format!(
        "ameui-measure-size-range-failed-{}.ame",
        std::process::id()
    ));
    std::fs::write(&failed_path, RESPONSIVE_PANEL).unwrap();
    let failed = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&failed_path)
        .args([
            "--viewport",
            "480x360",
            "--assert-width-range",
            "Inspector panel=300,400",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(failed_path).unwrap();
    assert!(!failed.status.success());
    let failed_report: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    assert_eq!(failed_report["passed"], false);
    assert_eq!(
        failed_report["viewports"][0]["size_range_assertions"][0]["actual"],
        240.0
    );
}

#[test]
fn measure_command_asserts_size_ranges_during_animation_samples() {
    const ANIMATED_PANEL: &str = r#"
app AnimatedPanelRange {
  window { title: "Animated panel range" size: 800, 480 min_size: 320, 240 }
  bind panel_width: Int = 180;
  action expand { panel_width = 320; }
  view {
    Card { Text("Inspector") }
      .frame(width: panel_width)
      .animate(duration_ms: 240, easing: ease_out_cubic)
      .accessible(role: group, name: "Inspector panel")
  }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-animated-size-range-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, ANIMATED_PANEL).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--action",
            "expand",
            "--sample-ms",
            "0",
            "--sample-ms",
            "120",
            "--sample-ms",
            "240",
            "--assert-width-range",
            "Inspector panel=180,320",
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
    let samples = report["viewports"].as_array().unwrap();
    assert_eq!(samples.len(), 3);
    let widths = samples
        .iter()
        .map(|sample| {
            let assertion = &sample["size_range_assertions"][0];
            assert_eq!(assertion["passed"], true);
            assertion["actual"].as_f64().unwrap()
        })
        .collect::<Vec<_>>();
    assert!(widths[0] < widths[1] && widths[1] < widths[2]);
    assert_eq!(widths[2], 320.0);
}

#[test]
fn measure_command_fails_when_a_requested_centering_assertion_is_off() {
    const OFF_CENTER: &str = r#"
app OffCenter {
  window { title: "Off center" size: 640, 480 min_size: 320, 240 }
  view { HStack(spacing: 0) { Text("Play") Spacer } }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-off-center-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, OFF_CENTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-centered", "Play"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["center_assertions"][0]["centered"], false);
    assert!(String::from_utf8_lossy(&output.stderr).contains("centering assertions failed"));
}

#[test]
fn measure_command_can_assert_horizontal_and_vertical_centering_separately() {
    const OFF_CENTER: &str = r#"
app AxisCenter {
  window { title: "Axis center" size: 640, 480 min_size: 320, 240 }
  view { HStack(spacing: 0) { Text("Play") Spacer } }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-axis-center-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, OFF_CENTER).unwrap();

    let vertical = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-centered-y", "Play"])
        .output()
        .unwrap();
    assert!(
        vertical.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&vertical.stderr),
        String::from_utf8_lossy(&vertical.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&vertical.stdout).unwrap();
    assert_eq!(report["center_assertions"][0]["axis"], "y");
    assert_eq!(report["center_assertions"][0]["centered"], true);

    let horizontal = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-centered-x", "Play"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!horizontal.status.success());
    let report: serde_json::Value = serde_json::from_slice(&horizontal.stdout).unwrap();
    assert_eq!(report["center_assertions"][0]["axis"], "x");
    assert_eq!(report["center_assertions"][0]["centered"], false);
}

#[test]
fn measure_command_asserts_alignment_between_distinct_nodes() {
    const ALIGNED: &str = r#"
app Alignment {
  window { title: "Alignment" size: 640, 480 min_size: 320, 240 }
  view { HStack(spacing: 12) { Text("Icon") Text("Library") } }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-alignment-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, ALIGNED).unwrap();

    let aligned = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "640x480",
            "--viewport",
            "720x480",
            "--output",
            "summary",
            "--assert-aligned-y",
            "Icon::Library",
        ])
        .output()
        .unwrap();
    assert!(
        aligned.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&aligned.stderr),
        String::from_utf8_lossy(&aligned.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&aligned.stdout).unwrap();
    let viewports = report["viewports"].as_array().unwrap();
    assert_eq!(viewports.len(), 2);
    for viewport in viewports {
        assert_eq!(viewport["alignment_assertions"][0]["aligned"], true);
        assert_eq!(viewport["alignment_assertions"][0]["axis"], "y");
    }

    let misaligned = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-aligned-x", "Icon::Library"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!misaligned.status.success());
    let report: serde_json::Value = serde_json::from_slice(&misaligned.stdout).unwrap();
    assert_eq!(report["alignment_assertions"][0]["aligned"], false);
    assert!(
        String::from_utf8_lossy(&misaligned.stderr).contains("sibling-alignment assertions failed")
    );
}

#[test]
fn measure_command_asserts_visual_alignment_from_offscreen_pixels_at_each_scale() {
    const VISUAL_ALIGNMENT: &str = r#"
app VisualAlignment {
  window { title: "Visual alignment" size: 400, 200 min_size: 320, 180 }
  view { HStack(spacing: 24) { Text("A").font_size(24) Text("B").font_size(24) } }
}
"#;
    let path = std::env::temp_dir().join(format!(
        "ameui-measure-visual-alignment-{}.ame",
        std::process::id()
    ));
    std::fs::write(&path, VISUAL_ALIGNMENT).unwrap();

    let aligned = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args([
            "--viewport",
            "400x200",
            "--scale",
            "1",
            "--scale",
            "2",
            "--assert-visual-aligned-y",
            "A::B",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    assert!(
        aligned.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&aligned.stderr),
        String::from_utf8_lossy(&aligned.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&aligned.stdout).unwrap();
    assert_eq!(report["passed"], true);
    let viewports = report["viewports"].as_array().unwrap();
    assert_eq!(viewports.len(), 2);
    for viewport in viewports {
        let assertion = &viewport["visual_alignment_assertions"][0];
        assert_eq!(assertion["aligned"], true);
        assert_eq!(assertion["axis"], "y");
        assert!(assertion["centroid_delta_px"][1].as_f64().is_some());
    }

    let misaligned = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--assert-visual-aligned-x", "A::B"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!misaligned.status.success());
    let report: serde_json::Value = serde_json::from_slice(&misaligned.stdout).unwrap();
    assert_eq!(report["visual_alignment_assertions"][0]["aligned"], false);
}

#[test]
fn measure_diff_requires_a_baseline_before_attempting_gpu_capture() {
    let path = std::env::temp_dir().join(format!("ameui-measure-args-{}.ame", std::process::id()));
    std::fs::write(&path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&path)
        .args(["--diff", "changed.png"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--diff requires --baseline"));
}

#[test]
fn measure_rejects_ambiguous_baseline_approval_before_gpu_capture() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-baseline-args-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args(["--baseline", "old.png", "--approve-baseline", "new.png"])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("use either --baseline or --approve-baseline, not both")
    );
}

#[test]
fn measure_click_dispatch_budget_fails_when_a_synthetic_click_exceeds_it() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-click-budget-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args(["--click", "Add", "--max-click-dispatch-ms", "0"])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(!output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["click_dispatch_budget_passed"], false);
    assert!(
        report["clicks"][0]["dispatch_and_rebuild_ms"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("exceeded --max-click-dispatch-ms"));
}

#[test]
fn measure_runs_each_requested_scale_factor() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-scale-sweep-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args(["--scale", "1", "--scale", "2", "--click", "Add"])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["reports"].as_array().unwrap().len(), 2);
    assert_eq!(report["reports"][0]["scale_factor"], 1.0);
    assert_eq!(report["reports"][1]["scale_factor"], 2.0);
    assert_eq!(report["clicks"][0]["scale_factor"], 1.0);
    assert_eq!(report["clicks"][1]["scale_factor"], 2.0);
}

#[test]
fn measure_requires_scale_placeholder_for_multiple_scale_snapshots() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-scale-path-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, COUNTER).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args(["--scale", "1", "--scale", "2", "--snapshot", "capture.png"])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("multiple scale factors require {scale} in image paths")
    );
}

#[test]
fn animated_frame_keeps_measurement_and_hit_bounds_in_sync() {
    use ame_ui::{
        app::App,
        view::{Button, Easing, View},
    };
    use std::{cell::Cell, rc::Rc};

    struct AnimatedFrameApp(Rc<Cell<bool>>);
    impl App for AnimatedFrameApp {
        fn view(&mut self) -> View {
            let expanded = self.0.get();
            let state = Rc::clone(&self.0);
            View::VStack(vec![
                View::Button(Button("Toggle").on_press(move |_| {
                    state.set(!state.get());
                })),
                View::animated_frame(
                    View::Button(Button("Inner").on_press(|_| {})),
                    Some(if expanded { 200 } else { 100 }),
                    Some(if expanded { 80 } else { 40 }),
                    200,
                    Easing::Linear,
                ),
            ])
        }
    }

    fn frame_and_button<A: App>(harness: &UiTestHarness<A>) -> (f32, f32) {
        let mut pending = vec![&harness.tree().root];
        let frame = loop {
            let node = pending.pop().expect("animated frame should exist");
            if matches!(
                node.kind,
                ame_ui::view::ViewKind::Frame {
                    animation: Some(_),
                    ..
                }
            ) {
                break node.id;
            }
            pending.extend(node.children.iter());
        };
        let button = harness
            .find_button("Inner")
            .expect("inner button should exist");
        let frame_bounds = harness.layout_metrics(frame).unwrap().bounds;
        let button_bounds = harness.button_bounds(button).unwrap();
        assert_eq!(
            harness.layout_metrics(button).unwrap().bounds,
            button_bounds
        );
        (frame_bounds[2], frame_bounds[3])
    }

    let state = Rc::new(Cell::new(false));
    let mut harness = UiTestHarness::new(
        AnimatedFrameApp(Rc::clone(&state)),
        Viewport {
            width: 400,
            height: 240,
        },
    )
    .unwrap();
    assert_eq!(frame_and_button(&harness), (100.0, 40.0));

    let toggle = harness.find_button("Toggle").unwrap();
    harness.reset_animation_clock();
    assert!(harness.click_button(toggle).unwrap());
    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    assert_eq!(frame_and_button(&harness), (150.0, 60.0));

    harness
        .advance_animation_time(std::time::Duration::from_millis(200))
        .unwrap();
    assert_eq!(frame_and_button(&harness), (200.0, 80.0));
}

#[test]
fn amec_measure_can_assert_that_a_named_element_moves_during_animation() {
    let source_path =
        std::env::temp_dir().join(format!("ameui-measure-motion-{}.ame", std::process::id()));
    std::fs::write(&source_path, ANIMATED_OFFSET).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args([
            "--action",
            "move_item",
            "--sample-ms",
            "0",
            "--sample-ms",
            "100",
            "--sample-ms",
            "200",
            "--sample-ms",
            "240",
            "--assert-motion",
            "Shifted",
            "--assert-settled",
            "Shifted",
            "--track",
            "Shifted",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let assertion = &report["viewports"][0]["motion_assertions"][0];
    assert_eq!(assertion["label"], "Shifted");
    assert_eq!(assertion["found_uniquely_in_every_sample"], true);
    assert_eq!(assertion["moved"], true);
    assert!(assertion["max_center_displacement"].as_f64().unwrap() > 90.0);
    let progress = &report["viewports"][1]["tracked_nodes"][0]["animation_progress"];
    assert_eq!(progress["property"], "position");
    assert_eq!(progress["elapsed_ms"], 100);
    assert_eq!(progress["duration_ms"], 200);
    assert_eq!(progress["time_fraction"], 0.5);
    assert_eq!(progress["eased_fraction"], 0.5);
    let settled = &report["viewports"][0]["settled_assertions"][0];
    assert_eq!(settled["settled"], true);
    assert_eq!(settled["last_sample_center_displacement"], 0.0);
}

#[test]
fn amec_measure_motion_assertion_tracks_transformed_bounds_for_scale_animation() {
    let source_path = std::env::temp_dir().join(format!(
        "ameui-measure-scale-motion-{}.ame",
        std::process::id()
    ));
    std::fs::write(&source_path, ANIMATED_SCALE).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_amec"))
        .arg("measure")
        .arg(&source_path)
        .args([
            "--action",
            "enlarge",
            "--sample-ms",
            "0",
            "--sample-ms",
            "100",
            "--sample-ms",
            "200",
            "--sample-ms",
            "220",
            "--assert-motion",
            "Scale probe",
            "--assert-settled",
            "Scale probe",
            "--track",
            "Scale probe",
            "--output",
            "summary",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(source_path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let motion = &report["viewports"][0]["motion_assertions"][0];
    assert_eq!(motion["moved"], true);
    assert_eq!(
        motion["coordinate_space"],
        "logical_pixels_after_presentation_transform"
    );
    assert!(motion["max_bounds_delta"].as_f64().unwrap() > 10.0);
    let settled = &report["viewports"][0]["settled_assertions"][0];
    assert_eq!(settled["settled"], true);
    let samples = report["viewports"].as_array().unwrap();
    let first = &samples[0]["tracked_nodes"][0];
    let middle = &samples[1]["tracked_nodes"][0];
    assert_eq!(first["bounds"], middle["bounds"]);
    assert!(
        middle["visual_bounds"][2].as_f64().unwrap()
            > first["visual_bounds"][2].as_f64().unwrap() + 10.0
    );
    assert!(middle["visual_delta_from_previous_sample"].is_array());
}
