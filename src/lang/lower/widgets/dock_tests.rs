use super::*;
use crate::app::{App, Viewport};
use crate::docking::DockAction;
use crate::event::{ActionValue, AmeEvent};
use crate::lang::{IMPLICIT_BINDING_ACTION_PREFIX, Value, compile};
use crate::testing::UiTestHarness;
use crate::view::{ViewKind, ViewNode};

const INLINE: &str = r#"
app DockWorkspaceInline {
  window { title: "Dock" size: 720, 420 min_size: 480, 280 }
  bind active_side: String = "inspector";
  bind split_ratio: Float = 0.6;
  action dock_changed;
  view {
    DockWorkspace(action: dock_changed) {
      DockSplit(id: "root", axis: horizontal, ratio: split_ratio) {
        DockPane(scene, "Scene") { Text("Scene content") }
        DockTabs(id: "side", active: active_side) {
          DockPane(inspector, "Inspector") { Text("Inspector content") }
          DockPane(effects, "Effects") { Text("Effects content") }
        }
      }
    }
  }
}
"#;

const SAVED: &str = r#"
app DockWorkspaceSaved {
  window { title: "Dock" size: 720, 420 min_size: 480, 280 }
  bind layout: String = "{\"version\":1,\"root\":{\"type\":\"tabs\",\"id\":\"main\",\"panels\":[\"scene\",\"inspector\"],\"active\":\"scene\"}}";
  action dock_changed;
  view {
    DockWorkspace(layout: layout, action: dock_changed) {
      DockSplit(id: "root", axis: horizontal, ratio: 0.6) {
        DockPane(scene, "Scene") { Text("Scene content") }
        DockPane(inspector, "Inspector") { Text("Inspector content") }
      }
    }
  }
}
"#;

const SAVED_SPLIT: &str = r#"
app DockWorkspaceDrop {
  window { title: "Dock" size: 720, 420 min_size: 480, 280 }
  bind layout: String = "{\"version\":1,\"root\":{\"type\":\"split\",\"id\":\"root\",\"axis\":\"horizontal\",\"ratio\":0.5,\"first\":{\"type\":\"tabs\",\"id\":\"scene_tabs\",\"panels\":[\"scene\"],\"active\":\"scene\"},\"second\":{\"type\":\"tabs\",\"id\":\"inspector_tabs\",\"panels\":[\"inspector\"],\"active\":\"inspector\"}}}";
  action dock_changed;
  view {
    DockWorkspace(layout: layout, action: dock_changed) {
      DockSplit(id: "root", axis: horizontal, ratio: 0.5) {
        DockPane(scene, "Scene") { Text("Scene content") }
        DockPane(inspector, "Inspector") { Text("Inspector content") }
      }
    }
  }
}
"#;

fn find_split(node: &ViewNode) -> Option<(crate::view::ViewId, String, f32)> {
    if let ViewKind::SplitPane {
        action_id: Some(id),
        ratio,
        ..
    } = &node.kind
    {
        return Some((node.id, id.clone(), *ratio));
    }
    node.children.iter().find_map(find_split)
}

fn label_present(report: &crate::testing::HeadlessMeasurementReport, label: &str) -> bool {
    report
        .nodes
        .iter()
        .any(|node| node.label.as_deref() == Some(label))
}

fn find_drag_source(node: &ViewNode, payload: &str) -> Option<crate::view::ViewId> {
    (matches!(&node.kind, ViewKind::DragSource { payload: value, .. } if value == payload))
        .then_some(node.id)
        .or_else(|| {
            node.children
                .iter()
                .find_map(|child| find_drag_source(child, payload))
        })
}

fn find_drop_target(node: &ViewNode, suffix: &str) -> Option<crate::view::ViewId> {
    (matches!(&node.kind, ViewKind::DropTarget { action_id, .. } if action_id.ends_with(suffix)))
        .then_some(node.id)
        .or_else(|| {
            node.children
                .iter()
                .find_map(|child| find_drop_target(child, suffix))
        })
}

fn saved_layout(harness: &UiTestHarness<crate::lang::AmeRuntime>) -> DockLayout {
    let Some(Value::String(json)) = harness.app().state("layout") else {
        panic!("DockWorkspace keeps its layout in its String binding");
    };
    DockLayout::from_json(json.as_str()).expect("valid serialized layout")
}

#[test]
fn dock_workspace_parses_and_lowers_inline_topology_into_split_and_tabs() {
    let harness = UiTestHarness::new(
        compile("dock_inline.ame", INLINE).unwrap(),
        Viewport {
            width: 720,
            height: 420,
        },
    )
    .unwrap();
    let scene = harness.find_button("Scene").expect("scene tab button");
    let inspector = harness
        .find_button("Inspector")
        .expect("inspector tab button");
    assert!(harness.find_button("Effects").is_some());
    let scene_bounds = harness.layout_metrics(scene).unwrap().bounds;
    let inspector_bounds = harness.layout_metrics(inspector).unwrap().bounds;
    assert!(
        scene_bounds[0] + scene_bounds[2] <= inspector_bounds[0] + 1.0,
        "inline split did not place Scene left of Inspector: {scene_bounds:?} {inspector_bounds:?}"
    );
    let (_, action_id, ratio) =
        find_split(&harness.tree().root).expect("split pane in lowered view");
    assert!(action_id.starts_with(IMPLICIT_BINDING_ACTION_PREFIX));
    assert!((ratio - 0.6).abs() < 1e-6);
}

#[test]
fn inline_tab_click_updates_the_active_binding_without_a_serialized_layout() {
    let mut harness = UiTestHarness::new(
        compile("dock_inline.ame", INLINE).unwrap(),
        Viewport {
            width: 720,
            height: 420,
        },
    )
    .unwrap();
    assert_eq!(
        harness.app().state("active_side"),
        Some(&Value::String("inspector".to_owned()))
    );
    let effects = harness.find_button("Effects").expect("effects tab button");
    let bounds = harness.layout_metrics(effects).unwrap().bounds;
    harness
        .click(
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + bounds[3] * 0.5),
        )
        .unwrap();
    assert_eq!(
        harness.app().state("active_side"),
        Some(&Value::String("effects".to_owned()))
    );
    harness.refresh().unwrap();
    let report = harness.measurement_report().unwrap();
    assert!(label_present(&report, "Effects content"));
    assert!(!label_present(&report, "Inspector content"));
}

#[test]
fn inline_split_ratio_binding_drives_the_lowered_pane_geometry() {
    let mut harness = UiTestHarness::new(
        compile("dock_inline.ame", INLINE).unwrap(),
        Viewport {
            width: 720,
            height: 420,
        },
    )
    .unwrap();
    let (target, action_id, _) = find_split(&harness.tree().root).expect("split pane");
    harness.app_mut().on_event(&AmeEvent::ActionInvoked {
        target,
        action_id,
        value: Some(ActionValue::Number(0.72)),
    });
    assert_eq!(
        harness.app().state("split_ratio"),
        Some(&Value::Float(0.72))
    );
    harness.refresh().unwrap();
    let (_, _, ratio) = find_split(&harness.tree().root).expect("rebuilt split pane");
    assert!((ratio - 0.72).abs() < 1e-6);
}

#[test]
fn saved_layout_drives_tabs_and_clicks_update_serialized_docking_state() {
    let mut harness = UiTestHarness::new(
        compile("dock_saved.ame", SAVED).unwrap(),
        Viewport {
            width: 720,
            height: 420,
        },
    )
    .unwrap();
    let inspector = harness.find_button("Inspector").expect("inspector tab");
    let bounds = harness.layout_metrics(inspector).unwrap().bounds;
    harness
        .click(
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + bounds[3] * 0.5),
        )
        .unwrap();
    let Some(Value::String(json)) = harness.app().state("layout") else {
        panic!("saved layout stays in its String binding");
    };
    let layout = DockLayout::from_json(json).unwrap();
    assert!(matches!(
        layout.root(),
        DockNode::Tabs { active, .. } if active == "inspector"
    ));
    // The intrinsic dock action writes the serialized layout back; no extra
    // host action is queued by the pure lowering path.
    assert!(harness.app().state("layout") != Some(&Value::String(String::new())));
}

#[test]
fn headless_tab_drag_moves_a_panel_between_dock_groups() {
    let mut harness = UiTestHarness::new(
        compile("dock_drop.ame", SAVED_SPLIT).unwrap(),
        Viewport {
            width: 720,
            height: 420,
        },
    )
    .unwrap();
    let source = find_drag_source(&harness.tree().root, "ame.dock.panel.scene")
        .expect("scene tab is draggable");
    let target = find_drop_target(&harness.tree().root, "|drop|inspector_tabs")
        .expect("inspector group is a drop target");
    let bounds = harness.layout_metrics(target).unwrap().bounds;
    harness
        .drag_and_drop(
            source,
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + bounds[3] * 0.5),
        )
        .unwrap();
    let layout = saved_layout(&harness);
    // Moving the only panel out of the left group collapses the empty split,
    // leaving the destination tab group as the root.
    assert!(matches!(
        layout.root(),
        DockNode::Tabs { id, panels, active }
            if id == "inspector_tabs" && panels == &["inspector", "scene"] && active == "scene"
    ));
    assert_eq!(
        crate::docking::find_panel_group(layout.root(), "scene"),
        Some("inspector_tabs")
    );
}

#[test]
fn headless_edge_drop_creates_a_real_split_in_serialized_state() {
    // All four edges, not just Left: each must become the matching split axis
    // in the serialized layout, with no native window or OS drag involved.
    let cases = [
        ("left", 0.01, 0.5, StackAxis::Horizontal),
        ("right", 0.99, 0.5, StackAxis::Horizontal),
        ("top", 0.5, 0.01, StackAxis::Vertical),
        ("bottom", 0.5, 0.99, StackAxis::Vertical),
    ];
    for (edge, fx, fy, expected_axis) in cases {
        let mut harness = UiTestHarness::new(
            compile("dock_drop.ame", SAVED_SPLIT).unwrap(),
            Viewport {
                width: 720,
                height: 420,
            },
        )
        .unwrap();
        let source = find_drag_source(&harness.tree().root, "ame.dock.panel.scene")
            .expect("scene tab is draggable");
        let target = find_drop_target(&harness.tree().root, "|drop|inspector_tabs")
            .expect("inspector group is a drop target");
        let [x, y, width, height] = harness.layout_metrics(target).unwrap().bounds;
        harness
            .drag_and_drop(
                source,
                f64::from(x) + f64::from(width) * fx,
                f64::from(y) + f64::from(height) * fy,
            )
            .unwrap();
        let layout = saved_layout(&harness);
        let root = layout.root();
        assert!(
            matches!(root, DockNode::Split { axis, .. } if *axis == expected_axis),
            "{edge} drop produced {root:?}, expected {expected_axis:?}"
        );
        assert!(layout.contains_panel("scene"), "{edge} drop lost the panel");
        assert!(
            layout.validate().is_ok(),
            "{edge} drop produced an invalid layout"
        );
    }
}

#[test]
fn saved_layout_binding_swap_rebuilds_topology() {
    let mut harness = UiTestHarness::new(
        compile("dock_swap.ame", SAVED).unwrap(),
        Viewport {
            width: 720,
            height: 420,
        },
    )
    .unwrap();
    assert!(matches!(
        saved_layout(&harness).root(),
        DockNode::Tabs { .. }
    ));

    let split = r#"{"version":1,"root":{"type":"split","id":"root","axis":"horizontal","ratio":0.5,"first":{"type":"tabs","id":"scene_tabs","panels":["scene"],"active":"scene"},"second":{"type":"tabs","id":"inspector_tabs","panels":["inspector"],"active":"inspector"}}}"#;
    harness
        .app_mut()
        .set_binding("layout", Value::String(split.to_owned()))
        .expect("layout binding accepts a new serialized topology");
    harness.refresh().unwrap();
    let layout = saved_layout(&harness);
    assert!(matches!(layout.root(), DockNode::Split { .. }));
    assert!(layout.contains_panel("scene"));
    assert!(layout.contains_panel("inspector"));
    assert!(layout.validate().is_ok());
}

#[test]
fn inline_dock_tabs_are_draggable_and_groups_accept_dock_drops() {
    let mut harness = UiTestHarness::new(
        compile("dock_inline_drag.ame", INLINE).unwrap(),
        Viewport {
            width: 720,
            height: 420,
        },
    )
    .unwrap();
    let source = find_drag_source(&harness.tree().root, "ame.dock.panel.scene")
        .expect("inline scene tab is a drag source");
    let target = find_drop_target(&harness.tree().root, "inline.drop.side")
        .expect("inline side group accepts dock drops");
    let [x, y, width, height] = harness.layout_metrics(target).unwrap().bounds;
    let accepted = harness
        .drag_and_drop(
            source,
            f64::from(x) + 2.0,
            f64::from(y) + f64::from(height) * 0.5,
        )
        .expect("inline dock drag dispatch");
    assert!(accepted, "inline dock drop must be accepted");
    let _ = width;
}

#[test]
fn saved_layout_cannot_reference_an_undeclared_panel() {
    let source = SAVED.replace("\\\"inspector\\\"", "\\\"missing\\\"");
    let runtime = compile("dock_invalid.ame", &source).unwrap();
    let error = runtime.view_tree().unwrap_err();
    assert!(error.message.contains("missing"), "{error}");
}

#[test]
fn duplicate_dock_node_ids_are_reported_before_the_view_is_built() {
    let source = INLINE.replace("id: \"side\"", "id: \"root\"");
    let runtime = compile("dock_duplicate.ame", &source).unwrap();
    let error = runtime.view_tree().unwrap_err();
    assert!(
        error.message.contains("duplicate docking node ID"),
        "{error}"
    );
}

fn resolved_pane(id: &str) -> ResolvedPane {
    ResolvedPane {
        id: id.to_owned(),
        title: format!("Title {id}"),
        content: Widget::Text(id.to_owned()),
    }
}

fn fixture_layout() -> DockLayout {
    let node = ResolvedDockNode::Split {
        id: "root".to_owned(),
        axis: StackAxis::Horizontal,
        ratio: 0.62,
        first: Box::new(ResolvedDockNode::Tabs {
            id: "main".to_owned(),
            active: "scene".to_owned(),
            panes: vec![resolved_pane("scene"), resolved_pane("graph")],
        }),
        second: Box::new(ResolvedDockNode::Tabs {
            id: "side".to_owned(),
            active: "inspector".to_owned(),
            panes: vec![resolved_pane("inspector")],
        }),
    };
    build_dock_layout(&node).expect("valid fixture")
}

#[test]
fn declaration_lowers_into_real_dock_layout_nodes() {
    let layout = fixture_layout();
    let DockNode::Split {
        axis,
        ratio,
        first,
        second,
        ..
    } = layout.root()
    else {
        panic!("expected split root");
    };
    assert_eq!(*axis, StackAxis::Horizontal);
    assert!((ratio - 0.62).abs() < 1e-6);
    assert!(matches!(
        first.as_ref(),
        DockNode::Tabs { id, panels, active }
            if id == "main" && panels == &["scene", "graph"] && active == "scene"
    ));
    assert!(matches!(
        second.as_ref(),
        DockNode::Tabs { id, panels, .. } if id == "side" && panels == &["inspector"]
    ));
}

#[test]
fn bare_pane_receives_a_collision_free_generated_group_id() {
    let node = ResolvedDockNode::Split {
        id: "tabs_scene".to_owned(),
        axis: StackAxis::Vertical,
        ratio: 0.5,
        first: Box::new(ResolvedDockNode::Pane(Box::new(resolved_pane("scene")))),
        second: Box::new(ResolvedDockNode::Pane(Box::new(resolved_pane(
            "scene_other",
        )))),
    };
    let layout = build_dock_layout(&node).expect("generated ids are unique");
    let DockNode::Split { first, second, .. } = layout.root() else {
        panic!("expected split");
    };
    let id = |node: &DockNode| match node {
        DockNode::Tabs { id, .. } => id.clone(),
        _ => panic!("expected tabs"),
    };
    assert_eq!(id(first), "tabs_scene_2");
    assert_eq!(id(second), "tabs_scene_other");
}

#[test]
fn tab_add_and_close_mutate_the_generated_dock_state() {
    let mut layout = fixture_layout();
    layout
        .apply_action(DockAction::DropPanel {
            tab_group: "side".to_owned(),
            panel: "scene".to_owned(),
            position: crate::event::DropPosition::Inside,
        })
        .expect("drop into tab group");
    assert!(matches!(
        layout.root(),
        DockNode::Split { second, .. }
            if matches!(second.as_ref(), DockNode::Tabs { panels, active, .. }
                if panels == &["inspector", "scene"] && active == "scene")
    ));
    layout
        .apply_action(DockAction::ClosePanel {
            panel: "scene".to_owned(),
        })
        .expect("close tab");
    assert!(!layout.contains_panel("scene"));
}

#[test]
fn layout_serialization_round_trips_through_the_shared_state_model() {
    let layout = fixture_layout();
    let json = layout.to_json().expect("serialize");
    let restored = DockLayout::from_json(&json).expect("deserialize");
    assert_eq!(layout, restored);
    let viewport = crate::workspace::Viewport::new(0.0, 0.0, 720.0, 420.0);
    assert_eq!(layout.panel_rects(viewport), restored.panel_rects(viewport));
    assert_eq!(
        layout.panel_rect("inspector", viewport),
        Some(crate::workspace::Rect::new(446.4, 0.0, 273.6, 420.0))
    );
}

#[test]
fn dock_panel_title_resolves_binding_interpolation() {
    let source = r#"
app DockTitleInterpolationRepro {
  window { title: "Dock title interpolation" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind workspace_layout: String = "{\"root\":{\"type\":\"tabs\",\"id\":\"main\",\"panels\":[\"interpolated\",\"literal\"],\"active\":\"interpolated\"}}";
  bind panel_title: String = "翻訳済みパネル名";
  action docking_changed;
  view {
    DockSpace(layout: workspace_layout, action: docking_changed) {
      DockPanel(interpolated, "{panel_title}") { Text("Interpolated title content") }
      DockPanel(literal, "Literal title") { Text("Literal title content") }
    }
  }
}
"#;
    let runtime = crate::lang::compile("dock_title_interpolation.ame", source).expect("compile");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness");
    let report = harness.measurement_report().expect("report");
    let labels: Vec<&str> = report
        .nodes
        .iter()
        .filter_map(|node| node.label.as_deref())
        .collect();
    assert!(
        labels.contains(&"翻訳済みパネル名"),
        "expected interpolated DockPanel title in rendered nodes, got: {labels:?}"
    );
    assert!(
        !labels.iter().any(|l| l.contains("{panel_title}")),
        "unresolved template placeholder remained in labels: {labels:?}"
    );
}

#[test]
fn ame_dock_workspace_snapshot_round_trips_through_the_workspace_panel_model() {
    let harness = UiTestHarness::new(
        compile("dock_workspace_snapshot.ame", SAVED).unwrap(),
        Viewport {
            width: 720,
            height: 420,
        },
    )
    .unwrap();
    let layout = saved_layout(&harness);
    let viewport = crate::workspace::Viewport::new(0.0, 0.0, 720.0, 420.0);
    let snapshot = layout.workspace_snapshot("saved", viewport);
    let mut restored = crate::workspace::Workspace::restore(
        &snapshot,
        crate::workspace::Viewport::size(480.0, 320.0),
    );
    assert_eq!(restored.name(), "saved");
    for panel in ["scene", "inspector"] {
        let placement = &restored.panel(panel).expect("panel restored").placement;
        assert!(
            placement
                .rect()
                .is_within(crate::workspace::Viewport::size(480.0, 320.0))
        );
    }
    restored
        .set_hidden("inspector", true)
        .expect("hide inspector");
    let saved = restored.save();
    let json = serde_json::to_string(&saved).expect("serialize snapshot");
    let parsed: crate::workspace::WorkspaceSnapshot =
        serde_json::from_str(&json).expect("deserialize snapshot");
    let again = crate::workspace::Workspace::restore(
        &parsed,
        crate::workspace::Viewport::size(480.0, 320.0),
    );
    assert!(again.is_hidden("inspector"));
    assert_eq!(again.save(), saved);
}
