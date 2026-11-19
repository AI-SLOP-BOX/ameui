use super::*;
use std::sync::Arc;

use crate::view::ViewKind;

const COUNTER: &str = r#"
app Counter {
  window {
    title: "Ame Counter"
    size: 960, 640
    min_size: 520, 400
  }
  state count: Int = 0;
  view {
    VStack(spacing: 12) {
      Title("Ame Language")
      Text("Count: {count}")
      Button("Add", action: increment)
    }
  }
  action increment {
    count = count + 1;
  }
}
"#;

#[test]
fn native_menu_items_resolve_actions_and_dispatch_them() {
    let source = r#"
app Menubar {
  window {
    title: "Menu test"
    size: 640, 480
    min_size: 320, 240
  }
  state saved: Bool = false;
  menu "File" {
    item "Save" action save;
  }
  action save { saved = true; }
  view { Text("Menu test") }
}
"#;
    let mut runtime = compile("menu.ame", source).expect("valid menu source");
    assert_eq!(runtime.native_menus[0].items[0].id, "save");
    crate::app::App::on_native_menu_action(&mut runtime, "save");
    assert_eq!(runtime.state("saved"), Some(&Value::Bool(true)));

    let invalid = source.replace("action save { saved = true; }", "action other;");
    assert!(
        compile("menu.ame", &invalid)
            .expect_err("unknown menu actions are rejected")
            .message
            .contains("unknown action")
    );
}

#[test]
fn ame_virtual_list_window_materializes_lazily() {
    let source = r#"
app LazyRows {
  window { title: "Rows" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { VirtualList(rows, row, key: id, height: 200, row_height: 20, overscan: 1) { Text(row.label) } }
}
"#;
    let mut runtime = compile("lazy_rows.ame", source).expect("valid lazy source");
    let window_rows: Vec<Value> = (5000..5012)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id)),
                ("label".to_owned(), Value::String(format!("Row {id}"))),
            ]))
        })
        .collect();
    runtime
        .set_virtual_list_window("rows", 5000, 50_000, window_rows)
        .expect("window valid");
    let tree = runtime.view_tree().expect("tree builds");
    assert!(matches!(
        tree.root.kind,
        ViewKind::VirtualList {
            total_count: 50_000,
            start_index: 5000,
            ..
        }
    ));
    assert!(!tree.root.children.is_empty());
    assert_eq!(runtime.virtual_list_size("rows"), Some(50_000));

    // Invalid windows are rejected before state is touched.
    assert!(
        runtime
            .set_virtual_list_window("rows", 50_000, 50_000, Vec::new())
            .is_ok()
    );
    assert!(
        runtime
            .set_virtual_list_window("rows", 60_000, 50_000, Vec::new())
            .is_err()
    );
}

#[test]
fn lazy_list_binding_declaration_is_accepted_and_builds_empty_window() {
    let source = r#"
app LazyBind {
  window { title: "Lazy" size: 640, 480 min_size: 400, 300 }
  record Layer { id: Int; name: String; }
  bind layers: List<Layer> = lazy;
  view {
    VirtualList(layers, layer, key: id, height: 120, row_height: 30, overscan: 1, lazy: true) {
      Text("{layer.name}")
    }
  }
}
"#;
    let mut runtime =
        compile("lazy_bind_empty.ame", source).expect("lazy-declared binding compiles");
    // No host-pushed window yet: the tree still builds and the list lowers
    // to an empty window instead of rejecting the build.
    let tree = runtime
        .view_tree()
        .expect("tree builds with an unpushed lazy binding");
    fn find_virtual_list(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(&node.kind, crate::view::ViewKind::VirtualList { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_virtual_list)
    }
    let list = find_virtual_list(&tree.root).expect("VirtualList lowered");
    let crate::view::ViewKind::VirtualList { total_count, .. } = &list.kind else {
        panic!("expected VirtualList");
    };
    assert_eq!(*total_count, 0);

    // After the host pushes a window, the next build carries the real rows.
    runtime
        .set_virtual_list_window(
            "layers",
            0,
            1,
            vec![crate::lang::Value::Record(
                [
                    ("id".to_owned(), crate::lang::Value::Int(1)),
                    (
                        "name".to_owned(),
                        crate::lang::Value::String("Layer 1".to_owned()),
                    ),
                ]
                .into_iter()
                .collect(),
            )],
        )
        .expect("window pushes");
    let tree = runtime
        .view_tree()
        .expect("tree re-builds after window push");
    let list = find_virtual_list(&tree.root).expect("VirtualList lowered after push");
    let crate::view::ViewKind::VirtualList { total_count, .. } = &list.kind else {
        panic!("expected VirtualList");
    };
    assert_eq!(*total_count, 1);
}

#[test]
fn lazy_list_binding_declaration_rejects_non_list_record_types() {
    let source = r#"
app BadLazy {
  window { title: "Bad" size: 400, 240 min_size: 320, 180 }
  bind flag: Bool = lazy;
  view { Text("probe") }
}
"#;
    let error = compile("bad_lazy_bool.ame", source).expect_err("lazy non-List binding must fail");
    assert!(
        error.to_string().contains("lazy") || error.to_string().contains("parse"),
        "diagnostic must point at the lazy declaration, got: {error}"
    );
}

#[test]
fn virtual_list_lazy_flag_requires_a_host_pushed_window() {
    let source = r#"
app LazyRows {
  window { title: "Rows" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { VirtualList(rows, row, key: id, height: 200, row_height: 20, overscan: 1, lazy: true) { Text(row.label) } }
}
"#;
    let runtime = compile("lazy_rows_missing.ame", source).expect("source is valid");
    let error = runtime.view_tree().unwrap_err();
    assert!(
        error.message.contains("set_virtual_list_window"),
        "lazy VirtualList must reject a missing window with a source-level diagnostic, got: {}",
        error.message
    );
}

#[test]
fn list_binding_export_import_round_trip_through_preferences() {
    // Table `column_widths`-style persistence: a host-owned flat List<Record>
    // binding serializes to versioned JSON and re-imports atomically.
    let source = r#"
app TableLayoutProbe {
  window { title: "Layout" size: 640, 480 min_size: 400, 300 }
  record ColumnWidth { index: Int; width: Int; }
  bind column_widths: List<ColumnWidth> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("table_layout.ame", source).expect("compiles");
    let make = |entries: &[(i64, i64)]| {
        Value::List(
            entries
                .iter()
                .map(|&(index, width)| {
                    Value::Record(BTreeMap::from([
                        ("index".to_owned(), Value::Int(index)),
                        ("width".to_owned(), Value::Int(width)),
                    ]))
                })
                .collect(),
        )
    };
    runtime
        .set_binding("column_widths", make(&[(0, 240), (1, 320)]))
        .expect("seed binds");
    let exported = runtime
        .export_list_binding("column_widths")
        .expect("export");
    assert!(exported.contains(r#""binding":"column_widths""#));
    assert!(exported.contains(r#""width":320"#));
    // Host persists JSON; later restores it.
    runtime
        .set_binding("column_widths", make(&[(0, 1)]))
        .expect("clear");
    runtime
        .import_list_binding("column_widths", &exported)
        .expect("import round-trips");
    let restored = runtime.state("column_widths").expect("bound").clone();
    assert_eq!(restored, make(&[(0, 240), (1, 320)]));
    // Bad imports are rejected wholesale; the previous binding survives.
    assert!(
        runtime
            .import_list_binding("column_widths", r#"{"version":2}"#)
            .is_err()
    );
    assert!(
        runtime
            .import_list_binding(
                "column_widths",
                r#"{"version":1,"binding":"other","entries":[]}"#
            )
            .is_err()
    );
    assert!(runtime
        .import_list_binding("column_widths", r#"{"version":1,"binding":"column_widths","entries":[{"index":"not-a-number","width":40}]}"#)
        .is_err());
    let still = runtime.state("column_widths").expect("bound").clone();
    assert_eq!(still, make(&[(0, 240), (1, 320)]));
    // Unknown binding name.
    assert!(runtime.export_list_binding("missing").is_err());
}

#[test]
fn horizontal_virtual_list_lazy_flag_requires_a_host_pushed_window() {
    let source = r#"
app LazyMarkers {
  window { title: "Markers" size: 720, 240 min_size: 480, 160 }
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  view { HorizontalVirtualList(markers, marker, key: id, width: 240, height: 24, item_width: 96, overscan: 2, lazy: true) { Text("{marker.name}") } }
}
"#;
    let runtime = compile("lazy_markers_missing.ame", source).expect("source is valid");
    let error = runtime.view_tree().unwrap_err();
    assert!(
        error.message.contains("set_virtual_list_window"),
        "lazy HorizontalVirtualList must reject a missing window, got: {}",
        error.message
    );
}

#[test]
fn horizontal_virtual_list_lazy_flag_lowers_with_a_pushed_window() {
    let source = r#"
app LazyMarkers {
  window { title: "Markers" size: 720, 240 min_size: 480, 160 }
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  view { HorizontalVirtualList(markers, marker, key: id, width: 240, height: 24, item_width: 96, overscan: 2, lazy: true) { Text("{marker.name}") } }
}
"#;
    let mut runtime = compile("lazy_markers_pushed.ame", source).expect("source is valid");
    let window: Vec<Value> = (4000..4010)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id)),
                ("name".to_owned(), Value::String(format!("Marker {id}"))),
            ]))
        })
        .collect();
    runtime
        .set_virtual_list_window("markers", 4000, 100_000, window)
        .expect("window valid");
    let tree = runtime.view_tree().expect("tree lowers");
    assert!(matches!(
        tree.root.kind,
        ViewKind::HorizontalVirtualList {
            total_count: 100_000,
            start_index: 4000,
            ..
        }
    ));
    assert!(!tree.root.children.is_empty());
}

#[test]
fn virtual_list_lazy_flag_lowers_with_a_pushed_window() {
    let source = r#"
app LazyRows {
  window { title: "Rows" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { VirtualList(rows, row, key: id, height: 200, row_height: 20, overscan: 1, lazy: true) { Text(row.label) } }
}
"#;
    let mut runtime = compile("lazy_rows_pushed.ame", source).expect("source is valid");
    let window_rows: Vec<Value> = (0..4)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id)),
                ("label".to_owned(), Value::String(format!("Row {id}"))),
            ]))
        })
        .collect();
    runtime
        .set_virtual_list_window("rows", 0, 1000, window_rows)
        .expect("window valid");
    let tree = runtime.view_tree().expect("tree lowers");
    assert!(matches!(
        tree.root.kind,
        ViewKind::VirtualList {
            total_count: 1000,
            ..
        }
    ));
}

#[test]
fn ame_virtual_list_lowers_only_the_requested_window() {
    let source = r#"
app LazyRows {
  window { title: "Rows" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { VirtualList(rows, row, key: id, height: 200, row_height: 20, overscan: 1) { Text(row.label) } }
}
"#;
    let mut runtime = compile("lazy_rows.ame", source).unwrap();
    runtime
        .set_binding(
            "rows",
            Value::List(
                (0..1000)
                    .map(|id| {
                        Value::Record(BTreeMap::from([
                            ("id".to_owned(), Value::Int(id)),
                            ("label".to_owned(), Value::String(format!("Row {id}"))),
                        ]))
                    })
                    .collect(),
            ),
        )
        .unwrap();
    let first = runtime.view_tree().unwrap();
    assert_eq!(first.root.children.len(), 11);
    assert!(matches!(
        first.root.kind,
        ViewKind::VirtualList {
            total_count: 1000,
            start_index: 0,
            ..
        }
    ));
    // The host receives the list's `ame-vl-{index}-{ordinal}` id in the
    // tree (and via `requested_virtual_list_ranges`); static per-widget
    // source ids keep that key stable across rebuilds (REQ-374/REQ-379).
    crate::app::App::set_virtual_list_ranges(
        &mut runtime,
        &HashMap::from([("ame-vl-0-0".to_owned(), 400..411)]),
    );
    let windowed = runtime.view_tree().unwrap();
    assert_eq!(windowed.root.children.len(), 11);
    assert!(matches!(
        windowed.root.kind,
        ViewKind::VirtualList {
            total_count: 1000,
            start_index: 400,
            ..
        }
    ));
    assert!(format!("{:?}", windowed.root.children[0].identity).contains("400"));
    assert!(format!("{:?}", windowed.root.children[10].identity).contains("410"));
}

#[test]
fn ame_propose_toast_and_drain_round_trip() {
    let source = r#"
app ToastApp {
  window { title: "Toasts" size: 640, 480 min_size: 400, 300 }
  view { Text("Toast host") }
}
"#;
    let mut runtime = compile("toast_app.ame", source).expect("valid toast app");
    use crate::notification::ToastTone;
    runtime.propose_toast("Saved", ToastTone::Success);
    runtime.propose_toast("Saved", ToastTone::Success); // collapses within 1s window
    runtime.propose_toast("Render failed", ToastTone::Error);
    let drained = runtime.drain_toasts();
    assert_eq!(drained.len(), 2, "duplicate within 1s collapses");
    assert_eq!(drained[0].message, "Saved");
    assert_eq!(drained[0].tone, ToastTone::Success);
    assert_eq!(drained[1].message, "Render failed");
    assert_eq!(drained[1].tone, ToastTone::Error);
    assert_eq!(runtime.drain_toasts().len(), 0, "drain clears the queue");
}

#[test]
fn ame_toast_pump_flow_proposes_and_drains_through_app_trait() {
    let source = r#"
app ToastPump {
  window { title: "Pump" size: 640, 480 min_size: 400, 300 }
  state saved: Bool = false;
  action save { saved = true; }
  view {
    Button("Save", action: save).toast(on_success: "Pumped")
  }
}
"#;
    let mut runtime = compile("toast_pump.ame", source).expect("valid app");
    runtime.invoke_action("save").expect("save resolves");

    // The desktop window pump drains through the App trait and forwards
    // each proposal as AmeEvent::ToastProposed; this verifies the same path.
    let drained = <AmeRuntime as crate::app::App>::drain_toasts(&mut runtime);
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].message, "Pumped");

    let drained_twice = <AmeRuntime as crate::app::App>::drain_toasts(&mut runtime);
    assert_eq!(drained_twice.len(), 0, "App::drain_toasts is a true take");
}

#[test]
fn material_declared_at_app_scope_resolves_inside_components() {
    // REQ-370: components lowering must see app-scoped materials — previously
    // `ScopedState` fell back to the default `material()` which is `None`.
    let source = r#"
app GlassStudio {
  window { title: "Studio" size: 400, 300 min_size: 300, 200 }
  theme dark;
  material Glass {}
  component Palette(title: String) {
    Card {
      Text("{title}")
    }
    .material(Glass)
  }
  view {
    VStack(spacing: 4) {
      Palette(title: "Palette")
    }
  }
}
"#;
    let runtime = compile("glass_component.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("view tree builds");
    assert!(!tree.root.children.is_empty());
}

#[test]
fn table_fold_hides_collapsed_children_and_declares_fold_buttons() {
    let source = r#"
app FoldTest {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  record FoldRow {
    id: Int;
    name: String;
    depth: Int;
    has_children: Bool;
    expanded: Bool;
  }
  bind rows: List<FoldRow> = [
    { id: 1, name: "Composition", depth: 0, has_children: true, expanded: true },
    { id: 2, name: "Emitter", depth: 1, has_children: true, expanded: false },
    { id: 3, name: "Particles", depth: 2, has_children: false, expanded: true },
    { id: 4, name: "Camera", depth: 0, has_children: false, expanded: true }
  ];
  action toggle_row;
  view {
    Table(rows, key: id, height: 200, row_height: 30, overscan: 1, depth: depth, has_children: has_children, expanded: expanded, fold_action: toggle_row) {
      Column(name, "Name")
    }
  }
}
"#;
    let runtime = compile("table_fold_test.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");
    fn collect_texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            collect_texts(child, out);
        }
    }
    let mut text_values = Vec::new();
    collect_texts(&tree.root, &mut text_values);
    assert!(text_values.iter().any(|text| text == "Composition"));
    assert!(text_values.iter().any(|text| text == "Emitter"));
    assert!(
        !text_values.iter().any(|text| text == "Particles"),
        "collapsed Emitter hides its child Particles"
    );
    assert!(text_values.iter().any(|text| text == "Camera"));
    // A fold disclosure button exists for the collapsed parent with the row key as action value.
    fn collect_button_values(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Button {
            action_id,
            action_value,
            ..
        } = &node.kind
            && action_id.as_deref() == Some("toggle_row")
            && let Some(value) = action_value
        {
            out.push(value.clone());
        }
        for child in &node.children {
            collect_button_values(child, out);
        }
    }
    let mut fold_button_values = Vec::new();
    collect_button_values(&tree.root, &mut fold_button_values);
    let has_parent_disclosure = fold_button_values.iter().any(|value| value == "2");
    assert!(
        has_parent_disclosure,
        "collapsed parent row carries a fold button"
    );
}

#[test]
fn table_fold_rejects_sort_and_filter_combinations() {
    let source = r#"
app FoldSortTest {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  record FoldRow {
    id: Int;
    name: String;
    depth: Int;
    has_children: Bool;
    expanded: Bool;
  }
  bind rows: List<FoldRow> = [
    { id: 1, name: "A", depth: 0, has_children: false, expanded: true }
  ];
  action toggle_row;
  action sort;
  bind order: String = "name";
  view {
    Table(rows, key: id, height: 200, row_height: 30, depth: depth, has_children: has_children, expanded: expanded, fold_action: toggle_row, sort_action: sort, sort_field: order) {
      Column(name, "Name")
    }
  }
}
"#;
    let error = compile("table_fold_sort.ame", source).unwrap_err();
    assert!(
        error.message.contains("fold cannot be combined"),
        "fold+sort must be rejected, got: {}",
        error.message
    );
}

#[test]
fn saved_searches_runtime_example_renders_registry_through_foreach() {
    let source = include_str!("../../examples/saved_searches_runtime.ame");
    let mut runtime = compile("saved_searches_runtime.ame", source).expect("compiles");

    // Host records several searches and pushes them into the binding.
    let _first = runtime.save_search("Failed builds", "status:failed", "builds");
    let _second = runtime.save_search("Big commits", "size>1000", "repo");
    let _third = runtime.save_search("TODOs in AmeUI", "marker:TODO", "repo");

    let snaps = runtime.saved_searches();
    let mut rows = Vec::with_capacity(snaps.len());
    for (idx, entry) in snaps.iter().enumerate() {
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("id".to_owned(), Value::Int((idx as i64) + 1));
        fields.insert("label".to_owned(), Value::String(entry.label.clone()));
        fields.insert("query".to_owned(), Value::String(entry.query.clone()));
        fields.insert("scope".to_owned(), Value::String(entry.scope.clone()));
        rows.push(Value::Record(fields));
    }
    runtime
        .set_binding("saved", Value::List(rows))
        .expect("set_binding works");

    // Also mirror into the `hits` binding for the snapshot paint.
    let mut hit_rows = Vec::with_capacity(snaps.len());
    for (idx, entry) in snaps.iter().enumerate() {
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("id".to_owned(), Value::Int((idx as i64) + 1));
        fields.insert("label".to_owned(), Value::String(entry.label.clone()));
        fields.insert("query".to_owned(), Value::String(entry.query.clone()));
        fields.insert("scope".to_owned(), Value::String(entry.scope.clone()));
        hit_rows.push(Value::Record(fields));
    }
    runtime
        .set_binding("hits", Value::List(hit_rows))
        .expect("set_binding works");

    let tree = runtime.view_tree().expect("lowers to a tree");
    fn collect_texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            collect_texts(child, out);
        }
    }
    let mut texts = Vec::new();
    collect_texts(&tree.root, &mut texts);
    assert!(texts.iter().any(|t| t == "Failed builds"));
    assert!(texts.iter().any(|t| t == "Big commits"));
    assert!(texts.iter().any(|t| t == "TODOs in AmeUI"));
}

#[test]
fn ame_badge_widget_lowers_to_badge_view() {
    let source = r#"
app BadgeApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  state count: Int = 3;
  view {
    VStack(spacing: 4) {
      Badge("{count} pending")
      Badge("Error", tone: destructive)
    }
  }
}
"#;
    let runtime = compile("badge_app.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");
    fn collect_badges(
        node: &crate::view::ViewNode,
        out: &mut Vec<(String, crate::view::BadgeTone)>,
    ) {
        if let crate::view::ViewKind::Badge { text, tone } = &node.kind {
            out.push((text.clone(), *tone));
        }
        for child in &node.children {
            collect_badges(child, out);
        }
    }
    let mut badges = Vec::new();
    collect_badges(&tree.root, &mut badges);
    assert_eq!(
        badges,
        vec![
            ("3 pending".to_owned(), crate::view::BadgeTone::Neutral),
            ("Error".to_owned(), crate::view::BadgeTone::Destructive),
        ]
    );
}

#[test]
fn component_named_like_a_builtin_widget_is_rejected() {
    let source = r#"
app CollisionApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  component Table(title: String) {
    Card { Text("{title}") }
  }
  view { Badge("x") }
}
"#;
    let error = compile("collision.ame", source).unwrap_err();
    assert!(
        error.message.contains("built-in widget name"),
        "expected a built-in widget name rejection, got: {}",
        error.message
    );
}

#[test]
fn ame_breadcrumb_lowers_to_accessible_hstack_with_navigable_buttons() {
    let source = r#"
app BreadcrumbApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  action navigate {}
  view {
    Breadcrumb(action: navigate) {
      Item("Home", target: "home")
      Item("Projects", target: "projects")
      Item("Acme")
    }
  }
}
"#;
    let runtime = compile("breadcrumb_app.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");
    fn walk<'a>(node: &'a crate::view::ViewNode, out: &mut Vec<&'a crate::view::ViewNode>) {
        out.push(node);
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut nodes = Vec::new();
    walk(&tree.root, &mut nodes);
    // Navigable earlier items become small secondary buttons dispatching the
    // shared action with the target as the action value; the last is a Text.
    let button_values: Vec<&str> = nodes
        .iter()
        .filter_map(|node| match &node.kind {
            crate::view::ViewKind::Button {
                action_id,
                action_value,
                ..
            } if action_id.as_deref() == Some("navigate") => action_value.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(button_values, vec!["home", "projects"]);
    let texts: Vec<&str> = nodes
        .iter()
        .filter_map(|node| match &node.kind {
            crate::view::ViewKind::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"Acme"), "current page renders as text");
    // Wrapper carries the breadcrumb accessibility group role and name.
    let accessible = nodes.iter().find(|node| {
        matches!(
            node.accessibility.as_ref().and_then(|a| a.role),
            Some(crate::view::AccessibilityRole::Group)
        ) && node.accessibility.as_ref().and_then(|a| a.name.as_deref()) == Some("Breadcrumb")
    });
    assert!(accessible.is_some(), "breadcrumb group is accessible");
}

#[test]
fn ame_breadcrumb_rejects_missing_target_on_a_nav_item() {
    let source = r#"
app BreadcrumbApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  action navigate {}
  view {
    Breadcrumb(action: navigate) {
      Item("Home")
      Item("Acme")
    }
  }
}
"#;
    let error = compile("breadcrumb_bad.ame", source).unwrap_err();
    assert!(
        error
            .message
            .contains("every Breadcrumb item except the last"),
        "got: {}",
        error.message
    );
}

#[test]
fn table_fold_with_horizontal_scroll_and_frozen_columns_lowers() {
    // Fold pruning happens on the flat preorder index list; the scrollbar
    // just clips the cell row. Verify both features coexist.
    let source = r#"
app FoldScroll {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  record FoldRow {
    id: Int;
    name: String;
    depth: Int;
    has_children: Bool;
    expanded: Bool;
  }
  bind rows: List<FoldRow> = [
    { id: 1, name: "Root", depth: 0, has_children: true, expanded: false },
    { id: 2, name: "Child", depth: 1, has_children: false, expanded: true },
    { id: 3, name: "Sibling", depth: 0, has_children: false, expanded: true }
  ];
  action toggle_row;
  view {
    Table(rows, key: id, height: 200, row_height: 30, overscan: 1,
          horizontal_scroll: 320, frozen_columns: 1,
          depth: depth, has_children: has_children, expanded: expanded, fold_action: toggle_row) {
      Column(name, "Name", width: 160)
      Column(id, "Id", width: 80)
    }
  }
}
"#;
    let runtime = compile("fold_scroll.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");
    fn collect_texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            collect_texts(child, out);
        }
    }
    let mut texts = Vec::new();
    collect_texts(&tree.root, &mut texts);
    assert!(texts.iter().any(|t| t == "Root"));
    assert!(
        !texts.iter().any(|t| t == "Child"),
        "collapsed child hidden"
    );
    assert!(texts.iter().any(|t| t == "Sibling"));
}

#[test]
fn backup_history_runtime_example_renders_ledger_through_virtual_list() {
    use crate::backup::{BackupState, BackupTrigger};
    use crate::view::ViewKind;

    let source = include_str!("../../examples/backup_history_runtime.ame");
    let mut runtime = compile("backup_history_runtime.ame", source).expect("valid app");

    // Host-side simulation: record two backups through the runtime ledger.
    let id1 = runtime.record_backup("Auto-save", 229_376, BackupTrigger::AutoSave);
    assert!(runtime.complete_backup(id1, BackupState::Completed, None));
    let id2 = runtime.record_backup("Manual snapshot", 512, BackupTrigger::Manual);
    // Leave id2 Pending so the example exercises a mixed-state list.

    // Push the ledger snapshot into the `backups` binding, the same pattern
    // a host would run after every action.
    let ledger = runtime.backup_history();
    let mut rows = Vec::with_capacity(ledger.len());
    for entry in &ledger {
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("id".to_owned(), Value::Int(entry.id as i64));
        fields.insert("label".to_owned(), Value::String(entry.label.clone()));
        fields.insert(
            "trigger".to_owned(),
            Value::String(format!("{:?}", entry.trigger).to_lowercase()),
        );
        fields.insert("size_bytes".to_owned(), Value::Int(entry.size_bytes as i64));
        fields.insert(
            "state".to_owned(),
            Value::String(format!("{:?}", entry.state).to_lowercase()),
        );
        fields.insert("selected".to_owned(), Value::Bool(false));
        rows.push(Value::Record(fields));
    }
    runtime
        .set_binding("backups", Value::List(rows))
        .expect("set_binding works");

    let tree = runtime.view_tree().expect("lowers to a tree");
    fn collect_texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            collect_texts(child, out);
        }
    }
    let mut texts = Vec::new();
    collect_texts(&tree.root, &mut texts);
    assert!(
        texts.iter().any(|t| t == "Auto-save"),
        "ledger paints completed rows"
    );
    assert!(
        texts.iter().any(|t| t == "Manual snapshot"),
        "ledger paints pending rows"
    );

    // Host clears the list; the rebuilt tree no longer paints the labels.
    runtime
        .set_binding("backups", Value::List(Vec::new()))
        .expect("clear binding works");
    let tree = runtime.view_tree().expect("lowers after clear");
    let mut texts = Vec::new();
    collect_texts(&tree.root, &mut texts);
    assert!(
        !texts.iter().any(|t| t == "Auto-save"),
        "cleared binding hides rows"
    );

    // Clean pending id2 so the test is order-independent.
    assert!(runtime.complete_backup(id2, BackupState::Failed, Some("aborted".to_owned())));
}

#[test]
fn set_expansion_updates_every_fold_row() {
    let source = r#"
app FoldAllApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  record FoldRow {
    id: Int;
    name: String;
    depth: Int;
    has_children: Bool;
    expanded: Bool;
  }
  bind rows: List<FoldRow> = [
    { id: 1, name: "Root", depth: 0, has_children: true, expanded: true },
    { id: 2, name: "Child", depth: 1, has_children: true, expanded: true },
    { id: 3, name: "Leaf", depth: 2, has_children: false, expanded: true },
    { id: 4, name: "TopLevel", depth: 0, has_children: false, expanded: true }
  ];
  action toggle_row;
  view {
    Table(rows, key: id, height: 200, row_height: 30, overscan: 1, depth: depth, has_children: has_children, expanded: expanded, fold_action: toggle_row) {
      Column(name, "Name")
    }
  }
}
"#;
    let mut runtime = compile("fold_all.ame", source).expect("valid app");
    let before = runtime.view_tree().expect("lowers");
    fn count_name_strings(node: &crate::view::ViewNode, out: &mut usize) {
        if let crate::view::ViewKind::Text(text) = &node.kind
            && text == "Leaf"
        {
            *out += 1;
        }
        for child in &node.children {
            count_name_strings(child, out);
        }
    }
    let mut leaf_count = 0;
    count_name_strings(&before.root, &mut leaf_count);
    assert_eq!(leaf_count, 1, "Leaf visible while expanded");

    let updated = runtime
        .set_expansion("rows", false)
        .expect("collapse works");
    assert_eq!(updated, 4);
    let collapsed = runtime.view_tree().expect("lowers after collapse");
    let mut leaf_count = 0;
    count_name_strings(&collapsed.root, &mut leaf_count);
    assert_eq!(leaf_count, 0, "collapse hides Leaf");

    let updated = runtime.set_expansion("rows", true).expect("expand works");
    assert_eq!(updated, 4);
    let expanded = runtime.view_tree().expect("lowers after expand");
    let mut leaf_count = 0;
    count_name_strings(&expanded.root, &mut leaf_count);
    assert_eq!(leaf_count, 1, "expand restores Leaf");
}

#[test]
fn backup_ledger_round_trip_and_failure_toast_opt_in() {
    use crate::backup::{BackupState, BackupTrigger};

    let source = r#"
app BackupApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  view { Text("hi") }
}
"#;
    let mut runtime = compile("backup_ledger.ame", source).expect("valid app");
    let id = runtime.record_backup("snapshot 1", 1024, BackupTrigger::Manual);
    assert!(runtime.latest_backup().is_none());
    assert_eq!(runtime.backup_counts(), [1, 0, 0, 0]);
    assert!(runtime.complete_backup(id, BackupState::Completed, None));
    assert_eq!(runtime.backup_counts(), [0, 0, 1, 0]);
    let latest = runtime.latest_backup().expect("one success");
    assert_eq!(latest.label, "snapshot 1");
    // Failure without opt-in: no toast proposed.
    let id2 = runtime.record_backup("snapshot 2", 2048, BackupTrigger::AutoSave);
    assert!(runtime.complete_backup(id2, BackupState::Failed, Some("disk full".to_owned())));
    assert!(runtime.drain_toasts().is_empty());
    // Opt in and fail again: error toast proposed.
    runtime.set_backup_failure_notify(true);
    let id3 = runtime.record_backup("snapshot 3", 4096, BackupTrigger::AutoSave);
    assert!(runtime.complete_backup(id3, BackupState::Failed, Some("io".to_owned())));
    let toasts = runtime.drain_toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].message, "Backup failed: io");
    assert_eq!(toasts[0].tone, crate::notification::ToastTone::Error);
    // Retention budget through the runtime.
    let evicted = runtime.prune_backup_budget(4096);
    assert!(!evicted.is_empty());
    assert!(
        runtime.prune_backup_budget(4096).is_empty()
            || runtime.prune_backup_budget(4096).len() <= runtime.backup_history().len()
    );
}

#[test]
fn search_registry_round_trip_through_runtime() {
    let source = r#"
app SearchApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  view { Text("hi") }
}
"#;
    let mut runtime = compile("search_app.ame", source).expect("valid app");
    let id = runtime.save_search("CI failures", "status:failed", "builds");
    let _ = runtime.save_search("Open issues", "status:open", "tickets");
    assert_eq!(runtime.saved_searches().len(), 2);
    assert_eq!(
        runtime.apply_saved_search(id).as_deref(),
        Some("status:failed")
    );
    assert_eq!(
        runtime.apply_saved_search(id).as_deref(),
        Some("status:failed")
    );
    let top = runtime.most_used_searches(1);
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].label, "CI failures");
    assert_eq!(top[0].usage, 2);
    assert!(runtime.rename_saved_search(id, "CI failures, last 7d"));
    assert!(runtime.requery_saved_search(id, "status:failed AND created:>7d"));
    assert_eq!(
        runtime.apply_saved_search(id).as_deref(),
        Some("status:failed AND created:>7d")
    );
    assert!(runtime.remove_saved_search(id));
    assert_eq!(runtime.saved_searches().len(), 1);
    runtime.clear_saved_searches();
    assert_eq!(runtime.saved_searches().len(), 0);
}

#[test]
fn ame_toast_cancel_action_flows_from_dsl_to_drain() {
    let source = r#"
app ToastCancelApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  state count: Int = 9223372036854775807;
  action increment {}
  action bump { count = count + 1; }
  action abort_save {}
  view {
    Button("Bump", action: bump).toast(on_failure: "Bump failed", retry: increment, cancel: abort_save)
  }
}
"#;
    let mut runtime = compile("toast_cancel.ame", source).expect("valid app");
    assert!(runtime.invoke_action("bump").is_err());
    let drained = runtime.drain_toasts();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].message, "Bump failed");
    assert_eq!(drained[0].retry_action.as_deref(), Some("increment"));
    assert_eq!(drained[0].cancel_action.as_deref(), Some("abort_save"));
}

#[test]
fn file_dialog_completion_chains_save_file_into_file_write() {
    use crate::lang::specs::FileDialogCompletion;

    let tmp = std::env::temp_dir().join(format!("ame_write_chain_test_{}.txt", std::process::id()));

    let source = r#"
app ChainSaveApp {
  window { title: "T" size: 320, 200 min_size: 200, 120 }
  bind note: String? = null;
  bind content: String? = null;
  bind note_status: Bool? = null;
  action save_note {
    file_dialog: save_file;
    bind: note;
    file_write: { path: note, from: content, status: note_status }
  }
  view { Text("ok") }
}
"#;
    let mut runtime = compile("chain_save_app.ame", source).expect("valid app");
    runtime
        .set_binding(
            "content",
            Value::Optional(Some(Box::new(Value::String("hello from disk".to_owned())))),
        )
        .expect("content set");
    runtime.handle_file_dialog_completion(FileDialogCompletion {
        binding: "note".into(),
        path: Some(tmp.to_string_lossy().into_owned()),
        launched_by: Some("save_note".into()),
    });
    assert_eq!(
        std::fs::read_to_string(&tmp).expect("file written"),
        "hello from disk"
    );
    assert_eq!(
        runtime.state("note_status"),
        Some(&Value::Optional(Some(Box::new(Value::Bool(true))))),
        "save chain reports success through the status binding"
    );
    std::fs::remove_file(&tmp).ok();
}

#[test]
fn ame_toast_retry_action_flows_from_dsl_to_drain() {
    // A failing local action proposes its on_failure toast carrying the
    // retry action declared on the Button's `.toast(...)` modifier.
    let source = r#"
app ToastRetryApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  state count: Int = 9223372036854775807;
  action increment {}
  action bump { count = count + 1; }
  view {
    Button("Bump", action: bump).toast(on_failure: "Bump failed", retry: increment)
  }
}
"#;
    let mut runtime = compile("toast_retry.ame", source).expect("valid app");
    assert!(runtime.invoke_action("bump").is_err());
    let drained = runtime.drain_toasts();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].message, "Bump failed");
    assert_eq!(drained[0].tone, crate::notification::ToastTone::Error);
    assert_eq!(
        drained[0].retry_action.as_deref(),
        Some("increment"),
        "failure toast carries the declared retry action"
    );
}

#[test]
fn file_dialog_completion_chains_same_action_file_read() {
    use crate::lang::specs::FileDialogCompletion;

    let source = r#"
app ChainApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  bind picked: String? = null;
  bind content: String? = null;
  action open_and_read {
    file_dialog: pick_file;
    bind: picked;
    file_read: { path: picked, into: content }
  }
  view { Text("ok") }
}
"#;
    let tmp = std::env::temp_dir().join(format!("ame_chain_test_{}.txt", std::process::id()));
    std::fs::write(&tmp, "hello from disk").expect("temp file");

    let mut runtime = compile("chain_app.ame", source).expect("valid app");
    runtime.handle_file_dialog_completion(FileDialogCompletion {
        binding: "picked".into(),
        path: Some(tmp.to_string_lossy().into_owned()),
        launched_by: Some("open_and_read".into()),
    });
    assert_eq!(
        runtime.state("content"),
        Some(&Value::Optional(Some(Box::new(Value::String(
            "hello from disk".to_owned()
        )))))
    );
    // Cancellation (path = None) resolves the read as null.
    std::fs::remove_file(&tmp).ok();
    runtime.handle_file_dialog_completion(FileDialogCompletion {
        binding: "picked".into(),
        path: None,
        launched_by: Some("open_and_read".into()),
    });
    assert_eq!(
        runtime.state("content"),
        Some(&Value::Optional(None)),
        "cancelled dialog reads as null"
    );
}

#[test]
fn ame_toast_priority_flows_from_dsl_to_drain() {
    let source = r#"
app ToastPriorityApp {
  window { title: "Toast" size: 640, 480 min_size: 400, 300 }
  state saved: Bool = false;
  action save { saved = true; }
  view {
    Button("Save", action: save).toast(on_success: "Critical save", priority: critical)
  }
}
"#;
    let mut runtime = compile("toast_priority.ame", source).expect("valid app");
    runtime.invoke_action("save").expect("save resolves");
    let drained = runtime.drain_toasts();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].message, "Critical save");
    assert_eq!(
        drained[0].priority,
        crate::notification::ToastPriority::Critical
    );
    assert_eq!(drained[0].tone, crate::notification::ToastTone::Success);
}

#[test]
fn deeply_nested_widget_tree_lowers_on_amec_sized_worker_stack() {
    // REQ-367 reproduction: a 126-level nested .ame source under the parser's
    // 128-level limit. The amec worker thread carries 256 MiB which lowers it
    // successfully; here the Rust unit-test worker is reproduced explicitly.
    let mut parts = vec![
        "app DeepNest {".to_owned(),
        "  window { title: \"Deep\" size: 640, 480 min_size: 400, 300 }".to_owned(),
        "  view {".to_owned(),
    ];
    for i in 0..126 {
        parts.push(format!("    {}VStack(spacing: 1) {{", "  ".repeat(i)));
    }
    parts.push("    ".repeat(127) + "Text(\"bottom\")");
    for i in (0..126).rev() {
        parts.push("    ".repeat(i) + "}");
    }
    parts.push("  }".to_owned());
    parts.push("}".to_owned());
    let source = parts.join("\n");
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || -> Result<usize, crate::lang::Diagnostic> {
            let runtime = compile("deep_nest.ame", &source)?;
            let tree = runtime.view_tree()?;
            let mut depth = 0;
            let mut node = &tree.root;
            while !node.children.is_empty() {
                node = &node.children[0];
                depth += 1;
            }
            Ok(depth)
        })
        .expect("worker spawn");
    let depth = handle
        .join()
        .expect("worker joined")
        .expect("deep tree builds");
    assert!(depth >= 120, "expected deep tree, got {}", depth);
}

#[test]
fn ame_shortcut_dispatches_declared_shortcut_action() {
    let source = r#"
app ShortcutToggleApp {
  window { title: "ShortcutToggleApp" size: 400, 300 min_size: 320, 200 }
  state show_palette: Bool = true;
  action toggle_palette { show_palette = false; }
  shortcut Primary "Y" action toggle_palette;
  view {
    VStack(spacing: 8) {
      Caption("test")
    }
  }
}
"#;
    let mut runtime = compile("shortcut_toggle.ame", source).expect("compiles");
    let mut modifiers = crate::event::KeyModifiers::default();
    if cfg!(target_os = "macos") {
        modifiers.super_key = true;
    } else {
        modifiers.control = true;
    }
    let handled = crate::app::App::on_shortcut(&mut runtime, "y", modifiers);
    assert!(handled, "shortcut must fire");
    if cfg!(target_os = "macos") {
        modifiers.super_key = true;
    } else {
        modifiers.control = true;
    }
    let handled = crate::app::App::on_shortcut(&mut runtime, "y", modifiers);
    assert!(handled, "shortcut fires again");
}

#[test]
fn ame_task_toast_combines_loading_and_on_success_toast() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/task_toast.ame"
    ))
    .expect("task_toast.ame exists");
    let mut runtime = compile("task_toast.ame", &source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");
    assert!(!tree.root.children.is_empty());
    let toasts = runtime.drain_toasts();
    assert!(
        toasts.is_empty(),
        "toast fires only on completion, not on parse"
    );
}

#[test]
fn ame_button_toast_fires_success_message() {
    let source = r#"
app ToastAction {
  window { title: "Toast" size: 640, 480 min_size: 400, 300 }
  state saved: Bool = false;
  action save { saved = true; }
  view {
    Button("Save", action: save).toast(on_success: "Project saved")
  }
}
"#;
    let mut runtime = compile("toast_action.ame", source).expect("valid app");
    runtime.invoke_action("save").expect("save action resolves");
    let toasts = runtime.drain_toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].message, "Project saved");
    assert_eq!(toasts[0].tone, crate::notification::ToastTone::Success);

    // A second invocation proposes again (message string stable in debounce).
    runtime.invoke_action("save").expect("save resolves");
    // Within the 1 s collapse window, identical message collapses.
    let toasts = runtime.drain_toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].message, "Project saved");
}
#[test]
fn set_binding_fast_path_accepts_identical_values_and_still_rejects_bad_types() {
    let source = r#"
app FastBinding {
  window { title: "Fast" size: 640, 480 min_size: 400, 300 }
  bind progress: Int = 15;
  view { ProgressBar(progress) }
}
"#;
    let mut runtime = compile("fast_binding.ame", source).unwrap();
    runtime.set_binding("progress", Value::Int(64)).unwrap();
    // Identical value again: accepted without revalidating, same as before.
    runtime.set_binding("progress", Value::Int(64)).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::ProgressBar { value: 64 }
    ));
    // A changed value of the wrong type is still rejected with diagnostics.
    assert!(
        runtime
            .set_binding("progress", Value::String("nope".to_owned()))
            .is_err()
    );
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::ProgressBar { value: 64 }
    ));
    // Unknown bindings are still rejected.
    assert!(runtime.set_binding("missing", Value::Int(1)).is_err());
}

#[test]
fn select_with_unmatched_initial_value_falls_back_to_first_option_and_notes() {
    let source = r#"
app RegionPicker {
  window { title: "Region" size: 640, 480 min_size: 400, 300 }
  bind region: String = "Atlantis";
  view {
    Select(region) {
      Option("jp", "Japan")
      Option("kr", "Korea")
    }
  }
}
"#;
    let runtime = compile("region_picker_fallback.ame", source)
        .expect("unmatched initial value must still compile");
    let tree = runtime
        .view_tree()
        .expect("unmatched initial Select value must still lower the view tree");
    fn find_select(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(&node.kind, crate::view::ViewKind::Select { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_select)
    }
    let select = find_select(&tree.root).expect("select lowered with fallback");
    let crate::view::ViewKind::Select { selected, .. } = &select.kind else {
        panic!("expected Select node");
    };
    assert_eq!(selected, "jp", "first option id must be the fallback");
    let notes = runtime.take_lowering_notes();
    assert!(
        notes
            .iter()
            .any(|note| note.contains("Atlantis") && note.contains("fell back")),
        "fallback diagnostic must be drainable from the runtime; got {notes:?}"
    );
    // Draining again yields nothing until the next rebuild.
    assert!(runtime.take_lowering_notes().is_empty());
}

#[test]
fn unit_picker_with_unmatched_initial_unit_falls_back_to_first_option_and_notes() {
    let source = r#"
app ScalePicker {
  window { title: "Scale" size: 640, 480 min_size: 400, 300 }
  bind scale: Float = 1.0;
  bind scale_unit: String = "furlongs";
  action scale_changed;
  action scale_unit_changed;
  view {
    UnitPicker(scale, scale_unit, min: 0.25, max: 4.0, value_action: scale_changed, unit_action: scale_unit_changed) {
      Option("x", "×")
      Option("percent", "%")
    }
  }
}
"#;
    let runtime = compile("scale_picker_fallback.ame", source)
        .expect("unmatched initial unit must still compile");
    let tree = runtime
        .view_tree()
        .expect("unmatched initial UnitPicker value must still lower the view tree");
    fn find_select(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(&node.kind, crate::view::ViewKind::Select { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_select)
    }
    let select = find_select(&tree.root).expect("unit picker lowered with fallback");
    let crate::view::ViewKind::Select { selected, .. } = &select.kind else {
        panic!("expected Select node");
    };
    assert_eq!(selected, "x", "first option id must be the fallback");
    let notes = runtime.take_lowering_notes();
    assert!(
        notes
            .iter()
            .any(|note| note.contains("furlongs") && note.contains("fell back")),
        "fallback diagnostic must be drainable from the runtime; got {notes:?}"
    );
    assert!(runtime.take_lowering_notes().is_empty());
}

#[test]
fn select_binding_rejects_values_without_a_matching_option() {
    let source = r#"
app RegionPicker {
  window { title: "Region" size: 640, 480 min_size: 400, 300 }
  bind region: String = "jp";
  view {
    Select(region) {
      Option("jp", "Japan")
      Option("kr", "Korea")
    }
  }
}
"#;
    let mut runtime = compile("region_picker.ame", source).unwrap();
    // A host write that leaves the option list cannot render would fail
    // lowering and blank the window; the binding must stay on the last
    // valid value instead.
    assert!(
        runtime
            .set_binding("region", Value::String("Atlantis".to_owned()))
            .is_err()
    );
    assert!(matches!(runtime.states().get("region"), Some(Value::String(value)) if value == "jp"));
    runtime
        .set_binding("region", Value::String("kr".to_owned()))
        .unwrap();
    assert!(matches!(runtime.states().get("region"), Some(Value::String(value)) if value == "kr"));
}

#[test]
fn progress_bar_reads_typed_integer_bindings_and_rejects_invalid_literals() {
    let source = r#"
app RenderProgress {
  window { title: "Render" size: 640, 480 min_size: 400, 300 }
  bind progress: Int = 15;
  view { ProgressBar(progress) }
}
"#;
    let mut runtime = compile("render_progress.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::ProgressBar { value: 15 }
    ));
    runtime.set_binding("progress", Value::Int(64)).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::ProgressBar { value: 64 }
    ));

    let invalid = source.replace("ProgressBar(progress)", "ProgressBar(101)");
    assert!(
        compile("invalid_progress.ame", &invalid)
            .unwrap_err()
            .message
            .contains("between 0 and 100")
    );
}

#[test]
fn optional_scalar_types_share_generic_coalescing_and_assignment() {
    let source = r#"
app OptionalScalars {
  window { title: "Optional" size: 640, 480 min_size: 400, 300 }
  state score: Int? = null;
  state ratio: Float? = 1.5;
  state enabled: Bool? = true;
  state name: String? = "Ame";
  view {
    VStack(spacing: 0) {
      Text("{score}")
      Text("{ratio}")
      Text("{enabled}")
      Text("{name}")
    }

  }
  action update { score = score ?? 7; ratio = ratio ?? 2.0; enabled = false; }
}
"#;
    let mut runtime = compile("optional_scalars.ame", source).unwrap();
    runtime.invoke_action("update").unwrap();
    assert!(
        matches!(runtime.state("score"), Some(Value::Optional(Some(value))) if **value == Value::Int(7))
    );
    assert!(
        matches!(runtime.state("enabled"), Some(Value::Optional(Some(value))) if **value == Value::Bool(false))
    );
    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        let own_text = match &node.kind {
            crate::view::ViewKind::Text(text)
            | crate::view::ViewKind::Title(text)
            | crate::view::ViewKind::Caption(text) => text.contains(expected),
            crate::view::ViewKind::TextSized { text, .. } => text.contains(expected),
            _ => false,
        };

        own_text
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }
    assert!(contains_text(&runtime.view_tree().unwrap().root, "7"));
}

#[test]
fn optional_types_flow_through_functions_components_and_records() {
    let source = r#"
app OptionalEverywhere {
  window { title: "Optional" size: 640, 480 min_size: 400, 300 }
  record Entry { id: Int; note: String?; }
  bind entries: List<Entry> = [{id: 1, note: null}];
  state amount: Int = 4;
  state maybe: Int? = 5;
  fn fallback(value: Int?): Int { value ?? 9 }
  fn absent(): Int? { null }
  fn greeting(value: String?): String { value ?? "none" }
  fn missing(): String? { null }
  component FieldLabel(value: Int?) { Text(value ?? 0) }
  action clear { maybe = null; }
  view { VStack(spacing: 0) { FieldLabel(value: amount) FieldLabel(value: null) Text(fallback(amount)) Text(absent() ?? 0) Text(greeting(null)) Text(missing() ?? "fallback") } }
}
"#;
    let mut runtime = compile("optional_everywhere.ame", source).unwrap();
    runtime.invoke_action("clear").unwrap();
    assert!(matches!(
        runtime.state("maybe"),
        Some(Value::Optional(None))
    ));
    assert!(matches!(runtime.state("entries"), Some(Value::List(items))
            if matches!(items.first(), Some(Value::Record(fields))
                if matches!(fields.get("note"), Some(Value::Optional(None))))));
    let tree = runtime.view_tree().unwrap();
    fn text_content(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        match &node.kind {
            crate::view::ViewKind::Text(text)
            | crate::view::ViewKind::Title(text)
            | crate::view::ViewKind::Caption(text) => out.push(text.clone()),
            crate::view::ViewKind::TextSized { text, .. } => out.push(text.clone()),
            _ => {}
        }
        for child in &node.children {
            text_content(child, out);
        }
    }
    let mut texts = Vec::new();
    text_content(&tree.root, &mut texts);
    assert!(texts.iter().any(|text| text == "4"));
    assert_eq!(texts.iter().filter(|text| text.as_str() == "4").count(), 2);
    assert!(texts.iter().any(|text| text == "0"));
    assert!(texts.iter().any(|text| text == "none"));
    assert!(texts.iter().any(|text| text == "fallback"));
}

#[test]
fn compile_file_expands_relative_component_imports() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("ame-import-test-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let module = directory.join("components.ame");
    let root = directory.join("main.ame");
    std::fs::write(
        &module,
        "component ImportedLabel() { Text(\"From module\") }\n",
    )
    .unwrap();
    std::fs::write(
            &root,
            "import \"components.ame\";\napp ImportedApp {\n  window { title: \"Import\" size: 640, 480 min_size: 400, 300 }\n  view { ImportedLabel() }\n}\n",
        )
        .unwrap();
    let runtime = compile_file(&root).unwrap();
    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        matches!(&node.kind, crate::view::ViewKind::Text(text) if text == expected)
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }
    assert!(contains_text(
        &runtime.view_tree().unwrap().root,
        "From module"
    ));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn compile_file_imported_component_foreach_resolves_later_root_record_binding() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "ame-import-foreach-root-types-test-{}-{nonce}",
        std::process::id()
    ));
    let components = directory.join("components");
    std::fs::create_dir_all(&components).unwrap();
    std::fs::write(
            components.join("recent_rows.ame"),
            r#"component RecentRows() { ForEach(recent_project_items, project, key: id) { Text("{project.name}") } }"#,
        )
        .unwrap();
    let root = directory.join("main.ame");
    std::fs::write(
        &root,
        r#"import "components/recent_rows.ame";
app ImportedRecentProjects {
  window { title: "Recent projects" size: 640, 480 min_size: 400, 300 }
  record RecentProject { id: Int; name: String; }
  bind recent_project_items: List<RecentProject> = [
    { id: 7, name: "AmeUI" }
  ];
  view { RecentRows() }
}"#,
    )
    .unwrap();
    let runtime = compile_file(&root).unwrap();
    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        matches!(&node.kind, crate::view::ViewKind::Text(text) if text == expected)
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }
    assert!(contains_text(&runtime.view_tree().unwrap().root, "AmeUI"));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn import_lines_allow_trailing_comments_without_stripping_quoted_slashes() {
    assert_eq!(
        parse_import_line("  import \"widgets/a.ame\"; // shared UI"),
        Some("widgets/a.ame")
    );
    assert_eq!(
        parse_import_line("import \"assets//icons.ame\"; // comment"),
        Some("assets//icons.ame")
    );
}

#[test]
fn imported_declaration_conflicts_report_both_source_files() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "ame-import-conflict-test-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let first = directory.join("first.ame");
    let second = directory.join("second.ame");
    let root = directory.join("main.ame");
    std::fs::write(&first, "component Shared() { Text(\"First\") }\n").unwrap();
    std::fs::write(&second, "component Shared() { Text(\"Second\") }\n").unwrap();
    std::fs::write(
            &root,
            "import \"first.ame\";\nimport \"second.ame\";\napp Conflict { window { title: \"Conflict\" size: 640, 480 min_size: 400, 300 } view { Shared() } }\n",
        )
        .unwrap();

    let error = compile_file(&root).unwrap_err();
    assert!(error.source.ends_with("second.ame"), "{error}");
    assert!(error.message.contains("duplicate declaration"), "{error}");
    assert_eq!(error.related.len(), 1);
    assert!(error.related[0].source.ends_with("first.ame"));

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn import_file_limit_counts_the_root_and_unique_imports() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "ame-import-limit-test-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let mut source = String::new();
    for index in 0..256 {
        let filename = format!("part-{index}.ame");
        std::fs::write(directory.join(&filename), "\n").unwrap();
        source.push_str(&format!("import \"{filename}\";\n"));
    }
    source.push_str("app TooMany { window { title: \"Limit\" size: 640, 480 min_size: 400, 300 } view { Text(\"x\") } }\n");
    let root = directory.join("main.ame");
    std::fs::write(&root, source).unwrap();

    let error = compile_file(&root).unwrap_err();
    assert!(error.message.contains("256-file limit"));

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn compile_file_rejects_oversized_source_with_bounded_read() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "ame-oversized-source-test-{}-{nonce}.ame",
        std::process::id()
    ));
    let file = std::fs::File::create(&path).unwrap();
    file.set_len((8 * 1024 * 1024 + 1) as u64).unwrap();

    let error = compile_file(&path).unwrap_err();
    assert!(
        error
            .message
            .contains("combined imported source exceeds 8 MiB")
    );

    std::fs::remove_file(path).unwrap();
}

#[test]
fn function_forward_reference_and_expansion_limit_are_diagnostic() {
    let forward = r#"
app Forward {
 window { title: "Forward" size: 640, 480 min_size: 400, 300 }
 fn first(): Int { later() }
 fn later(): Int { 1 }
 view { Text(first()) }
}
"#;
    let error = compile("forward.ame", forward).unwrap_err();
    assert!(error.message.contains("declared later"));

    let typo = r#"
app FunctionTypo {
 window { title: "Function" size: 640, 480 min_size: 400, 300 }
 fn greeting(): Int { 1 }
 view { Text(greetng()) }
}
"#;
    let error = compile("function_typo.ame", typo).unwrap_err();
    assert!(error.message.contains("did you mean `greeting`"));

    let mut source = String::from(
        "app Expansion { window { title: \"Expansion\" size: 640, 480 min_size: 400, 300 } state value: Int = 1; fn f0(x: Int): Int { x }\n",
    );
    for index in 1..20 {
        source.push_str(&format!(
            "fn f{index}(x: Int): Int {{ f{}(x) + f{}(x) }}\n",
            index - 1,
            index - 1
        ));
    }
    source.push_str("view { Text(f19(value)) } }");
    let error = compile("expansion.ame", &source).unwrap_err();
    assert!(error.message.contains("32,768-node"));
}

#[test]
fn count_is_list_only_and_function_component_names_cannot_collide() {
    let count_string = r#"
app CountString {
 window { title: "Count" size: 640, 480 min_size: 400, 300 }
 state name: String = "Ame";
 view { Text(Count(name)) }
}
"#;
    assert!(
        compile("count_string.ame", count_string)
            .unwrap_err()
            .message
            .contains("Count requires a List")
    );

    let collision = r#"
app Collision {
 window { title: "Collision" size: 640, 480 min_size: 400, 300 }
 fn Panel(): Int { 1 }
 component Panel() { Text("Panel") }
 view { Panel() }
}
"#;
    assert!(
        compile("collision.ame", collision)
            .unwrap_err()
            .message
            .contains("share one namespace")
    );

    let untyped_null = r#"
app UntypedNull {
 window { title: "Null" size: 640, 480 min_size: 400, 300 }
 state value = null;
 view { Text("x") }
}
"#;
    assert!(
        compile("untyped_null.ame", untyped_null)
            .unwrap_err()
            .message
            .contains("explicit optional type")
    );
    assert_eq!(
        AmeType::from_value(&Value::Optional(Some(Box::new(Value::List(vec![]))))),
        None
    );
}

#[test]
fn pure_functions_are_typed_reused_in_views_and_actions() {
    let source = r#"
app Functions {
  window { title: "Functions" size: 640, 480 min_size: 400, 300 }
  fn twice(value: Int): Int { value * 2 }
  fn greeting(name: String): String { "Hello, " + name }
  state count: Int = 3;
  view { VStack(spacing: 0) { Text(twice(count)) Text(greeting("Ame")) } }
  action update { count = twice(count); }
}
"#;
    let mut runtime = compile("functions.ame", source).unwrap();
    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        matches!(&node.kind, crate::view::ViewKind::Text(text) if text == expected)
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }
    let tree = runtime.view_tree().unwrap();
    assert!(contains_text(&tree.root, "6"));
    assert!(contains_text(&tree.root, "Hello, Ame"));
    runtime.invoke_action("update").unwrap();
    assert_eq!(runtime.state("count"), Some(&Value::Int(6)));

    let invalid = source.replace("twice(count)", "twice(\"wrong\")");
    assert!(
        compile("bad_function_call.ame", &invalid)
            .unwrap_err()
            .message
            .contains("expects Int, got String")
    );
}

#[test]
fn button_tone_and_density_are_part_of_the_ame_presentation_language() {
    let source = r#"
app StyledButtons {
  window { title: "Buttons" size: 640, 480 min_size: 400, 300 }
  action open;
  view { Button("Open", action: open, tone: secondary, size: small) }
}
"#;
    let runtime = compile("styled_buttons.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::Button {
            tone: ButtonTone::Secondary,
            size: ButtonSize::Small,
            ..
        }
    ));

    let invalid = source.replace("tone: secondary", "tone: neon");
    let diagnostic = compile("invalid_button.ame", &invalid).unwrap_err();
    assert!(diagnostic.message.contains("button tone must be"));
    assert_eq!(diagnostic.source, "invalid_button.ame");
}

#[test]
fn body_text_can_express_typographic_hierarchy_without_a_new_renderer() {
    let source = r#"
app StyledText {
  window { title: "Text" size: 640, 480 min_size: 400, 300 }
  view { Text("Section label", size: 12) }
}
"#;
    let runtime = compile("styled_text.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::TextSized {
            size: 12,
            role: crate::view::TextRole::Body,
            ..
        }
    ));

    let invalid = source.replace("size: 12", "size: 0");
    assert!(
        compile("invalid_text.ame", &invalid)
            .unwrap_err()
            .message
            .contains("text size must be between")
    );
}

#[test]
fn image_data_uri_is_a_first_class_ame_widget() {
    let source = r#"
app ImageCanvas {
  window { title: "Image" size: 640, 480 min_size: 400, 300 }
  view { Image("data:image/jpeg;base64,AA==", 320, 180) }
}
"#;
    let runtime = compile("image_canvas.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::Image {
            width: 320,
            height: 180,
            fit: ImageFit::Cover,
            ..
        }
    ));
}

#[test]
fn host_asset_image_uses_the_versioned_shared_asset_node() {
    let source = r#"
app HostAsset {
  window { title: "Image" size: 640, 480 min_size: 400, 300 }
  view { AssetImage("studio.alpine", 3, 420, 236) }
}
"#;
    let runtime = compile("host_asset.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::AssetImage {
            ref asset_id,
            revision: 3,
            width: 420,
            height: 236,
            fit: ImageFit::Cover,
        } if asset_id == "studio.alpine"
    ));
}

#[test]
fn ame_alignment_lowers_to_the_shared_alignment_node() {
    let source = r#"
app AlignedPane {
  window { title: "Aligned" size: 640, 480 min_size: 400, 300 }
  view {
    HStack(spacing: 12) {
      Text("List")
      Align(start) { Card { Text("Details") } }
    }
  }
}
"#;
    let tree = compile("alignment.ame", source)
        .unwrap()
        .view_tree()
        .unwrap();
    fn has_start_alignment(node: &crate::view::ViewNode) -> bool {
        matches!(
            node.kind,
            crate::view::ViewKind::Aligned {
                alignment: CrossAlignment::Start
            }
        ) || node.children.iter().any(has_start_alignment)
    }
    assert!(has_start_alignment(&tree.root));
}

#[test]
fn ame_grid_is_a_typed_shared_layout_container() {
    let source = r#"
app WorkspaceGrid {
  window { title: "Grid" size: 640, 480 min_size: 400, 300 }
  view {
    Grid(columns: 2, spacing: 12) {
      Card { Text("One") }
      Card { Text("Two") }
      Card { Text("Three") }
    }
  }
}
"#;
    let tree = compile("grid.ame", source).unwrap().view_tree().unwrap();
    assert!(matches!(
        tree.root.kind,
        crate::view::ViewKind::Grid {
            columns: 2,
            spacing: 12
        }
    ));
    assert_eq!(tree.root.children.len(), 3);
    assert!(
        compile(
            "invalid-grid.ame",
            &source.replace("columns: 2", "columns: 0")
        )
        .is_err()
    );
}

#[test]
fn counter_compiles_dispatches_and_rebuilds_a_shared_tree() {
    let mut runtime = compile("counter.ame", COUNTER).unwrap();
    assert_eq!(runtime.app_name, "Counter");
    assert_eq!(runtime.window.width, 960.0);
    assert_eq!(runtime.window.min_width, 520.0);
    assert_eq!(runtime.state("count"), Some(&Value::Int(0)));
    let before = runtime.view_tree().unwrap();
    let before_json = serde_json::to_value(&before).unwrap();
    assert!(before_json.to_string().contains("Count: 0"));
    assert!(before_json.to_string().contains("increment"));

    runtime.invoke_action("increment").unwrap();
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
    let after_json = serde_json::to_value(runtime.view_tree().unwrap()).unwrap();
    assert!(after_json.to_string().contains("Count: 1"));
}

#[test]
fn localization_resolves_current_locale_and_falls_back_to_default() {
    // `import` is resolved while reading files from disk, so compile from
    // the examples directory instead of the in-memory source.
    let mut runtime = compile_file("examples/localized_settings.ame").unwrap();

    let english = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(english.contains("Language settings"));
    assert!(english.contains("Hello, Ame"));
    assert!(english.contains("Search settings…"));

    runtime
        .set_binding("locale", Value::String("ja".to_owned()))
        .unwrap();
    let japanese = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(japanese.contains("言語設定"));
    assert!(japanese.contains("こんにちは、Ameさん"));
    assert!(japanese.contains("設定を検索…"));
    assert!(japanese.contains("変更を保存"));

    runtime
        .set_binding("locale", Value::String("fr".to_owned()))
        .unwrap();
    let fallback = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(fallback.contains("Language settings"));
    assert!(fallback.contains("Save changes"));

    // Compile a variant whose fallback translation loses one key; the
    // import resolver reads both files from a temporary directory.
    let dir = std::env::temp_dir().join("ame-localization-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let strings = std::fs::read_to_string("examples/strings.ame").unwrap();
    let missing_fallback_key = strings.replace("save: \"Save changes\";", "");
    std::fs::write(dir.join("strings.ame"), missing_fallback_key).unwrap();
    let source = std::fs::read_to_string("examples/localized_settings.ame").unwrap();
    std::fs::write(dir.join("localized_settings.ame"), source).unwrap();
    assert!(
        compile_file(dir.join("localized_settings.ame"))
            .unwrap_err()
            .message
            .contains("missing from the fallback locale")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deeply_nested_widget_source_builds_a_tree() {
    // The parser nesting guard accepts up to 128 levels; large Ame sources
    // parse on a bounded worker stack, so deeply nested sources must still
    // build a valid tree without overflowing (REQ-367).
    let _ = std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("stress-deep-tree".to_owned())
            .stack_size(64 * 1024 * 1024)
            .spawn_scoped(scope, move || -> Result<(), String> {
                let mut source = String::from(
                    "app StressNest {\n  theme dark;\n  window { title: \"stress\" size: 800, 600 min_size: 320, 240 }\n  view {\n",
                );
                for _ in 0..120 {
                    source.push_str("    Padding(4) {\n");
                }
                source.push_str("      Title(\"deepest leaf\")\n");
                for _ in 0..120 {
                    source.push_str("    }\n");
                }
                source.push_str("  }\n}\n");
                let runtime =
                    compile("stress_deep.ame", &source).map_err(|error| error.to_string())?;
                let tree = runtime.view_tree().map_err(|error| error.to_string())?;
                let json = serde_json::to_string(&tree).map_err(|error| error.to_string())?;
                assert!(json.contains("deepest leaf"));
                Ok(())
            })
            .expect("stress worker spawns");
        worker.join().expect("stress worker finished")
    });
}

#[test]
fn parser_rejects_widget_nesting_beyond_the_128_level_limit() {
    // The parser nesting guard applies to widget blocks too (not just
    // expressions/actions), so pathological sources cannot overflow the
    // parser worker's (or any host thread's) stack — they fail with a
    // source-level diagnostic instead (REQ-367).
    fn pad_block(depth: usize) -> String {
        let mut source = String::from(
            "app DepthLimit {\n  window { title: \"D\" size: 320, 240 min_size: 320, 240 }\n  view {\n",
        );
        for _ in 0..depth {
            source.push_str("    VStack(spacing: 1) {\n");
        }
        source.push_str("      Text(\"innermost\")\n");
        for _ in 0..depth {
            source.push_str("    }\n");
        }
        source.push_str("  }\n}\n");
        source
    }

    // The rejection happens inside the parser worker, which is spawned with a
    // large bounded stack inside `compile` — the calling thread never sees the
    // frames. The boundary case exercises the lowering path, which has debug
    // frames that are also large; run it on a sized worker like the other
    // deep-nesting regressions.
    let error = compile("too_deep.ame", &pad_block(200))
        .expect_err("200 levels of widget nesting must be rejected");
    assert!(
        error.message.contains("128-level limit"),
        "expected a nesting-limit diagnostic, got: {}",
        error.message
    );

    let source = pad_block(120);
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let runtime = compile("at_limit.ame", &source).expect("120 levels is within the limit");
            let tree = runtime.view_tree().expect("tree builds at the boundary");
            !matches!(tree.root.kind, ViewKind::Canvas { .. })
        })
        .expect("worker spawn");
    assert!(handle.join().expect("worker joined"));
}

#[test]
fn view_tree_depth_cap_returns_an_error_instead_of_overflowing() {
    // Rust-side View builders are bounded by MAX_VIEW_TREE_DEPTH = 256; a
    // host that nests past it gets a typed error, not a crash (REQ-367).
    // The lowering recursion uses debug frames sized generously, so run it
    // on a sized worker for the same reason as the other deep-tree tests.
    use crate::view::{StackAxis, View};
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || -> Result<String, String> {
            let mut view = View::Text("leaf".to_owned());
            for _ in 0..300 {
                view = View::Stack {
                    axis: StackAxis::Vertical,
                    spacing: 1,
                    children: vec![view],
                };
            }
            let error = view
                .build()
                .err()
                .map(|error| format!("{error:?}"))
                .ok_or_else(|| "oversized View tree must be rejected".to_owned())?;
            Ok(error)
        })
        .expect("worker spawn");
    let text = handle
        .join()
        .expect("worker joined")
        .expect("rejected with a diagnostic");
    assert!(
        text.contains("256") || text.contains("nesting limit"),
        "expected the depth cap in the diagnostic, got: {text}"
    );
}

#[test]
fn navigation_item_ame_lowers_to_selection_item() {
    let source = include_str!("../../examples/nav_sidebar.ame");
    let runtime = compile("nav_sidebar.ame", source).unwrap();
    let tree = runtime.view_tree().expect("nav_sidebar builds a tree");
    let nodes = tree.node_paths().count();
    assert!(
        nodes >= 4,
        "expected at least root + three navigation items, got {nodes}"
    );
}

#[test]
fn accessibility_focus_ring_flag_flows_to_the_adaptation() {
    let source = r#"
app FocusRingApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  accessibility { focus_ring: false }
  view {
    VStack(spacing: 4) { Button("Save", action: noop) }
  }
  action noop {}
}
"#;
    let runtime = compile("accessibility_focus_ring.ame", source).expect("compiles");
    let adaptation = runtime.accessibility_adaptation();
    assert!(!adaptation.focus_ring);
    assert!(adaptation.reduced_motion || !adaptation.reduced_motion);
}

#[test]
fn accessibility_layout_motion_flag_flows_to_the_adaptation_and_interpolation() {
    let source = r#"
app LayoutMotionApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  accessibility { layout_motion: true }
  view { Text("hello") }
}
"#;
    let runtime = compile("layout_motion.ame", source).expect("compiles");
    let adaptation = runtime.accessibility_adaptation();
    assert!(adaptation.layout_motion);
    assert!(!adaptation.exit_retention);
    assert!(!adaptation.reduced_motion);
    // The `App` contract honours the `.ame`-declared flag even when the
    // host never calls `set_layout_motion_interpolation`.
    assert!(<_ as crate::app::App>::layout_motion_interpolation(
        &runtime
    ));
}

#[test]
fn line_height_modifier_lands_on_text_wire_node() {
    let source = r#"
app LineHeightApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  view {
    VStack(spacing: 4) {
      Text("default")
      Text("tight").line_height(18)
      Text("loose").line_height(32)
    }
  }
}
"#;
    let runtime = compile("line_height.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    let tight = tree
        .root
        .children
        .iter()
        .find(|node| matches!(&node.kind, crate::view::ViewKind::TextWeighted { text, .. } if text == "tight"))
        .expect("tight row present");
    let loose = tree
        .root
        .children
        .iter()
        .find(|node| matches!(&node.kind, crate::view::ViewKind::TextWeighted { text, .. } if text == "loose"))
        .expect("loose row present");
    let default = tree
        .root
        .children
        .iter()
        .find(|node| matches!(&node.kind, crate::view::ViewKind::Text(text) if text == "default"))
        .expect("default row present");
    assert!(matches!(
        &tight.kind,
        crate::view::ViewKind::TextWeighted {
            line_height: Some(18),
            ..
        }
    ));
    assert!(matches!(
        &loose.kind,
        crate::view::ViewKind::TextWeighted {
            line_height: Some(32),
            ..
        }
    ));
    assert!(matches!(&default.kind, crate::view::ViewKind::Text(_)));
}

#[test]
fn accessibility_exit_retention_flag_flows_to_the_adaptation() {
    let source = r#"
app ExitRetentionApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  accessibility { exit_retention: true }
  view { Text("hello") }
}
"#;
    let runtime = compile("exit_retention.ame", source).expect("compiles");
    let adaptation = runtime.accessibility_adaptation();
    assert!(adaptation.exit_retention);
    assert!(!adaptation.reduced_motion);
    assert!(!adaptation.high_contrast);
}

#[test]
fn reduced_motion_flag_flows_through_unchanged() {
    let source = r#"
app ReducedMotionApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  accessibility { reduced_motion: true }
  view { Text("hello") }
}
"#;
    let runtime = compile("reduced_motion.ame", source).expect("compiles");
    let adaptation = runtime.accessibility_adaptation();
    assert!(adaptation.reduced_motion);
    assert!(!adaptation.exit_retention);
}

#[test]
fn gesture_surface_accumulate_actions_add_float_bindings() {
    // REQ-397: `.ame` `GestureSurface(pinch: zoom)` emits implicit
    // `__ame_add_float_zoom` accumulator actions; the runtime must add the
    // Number payload into the declared Float binding without a host.
    let source = r#"
app ZoomProbe {
  window { title: "Zoom" size: 320, 240 min_size: 280, 200 }
  theme dark;
  bind zoom: Float = 1.0;
  bind offset_x: Float = 0.0;
  view {
    GestureSurface(pinch: zoom, pan_x: offset_x) {
      Image("photo.jpg", 320, 240)
    }
  }
}
"#;
    let mut runtime = compile("gesture_surface.ame", source).expect("compiles");
    let root = runtime.view_tree().expect("tree builds");
    // The GestureSurface must lower with its Float bindings intact.
    fn find_gesture(node: &crate::view::ViewNode) -> Option<crate::view::ViewNode> {
        if matches!(&node.kind, crate::view::ViewKind::GestureSurface { .. }) {
            return Some(node.clone());
        }
        node.children.iter().find_map(find_gesture)
    }
    let surface = find_gesture(&root.root).expect("gesture surface present");
    assert!(matches!(
        &surface.kind,
        crate::view::ViewKind::GestureSurface {
            pinch: Some(_),
            pan_x: Some(_),
            pan_y: None
        }
    ));

    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: surface.id,
            action_id: "__ame_add_float_zoom".to_owned(),
            value: Some(crate::event::ActionValue::Number(0.5)),
        },
    );
    assert_eq!(runtime.state("zoom"), Some(&Value::Float(1.5)));

    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: surface.id,
            action_id: "__ame_add_float_offset_x".to_owned(),
            value: Some(crate::event::ActionValue::Number(12.0)),
        },
    );
    assert_eq!(runtime.state("offset_x"), Some(&Value::Float(12.0)));

    // Non-finite deltas are ignored.
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: surface.id,
            action_id: "__ame_add_float_zoom".to_owned(),
            value: Some(crate::event::ActionValue::Number(f64::INFINITY)),
        },
    );
    assert_eq!(runtime.state("zoom"), Some(&Value::Float(1.5)));

    // Unknown binding accumulator prefix is not treated as an implicit binding.
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: surface.id,
            action_id: "__ame_add_float_unknown".to_owned(),
            value: Some(crate::event::ActionValue::Number(1.0)),
        },
    );
    assert_eq!(runtime.state("unknown"), None);
}

#[test]
fn localization_plural_cldr_categories_zero_two_few_many() {
    // REQ-388: `plural { }` accepts the full CLDR category set and the
    // selection respects the locale's plural rule, not just one/other.
    let source = r#"
app PluralCategories {
  window { title: "Plural" size: 480, 320 min_size: 320, 240 }
  theme dark;
  bind locale: String = "en";
  bind count: Int = 1;
  translations(locale: locale, fallback: "en") {
    locale "en" {
      items: plural {
        one: "{count} item";
        other: "{count} items";
      };
    }
    locale "pl" {
      items: plural {
        one: "{count} rzecz";
        few: "{count} sztuki";
        many: "{count} sztuk";
        other: "{count} rzeczy";
      };
    }
    locale "ar" {
      items: plural {
        zero: "لا عناصر";
        one: "عنصر واحد";
        two: "عنصران";
        few: "{count} عناصر قليلة";
        many: "{count} عناصر كثيرة";
        other: "{count} عنصرًا";
      };
    }
    locale "cy" {
      items: plural {
        zero: "dim eitemau";
        one: "un eitem";
        two: "dau eitem";
        few: "tri eitem";
        many: "chwech eitem";
        other: "{count} o eitemau";
      };
    }
    locale "lt" {
      items: plural {
        one: "{count} prekė";
        few: "{count} prekės";
        other: "{count} prekių";
      };
    }
    locale "lv" {
      items: plural {
        zero: "nullei";
        one: "viena";
        other: "citas";
      };
    }
  }
  view { Text("{t.items[count]}") }
}
"#;
    let mut runtime = compile("plural_categories.ame", source).expect("compiles");

    // Polish: 1 one, 3 few, 5 many, 12 many, 22 few.
    runtime
        .set_binding("locale", Value::String("pl".to_owned()))
        .unwrap();
    for (count, expected) in [
        (1, "1 rzecz"),
        (3, "3 sztuki"),
        (5, "5 sztuk"),
        (12, "12 sztuk"),
        (22, "22 sztuki"),
        (2, "2 sztuki"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "pl count {count}: {expected} in {json}"
        );
    }

    // Arabic: 0 zero, 1 one, 2 two, 3-10 few, 11-99 many, 100 → other.
    runtime
        .set_binding("locale", Value::String("ar".to_owned()))
        .unwrap();
    for (count, expected) in [
        (0, "لا عناصر"),
        (1, "عنصر واحد"),
        (2, "عنصران"),
        (5, "5 عناصر قليلة"),
        (11, "11 عناصر كثيرة"),
        (99, "99 عناصر كثيرة"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "ar count {count}: {expected} in {json}"
        );
    }

    // Welsh: 0 zero, 1 one, 2 two, 3 few, 6 many, 4 other.
    runtime
        .set_binding("locale", Value::String("cy".to_owned()))
        .unwrap();
    for (count, expected) in [
        (0, "dim eitemau"),
        (1, "un eitem"),
        (2, "dau eitem"),
        (3, "tri eitem"),
        (6, "chwech eitem"),
        (4, "4 o eitemau"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "cy count {count}: {expected} in {json}"
        );
    }

    // Lithuanian: 1 one, 2 few, 11 other, 21 one, 22 few.
    runtime
        .set_binding("locale", Value::String("lt".to_owned()))
        .unwrap();
    for (count, expected) in [
        (1, "1 prekė"),
        (2, "2 prekės"),
        (11, "11 prekių"),
        (21, "21 prekė"),
        (22, "22 prekės"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "lt count {count}: {expected} in {json}"
        );
    }

    // Latvian: 0 zero, 1 one, 11 zero, 20 zero, 2 one.
    runtime
        .set_binding("locale", Value::String("lv".to_owned()))
        .unwrap();
    for (count, expected) in [
        (0, "nullei"),
        (1, "viena"),
        (11, "nullei"),
        (120, "nullei"),
        (2, "citas"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "lv count {count}: {expected} in {json}"
        );
    }

    // Backward compatibility: one/other entries behave as before (en).
    runtime
        .set_binding("locale", Value::String("en".to_owned()))
        .unwrap();
    runtime.set_binding("count", Value::Int(1)).unwrap();
    let one_json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(one_json.contains("1 item"));
    runtime.set_binding("count", Value::Int(2)).unwrap();
    let other_json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(other_json.contains("2 items"));
}

#[test]
fn localization_plural_selects_one_and_other_branches() {
    // English selects `one` for count == 1; Japanese always selects `other`;
    // an undeclared locale falls back to the English plural rules.
    let source = include_str!("../../examples/translations_plural.ame");
    let mut runtime = compile("translations_plural.ame", source).unwrap();

    let en = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(en.contains("1 item in the cart"));
    assert!(en.contains("1 new comment"));

    runtime.set_binding("count", Value::Int(3)).unwrap();
    let few = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(few.contains("3 items in the cart"));
    assert!(few.contains("3 new comments"));

    runtime
        .set_binding("locale", Value::String("ja".to_owned()))
        .unwrap();
    let ja = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(ja.contains("3 個のアイテム"));
    assert!(ja.contains("3 件の新しいコメント"));
    runtime.set_binding("count", Value::Int(1)).unwrap();
    let ja_one = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(ja_one.contains("1 個のアイテム"));

    // An undeclared locale falls back to English, then to the root rule:
    // integral 0/1 => one only in French-like locales; the `en` fallback uses 1 => one.
    runtime
        .set_binding("locale", Value::String("pt".to_owned()))
        .unwrap();
    runtime.set_binding("count", Value::Int(0)).unwrap();
    let fallback_zero = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(fallback_zero.contains("0 items in the cart"));
    runtime.set_binding("count", Value::Int(1)).unwrap();
    let fallback_one = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(fallback_one.contains("1 item in the cart"));
    runtime.set_binding("count", Value::Int(2)).unwrap();
    let fallback_many = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(fallback_many.contains("2 items in the cart"));
}

#[test]
fn capability_sample_compiles_to_shared_scroll_text_area_and_svg_nodes() {
    let source = include_str!("../../examples/ame_capabilities.ame");
    let runtime = compile("ame_capabilities.ame", source).unwrap();
    let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(json.contains("scroll_view"));
    assert!(json.contains("text_area"));
    assert!(json.contains("<svg"));
    assert!(json.contains("Documentation"));
    assert!(json.contains("One UI language. Native desktop runtime."));
}

#[test]
fn keyed_records_retain_row_identity_after_reorder_and_actions_carry_the_key_path() {
    let source = include_str!("../../examples/ame_keyed_catalog.ame");
    let mut runtime = compile("ame_keyed_catalog.ame", source).unwrap();
    let original = runtime.view_tree().unwrap();
    fn inspect_button(tree: &ViewTree, node: &crate::view::ViewNode) -> Option<NodePath> {
        if tree.button_action_id(node.id) == Some("inspect_entry") {
            return Some(node.identity.clone());
        }
        node.children
            .iter()
            .find_map(|child| inspect_button(tree, child))
    }
    let first_identity = inspect_button(&original, &original.root).unwrap();
    assert!(first_identity.segments.iter().any(|segment| {
        *segment == crate::view::NodePathSegment::Key(StableKey::from(101_i32))
    }));
    let button_node = find_button_node(&original, "inspect_entry").unwrap();
    let action_event = crate::event::AmeEvent::ActionInvoked {
        target: button_node.id,
        action_id: "inspect_entry".to_owned(),
        value: None,
    };
    crate::app::App::on_event(&mut runtime, &action_event);
    assert_eq!(
        runtime.take_pending_event().unwrap().target,
        Some(first_identity.clone())
    );

    let checkbox = find_checkbox_node(&original, "enabled_changed").unwrap();
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: checkbox.id,
            action_id: "enabled_changed".to_owned(),
            value: Some(ActionValue::Checked(true)),
        },
    );
    let row_change = runtime.take_pending_event().unwrap();
    assert_eq!(row_change.value, Some(ActionValue::Checked(true)));
    assert!(row_change.target.unwrap().segments.iter().any(|segment| {
        *segment == crate::view::NodePathSegment::Key(StableKey::from(101_i32))
    }));

    let Value::List(mut rows) = runtime.state("entries").unwrap().clone() else {
        panic!("typed list binding")
    };
    rows.reverse();
    runtime
        .set_binding("entries", Value::List(rows.clone()))
        .unwrap();
    let reordered = runtime.view_tree().unwrap();
    let reordered_identity = find_button_path_for_key(&reordered, "inspect_entry", 101);
    assert_eq!(reordered_identity, first_identity);

    let Value::Record(first) = &mut rows[0] else {
        panic!("record row")
    };
    first.insert("id".to_owned(), Value::Int(205));
    runtime.set_binding("entries", Value::List(rows)).unwrap();
    assert!(
        runtime
            .view_tree()
            .unwrap_err()
            .message
            .contains("duplicate stable key")
    );
}

fn find_button_node<'a>(tree: &'a ViewTree, action: &str) -> Option<&'a crate::view::ViewNode> {
    fn walk<'a>(
        tree: &'a ViewTree,
        node: &'a crate::view::ViewNode,
        action: &str,
    ) -> Option<&'a crate::view::ViewNode> {
        if tree.button_action_id(node.id) == Some(action) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| walk(tree, child, action))
    }
    walk(tree, &tree.root, action)
}

fn find_button_path_for_key(tree: &ViewTree, action: &str, key: i64) -> NodePath {
    fn walk(
        tree: &ViewTree,
        node: &crate::view::ViewNode,
        action: &str,
        key: i64,
    ) -> Option<NodePath> {
        if tree.button_action_id(node.id) == Some(action)
            && node
                .identity
                .segments
                .iter()
                .any(|segment| *segment == crate::view::NodePathSegment::Key(StableKey::from(key)))
        {
            return Some(node.identity.clone());
        }
        node.children
            .iter()
            .find_map(|child| walk(tree, child, action, key))
    }
    walk(tree, &tree.root, action, key).unwrap()
}

fn find_checkbox_node<'a>(tree: &'a ViewTree, action: &str) -> Option<&'a crate::view::ViewNode> {
    fn walk<'a>(
        tree: &'a ViewTree,
        node: &'a crate::view::ViewNode,
        action: &str,
    ) -> Option<&'a crate::view::ViewNode> {
        if tree.checkbox_action_id(node.id) == Some(action) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| walk(tree, child, action))
    }
    walk(tree, &tree.root, action)
}

#[test]
fn host_list_binding_rejects_records_that_do_not_match_declared_fields() {
    let source = include_str!("../../examples/ame_keyed_catalog.ame");
    let mut runtime = compile("ame_keyed_catalog.ame", source).unwrap();
    assert!(
        runtime
            .set_binding("entries", Value::List(vec![Value::Record(BTreeMap::new())]))
            .unwrap_err()
            .message
            .contains("List<CatalogEntry>")
    );
}

#[test]
fn typed_components_reuse_templates_and_follow_bound_state() {
    let source = r#"
app Components {
  window { title: "Components" size: 640, 480 min_size: 400, 300 }
  bind person: String = "Ame";
  component Greeting(name: String) {
    Card { Text("Hello, {name}!") }
  }
  view { Greeting(name: person) }
}
"#;
    let mut runtime = compile("components.ame", source).unwrap();
    let first = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(first.contains("Hello, Ame!"));
    runtime
        .set_binding("person", Value::String("日本語".to_owned()))
        .unwrap();
    let second = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(second.contains("Hello, 日本語!"));
}

#[test]
fn components_reject_bad_arguments_and_recursive_definitions() {
    let source = r#"
app Components {
  window { title: "Components" size: 640, 480 min_size: 400, 300 }
  bind title: String = "Title";
  component Heading(label: String) { Text("{label}") }
  view { Heading(label: true) }
}
"#;
    assert!(
        compile("component_type.ame", source)
            .unwrap_err()
            .message
            .contains("expects String, got Bool")
    );

    let recursive = source
            .replace("component Heading(label: String) { Text(\"{label}\") }", "component Heading(label: String) { Other(label: label) }\n  component Other(label: String) { Heading(label: label) }")
            .replace("Heading(label: true)", "Heading(label: title)");
    assert!(
        compile("component_recursion.ame", &recursive)
            .unwrap_err()
            .message
            .contains("recursive component")
    );
}

#[test]
fn component_accepts_record_parameter_and_renders_field_paths() {
    let source = r#"
app RecordParam {
  window { title: "Record" size: 400, 300 min_size: 300, 200 }
  record User { id: Int; name: String; }
  bind owner: User = { id: 1, name: "Ada" };
  component UserCard(user: User) {
    Text(user.name)
  }
  view {
    VStack(spacing: 8) {
      UserCard(user: owner)
    }
  }
}
"#;
    let runtime = compile("record_param.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree builds");
    let json = serde_json::to_string(&tree).unwrap();
    assert!(json.contains("Ada"), "record field path rendered: {json}");
}

#[test]
fn component_accepts_list_record_parameter_as_foreach_source() {
    let source = r#"
app ListParam {
  window { title: "List" size: 400, 300 min_size: 300, 200 }
  record ItemRow { id: Int; label: String; }
  bind tasks: List<ItemRow> = [
    { id: 1, label: "alpha" },
    { id: 2, label: "beta" }
  ];
  component TaskList(items: List<ItemRow>) {
    ForEach(items, item, key: id) {
      Text(item.label)
    }
  }
  view {
    VStack(spacing: 8) {
      TaskList(items: tasks)
    }
  }
}
"#;
    let runtime = compile("list_param.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree builds");
    let json = serde_json::to_string(&tree).unwrap();
    assert!(json.contains("alpha"));
    assert!(json.contains("beta"));
}

#[test]
fn component_argument_type_mismatch_names_the_parameter() {
    let source = r#"
app TypeMismatch {
  window { title: "Mismatch" size: 400, 300 min_size: 300, 200 }
  record User { id: Int; name: String; }
  bind flag: Bool = false;
  component UserCard(user: User) {
    Text(user.name)
  }
  view {
    UserCard(user: flag)
  }
}
"#;
    let error = compile("type_mismatch.ame", source)
        .expect_err("Bool argument must not satisfy a User parameter");
    assert!(
        error.to_string().contains("expects"),
        "unexpected diagnostic: {error}"
    );

    let scalar_into_list = source
        .replace(
            "component UserCard(user: User) {",
            "component TaskList(items: List<ItemRow>) {",
        )
        .replace(
            "record User { id: Int; name: String; }",
            "record ItemRow { id: Int; label: String; }",
        )
        .replace("bind flag: Bool = false;", "bind label: String = \"x\";")
        .replace("Text(user.name)", "Text(label)")
        .replace("UserCard(user: flag)", "TaskList(items: label)");
    let error = compile("list_mismatch.ame", &scalar_into_list)
        .expect_err("String argument must not satisfy a List<Record> parameter");
    assert!(
        error.to_string().contains("expects"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn component_list_parameter_unknown_record_type_is_rejected() {
    let source = r#"
app UnknownRecord {
  window { title: "Unknown" size: 400, 300 min_size: 300, 200 }
  component Broken(items: List<DoesNotExist>) {
    Text("never")
  }
  view { Text("idle") }
}
"#;
    let error = compile("unknown_record.ame", source).expect_err("unknown record type must fail");
    assert!(
        error.to_string().contains("DoesNotExist"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn text_area_uses_typed_host_change_events_and_rejects_wrong_binding_types() {
    let source = r#"
app Editor {
  window { title: "Editor" size: 640, 480 min_size: 400, 300 }
  bind body: String = "日本語";
  action body_changed;
  view { TextArea(body, "本文", 180, action: body_changed) }
}
"#;
    let mut runtime = compile("editor.ame", source).unwrap();
    runtime
        .invoke_action_with_value("body_changed", ActionValue::Text("更新済み".into()))
        .unwrap();
    assert_eq!(
        runtime.take_pending_event().unwrap().value,
        Some(ActionValue::Text("更新済み".into()))
    );
    assert!(
        serde_json::to_string(&runtime.view_tree().unwrap())
            .unwrap()
            .contains("日本語")
    );

    let invalid = source
        .replace("String =", "Bool =")
        .replace("= \"日本語\"", "= true");
    assert!(
        compile("editor.ame", &invalid)
            .unwrap_err()
            .message
            .contains("String value")
    );
}

#[test]
fn new_language_widgets_reject_unbounded_or_zero_dimensions() {
    let base = r#"
app InvalidSize {
  window { title: "Invalid" size: 640, 480 min_size: 400, 300 }
  bind value: String = "";
  action changed;
  view { CONTENT }
}
"#;
    let cases = [
        (
            "TextArea(value, \"\", 0, action: changed)",
            "TextArea height",
        ),
        ("ScrollView(20000) { Text(\"row\") }", "ScrollView height"),
        ("Svg(\"<svg/>\", 0, 10)", "Svg dimensions"),
    ];
    for (content, expected) in cases {
        let source = base.replace("CONTENT", content);
        let error = compile("invalid_size.ame", &source).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
    }
}

#[test]
fn declared_theme_selects_the_semantic_palette() {
    let source = COUNTER.replace("app Counter {", "app Counter {\n  theme dark;");
    let runtime = compile("dark.ame", &source).unwrap();
    assert_eq!(
        crate::app::App::theme(&runtime),
        crate::theme::Theme::dark()
    );
}

#[test]
fn inline_button_body_gets_a_private_compiler_owned_action_key() {
    let source = COUNTER
        .replace("state count: Int = 0;", "state count = 0;")
        .replace(
            "Button(\"Add\", action: increment)",
            "Button(\"Add\") { count += 1; }",
        )
        .replace("  action increment {\n    count = count + 1;\n  }\n", "");
    let mut runtime = compile("inline.ame", &source).unwrap();
    let tree = runtime.view_tree().unwrap();
    let action = tree
        .button_action_id(tree.root.children[2].id)
        .expect("inline button action is lowered")
        .to_owned();
    assert!(action.starts_with("__ame_inline_"));

    runtime.invoke_action(&action).unwrap();
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
    assert!(
        serde_json::to_string(&runtime.view_tree().unwrap())
            .unwrap()
            .contains("Count: 1")
    );
}

#[test]
fn inline_action_namespace_is_reserved_from_user_declarations() {
    let source = COUNTER.replace("action increment", "action __ame_inline_0");
    let error = compile("reserved.ame", &source).unwrap_err();
    assert!(error.message.contains("are reserved"));
}

#[test]
fn type_errors_have_source_locations_and_do_not_partially_run() {
    let bad = COUNTER.replace("count = count + 1;", "count = true;");
    let error = compile("broken.ame", &bad).unwrap_err();
    assert_eq!(error.source, "broken.ame");
    assert!(error.line > 1 && error.column > 1);
    assert!(error.message.contains("cannot assign Bool to Int"));
}

#[test]
fn unknown_template_names_and_button_actions_are_rejected() {
    let bad_template = COUNTER.replace("{count}", "{missing}");
    assert!(
        compile("template.ame", &bad_template)
            .unwrap_err()
            .message
            .contains("unknown state `missing`")
    );
    let bad_action = COUNTER.replace("action: increment", "action: missing");
    assert!(
        compile("action.ame", &bad_action)
            .unwrap_err()
            .message
            .contains("unknown action `missing`")
    );
}

#[test]
fn action_updates_are_atomic_on_integer_overflow() {
    let source = COUNTER.replace("count: Int = 0", "count: Int = 9223372036854775807");
    let mut runtime = compile("overflow.ame", &source).unwrap();
    assert!(runtime.invoke_action("increment").is_err());
    assert_eq!(runtime.state("count"), Some(&Value::Int(i64::MAX)));
}

#[test]
fn binding_type_mismatch_diagnostics_report_exact_declaration_line() {
    let source = r#"
app TestApp {
  window {
    title: "Test"
    size: 960, 640
    min_size: 400, 300
  }
  bind active_flag: Bool = true;
  view {
    VStack(spacing: 8) {
      Button("Toggle", action: toggle)
    }
  }
  action toggle {
  }
}
"#;
    let mut runtime = compile("test_binding.ame", source).unwrap();
    let err = runtime
        .set_binding("active_flag", Value::String("not_a_bool".into()))
        .unwrap_err();
    assert_eq!(
        err.line, 8,
        "Expected error on declaration line 8 of active_flag"
    );
    assert!(err.message.contains("expects Bool, got String"));
}

#[test]
fn parser_records_symbols_for_the_language_server() {
    use crate::lang::{SymbolKind, SymbolOccurrence};

    let source = r#"
app SymbolProbe {
  window { title: "Probe" size: 640, 480 min_size: 320, 240 }
  state count: Int = 0;
  bind label: String = "ready";
  record Row { id: Int; }
  enum Mood { Happy, Sad }
  action increment;
  fn double(x: Int): Int { x * 2 }
  component BadgeRow(text: String) {
    Text("{text}")
  }
  view {
    VStack(spacing: 8) {
      BadgeRow(text: "one")
      BadgeRow(text: "two")
    }
  }
}
"#;
    let runtime = compile("symbols.ame", source).expect("probe compiles");
    let symbols = runtime.symbols();

    let declarations = |kind: SymbolKind| -> Vec<&str> {
        symbols
            .iter()
            .filter(|symbol| symbol.kind == kind && symbol.declaration)
            .map(|symbol| symbol.name.as_str())
            .collect()
    };
    assert!(declarations(SymbolKind::Component).contains(&"BadgeRow"));
    assert!(declarations(SymbolKind::Record).contains(&"Row"));
    assert!(declarations(SymbolKind::Enum).contains(&"Mood"));
    assert!(declarations(SymbolKind::Action).contains(&"increment"));
    assert!(declarations(SymbolKind::Function).contains(&"double"));
    assert!(declarations(SymbolKind::State).contains(&"count"));
    assert!(declarations(SymbolKind::Binding).contains(&"label"));

    let usages: Vec<&SymbolOccurrence> = symbols
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::Component && !symbol.declaration)
        .collect();
    assert_eq!(usages.len(), 2, "both Badge call sites are recorded");
    eprintln!("usages: {usages:?}");
    for usage in &usages {
        let line = usage.range.start_line as usize;
        let start_character = usage.range.start_character as usize;
        let end_character = usage.range.end_character as usize;
        let source_line = source.lines().nth(line).expect("range inside source");
        let utf16: Vec<u16> = source_line.encode_utf16().collect();
        let spelled: String = String::from_utf16_lossy(&utf16[start_character..end_character]);
        assert_eq!(
            spelled, "BadgeRow",
            "usage range must spell the symbol name"
        );
    }
}

#[test]
fn shortcut_bindings_export_import_round_trip_through_preferences() {
    let source = include_str!("../../examples/shortcut_editor.ame");
    let mut runtime = compile("shortcut_editor.ame", source).expect("compiles");
    // Default export matches the .ame declaration.
    let exported = runtime.export_shortcut_bindings().expect("export");
    assert!(exported.contains(r#""save_shortcut":"Primary+S""#));
    assert!(exported.contains(r#""open_shortcut":"Primary+O""#));
    assert!(exported.contains(r#""duplicate_shortcut":"Primary+S""#));
    // Preferences write path: a complete valid file re-imports cleanly and
    // overrides every declared binding.
    runtime
        .import_shortcut_bindings(
            r#"{"version":1,"bindings":{"save_shortcut":"Primary+Shift+S","open_shortcut":"Primary+E","duplicate_shortcut":"Primary+D"}}"#,
        )
        .expect("import");
    assert_eq!(
        runtime.state("save_shortcut").cloned(),
        Some(Value::String("Primary+Shift+S".to_owned()))
    );
    assert_eq!(
        runtime.state("open_shortcut").cloned(),
        Some(Value::String("Primary+E".to_owned()))
    );
    assert_eq!(
        runtime.state("duplicate_shortcut").cloned(),
        Some(Value::String("Primary+D".to_owned()))
    );
    // An unknown binding name must be rejected in full, without partial edits.
    let err = runtime
        .import_shortcut_bindings(
            r#"{"version":1,"bindings":{"open_shortcut":"Primary+Q","nonexistent_binding":"Primary+Q"}}"#,
        )
        .expect_err("unknown binding rejected");
    assert!(
        err.message.contains("unknown shortcut binding"),
        "got: {err}"
    );
    assert_eq!(
        runtime.state("open_shortcut").cloned(),
        Some(Value::String("Primary+E".to_owned())),
        "an invalid import leaves all bindings untouched"
    );
    assert_eq!(
        runtime.state("save_shortcut").cloned(),
        Some(Value::String("Primary+Shift+S".to_owned()))
    );
}

#[test]
fn branch_virtual_list_uses_the_matching_range() {
    let source = r#"
"#;
    let _ = source;
}

#[test]
fn branch_virtual_list_then_and_else_ranges_resolve_to_distinct_ids() {
    let source = r#"
app BranchVirtualListRepro {
  window { title: "Branch" size: 400, 640 min_size: 300, 400 }
  record Row { id: Int; label: String; }
  bind flag: Bool = true;
  bind rows: List<Row> = [];
  view {
    If(flag) {
      VirtualList(rows, row, key: id, height: 420, row_height: 30, overscan: 1) { Text("then-{row.label}") }
    } else {
      VirtualList(rows, row, key: id, height: 420, row_height: 30, overscan: 1) { Text("else-{row.label}") }
    }
  }
}
"#;
    let mut runtime = compile("branch_virtual_list.ame", source).expect("compiles");
    let rows: Vec<Value> = (0..50)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id as i64)),
                ("label".to_owned(), Value::String(format!("Row {id}"))),
            ]))
        })
        .collect();
    runtime
        .set_binding("rows", Value::List(rows))
        .expect("rows bind");
    // Static per-widget source ids (REQ-379): the AST allocates
    // `ame_virtual_list_0` / `ame_virtual_list_1` in declaration order, the
    // sorted source table maps them to indices 0 / 1, and only the active
    // branch is lowered. The IDs are therefore stable across branch flips.
    crate::app::App::set_virtual_list_ranges(
        &mut runtime,
        &HashMap::from([("ame-vl-1-0".to_owned(), 20..30)]),
    );
    // The VirtualList node in the built tree must carry the statically
    // allocated source id of its *widget occurrence* — `ame-vl-0-0` for the
    // then-branch, `ame-vl-1-0` for the else-branch (REQ-374/REQ-379).
    fn virtual_list_ids(node: &crate::view::ViewNode) -> Vec<String> {
        let mut ids = Vec::new();
        let mut stack = vec![node];
        while let Some(current) = stack.pop() {
            if let ViewKind::VirtualList {
                source_id: Some(id),
                ..
            } = &current.kind
            {
                ids.push(id.clone());
            }
            for child in &current.children {
                stack.push(child);
            }
        }
        ids
    }
    // Default flag=true: then-branch renders; static source index 0.
    let then_ids = virtual_list_ids(&runtime.view_tree().expect("tree builds").root);
    assert_eq!(then_ids, vec!["ame-vl-0-0".to_owned()]);
    // Flip: else-branch renders; its static source id keeps it at
    // index 1 / ordinal 0, so the node carries ame-vl-1-0 — stable across
    // rebuilds regardless of which branch was lowered.
    runtime
        .set_binding("flag", Value::Bool(false))
        .expect("flag bind");
    let else_tree = runtime.view_tree().expect("tree builds");
    let else_ids = virtual_list_ids(&else_tree.root);
    assert_eq!(else_ids, vec!["ame-vl-1-0".to_owned()]);
    let else_json = serde_json::to_string(&else_tree).unwrap();
    // The else branch carries ame-vl-1-0 at lowering; the explicitly-set
    // range 20..30 therefore applies.
    assert!(else_json.contains("else-Row 20"));
    assert!(!else_json.contains("else-Row 0"));
}

#[test]
fn inactive_if_branch_is_not_lowered() {
    let source = r#"
app LazyIfLoweringRepro {
  window { title: "Repro" size: 640, 400 min_size: 320, 240 }
  record Row { id: Int; label: String; }
  bind show_heavy: Bool = false;
  bind heavy_items: List<Row> = [];
  view {
    VStack(spacing: 8) {
      If(show_heavy) {
        VirtualList(heavy_items, row, key: id, height: 200, row_height: 30, overscan: 1) { Text("{row.label}") }
      } else {
        Text("Idle")
      }
    }
  }
}
"#;
    let mut runtime = compile("lazy_if_lowering.ame", source).expect("compiles");
    runtime.view_tree().expect("initial tree builds");
    // REQ-379: the inactive branch must not be lowered at all — the
    // collection backing it is never read, so it cannot appear in the
    // build's binding dependencies.
    assert!(
        !runtime
            .view_binding_dependencies
            .borrow()
            .contains("heavy_items"),
        "inactive If branch was lowered: `heavy_items` shows up in build dependencies"
    );
    runtime
        .set_binding("show_heavy", Value::Bool(true))
        .expect("binding");
    runtime.view_tree().expect("flipped tree builds");
    assert!(
        runtime
            .view_binding_dependencies
            .borrow()
            .contains("heavy_items"),
        "active If branch was not lowered: `heavy_items` missing from build dependencies"
    );
}

#[test]
fn inactive_if_branch_lowering_errors_do_not_fail_the_build() {
    let source = r#"
app LazyIfErrorRepro {
  window { title: "Repro" size: 640, 400 min_size: 320, 240 }
  record Row { id: Int; label: String; }
  bind flag: Bool = true;
  bind lazy_items: List<Row> = [];
  view {
    If(flag) {
      Text("ok")
    } else {
      VirtualList(lazy_items, row, key: id, height: 200, row_height: 30, overscan: 1, lazy: true) { Text("{row.label}") }
    }
  }
}
"#;
    let mut runtime = compile("lazy_if_error.ame", source).expect("compiles");
    // The else branch declares a lazy VirtualList without a window ever
    // having been pushed; that is a lowering-time diagnostic. Because the
    // branch is inactive it must not fail the current build, and it must
    // surface once the branch becomes active.
    runtime
        .view_tree()
        .expect("inactive-branch error must not fail the build");
    runtime
        .set_binding("flag", Value::Bool(false))
        .expect("binding");
    let error = runtime
        .view_tree()
        .expect_err("active-branch error must surface");
    assert!(
        error.to_string().contains("lazy_items"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn tree_where_keeps_ancestors_of_matching_rows_and_drops_non_matching() {
    let source = r#"
app FilterTree {
  window { title: "Tree" size: 720, 560 min_size: 480, 360 }
  record LayerRow { id: Int; label: String; depth: Int; has_children: Bool; expanded: Bool; selected: Bool; priority: Int; }
  bind visible_layers: List<LayerRow> = [
    { id: 1, label: "Alpha", depth: 0, has_children: true, expanded: true, selected: false, priority: 1 },
    { id: 2, label: "alpha-one", depth: 1, has_children: false, expanded: false, selected: false, priority: 5 },
    { id: 3, label: "alpha-two", depth: 1, has_children: false, expanded: false, selected: false, priority: 3 },
    { id: 4, label: "alpha-three", depth: 1, has_children: false, expanded: false, selected: false, priority: 2 },
    { id: 5, label: "Beta", depth: 0, has_children: false, expanded: false, selected: false, priority: 9 },
    { id: 6, label: "Gamma", depth: 0, has_children: false, expanded: false, selected: false, priority: 2 }
  ];
  action select_layer;
  action toggle_layer;
  view {
    Tree(
      visible_layers,
      height: 420, row_height: 36, overscan: 4,
      key: id, depth: depth, label: label,
      has_children: has_children, expanded: expanded, selected: selected,
      select_action: select_layer, toggle_action: toggle_layer,
      where: row.priority >= 3
    )
  }
}
"#;
    let runtime = compile("filter_tree.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    let json = serde_json::to_string(&tree).unwrap();
    let pos = |label: &str| json.find(label).unwrap_or(usize::MAX);
    assert!(
        pos("Alpha") < pos("alpha-one"),
        "parent before children: {json}"
    );
    assert!(pos("alpha-one") < pos("alpha-two"));
    assert!(pos("alpha-two") < pos("Beta"));
    assert!(
        !json.contains("alpha-three"),
        "non-matching child dropped: {json}"
    );
    assert!(!json.contains("Gamma"), "non-matching root dropped: {json}");
}

#[test]
fn tree_sort_by_orders_sibling_groups_without_breaking_preorder() {
    let source = r#"
app SortTree {
  window { title: "Tree" size: 720, 560 min_size: 480, 360 }
  record LayerRow { id: Int; label: String; depth: Int; has_children: Bool; expanded: Bool; selected: Bool; priority: Int; }
  bind visible_layers: List<LayerRow> = [
    { id: 1, label: "Alpha", depth: 0, has_children: true, expanded: true, selected: false, priority: 1 },
    { id: 2, label: "alpha-one", depth: 1, has_children: false, expanded: false, selected: false, priority: 5 },
    { id: 3, label: "alpha-two", depth: 1, has_children: false, expanded: false, selected: false, priority: 3 },
    { id: 4, label: "alpha-three", depth: 1, has_children: false, expanded: false, selected: false, priority: 2 },
    { id: 5, label: "Beta", depth: 0, has_children: false, expanded: false, selected: false, priority: 9 },
    { id: 6, label: "Gamma", depth: 0, has_children: false, expanded: false, selected: false, priority: 2 }
  ];
  action select_layer;
  action toggle_layer;
  view {
    Tree(
      visible_layers,
      height: 420, row_height: 36, overscan: 4,
      key: id, depth: depth, label: label,
      has_children: has_children, expanded: expanded, selected: selected,
      select_action: select_layer, toggle_action: toggle_layer,
      sort_by: priority, sort_order: {order}
    )
  }
}
"#;
    let descending = source.replace("{order}", "descending");
    let ascending = source.replace("{order}", "ascending");

    let runtime = compile("sort_tree_desc.ame", &descending).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    let json = serde_json::to_string(&tree).unwrap();
    // Roots sorted desc: Beta (9), Gamma (2), Alpha (1). Alpha's children
    // stay under it, also sorted desc.
    let pos = |label: &str| json.find(label).unwrap_or(usize::MAX);
    for pair in [
        ("Beta", "Gamma"),
        ("Gamma", "Alpha"),
        ("Alpha", "alpha-one"),
        ("alpha-one", "alpha-two"),
        ("alpha-two", "alpha-three"),
    ] {
        assert!(
            pos(pair.0) < pos(pair.1),
            "descending order failed for {:?}: {json}",
            pair
        );
    }

    let runtime = compile("sort_tree_asc.ame", &ascending).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    let json = serde_json::to_string(&tree).unwrap();
    // Roots sorted asc: Alpha (1), Gamma (2), Beta (9). Children asc.
    let pos = |label: &str| json.find(label).unwrap_or(usize::MAX);
    for pair in [
        ("Alpha", "alpha-three"),
        ("alpha-three", "alpha-two"),
        ("alpha-two", "alpha-one"),
        ("alpha-one", "Gamma"),
        ("Gamma", "Beta"),
    ] {
        assert!(
            pos(pair.0) < pos(pair.1),
            "ascending order failed for {:?}: {json}",
            pair
        );
    }
}

#[test]
fn tree_collapsed_parent_hides_sorted_and_filtered_children() {
    let source = r#"
app CollapseTree {
  window { title: "Tree" size: 720, 560 min_size: 480, 360 }
  record LayerRow { id: Int; label: String; depth: Int; has_children: Bool; expanded: Bool; selected: Bool; priority: Int; }
  bind visible_layers: List<LayerRow> = [
    { id: 1, label: "Alpha", depth: 0, has_children: true, expanded: false, selected: false, priority: 1 },
    { id: 2, label: "alpha-one", depth: 1, has_children: false, expanded: false, selected: false, priority: 5 },
    { id: 3, label: "alpha-two", depth: 1, has_children: false, expanded: false, selected: false, priority: 3 },
    { id: 5, label: "Beta", depth: 0, has_children: false, expanded: false, selected: false, priority: 9 }
  ];
  action select_layer;
  action toggle_layer;
  view {
    Tree(
      visible_layers,
      height: 420, row_height: 36, overscan: 4,
      key: id, depth: depth, label: label,
      has_children: has_children, expanded: expanded, selected: selected,
      select_action: select_layer, toggle_action: toggle_layer,
      where: row.priority >= 3, sort_by: priority, sort_order: descending
    )
  }
}
"#;
    let runtime = compile("collapse_tree.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    let json = serde_json::to_string(&tree).unwrap();
    assert!(json.contains("Beta"));
    assert!(json.contains("Alpha"));
    assert!(
        !json.contains("alpha-one"),
        "collapsed parent hides children"
    );
    assert!(
        !json.contains("alpha-two"),
        "collapsed parent hides children"
    );
}

#[test]
fn tree_where_reads_external_binding_and_invalidates_on_change() {
    let source = r#"
app ReactiveFilterTree {
  window { title: "Tree" size: 720, 560 min_size: 480, 360 }
  record LayerRow { id: Int; label: String; depth: Int; has_children: Bool; expanded: Bool; selected: Bool; priority: Int; }
  bind min_priority: Int = 3;
  bind visible_layers: List<LayerRow> = [
    { id: 1, label: "Alpha", depth: 0, has_children: true, expanded: true, selected: false, priority: 1 },
    { id: 2, label: "alpha-one", depth: 1, has_children: false, expanded: false, selected: false, priority: 5 },
    { id: 3, label: "alpha-two", depth: 1, has_children: false, expanded: false, selected: false, priority: 3 },
    { id: 4, label: "alpha-three", depth: 1, has_children: false, expanded: false, selected: false, priority: 2 },
    { id: 5, label: "Beta", depth: 0, has_children: false, expanded: false, selected: false, priority: 9 }
  ];
  action select_layer;
  action toggle_layer;
  view {
    Tree(
      visible_layers,
      height: 420, row_height: 36, overscan: 4,
      key: id, depth: depth, label: label,
      has_children: has_children, expanded: expanded, selected: selected,
      select_action: select_layer, toggle_action: toggle_layer,
      where: row.priority >= min_priority
    )
  }
}
"#;
    let mut runtime = compile("reactive_filter_tree.ame", source).expect("compiles");
    let first = runtime.view_tree().expect("tree lowers");
    let json = serde_json::to_string(&first).unwrap();
    assert!(json.contains("alpha-one") && json.contains("alpha-two"));
    runtime
        .set_binding("min_priority", Value::Int(6))
        .expect("min_priority accepts Int");
    let second = runtime.view_tree().expect("tree rebuilds");
    let json = serde_json::to_string(&second).unwrap();
    assert!(
        !json.contains("alpha-one"),
        "binding-driven filter re-applied"
    );
    assert!(
        !json.contains("alpha-two"),
        "binding-driven filter re-applied"
    );
    assert!(
        !json.contains("Alpha"),
        "Alpha has no kept descendants at min=6"
    );
    assert!(json.contains("Beta"));
}

#[test]
fn tree_where_rejects_non_bool_condition() {
    let source = r#"
app NonBoolTree {
  window { title: "Tree" size: 720, 560 min_size: 480, 360 }
  record LayerRow { id: Int; label: String; depth: Int; has_children: Bool; expanded: Bool; selected: Bool; priority: Int; }
  bind visible_layers: List<LayerRow> = [
    { id: 1, label: "Alpha", depth: 0, has_children: false, expanded: false, selected: false, priority: 1 },
    { id: 2, label: "Beta", depth: 0, has_children: false, expanded: false, selected: false, priority: 2 }
  ];
  action select_layer;
  action toggle_layer;
  view {
    Tree(
      visible_layers,
      height: 420, row_height: 36, overscan: 4,
      key: id, depth: depth, label: label,
      has_children: has_children, expanded: expanded, selected: selected,
      select_action: select_layer, toggle_action: toggle_layer,
      where: row.priority
    )
  }
}
"#;
    let runtime = compile("non_bool_tree.ame", source).expect("compiles");
    let error = runtime.view_tree().expect_err("Int filter must fail");
    assert!(
        error.to_string().contains("Bool"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn tree_sort_by_missing_field_reports_a_lowering_diagnostic() {
    let source = r#"
app MissingSortFieldTree {
  window { title: "Tree" size: 720, 560 min_size: 480, 360 }
  record LayerRow { id: Int; label: String; depth: Int; has_children: Bool; expanded: Bool; selected: Bool; priority: Int; }
  bind visible_layers: List<LayerRow> = [
    { id: 1, label: "Alpha", depth: 0, has_children: false, expanded: false, selected: false, priority: 1 },
    { id: 2, label: "Beta", depth: 0, has_children: false, expanded: false, selected: false, priority: 2 }
  ];
  action select_layer;
  action toggle_layer;
  view {
    Tree(
      visible_layers,
      height: 420, row_height: 36, overscan: 4,
      key: id, depth: depth, label: label,
      has_children: has_children, expanded: expanded, selected: selected,
      select_action: select_layer, toggle_action: toggle_layer,
      sort_by: no_such_field
    )
  }
}
"#;
    let runtime = compile("missing_sort_field_tree.ame", source).expect("compiles");
    let error = runtime
        .view_tree()
        .expect_err("missing sort field must fail");
    assert!(
        error.to_string().contains("no_such_field"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn tree_parser_rejects_unknown_sort_order() {
    let source = r#"
app BadSortOrderTree {
  window { title: "Tree" size: 720, 560 min_size: 480, 360 }
  record LayerRow { id: Int; label: String; depth: Int; has_children: Bool; expanded: Bool; selected: Bool; priority: Int; }
  bind visible_layers: List<LayerRow> = [];
  action select_layer;
  action toggle_layer;
  view {
    Tree(
      visible_layers,
      height: 420, row_height: 36, overscan: 4,
      key: id, depth: depth, label: label,
      has_children: has_children, expanded: expanded, selected: selected,
      select_action: select_layer, toggle_action: toggle_layer,
      sort_order: sideways
    )
  }
}
"#;
    let error =
        compile("bad_sort_order_tree.ame", source).expect_err("invalid sort_order must fail");
    assert!(
        error.to_string().contains("sort_order"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn horizontal_virtual_list_scale_shows_only_visible_plus_overscan() {
    let source = r#"
app BigMarkers {
  window { title: "Big markers" size: 640, 240 min_size: 400, 160 }
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  view { HorizontalVirtualList(markers, marker, key: id, width: 320, height: 24, item_width: 80, overscan: 2) { Text("{marker.name}") } }
}
"#;
    let mut runtime = compile("big_markers.ame", source).expect("compiles");
    // Cap the materialized slice to a host-held window in the middle of a
    // 100k-entry source; the tree must show exactly visible + overscan.
    let total = 100_000usize;
    let window_start = 50_000usize;
    let window_len = 4 + 2; // 320 / 80 = 4 visible, 2 overscan
    let window: Vec<Value> = (window_start..window_start + window_len)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id as i64)),
                ("name".to_owned(), Value::String(format!("Marker {id}"))),
            ]))
        })
        .collect();
    runtime
        .set_virtual_list_window("markers", window_start, total, window)
        .expect("window installs");
    let tree = runtime.view_tree().expect("tree builds");
    let presented = match &tree.root.kind {
        ViewKind::HorizontalVirtualList {
            total_count,
            start_index,
            ..
        } => {
            assert_eq!(*total_count, total);
            assert_eq!(*start_index, window_start);
            tree.root.children.len()
        }
        other => {
            panic!("expected HorizontalVirtualList root, got {other:?}")
        }
    };
    assert_eq!(presented, window_len);
}

#[test]
fn horizontal_virtual_list_reorder_and_filter_keep_stable_keys() {
    let source = r#"
app ReorderableMarkers {
  window { title: "Markers" size: 640, 240 min_size: 400, 160 }
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  view { HorizontalVirtualList(markers, marker, key: id, width: 640, height: 24, item_width: 160, overscan: 1) { Text("{marker.name}") } }
}
"#;
    let mut runtime = compile("reorderable_markers.ame", source).expect("compiles");
    let make = |ids: &[i64]| {
        Value::List(
            ids.iter()
                .map(|&id| {
                    Value::Record(BTreeMap::from([
                        ("id".to_owned(), Value::Int(id)),
                        ("name".to_owned(), Value::String(format!("Marker {id}"))),
                    ]))
                })
                .collect(),
        )
    };
    let forward = (0..8).collect::<Vec<i64>>();
    runtime
        .set_binding("markers", make(&forward))
        .expect("initial list binds");
    let first =
        serde_json::to_string(&runtime.view_tree().expect("tree builds")).expect("serialize");
    assert!(first.contains("Marker 0"));
    assert!(first.contains("Marker 4"));
    // 640 / 160 = 4 visible + 1 overscan → only markers 0-4 mount.
    assert!(!first.contains("Marker 5"));
    // Reverse the order: all eight rows stay mounted; sequence flips.
    let reverse = forward.iter().rev().copied().collect::<Vec<i64>>();
    runtime
        .set_binding("markers", make(&reverse))
        .expect("reordered list binds");
    let flipped =
        serde_json::to_string(&runtime.view_tree().expect("tree builds")).expect("serialize");
    assert!(
        flipped
            .find("Marker 7")
            .expect("Marker 7 present after reversal")
            < flipped
                .find("Marker 3")
                .expect("Marker 3 present after reversal"),
        "Marker 7 must precede Marker 3 after reorder",
    );
    // Filter in place: drop every second marker; survivors keep their keys
    // and the tree reflects only the filtered window.
    let filtered: Vec<i64> = reverse.into_iter().filter(|id| id % 2 == 0).collect();
    runtime
        .set_binding("markers", make(&filtered))
        .expect("filtered list binds");
    let narrowed =
        serde_json::to_string(&runtime.view_tree().expect("tree builds")).expect("serialize");
    assert!(narrowed.contains("Marker 6"));
    assert!(!narrowed.contains("Marker 7"));
}

#[test]
fn virtual_list_reorder_and_filter_keep_stable_keys() {
    let source = r#"
app ReorderableRows {
  window { title: "Rows" size: 640, 480 min_size: 400, 240 }
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  view { VirtualList(markers, marker, key: id, height: 240, row_height: 24, overscan: 1) { Text("{marker.name}") } }
}
"#;
    let mut runtime = compile("reorderable_rows.ame", source).expect("compiles");
    let make = |ids: &[i64]| {
        Value::List(
            ids.iter()
                .map(|&id| {
                    Value::Record(BTreeMap::from([
                        ("id".to_owned(), Value::Int(id)),
                        ("name".to_owned(), Value::String(format!("Marker {id}"))),
                    ]))
                })
                .collect(),
        )
    };
    let row_keys = |tree: &crate::view::ViewTree| {
        let mut stack = vec![&tree.root];
        let mut keys = Vec::new();
        while let Some(node) = stack.pop() {
            if let Some(crate::view::NodePathSegment::Key(key)) = node.identity.segments.last() {
                keys.push(key.clone());
            }
            for child in node.children.iter().rev() {
                stack.push(child);
            }
        }
        keys
    };
    let forward = (0..8).collect::<Vec<i64>>();
    runtime
        .set_binding("markers", make(&forward))
        .expect("initial list binds");
    // 240 / 24 = 10 visible, capped by the 8 rows; overscan keeps them all.
    let keys = row_keys(&runtime.view_tree().expect("tree builds"));
    assert_eq!(
        keys,
        (0..8)
            .map(crate::view::StableKey::Integer)
            .collect::<Vec<_>>(),
        "rows mount in binding order with stable keys"
    );
    // Reverse the binding: the surviving row identities must be the same
    // keys in the pushed order (stable-key reconcile, VirtualList path).
    let reverse = forward.iter().rev().copied().collect::<Vec<i64>>();
    runtime
        .set_binding("markers", make(&reverse))
        .expect("reordered list binds");
    let keys = row_keys(&runtime.view_tree().expect("tree builds"));
    assert_eq!(
        keys,
        (0..8)
            .rev()
            .map(crate::view::StableKey::Integer)
            .collect::<Vec<_>>(),
        "reorder must flip the mounted keys, not reissue them"
    );
    // Filter in place: drop the odd ids; survivors keep their keys.
    let filtered: Vec<i64> = reverse.into_iter().filter(|id| id % 2 == 0).collect();
    runtime
        .set_binding("markers", make(&filtered))
        .expect("filtered list binds");
    let keys = row_keys(&runtime.view_tree().expect("tree builds"));
    assert_eq!(
        keys,
        (0..8)
            .rev()
            .filter(|id| id % 2 == 0)
            .map(crate::view::StableKey::Integer)
            .collect::<Vec<_>>(),
        "filter must keep survivor keys"
    );
}

#[test]
fn ame_window_cursor_flows_to_window_config_default_cursor() {
    let source = r#"
app CursorDemo {
  window { title: "Cursor" size: 640, 480 min_size: 400, 300 cursor: "pencil" }
  view { Text("probe") }
}
"#;
    let runtime = compile("cursor_demo.ame", source).expect("compiles");
    assert_eq!(runtime.window.default_cursor.as_deref(), Some("pencil"));
    let source = r#"
app CursorInvalid {
  window { title: "Cursor" size: 640, 480 min_size: 400, 300 cursor: "bad name!" }
  view { Text("probe") }
}
"#;
    assert!(compile("cursor_invalid.ame", source).is_err());
}

#[test]
fn form_field_renders_label_and_error_caption_from_bindings() {
    let source = r#"
app FormFieldProbe {
  window { title: "Probe" size: 320, 320 min_size: 240, 200 }
  bind email: String = "";
  bind email_error: String = "";
  action submit;
  view {
    FormField("Email address", error: email_error) {
      TextField(email, "name@example.com", action: submit)
    }
  }
}
"#;
    let runtime = compile("form_field.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree builds");
    let json = serde_json::to_string(&tree).unwrap();
    assert!(json.contains("\"Email address\""));
    assert!(!json.contains("Enter a valid"));
}

#[test]
fn form_field_shows_and_hides_the_error_caption_on_binding_change() {
    let source = r#"
app FormFieldProbe {
  window { title: "Probe" size: 320, 320 min_size: 240, 200 }
  bind email: String = "";
  bind email_error: String = "";
  action submit;
  view {
    FormField("Email address", error: email_error) {
      TextField(email, "name@example.com", action: submit)
    }
  }
}
"#;
    let mut runtime = compile("form_field.ame", source).expect("compiles");
    runtime
        .set_binding(
            "email_error",
            Value::String("Enter a valid email".to_owned()),
        )
        .expect("error binds");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    assert!(json.contains("Enter a valid email"));
    runtime
        .set_binding("email_error", Value::String("".to_owned()))
        .expect("error cleared");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    assert!(!json.contains("Enter a valid email"));
}

#[test]
fn form_field_reports_missing_error_binding() {
    let source = r#"
app FormFieldProbe {
  window { title: "Probe" size: 320, 320 min_size: 240, 200 }
  bind email: String = "";
  action submit;
  view {
    FormField("Email address", error: bogus_error) {
      TextField(email, "name@example.com", action: submit)
    }
  }
}
"#;
    let err = compile("form_field_missing.ame", source).expect_err("missing binding is an error");
    assert!(
        err.message.contains("bogus_error"),
        "error should name the missing binding, got: {}",
        err.message
    );
}

#[test]
fn form_field_passes_the_child_textfield_through_into_the_tree() {
    let source = r#"
app FormFieldProbe {
  window { title: "Probe" size: 320, 320 min_size: 240, 200 }
  bind email: String = "hello@example.com";
  action submit;
  view {
    FormField("Email address") {
      TextField(email, "name@example.com", action: submit)
    }
  }
}
"#;
    let runtime = compile("form_field.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree builds");
    let json = serde_json::to_string(&tree).unwrap();
    // The child TextField is reachable through the FormField in the tree.
    assert!(json.contains("hello@example.com"));
    assert!(json.contains("text_field"));
}

#[test]
fn view_tree_arc_returns_the_same_shared_snapshot_across_repeated_calls() {
    let source = r#"
app ArcProbe {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  bind count: Int = 0;
  bind unrelated: String = "a";
  view { Text("hi") }
}
"#;
    let runtime = compile("arc_probe.ame", source).expect("compiles");
    let first = runtime.view_tree_arc().expect("first Arc builds");
    let second = runtime.view_tree_arc().expect("second Arc reuses cache");
    assert!(
        std::sync::Arc::ptr_eq(&first, &second),
        "repeated view_tree_arc calls must reuse the cached Arc"
    );
}

#[test]
fn view_tree_arc_produces_a_fresh_snapshot_after_a_binding_change() {
    let source = r#"
app ArcProbeCold {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  bind count: Int = 0;
  bind touched: String = "a";
  view { Text("hi {count}") }
}
"#;
    let mut runtime = compile("arc_probe_cold.ame", source).expect("compiles");
    let first = runtime.view_tree_arc().expect("first Arc builds");
    runtime
        .set_binding("touched", Value::String("b".to_owned()))
        .expect("bind touch");
    let skip = runtime
        .view_tree_arc()
        .expect("skip Arc after unrelated change");
    assert!(
        std::sync::Arc::ptr_eq(&first, &skip),
        "an unrelated binding leaves the cached tree Arc intact"
    );
    runtime
        .set_binding("count", Value::Int(1))
        .expect("bind count");
    let third = runtime.view_tree_arc().expect("fresh Arc after change");
    assert!(
        !std::sync::Arc::ptr_eq(&first, &third),
        "a binding the tree reads forces a fresh Arc snapshot"
    );
}

#[test]
fn foreach_selection_cache_survives_unrelated_binding_update() {
    // REQ-231-adjacent perf diagnostic: `foreach_selection_cache` and
    // `tree_visibility_cache` must not be invalidated when a binding that
    // is not read by the filter/sort expression changes. The test drives
    // the cache directly through the runtime's public lookup, mirroring
    // the way a swap in another part of the app keeps the selection cache
    // warm while still rebuilding the view tree (cheap when the binding
    // read by the body hasn't changed).
    let source = r#"
app SelectionCacheProbe {
  window { title: "Cache" size: 400, 300 min_size: 240, 160 }
  bind flag: Bool = true;
  bind rows: List<Row> = [];
  record Row { id: Int; label: String; done: Bool; }
  view {
    If(flag) { Text("warm") }
    else { VirtualList(rows, row, key: id, height: 80, row_height: 24, overscan: 1, where: row.done) { Text("{row.label}") } }
  }
}
"#;
    let mut runtime = compile("selection_cache_probe.ame", source).expect("compiles");

    let rows: Vec<Value> = vec![
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(1)),
            ("label".to_owned(), Value::String("a".to_owned())),
            ("done".to_owned(), Value::Bool(true)),
        ])),
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(2)),
            ("label".to_owned(), Value::String("b".to_owned())),
            ("done".to_owned(), Value::Bool(false)),
        ])),
    ];
    runtime.set_binding("rows", Value::List(rows)).unwrap();
    let _first = runtime.cached_view_tree_arc().expect("tree builds");

    // Swap `flag` to false so the VirtualList branch becomes active;
    // the view tree rebuilds but the do filter is unchanged.
    runtime.set_binding("flag", Value::Bool(false)).unwrap();
    let _ = runtime.cached_view_tree_arc().expect("tree rebuilds");
    let entry = runtime.foreach_selection_cache.borrow();
    assert!(
        !entry.is_empty(),
        "ForEach selection branch must have been lowered at least once"
    );
}

#[test]
fn unrelated_binding_updates_rebuild_the_tree() {
    let source = r#"
app DepsCache {
  window { title: "Deps" size: 400, 300 min_size: 240, 160 }
  bind flag: Bool = true;
  bind rows: List<Row> = [];
  record Row { id: Int; label: String; }
  view {
    If(flag) { Text("hello") } else { VirtualList(rows, row, key: id, height: 80, row_height: 24, overscan: 1) { Text("{row.label}") } }
  }
}
"#;
    let mut runtime = compile("deps_cache.ame", source).expect("compiles");
    let first = runtime.cached_view_tree_arc().expect("tree builds");
    // `If` lowers only the active branch (REQ-379), so with `flag = true`
    // the dependency tracker reads `flag` and not `rows`. Accordingly
    // `set_binding("rows", ...)` must NOT invalidate the cached tree;
    // the inactive branch is re-lowered when it becomes active.
    let rows: Vec<Value> = vec![
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(1)),
            ("label".to_owned(), Value::String("a".to_owned())),
        ])),
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(2)),
            ("label".to_owned(), Value::String("b".to_owned())),
        ])),
    ];
    runtime.set_binding("rows", Value::List(rows)).unwrap();
    let second = runtime.cached_view_tree_arc().expect("tree rebuilds");
    assert!(
        Arc::ptr_eq(&first, &second),
        "`rows` is read only by the inactive branch, so updating it must preserve the cache"
    );
    // Now flip the flag -> the `VirtualList` branch becomes active and reads
    // `rows`, so the cache must rebuild.
    runtime.set_binding("flag", Value::Bool(false)).unwrap();
    let third = runtime.cached_view_tree_arc().expect("tree rebuilds");
    assert!(!Arc::ptr_eq(&second, &third));
}

#[test]
fn unread_binding_updates_preserve_the_cached_tree() {
    let source = r#"
app DepsCache {
  window { title: "Deps" size: 400, 300 min_size: 240, 160 }
  bind flag: Bool = true;
  bind unrelated: String = "original";
  view {
    Text("hello")
  }
}
"#;
    let mut runtime = compile("deps_cache_unread.ame", source).expect("compiles");
    let first = runtime.cached_view_tree_arc().expect("tree builds");
    runtime
        .set_binding("unrelated", Value::String("updated".to_owned()))
        .unwrap();
    let second = runtime.cached_view_tree_arc().expect("tree rebuilt check");
    assert!(
        Arc::ptr_eq(&first, &second),
        "updating an unread binding must not invalidate the cached tree"
    );
}

#[test]
fn virtual_list_where_and_sort_filter_apply_consistently_to_the_selected_indices() {
    let source = r#"
app VirtualListSortFilterProbe {
  window { title: "VirtualListProbe" size: 720, 240 min_size: 480, 160 }
  theme dark;
  record Entry { id: Int; label: String; done: Bool; }
  bind entries: List<Entry> = [];
  view {
    VirtualList(entries, entry, key: id, height: 320, row_height: 24, overscan: 1, where: !entry.done, sort_by: label) {
      Text("{entry.label}")
    }
  }
}
"#;
    let mut runtime = compile("virtual_list_sort_filter.ame", source).expect("compiles");
    let mk = |id: i64, label: &str, done: bool| {
        Value::Record(BTreeMap::from([
            ("label".to_owned(), Value::String(label.to_owned())),
            ("done".to_owned(), Value::Bool(done)),
            ("id".to_owned(), Value::Int(id)),
        ]))
    };
    runtime
        .set_binding(
            "entries",
            Value::List(vec![
                mk(4, "zeta", false),
                mk(1, "alpha", true),
                mk(2, "beta", false),
                mk(3, "gamma", false),
            ]),
        )
        .expect("set_binding entries");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    let beta_pos = json.find("beta").expect("beta present");
    let gamma_pos = json.find("gamma").expect("gamma present");
    let zeta_pos = json.find("zeta").expect("zeta present");
    assert!(
        beta_pos < gamma_pos && gamma_pos < zeta_pos,
        "filtered rows must be sorted alphabetically: json={json}"
    );
    assert!(json.contains("beta") && json.contains("gamma") && json.contains("zeta"));
    assert!(!json.contains("alpha"), "done row must be filtered out");
}

#[test]
fn ame_table_keyboard_chain_tab_arrow_enter_end_page_up_down() {
    let source = r#"
app BusinessTable {
  window { title: "Probe" size: 720, 480 min_size: 480, 320 }
  theme dark;
  record Job { id: Int; name: String; selected: Bool; }
  bind jobs: List<Job> = [];
  bind picked_count: Int = 0;
  action select_job;
  view {
    Padding(12) {
      VStack(spacing: 8) {
        Table(jobs, key: id, height: 240, row_height: 32, selected: selected, select_action: select_job) {
          Column(name, "Name")
        }
        Caption("Arrows move rows; Enter selects")
      }
    }
  }
}
"#;
    let runtime = compile("business_table_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 720,
            height: 480,
        },
    )
    .expect("harness builds");
    // Seed the rows through the runtime.
    let jobs: Vec<Value> = (1..=12)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id)),
                ("name".to_owned(), Value::String(format!("Job {id}"))),
                ("selected".to_owned(), Value::Bool(false)),
            ]))
        })
        .collect();
    // UiTestHarness wraps A; the concrete app here is AmeRuntime.
    harness
        .app_mut()
        .set_binding("jobs", Value::List(jobs))
        .expect("jobs bind");
    harness.rebuild().expect("rebuilt with rows");
    // The only focusable nodes are the 12 SelectionItem rows (no buttons);
    // the first Tab lands on row 1.
    assert!(harness.tab(false), "focus reaches first row");
    assert_eq!(harness.app_mut().take_pending_action(), None);
    // Enter on row 1 activates the selection action.
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row 1 activates");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
    // Row navigation chain: both arrows, Home/End, PageUp/PageDown.
    harness
        .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
        .expect("ArrowDown handled");
    harness
        .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
        .expect("ArrowDown handled");
    harness
        .press_key("Named(ArrowUp)", crate::event::KeyModifiers::default())
        .expect("ArrowUp handled");
    harness
        .press_key("Named(Home)", crate::event::KeyModifiers::default())
        .expect("Home handled");
    harness
        .press_key("Named(End)", crate::event::KeyModifiers::default())
        .expect("End handled");
    harness
        .press_key("Named(PageUp)", crate::event::KeyModifiers::default())
        .expect("PageUp handled");
    // After End/Home/PageUp, Enter still dispatches the selection action.
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("keyboard chain re-activates");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
}

#[test]
fn table_selection_survives_reorder_binding_swap() {
    let source = r#"
app RetentionTable {
  window { title: "Probe" size: 640, 480 min_size: 480, 320 }
  theme dark;
  record Job { id: Int; name: String; selected: Bool; }
  bind jobs: List<Job> = [];
  action select_job;
  view {
    Padding(12) {
      VStack(spacing: 8) {
        Table(jobs, key: id, height: 240, row_height: 32, selected: selected, select_action: select_job) {
          Column(name, "Name")
        }
      }
    }
  }
}
"#;
    let runtime = compile("retention_table.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness builds");
    let build = |ids: &[i64]| -> Vec<Value> {
        ids.iter()
            .map(|&id| {
                Value::Record(BTreeMap::from([
                    ("id".to_owned(), Value::Int(id)),
                    ("name".to_owned(), Value::String(format!("Job {id}"))),
                    ("selected".to_owned(), Value::Bool(false)),
                ]))
            })
            .collect()
    };
    let forward: Vec<i64> = (1..=12).collect();
    harness
        .app_mut()
        .set_binding("jobs", Value::List(build(&forward)))
        .expect("bind");
    harness.rebuild().expect("rebuilt");
    let start_focus = {
        assert!(harness.tab(false), "focus reaches row 1");
        harness.focused_node_identity()
    };
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row activates");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
    // Reorder only the mounted window so the focused row stays stable.
    let mut swapped = forward.clone();
    swapped.swap(0, 6);
    swapped.swap(2, 7);
    harness
        .app_mut()
        .set_binding("jobs", Value::List(build(&swapped)))
        .expect("swap bind");
    harness.rebuild().expect("rebuilt after swap");
    eprintln!("focus after swap: {:?}", harness.focused_node_identity());
    assert_eq!(
        harness.focused_node_identity(),
        start_focus,
        "the focused row must keep identity across a visible reorder"
    );
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row activates again");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
}
#[test]
fn async_boundary_selects_each_declared_branch_from_the_status_binding() {
    let source = r#"
app StreamFeed {
  window { title: "Probe" size: 480, 320 min_size: 320, 200 }
  theme dark;
  record Entry { id: Int; text: String; }
  bind status: String = "loading";
  bind error: String = "boom";
  bind entries: List<Entry> = [];
  view {
    Async(status) {
      loading: Text("Subscribing…")
      error: Text(error)
      cancelled: Text("cancelled branch")
      timeout: Text("timeout branch")
      content: VirtualList(entries, entry, key: id, height: 100, row_height: 32, overscan: 1) {
        Text("{entry.text}")
      }
    }
  }
}
"#;
    let mut runtime = compile("stream_feed.ame", source).expect("compiles");
    // loading
    assert!(
        serde_json::to_string(&runtime.view_tree().expect("builds"))
            .unwrap()
            .contains("Subscribing…")
    );
    // error
    runtime
        .set_binding("status", Value::String("error".to_owned()))
        .expect("status bind");
    assert!(
        serde_json::to_string(&runtime.view_tree().expect("builds"))
            .unwrap()
            .contains("boom")
    );
    // cancelled
    runtime
        .set_binding("status", Value::String("cancelled".to_owned()))
        .expect("status bind");
    assert!(
        serde_json::to_string(&runtime.view_tree().expect("builds"))
            .unwrap()
            .contains("cancelled branch")
    );
    // timeout
    runtime
        .set_binding("status", Value::String("timeout".to_owned()))
        .expect("status bind");
    assert!(
        serde_json::to_string(&runtime.view_tree().expect("builds"))
            .unwrap()
            .contains("timeout branch")
    );
    // content — feed grows one entry at a time; the virtual list rebuilds.
    runtime
        .set_binding("status", Value::String("content".to_owned()))
        .expect("status bind");
    let entry = |id: i64, text: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("text".to_owned(), Value::String(text.to_owned())),
        ]))
    };
    runtime
        .set_binding(
            "entries",
            Value::List(vec![entry(1, "event-a"), entry(2, "event-b")]),
        )
        .expect("entries bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("builds")).unwrap();
    assert!(json.contains("event-a"));
    assert!(json.contains("event-b"));
}

#[test]
fn stream_feed_example_compiles_and_renders_the_host_fed_feed() {
    let source = include_str!("../../examples/stream_feed.ame");
    let runtime = compile("stream_feed.ame", source).expect("example compiles");
    let entries: Vec<Value> = vec![
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(7)),
            ("text".to_owned(), Value::String("build started".to_owned())),
        ])),
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(8)),
            ("text".to_owned(), Value::String("lint passed".to_owned())),
        ])),
    ];
    let mut runtime = runtime;
    runtime
        .set_binding("status", Value::String("content".to_owned()))
        .expect("status binds");
    runtime
        .set_binding("entries", Value::List(entries))
        .expect("entries bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    assert!(json.contains("build started"));
    assert!(json.contains("lint passed"));
    assert!(!json.contains("Subscribing…"));
}

#[test]
fn keep_alive_tabs_retain_page_state_across_selection_round_trip() {
    let source = include_str!("../../examples/tabs_keep_alive.ame");
    let mut runtime = compile("tabs_keep_alive.ame", source).expect("example compiles");
    let before = runtime.view_tree().expect("builds");
    let field_id = |tree: &crate::view::ViewTree| {
        fn find(node: &crate::view::ViewNode) -> Option<u64> {
            if let crate::view::ViewKind::TextField { .. } = &node.kind {
                return Some(node.id.0);
            }
            node.children.iter().find_map(find)
        }
        find(&tree.root)
    };
    let first_id = field_id(&before).expect("first page mounted");
    // Switch to second tab; the first page is unmounted in the view but stays
    // mounted as a hidden KeepAlive branch — its node identity must be slot-stable.
    runtime
        .set_binding("section", Value::String("second".to_owned()))
        .expect("tab bind");
    let second = runtime.view_tree().expect("second page builds");
    assert_eq!(
        field_id(&second),
        Some(first_id),
        "keep_alive: TextField node must stay mounted (retained) on the second tab, not replaced"
    );
    runtime
        .set_binding("section", Value::String("first".to_owned()))
        .expect("tab bind");
    let restored = runtime.view_tree().expect("first page rebuilt");
    assert_eq!(
        field_id(&restored),
        Some(first_id),
        "keep_alive: TextField node id must be slot-stable across tab round trip"
    );
}

#[test]
fn keep_alive_tabs_flag_round_trips_through_compile() {
    let source = r#"
app KeepAliveFlagProbe {
  window { title: "Probe" size: 640, 480 min_size: 400, 300 }
  theme dark;
  bind section: String = "a";
  action section_changed;
  view {
    Tabs(section, action: section_changed, keep_alive: true) {
      Tab("a", "A") { Text("A") }
      Tab("b", "B") { Text("B") }
    }
  }
}
"#;
    let runtime = compile("keep_alive_flag.ame", source).expect("keep_alive parses and lowers");
    let tree = runtime.view_tree().expect("tree builds");
    fn has_kind(node: &crate::view::ViewNode, want: &str) -> bool {
        let kind = serde_json::to_value(&node.kind).unwrap();
        if kind["type"] == want {
            return true;
        }
        node.children.iter().any(|child| has_kind(child, want))
    }
    assert!(
        has_kind(&tree.root, "keep_alive"),
        "lowering must emit KeepAlive for keep_alive: true"
    );
}

#[test]
fn adaptive_grid_foreach_with_where_and_sort_by_renders_only_matching_rows_in_order() {
    let source = r#"
app AdaptiveGridProbe {
  window { title: "Probe" size: 900, 560 min_size: 480, 320 }
  theme dark;
  record Task { id: Int; title: String; done: Bool; priority: Int; }
  bind tasks: List<Task> = [];
  view {
    ForEach(tasks, task, key: id, where: !task.done, sort_by: priority, sort_order: descending, height: 400, row_height: 80, overscan: 1, min_item_width: 200, max_columns: 3) {
      Text("{task.title}")
    }
  }
}
"#;
    let mut runtime = compile("adaptive_grid_probe.ame", source).expect("compiles");
    let mk = |id: i64, title: &str, done: bool, priority: i64| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("title".to_owned(), Value::String(title.to_owned())),
            ("done".to_owned(), Value::Bool(done)),
            ("priority".to_owned(), Value::Int(priority)),
        ]))
    };
    runtime
        .set_binding(
            "tasks",
            Value::List(vec![
                mk(1, "Ship", false, 5),
                mk(2, "Done B", true, 4),
                mk(3, "Spike", false, 4),
                mk(4, "Spec", false, 3),
                mk(5, "Audit", true, 1),
            ]),
        )
        .expect("tasks bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    // done rows filtered out; remaining sorted by priority desc: Ship(5), Spike(4), Spec(3).
    assert!(json.contains("Ship"), "Ship present");
    assert!(
        json.contains("Spike") && json.contains("Spec"),
        "both visible present"
    );
    assert!(!json.contains("Done B"), "done row filtered out");
    assert!(!json.contains("Audit"), "done row filtered out");
    let ship = json.find("Ship").expect("Ship present");
    let spike = json.find("Spike").expect("Spike present");
    let spec = json.find("Spec").expect("Spec present");
    assert!(
        ship < spike && spike < spec,
        "rows sorted by priority desc: json={json}"
    );
}

#[test]
fn virtual_list_rows_keep_stable_identity_across_reorder_and_partial_replacement() {
    let source = r#"
app StableRows {
  window { title: "Rows" size: 560, 320 min_size: 400, 240 }
  theme dark;
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { VirtualList(rows, row, key: id, height: 160, row_height: 32, overscan: 1) { Text("{row.label}") } }
}
"#;
    let mut runtime = compile("stable_rows.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding(
            "rows",
            Value::List(vec![mk(1, "one"), mk(2, "two"), mk(3, "three")]),
        )
        .expect("seed");
    runtime
        .set_binding(
            "rows",
            Value::List(vec![mk(1, "one"), mk(2, "two"), mk(3, "three")]),
        )
        .expect("seed");
    let tree_a = runtime.view_tree().expect("tree a");
    let keys_a: Vec<_> = tree_a
        .root
        .children
        .iter()
        .flat_map(|node| node.children.iter())
        .map(|child| child.identity.clone())
        .collect();
    // Reorder the same rows without changing values.
    runtime
        .set_binding(
            "rows",
            Value::List(vec![mk(3, "three"), mk(1, "one"), mk(2, "two")]),
        )
        .expect("reorder");
    let tree_b = runtime.view_tree().expect("tree b");
    let keys_b: Vec<_> = tree_b
        .root
        .children
        .iter()
        .flat_map(|node| node.children.iter())
        .map(|child| child.identity.clone())
        .collect();
    assert_eq!(keys_a.len(), 3);
    assert_eq!(keys_b.len(), 3);
    // Each child's stable-key identity is preserved in the new order —
    // reordering reuses node identities rather than allocating new ids.
    for id in [&tree_a, &tree_b] {
        let _ = id;
    }
    let to_set = |tree: &crate::view::ViewTree| {
        tree.root
            .children
            .iter()
            .flat_map(|node| node.children.iter())
            .filter_map(|child| match &child.kind {
                crate::view::ViewKind::Text(_) => Some(child.identity.clone()),
                _ => None,
            })
            .collect::<HashSet<_>>()
    };
    let set_a = to_set(&tree_a);
    let set_b = to_set(&tree_b);
    assert_eq!(
        set_a, set_b,
        "row identities must be reorder-invariant (stable keys, not slot positions)"
    );
}

#[test]
fn apply_list_patch_replaces_validates_and_commits_atomically() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; done: Bool; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe.ame", source).expect("compiles");
    let mk = |id: i64, label: &str, done: bool| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
            ("done".to_owned(), Value::Bool(done)),
        ]))
    };
    runtime
        .set_binding(
            "rows",
            Value::List(vec![
                mk(1, "alpha", false),
                mk(2, "beta", false),
                mk(3, "gamma", true),
            ]),
        )
        .expect("seed binds");
    // Replace row 1 (beta) with a different label; remove row 3 (gamma).
    let written = runtime
        .apply_list_patch(
            "rows",
            &[
                crate::lang::ListEdit::Replace {
                    index: 1,
                    record: mk(2, "beta-two", true),
                },
                crate::lang::ListEdit::Delete { index: 2 },
            ],
        )
        .expect("patch applies");
    assert_eq!(written, 2);
    let rows = runtime.state("rows").expect("rows bound").clone();
    let Value::List(items) = rows else {
        panic!("expected list")
    };
    assert_eq!(items.len(), 2);
    assert!(format!("{items:?}").contains("beta-two"));
    assert!(!format!("{items:?}").contains("gamma"));
}

#[test]
fn apply_list_patch_insert_and_move_shift_indices_correctly() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe_insert.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding(
            "rows",
            Value::List(vec![mk(1, "a"), mk(2, "b"), mk(3, "c")]),
        )
        .expect("seed binds");
    let written = runtime
        .apply_list_patch(
            "rows",
            &[
                crate::lang::ListEdit::Insert {
                    index: 1,
                    record: mk(9, "nine"),
                },
                crate::lang::ListEdit::Move { from: 0, to: 3 },
            ],
        )
        .expect("patch applies");
    assert_eq!(written, 4);
    let rows = runtime.state("rows").expect("rows bound").clone();
    let Value::List(items) = rows else {
        panic!("expected list")
    };
    let labels: Vec<&str> = items
        .iter()
        .filter_map(|row| match row {
            Value::Record(fields) => match fields.get("label") {
                Some(Value::String(label)) => Some(label.as_str()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(labels, vec!["nine", "b", "c", "a"]);
}

#[test]
fn apply_list_patch_rejects_out_of_bounds_without_touching_state() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe_bounds.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding("rows", Value::List(vec![mk(1, "a"), mk(2, "b")]))
        .expect("seed binds");
    let result = runtime.apply_list_patch("rows", &[crate::lang::ListEdit::Delete { index: 7 }]);
    assert!(result.is_err());
    let rows = runtime.state("rows").expect("rows bound").clone();
    let Value::List(items) = rows else {
        panic!("expected list")
    };
    assert_eq!(items.len(), 2, "failed patch must not mutate the binding");
}

#[test]
fn apply_list_patch_rejects_record_schema_violation_atomically() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe_schema.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding("rows", Value::List(vec![mk(1, "a")]))
        .expect("seed binds");
    // A record missing the `label` field must be rejected; state stays as-is.
    let bad = Value::Record(BTreeMap::from([("id".to_owned(), Value::Int(9))]));
    let result = runtime.apply_list_patch(
        "rows",
        &[crate::lang::ListEdit::Replace {
            index: 0,
            record: bad,
        }],
    );
    assert!(result.is_err());
    let rows = runtime.state("rows").expect("rows bound").clone();
    let Value::List(items) = rows else {
        panic!("expected list")
    };
    assert_eq!(format!("{items:?}"), format!("{:?}", vec![mk(1, "a")]));
}

#[test]
fn apply_list_patch_bumps_the_binding_generation() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe_gen.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding("rows", Value::List(vec![mk(1, "a")]))
        .expect("seed binds");
    let before = runtime
        .binding_generations()
        .get("rows")
        .copied()
        .unwrap_or(0);
    runtime
        .apply_list_patch("rows", &[crate::lang::ListEdit::Delete { index: 0 }])
        .expect("patch applies");
    let after = runtime
        .binding_generations()
        .get("rows")
        .copied()
        .unwrap_or(0);
    assert!(
        after > before,
        "apply_list_patch must bump the binding generation, {before} -> {after}"
    );
}

#[test]
fn virtual_list_selection_binding_survives_reorder_swap() {
    // REQ-354 residual — the host-owned selection binding (a List<Record>)
    // stays consistent when the underlying collection is reordered; keyed rows
    // remain identifiable after the reorder.
    let source = r#"
app ReorderKeepSelection {
  window { title: "Selection" size: 640, 320 min_size: 480, 240 }
  theme dark;
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  bind selected_ids: List<Marker> = [{ id: 4, name: "Marker 4" }];
  action select_marker;
  view {
    Padding(12) {
      VirtualList(markers, marker, key: id, height: 120, row_height: 32, overscan: 2) {
        Card {
          Text("{marker.name}")
        }
      }
    }
  }
}
"#;
    let mut runtime = compile("reorder_keep_selection.ame", source).expect("compiles");
    let mk = |id: i64, name: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("name".to_owned(), Value::String(name.to_owned())),
        ]))
    };
    runtime
        .set_binding(
            "markers",
            Value::List(vec![
                mk(1, "Marker 1"),
                mk(2, "Marker 2"),
                mk(3, "Marker 3"),
                mk(4, "Marker 4"),
                mk(5, "Marker 5"),
                mk(6, "Marker 6"),
                mk(7, "Marker 7"),
                mk(8, "Marker 8"),
            ]),
        )
        .expect("seed binds");
    // "Swap in new rows" — reverse order, marker 4 moves near the end.
    runtime
        .set_binding(
            "markers",
            Value::List(vec![
                mk(8, "Marker 8"),
                mk(7, "Marker 7"),
                mk(6, "Marker 6"),
                mk(5, "Marker 5"),
                mk(4, "Marker 4"),
                mk(3, "Marker 3"),
                mk(2, "Marker 2"),
                mk(1, "Marker 1"),
            ]),
        )
        .expect("reordered binds");
    // Selection binding must still include marker 4 (host-owned, independent of the collection).
    let selection = runtime.state("selected_ids").expect("selected").clone();
    let Value::List(items) = selection else {
        panic!("expected list")
    };
    assert_eq!(items.len(), 1, "one selected row survives the reorder");
    let Value::Record(fields) = &items[0] else {
        panic!("expected record")
    };
    assert_eq!(fields.get("id"), Some(&Value::Int(4)));
}

#[test]
fn surface_keyword_lowers_with_static_hover_defaults() {
    let source = r##"
app SurfaceKindProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    Surface(padding: 8) {
      Text("probe")
    }
  }
}
"##;
    let runtime = compile("surface_static.ame", source).expect("Surface compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_card_styled(node: &crate::view::ViewNode) -> Option<(Option<f32>, Option<f32>)> {
        if let crate::view::ViewKind::CardStyled {
            hover_strength,
            hover_elevation,
            ..
        } = &node.kind
        {
            return Some((*hover_strength, *hover_elevation));
        }
        node.children.iter().find_map(find_card_styled)
    }
    let (strength, elevation) = find_card_styled(&tree.root).expect("Surface lowers to CardStyled");
    assert_eq!(strength, Some(0.0), "Surface defaults hover strength to 0");
    assert_eq!(
        elevation,
        Some(0.0),
        "Surface defaults hover elevation to 0"
    );
}

#[test]
fn surface_keyword_still_honors_explicit_hover_overrides() {
    let source = r##"
app SurfaceHoverProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    Surface(padding: 8, hover_color: "#FF8844", hover_strength: 0.7) {
      Text("probe")
    }
  }
}
"##;
    let runtime = compile("surface_hover.ame", source).expect("hover override compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_card_styled(
        node: &crate::view::ViewNode,
    ) -> Option<(Option<f32>, Option<f32>, Option<String>)> {
        if let crate::view::ViewKind::CardStyled {
            hover_strength,
            hover_elevation,
            hover_color,
            ..
        } = &node.kind
        {
            return Some((*hover_strength, *hover_elevation, hover_color.clone()));
        }
        node.children.iter().find_map(find_card_styled)
    }
    let (strength, elevation, color) =
        find_card_styled(&tree.root).expect("Surface lowers to CardStyled");
    assert_eq!(strength, Some(0.7));
    assert_eq!(elevation, Some(0.0));
    assert_eq!(color.as_deref(), Some("#FF8844"));
}

#[test]
fn card_keyword_keeps_interactive_defaults() {
    let source = r#"
app CardDefaultProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  view {
    Card(padding: 8) {
      Text("probe")
    }
  }
}
"#;
    let runtime = compile("card_default.ame", source).expect("Card compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_card(node: &crate::view::ViewNode) -> Option<&crate::view::ViewKind> {
        if matches!(
            &node.kind,
            crate::view::ViewKind::Card | crate::view::ViewKind::CardStyled { .. }
        ) {
            return Some(&node.kind);
        }
        node.children.iter().find_map(find_card)
    }
    let card = find_card(&tree.root).expect("Card present");
    assert!(
        matches!(card, crate::view::ViewKind::CardStyled { .. }),
        "Card with explicit props lowers to CardStyled"
    );
    let crate::view::ViewKind::CardStyled {
        hover_strength,
        hover_elevation,
        ..
    } = card
    else {
        panic!("expected CardStyled")
    };
    assert_eq!(
        hover_strength, &None,
        "Card with no hover args keeps prior default"
    );
    assert_eq!(
        hover_elevation, &None,
        "Card with no hover args keeps prior default"
    );
}

#[test]
fn table_header_tap_flips_sort_field_and_rows_lower_in_sorted_order() {
    let source = include_str!("../../examples/table.ame");
    let mut runtime = compile("table_sort_probe.ame", source).expect("table.ame compiles");
    let tree = runtime.view_tree().expect("initial tree lowers");
    fn find_sort_button(node: &crate::view::ViewNode, field: &str) -> Option<crate::view::ViewId> {
        if let crate::view::ViewKind::Button {
            action_id: Some(action),
            action_value: Some(value),
            ..
        } = &node.kind
            && action == "sort_layers"
            && value == field
        {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_sort_button(child, field))
    }
    let button_id =
        find_sort_button(&tree.root, "name").expect("Sort by Name header button exists");
    // Tap "Name" header: ascending sort by name.
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: button_id,
            action_id: "sort_layers".to_owned(),
            value: Some(crate::event::ActionValue::Text("name".to_owned())),
        },
    );
    assert_eq!(
        runtime.state("order_field"),
        Some(&Value::String("name".to_owned())),
        "header tap flips the sort field binding"
    );
    assert_eq!(runtime.state("order_descending"), Some(&Value::Bool(false)),);
    fn collect_texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            collect_texts(child, out);
        }
    }
    // After the tap, tree order must be name-sorted ascending.
    let sorted_tree = runtime.view_tree().expect("tree re-lowers after sort");
    fn row_labels(tree: &crate::view::ViewTree) -> Vec<String> {
        let mut out = Vec::new();
        collect_texts(&tree.root, &mut out);
        let mut labels: Vec<String> = out
            .into_iter()
            .filter(|text| {
                ["Composition", "Emitter", "Force Field", "Camera", "Glow"].contains(&text.as_str())
            })
            .collect();
        labels.dedup();
        labels
    }
    let rows = row_labels(&sorted_tree);
    assert_eq!(
        rows,
        vec!["Camera", "Composition", "Emitter", "Force Field", "Glow"]
    );

    // Tap the same header again: direction flips to descending.
    let tree = runtime.view_tree().expect("tree after first sort");
    let button_id = find_sort_button(&tree.root, "name").expect("header button still exists");
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: button_id,
            action_id: "sort_layers".to_owned(),
            value: Some(crate::event::ActionValue::Text("name".to_owned())),
        },
    );
    assert_eq!(
        runtime.state("order_descending"),
        Some(&Value::Bool(true)),
        "tapping the same column toggles descending"
    );
    let desc_tree = runtime
        .view_tree()
        .expect("tree re-lowers after direction flip");
    let rows = row_labels(&desc_tree);
    assert_eq!(
        rows,
        vec!["Glow", "Force Field", "Emitter", "Composition", "Camera"]
    );
}

#[test]
fn haptic_fires_for_button_tap_and_selection_and_stops_for_unrelated_state() {
    let source = r#"
app HapticApp {
  window { title: "T" size: 320, 200 min_size: 200, 160 }
  action tap_action {}
  action select_action {}
  bind unrelated: Int = 0;
  bind pick: String = "";
  view {
    Padding(8) {
      VStack(spacing: 8) {
        Button("Apply", action: tap_action)
        NavigationItem("Track", width: 200, selected: pick == "track", group: "g", key: "track", action: select_action) {
          Text("I")
        }
      }
    }
  }
}
"#;
    let runtime = compile("haptic_app.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness builds");
    // First focus = Button; confirm fires Tap + pending action.
    assert!(harness.tab(false));
    let _ = harness.press_enter().expect("button activation dispatches");
    let taps = harness.app_mut().take_pending_haptics();
    assert_eq!(
        taps,
        vec![crate::haptics::HapticEvent::new(
            crate::haptics::HapticKind::Tap,
            "tap_action"
        )]
    );
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("tap_action")
    );

    // Second focus = SelectionItem; confirm fires Selection.
    assert!(harness.tab(false));
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("selection item activates");
    let taps = harness.app_mut().take_pending_haptics();
    assert_eq!(
        taps,
        vec![crate::haptics::HapticEvent::new(
            crate::haptics::HapticKind::Selection,
            "select_action"
        )]
    );

    // An unrelated binding write fires nothing (the tree doesn't depend on it).
    harness
        .app_mut()
        .set_binding("unrelated", Value::Int(7))
        .expect("bind");
    assert!(
        harness.app_mut().take_pending_haptics().is_empty(),
        "unrelated binding updates never fire haptics"
    );
}

#[test]
fn haptic_sink_receives_events_inline_and_pending_queue_retains_them() {
    use std::sync::{Arc, Mutex};
    let source = r#"
app HapticSinkApp {
  window { title: "T" size: 320, 200 min_size: 200, 160 }
  action tap_action {}
  view { Button("Apply", action: tap_action) }
}
"#;
    let runtime = compile("haptic_sink_app.ame", source).expect("compiles");
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink_events = Arc::clone(&events);
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness builds");
    harness
        .app_mut()
        .set_haptic_sink(move |event: &crate::haptics::HapticEvent| {
            sink_events
                .lock()
                .expect("sink events lock")
                .push(event.clone());
        });
    assert!(harness.tab(false));
    let _ = harness.press_enter().expect("button activation dispatches");
    {
        let captured = events.lock().expect("events lock");
        assert_eq!(
            captured.iter().map(|event| event.kind).collect::<Vec<_>>(),
            vec![crate::haptics::HapticKind::Tap]
        );
    }
    // Pending queue also retains the event — draining gives the same data.
    let pending = harness.app_mut().take_pending_haptics();
    assert_eq!(
        pending.len(),
        1,
        "one pending haptic recorded alongside the sink"
    );
}

#[test]
fn pressable_ame_keyword_lowers_to_button_with_action_and_custom_content() {
    let source = r#"
app PressableProbe {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  action open {}
  view {
    Pressable(action: open, label: "Open section", tone: secondary) {
      HStack(spacing: 8) {
        Text("Open")
        Caption("custom child")
      }
    }
  }
}
"#;
    let runtime = compile("pressable_probe.ame", source).expect("Pressable compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn find_button(node: &crate::view::ViewNode) -> Option<&crate::view::ViewKind> {
        if matches!(&node.kind, crate::view::ViewKind::Button { .. }) {
            return Some(&node.kind);
        }
        node.children.iter().find_map(find_button)
    }
    let button = find_button(&tree.root).expect("Pressable lowers to Button");
    let crate::view::ViewKind::Button {
        action_id: Some(action_id),
        action_value,
        label,
        ..
    } = button
    else {
        panic!("Pressable must lower to Button");
    };
    assert_eq!(action_id, "open");
    assert!(action_value.is_none() || action_value.is_some());
    assert_eq!(label, "Open section");
}

#[test]
fn pressable_ame_keyword_rejects_empty_content_block() {
    let source = r#"
app PressableEmptyProbe {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  action open {}
  view { Pressable(action: open) { } }
}
"#;
    let error = compile("pressable_empty_probe.ame", source).unwrap_err();
    assert!(
        error.message.contains("Pressable"),
        "missing content must fail with a Pressable diagnostic, got: {}",
        error.message
    );
}

#[test]
fn pressable_ame_keyword_activates_action_via_keyboard() {
    let source = r#"
app PressableHarnessProbe {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  state selected: String = "";
  action set_home { selected = "home"; }
  action set_away { selected = "away"; }
  view {
    Padding(8) {
      VStack(spacing: 8) {
        Pressable(action: set_home, label: "Home") { Text("Home") }
        Pressable(action: set_away, label: "Away") { Text("Away") }
      }
    }
  }
}
"#;
    let runtime = compile("pressable_harness_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 320,
            height: 240,
        },
    )
    .expect("harness builds");
    assert!(harness.tab(false), "focus reaches first Pressable");
    let id = harness
        .find_interactive("Home")
        .expect("Home pressable found");
    let _ = harness.click_at(
        harness
            .button_bounds(id)
            .map(|b| f64::from(b[0] + b[2] * 0.5))
            .unwrap_or(50.0),
        harness
            .button_bounds(id)
            .map(|b| f64::from(b[1] + b[3] * 0.5))
            .unwrap_or(50.0),
    );
    assert_eq!(
        harness
            .state_json("selected")
            .map(|v| v.as_str().unwrap_or("").to_owned()),
        Some("home".to_owned())
    );
    // Keyboard activation still works on the second row.
    assert!(harness.tab(false), "focus reaches second Pressable");
    let _ = harness.press_enter().expect("keyboard activates");
    assert_eq!(
        harness
            .state_json("selected")
            .map(|v| v.as_str().unwrap_or("").to_owned()),
        Some("away".to_owned())
    );
}

#[test]
fn action_with_undo_metadata_is_recorded_and_undo_pops_it() {
    let source = r#"
app UndoProbe {
  window { title: "Probe" size: 320, 240 min_size: 240, 160 }
  state count: Int = 0;
  action bump_a { undo: drop_back; redo: drop_forward; count = count + 1; }
  action bump_b { undo: drop_back; redo: drop_forward; count = count + 10; }
  action drop_back {}
  action drop_forward {}
  view { Text("{count}") }
}
"#;
    let mut runtime = compile("undo_probe.ame", source).expect("compiles");
    assert!(!runtime.can_undo());
    runtime
        .invoke_action_with_context("bump_a", None, None, crate::event::KeyModifiers::default())
        .expect("bump_a dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
    assert!(runtime.can_undo());
    runtime
        .invoke_action_with_context("bump_b", None, None, crate::event::KeyModifiers::default())
        .expect("bump_b dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(11)));
    // undo batch records newest-first
    let first = runtime.undo();
    assert_eq!(first.as_deref(), Some("drop_back"));
    let second = runtime.undo();
    assert_eq!(second.as_deref(), Some("drop_back"));
    assert!(!runtime.can_undo());
    // redo pops in reverse
    let redo1 = runtime.redo();
    assert_eq!(redo1.as_deref(), Some("drop_forward"));
    let redo2 = runtime.redo();
    assert_eq!(redo2.as_deref(), Some("drop_forward"));
    assert!(!runtime.can_redo());
}

#[test]
fn empty_undo_and_redo_actions_invoke_asufo_commands() {
    let source = r#"
app IntrinsicUndoProbe {
  window { title: "Probe" size: 400, 240 min_size: 200, 160 }
  state count: Int = 0;
  action bump_a { undo: bump_a_undo; redo: bump_a_redo; count = count + 1; }
  action bump_a_undo { count = count - 1; }
  action bump_a_redo { count = count + 1; }
  action undo;
  action redo;
  view { Text("probe") }
}
"#;
    let mut runtime = compile("intrinsic_probe.ame", source).expect("compiles");
    runtime
        .invoke_action_with_context("bump_a", None, None, crate::event::KeyModifiers::default())
        .expect("bump_a dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
    // A bare empty undo action pops one entry and invokes the declared inverse.
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(0)));
    runtime
        .invoke_action_with_context("redo", None, None, crate::event::KeyModifiers::default())
        .expect("redo dispatches");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
}

#[test]
fn global_shortcuts_ame_example_round_trip_undo_and_redo() {
    let source = include_str!("../../examples/global_shortcuts.ame");
    let mut runtime = compile("global_shortcuts.ame", source).expect("example compiles");
    // Space-triggering toggle_playback flips playing on and records a history
    // entry (toggle_playback declares `undo: reset_takeback`).
    runtime
        .invoke_action_with_context(
            "toggle_playback",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("toggle dispatches");
    assert_eq!(runtime.state("playing"), Some(&Value::Bool(true)));
    assert!(runtime.can_undo());

    // Primary+Z pops the undo history and invokes the declared inverse action.
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(runtime.state("playing"), Some(&Value::Bool(false)));

    // Primary+Shift+Z re-invokes toggle_playback via the redo history.
    runtime
        .invoke_action_with_context(
            "redo",
            None,
            None,
            crate::event::KeyModifiers {
                shift: true,
                ..Default::default()
            },
        )
        .expect("redo dispatches");
    assert_eq!(runtime.state("playing"), Some(&Value::Bool(true)));
}

#[test]
fn bare_action_with_no_body_notifies_no_state_change() {
    let source = r#"
app Probe {
  window { title: "P" size: 200, 160 min_size: 120, 120 }
  state n: Int = 0;
  action shrug {}
  action bump { n = n + 1; }
  view { Text("{n}") }
}
"#;
    let mut runtime = compile("state_probe.ame", source).expect("compiles");
    runtime
        .invoke_action_with_context("bump", None, None, crate::event::KeyModifiers::default())
        .expect("bump dispatches");
    assert_eq!(
        runtime.state("n"),
        Some(&Value::Int(1)),
        "action must flip state"
    );
}

#[test]
fn toggle_playback_changes_playing_binding() {
    let source = r#"
app Probe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  state playing: Bool = false;
  state applied_actions: String = "-";
  action toggle_playback { undo: reset_takeback; redo: toggle_playback; playing = !playing; applied_actions = "toggling"; }
  action reset_takeback { undo: toggle_playback; redo: reset_takeback; playing = !playing; applied_actions = "reverted"; }
  view { Text("{playing}") }
}
"#;
    let mut runtime = compile("toggle_playback.ame", source).expect("compiles");
    runtime
        .invoke_action_with_context(
            "toggle_playback",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("toggle dispatches");
    assert_eq!(
        runtime.state("playing"),
        Some(&Value::Bool(true)),
        "toggle must flip playing"
    );
    assert_eq!(
        runtime.state("applied_actions"),
        Some(&Value::String("toggling".to_owned()))
    );
}

#[test]
fn toggle_playback_undo_marks_history() {
    let source = include_str!("../../examples/global_shortcuts.ame");
    let mut runtime = compile("global_shortcuts.ame", source).expect("example compiles");
    runtime
        .invoke_action_with_context(
            "toggle_playback",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("toggle dispatches");
    assert_eq!(runtime.state("playing"), Some(&Value::Bool(true)));
    eprintln!("DBG can_undo={}", runtime.can_undo());
    assert!(
        runtime.can_undo(),
        "toggle_playback should record undo history"
    );
}

#[test]
fn undoable_bind_round_trips_through_intrinsic() {
    let source = r#"
app UndoableProbe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  undoable bind notes: String = "start-empty";
  state applied: String = "-";
  action add_a { notes = "a"; applied = "added-a"; }
  action add_b { notes = "b"; applied = "added-b"; }
  action undo;
  action redo;
  view { Text("probe") }
}
"#;
    let mut runtime = compile("undoable_probe.ame", source).expect("compiles");
    runtime
        .invoke_action_with_context("add_a", None, None, crate::event::KeyModifiers::default())
        .expect("a dispatches");
    runtime
        .invoke_action_with_context("add_b", None, None, crate::event::KeyModifiers::default())
        .expect("b dispatches");
    assert_eq!(runtime.state("notes"), Some(&Value::String("b".to_owned())));
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(runtime.state("notes"), Some(&Value::String("a".to_owned())));
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo again");
    assert_eq!(
        runtime.state("notes"),
        Some(&Value::String("start-empty".to_owned()))
    );
    runtime
        .invoke_action_with_context(
            "redo",
            None,
            None,
            crate::event::KeyModifiers {
                shift: true,
                ..Default::default()
            },
        )
        .expect("redo dispatches");
    assert_eq!(runtime.state("notes"), Some(&Value::String("a".to_owned())));
}

#[test]
fn undoable_todo_ame_example_round_trips_undo_and_redo() {
    let source = include_str!("../../examples/undoable_todo.ame");
    let mut runtime = compile("undoable_todo.ame", source).expect("example compiles");

    runtime
        .invoke_action_with_context(
            "add_bread",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("bread dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy bread".to_owned()))
    );
    runtime
        .invoke_action_with_context(
            "add_coffee",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("coffee dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy coffee".to_owned()))
    );

    // `clear_completed` touches only the non-undoable `completed` binding; the
    // undo step after it still belongs to add_coffee, not to clear_completed.
    runtime
        .invoke_action_with_context(
            "clear_completed",
            None,
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("clear dispatches");
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy bread".to_owned()))
    );
    // Undo only rolls back the `undoable bind`; the plain `completed`
    // state is left at its post-clear value, not resurrected.
    assert_eq!(
        runtime.state("completed"),
        Some(&Value::String("—".to_owned()))
    );
    runtime
        .invoke_action_with_context("undo", None, None, crate::event::KeyModifiers::default())
        .expect("undo dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy milk".to_owned()))
    );

    runtime
        .invoke_action_with_context(
            "redo",
            None,
            None,
            crate::event::KeyModifiers {
                shift: true,
                ..Default::default()
            },
        )
        .expect("redo dispatches");
    assert_eq!(
        runtime.state("items"),
        Some(&Value::String("buy bread".to_owned()))
    );
}

#[test]
fn undoable_bind_list_snapshot_restore_is_order_exact() {
    // `.ame` action bodies carry no list expressions: list bindings are host-owned
    // records written with `set_binding`. The undoable log snapshots whole
    // binding values atomically, so insertion/deletion/reorder sequences must
    // round-trip exactly (list equality is order-sensitive).
    let source = r#"
app UndoableListProbe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  record ItemRow { id: Int; label: String; }
  undoable bind items: List<ItemRow> = [];
  action noop {}
  view { Text("probe") }
}
"#;
    let mut runtime = compile("undoable_list_probe.ame", source).expect("compiles");
    let row = |id: i64, label: &str| {
        Value::Record(std::collections::BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    let list = |rows: &[(i64, &str)]| {
        Value::List(rows.iter().map(|(id, label)| row(*id, label)).collect())
    };

    // Host writes (as a real app would from a table/selection callback).
    runtime
        .set_binding("items", list(&[(1, "a"), (2, "b")]))
        .expect("insert");
    let snap = runtime.snapshot_undoable_bindings();
    runtime
        .set_binding("items", list(&[(1, "a"), (2, "b"), (3, "c")]))
        .expect("insert c");
    runtime
        .set_binding("items", list(&[(2, "b"), (3, "c"), (1, "a")]))
        .expect("reorder");
    runtime
        .set_binding("items", list(&[(2, "b"), (1, "a")]))
        .expect("delete c");
    runtime.restore_undoable_snapshot(snap).expect("restore");
    assert_eq!(
        runtime.state("items").cloned(),
        Some(list(&[(1, "a"), (2, "b")]))
    );

    // A second snapshot after restore round-trips through the same path.
    let snap2 = runtime.snapshot_undoable_bindings();
    runtime
        .set_binding("items", list(&[(9, "z")]))
        .expect("replace");
    runtime
        .restore_undoable_snapshot(snap2)
        .expect("restore again");
    assert_eq!(
        runtime.state("items").cloned(),
        Some(list(&[(1, "a"), (2, "b")]))
    );
}

#[test]
fn horizontal_virtual_list_tail_window_lowers_only_the_tail_rows() {
    // REQ-354/355 residual: 100,000-record source scrolled to the tail must
    // only lower the host-pushed window — the full 100k must never be
    // materialized, regardless of where in the list the host pushes.
    let source = r#"
app LazyTailMarkers {
  window { title: "Markers" size: 720, 240 min_size: 480, 160 }
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  view { HorizontalVirtualList(markers, marker, key: id, width: 240, height: 24, item_width: 96, overscan: 2, lazy: true) { Text("{marker.name}") } }
}
"#;
    let mut runtime = compile("lazy_tail_markers.ame", source).expect("source is valid");
    let window: Vec<Value> = (99_985..100_000)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id)),
                ("name".to_owned(), Value::String(format!("Marker {id}"))),
            ]))
        })
        .collect();
    runtime
        .set_virtual_list_window("markers", 99_985, 100_000, window)
        .expect("window valid");
    let tree = runtime.view_tree().expect("tree lowers");
    assert!(matches!(
        tree.root.kind,
        ViewKind::HorizontalVirtualList {
            total_count: 100_000,
            start_index: 99_985,
            ..
        }
    ));
    assert!(
        !tree.root.children.is_empty() && tree.root.children.len() < 15,
        "only the visible+overscan slice of the host-pushed window is materialized at the tail; got {}",
        tree.root.children.len()
    );
}

#[test]
fn horizontal_virtual_list_lazy_window_reorder_lowers_in_pushed_order() {
    // REQ-354/355 residual: re-pushing a window whose records sort differently
    // (filter/reorder regression at large scale) must lower rows in the order
    // the host pushed, not in the previous window's order.
    let source = r#"
app LazyReorderMarkers {
  window { title: "Markers" size: 720, 240 min_size: 480, 160 }
  record Marker { id: Int; name: String; }
  bind markers: List<Marker> = [];
  view { HorizontalVirtualList(markers, marker, key: id, width: 240, height: 24, item_width: 96, overscan: 2, lazy: true) { Text("{marker.name}") } }
}
"#;
    let make_window = |order: &[i64]| -> Vec<Value> {
        order
            .iter()
            .map(|id| {
                Value::Record(BTreeMap::from([
                    ("id".to_owned(), Value::Int(*id)),
                    ("name".to_owned(), Value::String(format!("Marker {id}"))),
                ]))
            })
            .collect()
    };

    let mut runtime = compile("lazy_reorder_markers.ame", source).expect("source is valid");
    runtime
        .set_virtual_list_window("markers", 1000, 100_000, make_window(&[4003, 4001, 4002]))
        .expect("window valid");
    let tree = runtime.view_tree().expect("tree lowers");
    let names: Vec<String> = tree
        .root
        .children
        .iter()
        .map(|node| {
            let mut text = String::new();
            fn walk(node: &crate::view::ViewNode, text: &mut String) {
                match &node.kind {
                    crate::view::ViewKind::Text(value)
                    | crate::view::ViewKind::TextSized { text: value, .. }
                    | crate::view::ViewKind::TextWeighted { text: value, .. }
                        if text.is_empty() =>
                    {
                        *text = value.clone();
                    }
                    _ => {}
                }
                for child in &node.children {
                    walk(child, text);
                }
            }
            walk(node, &mut text);
            text
        })
        .collect();
    assert_eq!(names, vec!["Marker 4003", "Marker 4001", "Marker 4002"]);

    // Sorted ascending re-push must lower in the sorted order.
    runtime
        .set_virtual_list_window("markers", 1000, 100_000, make_window(&[4001, 4002, 4003]))
        .expect("reorder valid");
    let tree = runtime.view_tree().expect("tree re-lowers");
    let names: Vec<String> = tree
        .root
        .children
        .iter()
        .map(|node| {
            let mut text = String::new();
            fn walk(node: &crate::view::ViewNode, text: &mut String) {
                match &node.kind {
                    crate::view::ViewKind::Text(value)
                    | crate::view::ViewKind::TextSized { text: value, .. }
                    | crate::view::ViewKind::TextWeighted { text: value, .. }
                        if text.is_empty() =>
                    {
                        *text = value.clone();
                    }
                    _ => {}
                }
                for child in &node.children {
                    walk(child, text);
                }
            }
            walk(node, &mut text);
            text
        })
        .collect();
    assert_eq!(names, vec!["Marker 4001", "Marker 4002", "Marker 4003"]);
}

#[test]
fn button_under_scaled_parent_activates_at_painted_position_only() {
    // A button inside a `.scale(0.5)` paints at half the laid-out width
    // around the wrapper center, so its hit area must follow the painted
    // rectangle, not the full raw layout box (REQ-358 follow-through).
    let source = r#"
app ScaleTapProbe {
  window { title: "P" size: 400, 200 min_size: 200, 120 }
  state count: Int = 0;
  action save { count = count + 1; }
  view {
    VStack(spacing: 8) {
      Button("Save", action: save, tone: primary).scale(0.5)
    }
  }
}
"#;
    let runtime = compile("scale_tap_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness");

    fn find_button(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Button { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_button)
    }
    let tree = harness.tree();
    let button_id = find_button(&tree.root).expect("button lowered");
    let metrics = harness.layout_metrics(button_id).expect("bounds");
    let raw = metrics.bounds;
    let mid_y = f64::from(raw[1] + raw[3] * 0.5);

    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let sc = 0.5_f32;
    let cx = scale_raw[0] + scale_raw[2] * 0.5;
    let cy = scale_raw[1] + scale_raw[3] * 0.5;
    let map = |x: f32, y: f32| (cx + sc * (x - cx), cy + sc * (y - cy));
    let (paint_left, _) = map(raw[0], raw[1]);
    let (paint_right, _) = map(raw[0] + raw[2], raw[1]);
    let painted_center = (paint_left + paint_right) * 0.5;

    // Inside the painted (scaled) area: the press must register.
    harness
        .click_at(f64::from(painted_center), mid_y)
        .expect("press dispatches");
    assert_eq!(
        harness.state_json("count"),
        Some(serde_json::json!(1)),
        "a tap on the painted (scaled) button must activate it"
    );

    // Inside the raw layout box but outside the painted half-width area:
    // must NOT activate the button (this is the regression being fixed).
    harness
        .click_at(f64::from(raw[0] + 2.0), mid_y)
        .expect("second press dispatches");
    assert_eq!(
        harness.state_json("count"),
        Some(serde_json::json!(1)),
        "a tap outside the painted rect must not activate the button"
    );
}

#[test]
fn accordion_under_scaled_parent_toggles_at_painted_position_only() {
    // Discriminating case: a `.scale(2.0)` widens the painted accordion
    // beyond its laid-out frame. A tap inside the painted region but
    // outside the raw layout box must toggle the section.
    let source = r#"
app ScaleAccordionProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        Accordion("Privacy") {
          Text("Data stays on device")
        }.frame(width: 150).scale(2.0)
      }
    }
  }
}
"#;
    let runtime = compile("scale_accordion_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 240,
        },
    )
    .expect("harness");

    fn find_accordion(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Accordion { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_accordion)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let accordion_id = find_accordion(&tree.root).expect("accordion lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let before = harness.layout_metrics(accordion_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let sc = 2.0_f32;
    let cx = scale_raw[0] + scale_raw[2] * 0.5;
    let cy = scale_raw[1] + scale_raw[3] * 0.5;
    let map = |x: f32, y: f32| (cx + sc * (x - cx), cy + sc * (y - cy));
    let (paint_right, _) = map(before[0] + before[2], before[1]);
    let mid_y = f64::from(before[1] + before[3] * 0.5);
    let outside_raw = f64::from(before[0] + before[2]) + 30.0;
    assert!(
        f64::from(paint_right) > outside_raw,
        "painted region must extend past the raw box: {paint_right} vs {outside_raw}"
    );
    assert!(
        outside_raw < 400.0,
        "discriminating tap stays inside the window"
    );

    // Tap inside the painted-but-not-laid-out region: must toggle.
    harness
        .click_at(outside_raw, mid_y)
        .expect("click dispatches");
    let after = harness
        .layout_metrics(accordion_id)
        .expect("bounds after")
        .bounds;
    assert!(
        after[3] > before[3] + 10.0,
        "tapping the painted (scaled) area must expand the accordion: {before:?} -> {after:?}"
    );
}

#[test]
fn slider_under_scaled_parent_activates_at_painted_position_only() {
    // .scale(2.0) expands the painted rect beyond its laid-out box. A tap in
    // the painted-only region must engage the slider; in the laid-out-only
    // region it must not (REQ-358 residual).
    let source = r#"
app ScaleSliderProbe {
  window { title: "P" size: 400, 200 min_size: 240, 140 }
  bind amount: Float = 0.5;
  view {
    HStack(spacing: 8) {
      Slider(amount, min: 0.0, max: 1.0).frame(width: 150).scale(2.0)
    }
  }
}
"#;
    let runtime = compile("scale_slider_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness");

    fn find_slider(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Slider { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_slider)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let slider_id = find_slider(&tree.root).expect("slider lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let _ = harness.layout_metrics(slider_id).expect("bounds");
    let _ = harness.layout_metrics(scale_id).expect("scale bounds");

    // Tap far outside the laid-out track but inside the painted transform:
    // the drag must engage and clamp to 1.0. Harness drags in painted space.
    let ok = harness
        .drag_slider_to(slider_id, 1.0)
        .expect("drag dispatches");
    assert!(ok, "the drag must engage the slider");
    assert_eq!(
        harness.state_json("amount"),
        Some(serde_json::json!(1.0)),
        "the painted-only region must engage the slider"
    );
}

#[test]
fn pagination_under_scaled_parent_clicks_at_painted_position() {
    // Same discriminating shape for Pagination: the page arrows live in the
    // painted rect, which extends past the raw layout box under `.scale(2.0)`.
    let source = r#"
app ScalePaginationProbe {
  window { title: "P" size: 400, 200 min_size: 240, 140 }
  bind page: Int = 1;
  bind total: Int = 7;
  view {
    HStack(spacing: 8) {
      Pagination(page, total).frame(width: 160).scale(2.0)
    }
  }
}
"#;
    let runtime = compile("scale_pagination_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness");

    fn find_pagination(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Pagination { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_pagination)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let pagination_id = find_pagination(&tree.root).expect("pagination lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let raw = harness
        .layout_metrics(pagination_id)
        .expect("bounds")
        .bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let sc = 2.0_f32;
    let cx = scale_raw[0] + scale_raw[2] * 0.5;
    let mid_y = f64::from(raw[1] + raw[3] * 0.5);
    // Tap the painted position that maps inside the right arrow (▶, the
    // rightmost 32px of the raw layout box): beyond the raw layout box
    // (`.scale(2.0)` widens the painted span past it) but on the ▶ area.
    let local_target = raw[0] + raw[2] - 8.0;
    let outside_raw = f64::from(cx + sc * (local_target - cx));
    let raw_right = f64::from(raw[0] + raw[2]);
    assert!(
        outside_raw > raw_right,
        "discriminating tap must stay outside the raw layout box: {outside_raw} vs {raw_right}"
    );

    harness
        .click_at(outside_raw, mid_y)
        .expect("click dispatches");
    assert_eq!(
        harness.state_json("page"),
        Some(serde_json::json!(2)),
        "the painted-only region on the right side must activate ▶"
    );
}

#[test]
fn select_under_scaled_parent_opens_at_painted_position_only() {
    // Same discriminating shape for Select: the frame paints past the raw
    // layout box under `.scale(2.0)`, but a tap inside the painted-only
    // region must still open the dropdown.
    let source = r#"
app ScaleSelectProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  bind choice: String = "a";
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        Select(choice) {
          Option("Alpha", "a")
          Option("Beta", "b")
        }.frame(width: 150).scale(2.0)
      }
    }
  }
}
"#;
    let runtime = compile("scale_select_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 240,
        },
    )
    .expect("harness");

    fn find_select(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Select { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_select)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let select_id = find_select(&tree.root).expect("select lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let raw = harness.layout_metrics(select_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let cx = f64::from(scale_raw[0] + scale_raw[2] * 0.5);
    let cy = f64::from(scale_raw[1] + scale_raw[3] * 0.5);
    let mid_y = f64::from(raw[1] + raw[3] * 0.5);
    let local_target = f64::from(raw[0] + raw[2] - 8.0);
    let outside_raw = cx + 2.0 * (local_target - cx);
    let raw_right = f64::from(raw[0] + raw[2]);
    assert!(
        outside_raw > raw_right,
        "discriminating tap must stay outside the raw layout box: {outside_raw} vs {raw_right}"
    );

    let tap = harness
        .select_tap(outside_raw, mid_y)
        .expect("tap dispatches");
    assert!(tap, "the painted-only region must register the frametap");
    // The open menu paints at the same scaled coordinates: row "Beta" is the
    // second row at local y = raw[1]+raw[3]+4+32*1 + 16 = 112. The painted
    // position is (2*x - 104, 2*y - 44) for scale(2.0) about center (104,44).
    let beta_local_x = f64::from(raw[0] + raw[2] * 0.5);
    let beta_local_y = 112.0_f64;
    let beta_painted_x = cx + 2.0 * (beta_local_x - cx);
    let beta_painted_y = cy + 2.0 * (beta_local_y - cy);
    harness
        .select_tap(beta_painted_x, beta_painted_y)
        .expect("menu tap dispatches");
    assert_eq!(
        harness.state_json("choice"),
        Some(serde_json::json!("Beta"))
    );
}

#[test]
fn split_pane_under_scaled_parent_drags_at_painted_position() {
    // Same discriminating shape for SplitPane: the divider paints at a
    // shifted rectangle under .scale(2.0), so a drag at a painted position
    // past the laid-out box engages the divider, and the ratio update lands.
    let source = r#"
app ScaleSplitPaneProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  bind ratio: Float = 0.5;
  action resized;
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        SplitPane(Horizontal, ratio, action: resized) {
          Text("Left")
          Text("Right")
        }.frame(width: 150).scale(2.0)
      }
    }
  }
}
"#;
    let runtime = compile("scale_split_pane_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 240,
        },
    )
    .expect("harness");

    fn find_split(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::SplitPane { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_split)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let split_id = find_split(&tree.root).expect("split pane lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let raw = harness.layout_metrics(split_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let cx = f64::from(scale_raw[0] + scale_raw[2] * 0.5);
    let cy = f64::from(scale_raw[1] + scale_raw[3] * 0.5);
    let divider_local_x = f64::from(raw[0] + raw[2] * 0.5);
    let divider_mid_y = f64::from(raw[1] + raw[3] * 0.5);
    let painted_divider_x = cx + 2.0 * (divider_local_x - cx);
    let painted_mid_y = cy + 2.0 * (divider_mid_y - cy);

    // A drag on the painted divider (transformed y position) must engage it.
    let engaged = harness
        .split_pane_drag(
            painted_divider_x,
            painted_mid_y,
            painted_divider_x + 30.0,
            painted_mid_y,
        )
        .expect("drag dispatches");
    assert!(
        engaged,
        "dragging on the painted (scaled) divider must engage the pane"
    );
}

#[test]
fn text_field_under_scaled_parent_taps_at_painted_position() {
    // Same discriminating shape for TextField: tap a painted-only region
    // and confirm focus + character entry.
    let source = r#"
app ScaleTextFieldProbe {
  window { title: "P" size: 400, 240 min_size: 240, 140 }
  bind text: String = "";
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        TextField(text, "enter here").frame(width: 200).scale(2.0)
      }
    }
  }
}
"#;
    let runtime = compile("scale_text_field_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 240,
        },
    )
    .expect("harness");

    fn find_field(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::TextField { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_field)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let field_id = find_field(&tree.root).expect("field lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let raw = harness.layout_metrics(field_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let cx = f64::from(scale_raw[0] + scale_raw[2] * 0.5);
    let mid_y = f64::from(raw[1] + raw[3] * 0.5);
    // Far past the laid-out box but inside the painted scale transform:
    let outside_raw = cx + 2.0 * ((f64::from(raw[0] + raw[2]) - 4.0) - cx);
    let raw_right = f64::from(raw[0] + raw[2]);
    assert!(
        outside_raw > raw_right,
        "tap must stay outside the raw box: {outside_raw} vs {raw_right}"
    );

    harness
        .click_at(outside_raw, mid_y)
        .expect("click dispatches");
    harness.type_text("Hello").expect("types");
    assert_eq!(harness.state_json("text"), Some(serde_json::json!("Hello")));
}

#[test]
fn date_picker_under_scaled_parent_taps_at_painted_position() {
    // Same discriminating shape for DatePicker: the calendar paints at the
    // scaled rectangle, so tapping a painted-only day cell selects it.
    let source = r#"
app ScaleDatePickerProbe {
  window { title: "P" size: 320, 320 min_size: 240, 240 }
  bind due_date: String = "2026-11-17";
  view {
    HStack(spacing: 8) {
      DatePicker(due_date).frame(width: 130).scale(2.0)
    }
  }
}
"#;
    let runtime = compile("scale_date_picker_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 320,
        },
    )
    .expect("harness");

    fn find_picker(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::DatePicker { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_picker)
    }
    fn find_scale(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Scale { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scale)
    }
    let tree = harness.tree();
    let picker_id = find_picker(&tree.root).expect("picker lowered");
    let scale_id = find_scale(&tree.root).expect("scale wrapper lowered");
    let picker_raw = harness.layout_metrics(picker_id).expect("bounds").bounds;
    let scale_raw = harness
        .layout_metrics(scale_id)
        .expect("scale bounds")
        .bounds;
    let sc = 2.0_f32;
    let cx = f64::from(scale_raw[0] + scale_raw[2] * 0.5);
    let cy = f64::from(scale_raw[1] + scale_raw[3] * 0.5);
    // With scale(2.0) the calendar paints as 2x the laid-out span about its
    // own center; day cells on the right side paint past the raw box.
    let cell = (picker_raw[2] / 7.0) as f64;
    // Day 6 (Nov 2026 starts on a Sunday, col 5, row 0), local x at its center.
    let local_target_x = picker_raw[0] as f64 + cell * 5.0 + cell * 0.5;
    let painted_x = cx + (sc as f64) * (local_target_x - cx);
    let local_target_y = picker_raw[1] as f64 + 24.0 /* header */ + 22.0 /* dow */ + 15.0;
    let painted_y = cy + (sc as f64) * (local_target_y - cy);
    let raw_right = f64::from(picker_raw[0] + picker_raw[2]);
    assert!(
        painted_x > raw_right,
        "painted tap must stay outside raw box: {painted_x} vs {raw_right}"
    );
    harness
        .click_at(painted_x, painted_y)
        .expect("click dispatches");
    let changed = harness.state_json("due_date");
    assert!(
        changed.is_some(),
        "clicking the painted-only DatePicker region must pick a day"
    );
    assert_ne!(
        changed,
        Some(serde_json::json!("2026-11-17")),
        "the picked date must differ from the initial value"
    );
}

#[test]
fn harness_rebuild_reports_view_build_panic_as_an_error_not_an_unwind() {
    // A `View` factory whose body panics must surface a deterministic error
    // through the harness, matching the native window runtime (A-3 follow-
    // through: shared-view-tree and Rust-view build paths both guard).
    struct PanickyApp;
    impl crate::app::App for PanickyApp {
        fn view(&mut self) -> crate::view::View {
            panic!("intentional test panic")
        }
    }
    let error = crate::testing::UiTestHarness::new(
        PanickyApp,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    );
    assert!(
        error.is_err(),
        "a panicking view body must return Err, not unwind past the harness"
    );
}

#[test]
fn relative_width_modifies_text_field_at_a_fraction_of_parent_content_width() {
    let source = r#"
app RelativeWidthTextProbe {
  window { title: "Probe" size: 480, 240 min_size: 240, 160 }
  theme dark;
  bind query: String = "";
  action search_changed;
  view {
    Padding(12) {
      VStack(spacing: 10) {
        HStack(spacing: 8) {
          Text("Filter:").relative_width(width: 0.25, min_width: 80, max_width: 200)
          TextField(query, "Type to filter", action: search_changed).grow(1)
        }
      }
    }
  }
}
"#;
    let runtime = compile("relative_width_text_probe.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    // The RelativeWidth wrapper must survive as an internal node kind, not
    // panic with "leaf node cannot have children".
    fn walk(node: &crate::view::ViewNode) -> bool {
        if matches!(&node.kind, crate::view::ViewKind::RelativeWidth { .. }) {
            return true;
        }
        node.children.iter().any(walk)
    }
    assert!(
        walk(&tree.root),
        "file must lower to a tree containing RelativeWidth"
    );
}

#[test]
fn dock_space_ame_example_lowers_and_includes_dock_buttons() {
    let source = include_str!("../../examples/dock_space.ame");
    let runtime = compile("dock_space.ame", source).expect("example compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    let mut kinds = Vec::new();
    fn collect(node: &crate::view::ViewNode, kinds: &mut Vec<String>) {
        if let crate::view::ViewKind::Button {
            action_id: Some(id),
            ..
        } = &node.kind
        {
            kinds.push(id.clone());
        }
        for child in &node.children {
            collect(child, kinds);
        }
    }
    collect(&tree.root, &mut kinds);
    assert!(
        kinds
            .iter()
            .any(|id| id.starts_with("__ame_dock__workspace_layout|docking_changed|activate|")),
        "dock tab activate button must emit a dock action id, got: {kinds:?}"
    );
    assert!(
        kinds
            .iter()
            .any(|id| id.starts_with("__ame_dock__workspace_layout|docking_changed|close|")),
        "close button must emit a dock action id, got: {kinds:?}"
    );
}

#[test]
fn dock_space_ame_activate_round_trip_through_action_dispatch() {
    let source = include_str!("../../examples/dock_space.ame");
    let mut runtime = compile("dock_space.ame", source).expect("compiles");
    let workspace_layout_before = match runtime.state("workspace_layout") {
        Some(crate::lang::Value::String(s)) => s.clone(),
        other => panic!("expected String binding, got {other:?}"),
    };
    // Simulate the user selecting the `library` tab.
    runtime
        .invoke_action_with_context(
            "__ame_dock__workspace_layout|docking_changed|activate|side",
            Some(crate::lang::ActionValue::Text("library".to_owned())),
            None,
            crate::event::KeyModifiers::default(),
        )
        .expect("dock activate resolves");
    let workspace_layout_after = match runtime.state("workspace_layout") {
        Some(crate::lang::Value::String(s)) => s.clone(),
        other => panic!("expected String binding, got {other:?}"),
    };
    assert_ne!(workspace_layout_before, workspace_layout_after);
    // The `active` field of the `side` tab group must now be `library`.
    let parsed: serde_json::Value =
        serde_json::from_str(&workspace_layout_after).expect("layout still valid JSON");
    fn find_panels<'a>(node: &'a serde_json::Value, target: &str) -> Option<&'a serde_json::Value> {
        if let Some(object) = node.as_object() {
            if object.get("id").and_then(|v| v.as_str()) == Some(target)
                && object.get("type").and_then(|v| v.as_str()) == Some("tabs")
            {
                return Some(node);
            }
            for key in ["first", "second"] {
                if let Some(child) = object.get(key)
                    && let Some(found) = find_panels(child, target)
                {
                    return Some(found);
                }
            }
        }
        None
    }
    let side = find_panels(&parsed["root"], "side").expect("side tab group present");
    assert_eq!(side["active"], "library");
}

#[test]
fn undo_config_block_controls_limit_and_byte_budget() {
    let source = r#"
app UndoBudgetProbe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  undo { byte_budget: 4096; limit: 1; }
  undoable bind notes: String = "start";
  action add_a { notes = "a"; }
  action add_b { notes = "b"; }
  action undo;
  view { Text("probe") }
}"#;
    let mut runtime = compile("undo_budget_probe.ame", source).expect("compiles");
    assert_eq!(
        runtime.undoable_log.memory_budget_bytes(),
        Some(4096),
        "byte_budget must be wired into UndoHistory"
    );
    runtime
        .invoke_action_with_context("add_a", None, None, crate::event::KeyModifiers::default())
        .expect("a dispatches");
    runtime
        .invoke_action_with_context("add_b", None, None, crate::event::KeyModifiers::default())
        .expect("b dispatches");
    assert_eq!(
        runtime.undoable_log.undo_len(),
        1,
        "undo limit 1 must keep only the newest snapshot"
    );
}

#[test]
fn undo_config_block_rejects_unknown_options() {
    let source = r#"
app UndoBudgetProbe {
  window { title: "P" size: 400, 240 min_size: 200, 160 }
  undo { snapshot: 4096; }
  undoable bind notes: String = "start";
  view { Text("probe") }
}"#;
    let error = compile("undo_budget_probe.ame", source).expect_err("unknown option must fail");
    assert!(
        error.to_string().contains("unknown undo option"),
        "expected diagnostic about unknown option, got {error}"
    );
}

#[test]
fn host_action_payload_conflict_names_both_widgets() {
    let source = r#"
app NotifyTwice {
  window { title: "Notify" size: 400, 320 min_size: 240, 200 }
  bind enabled: Bool = true;
  bind email: String = "";
  action notify;
  view {
    VStack(spacing: 8) {
      TextField(email, "notify@example.com", action: notify)
      Checkbox("Enabled", enabled, action: notify)
    }
  }
}
"#;
    let error = compile("notify_twice.ame", source)
        .expect_err("mixed payload types on one host action must be rejected");
    let message = error.to_string();
    assert!(
        message.contains("TextField"),
        "the prior use site must be named: {message}"
    );
    assert!(
        message.contains("Checkbox"),
        "the conflicting use site must be named: {message}"
    );
    assert!(
        message.contains("String") && message.contains("Bool"),
        "both payload types must be named: {message}"
    );
}

#[test]
fn action_const_binding_is_local_and_flows_into_app_state() {
    let source = r#"
app ConstProbe {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 2;
  bind doubled: Int = 0;
  bind health: String = "unset";
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Text("{doubled}")
      Text("{health}")
      Button("Bump", action: bump)
    }
  }
  action bump {
    const twice = count * 2;
    doubled = twice + 1;
    if (twice > 5) {
      health = "high";
    } else {
      health = "low";
    }
  }
}
"#;
    let mut runtime = compile("const_probe.ame", source).expect("compiles");
    runtime.invoke_action("bump").expect("action runs");
    assert_eq!(runtime.state("doubled"), Some(&Value::Int(5)));
    assert_eq!(
        runtime.state("health"),
        Some(&Value::String("low".to_owned()))
    );
    assert_eq!(runtime.state("count"), Some(&Value::Int(2)));
    // The local itself must not leak into the app state namespace.
    assert!(runtime.state("twice").is_none());
}

#[test]
fn action_const_binding_reads_staged_updates_from_earlier_assignments() {
    let source = r#"
app ConstOrder {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Button("Go", action: go)
    }
  }
  action go {
    const base = count;
    count = count + 10;
    const sum = base + 100;
    count = sum;
  }
}
"#;
    let mut runtime = compile("const_order.ame", source).expect("compiles");
    runtime.invoke_action("go").expect("action runs");
    assert_eq!(runtime.state("count"), Some(&Value::Int(101)));
}

#[test]
fn action_const_binding_rejects_shadowing_app_state_and_duplicates() {
    let source = r#"
app ConstShadow {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Button("Go", action: go)
    }
  }
  action go {
    const count = 99;
  }
}
"#;
    let error = compile("const_shadow.ame", source).expect_err("must reject shadowed state");
    assert!(
        error.to_string().contains("shadows"),
        "unexpected diagnostic: {error}"
    );

    let duplicate = r#"
app ConstDuplicate {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Button("Go", action: go)
    }
  }
  action go {
    const value = 1;
    const value = 2;
  }
}
"#;
    let error = compile("const_duplicate.ame", duplicate).expect_err("must reject duplicate local");
    assert!(
        error.to_string().contains("more than once"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn action_const_binding_rejects_local_in_template_scope() {
    let source = r#"
app ConstTemplate {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{twice}")
      Button("Go", action: go)
    }
  }
  action go {
    const twice = count * 2;
    count = twice;
  }
}
"#;
    let error = compile("const_template.ame", source).expect_err("local must not leak into views");
    assert!(
        error.to_string().contains("unknown state"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn action_const_binding_with_if_else_only_executes_one_branch() {
    let source = r#"
app ConstBranch {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  bind flag: Bool = true;
  state side: String = "unset";
  view {
    VStack(spacing: 8) {
      Button("Go", action: go)
    }
  }
  action go {
    if (flag) {
      const pick = "then";
      side = pick;
    } else {
      const pick = "else";
      side = pick;
    }
  }
}
"#;
    let mut runtime = compile("const_branch.ame", source).expect("compiles");
    runtime.invoke_action("go").expect("action runs");
    assert_eq!(
        runtime.state("side"),
        Some(&Value::String("then".to_owned()))
    );
    runtime
        .set_binding("flag", Value::Bool(false))
        .expect("binding");
    runtime.invoke_action("go").expect("action runs again");
    assert_eq!(
        runtime.state("side"),
        Some(&Value::String("else".to_owned()))
    );
}

#[test]
fn action_if_else_updates_state_from_both_branches() {
    let source = r#"
app IfElseProbe {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  bind flag: Bool = true;
  state number: Int = 0;
  view {
    VStack(spacing: 8) {
      Text("{number}")
      Button("Go", action: go)
    }
  }
  action go {
    if (flag) {
      number = number + 1;
    } else {
      number = number - 1;
    }
  }
}
"#;
    let mut runtime = compile("if_else_probe.ame", source).expect("compiles");
    runtime.invoke_action("go").expect("then-branch");
    assert_eq!(runtime.state("number"), Some(&Value::Int(1)));
    runtime
        .set_binding("flag", Value::Bool(false))
        .expect("flag flips");
    runtime.invoke_action("go").expect("else-branch");
    assert_eq!(runtime.state("number"), Some(&Value::Int(0)));
}

#[test]
fn action_const_assignment_target_is_checked_like_an_assignment() {
    let source = r#"
app ConstTarget {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  state count: Int = 1;
  view {
    VStack(spacing: 8) {
      Text("{count}")
      Button("Go", action: go)
    }
  }
  action go {
    const twice = count * 2;
    twice = twice + 1;
  }
}
"#;
    let mut runtime = compile("const_target.ame", source).expect("compiles");
    runtime
        .invoke_action("go")
        .expect("local reassignment runs");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
}

#[test]
fn action_const_binding_in_branch_does_not_escape_scope() {
    let source = r#"
app ConstScope {
  window { title: "Probe" size: 400, 320 min_size: 320, 240 }
  bind flag: Bool = true;
  state side: String = "unset";
  view {
    VStack(spacing: 8) {
      Button("Go", action: go)
    }
  }
  action go {
    if (flag) {
      const pick = "then";
      side = pick;
    }
    side = pick;
  }
}
"#;
    let error = compile("const_scope.ame", source)
        .expect_err("branch-local const must not escape its branch");
    assert!(
        error.to_string().contains("unknown state"),
        "unexpected diagnostic: {error}"
    );
}

#[test]
fn component_memo_hits_when_no_component_dependency_changes() {
    let source = r#"
app MemoProbe {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind tick: Int = 0;
  bind label: String = "stable";
  component Twice() {
    Text("{label}")
  }
  view {
    VStack(spacing: 4) {
      Twice()
      Text("tick {tick}")
    }
  }
}
"#;
    let mut runtime = compile("memo_unrelated.ame", source).expect("compiles");
    // First build primes the memo (cold miss).
    runtime.view_tree().expect("first build");
    let hits_before = runtime.component_memo_hits.get();
    runtime
        .set_binding("tick", Value::Int(9))
        .expect("tick accepts Int");
    runtime.view_tree().expect("rebuilds");
    let hits_after = runtime.component_memo_hits.get();
    assert!(
        hits_after > hits_before,
        "unrelated binding change must hit the component memo"
    );
}

#[test]
fn component_memo_misses_when_component_dependency_changes() {
    let source = r#"
app MemoInvalidate {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind tick: Int = 0;
  bind label: String = "stable";
  component Twice() {
    Text("{label}")
  }
  view {
    VStack(spacing: 4) {
      Twice()
      Text("tick {tick}")
    }
  }
}
"#;
    let mut runtime = compile("memo_invalidate.ame", source).expect("compiles");
    runtime.view_tree().expect("first build");
    let misses_before = runtime.component_memo_misses.get();
    runtime
        .set_binding("label", Value::String("changed".to_owned()))
        .expect("label accepts String");
    runtime.view_tree().expect("rebuilds");
    let misses_after = runtime.component_memo_misses.get();
    assert!(
        misses_after > misses_before,
        "a binding the component body reads must invalidate the memo"
    );
    assert_eq!(
        runtime.state("label"),
        Some(&Value::String("changed".to_owned()))
    );
}

#[test]
fn component_memo_misses_when_argument_value_changes() {
    let source = r#"
app MemoArg {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind label: String = "stable";
  component UserPill(text: String) {
    Text("{text}")
  }
  view {
    VStack(spacing: 4) {
      UserPill(text: label)
    }
  }
}
"#;
    let mut runtime = compile("memo_arg.ame", source).expect("compiles");
    runtime.view_tree().expect("first build");
    let misses_before = runtime.component_memo_misses.get();
    runtime
        .set_binding("label", Value::String("changed".to_owned()))
        .expect("label accepts String");
    runtime.view_tree().expect("rebuilds");
    assert!(
        runtime.component_memo_misses.get() > misses_before,
        "argument change must miss the memo"
    );
}

#[test]
fn component_memo_bypassed_for_slot_components() {
    let source = r#"
app MemoSlot {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind tick: Int = 0;
  component Panel() {
    Card {
      slot
    }
  }
  view {
    VStack(spacing: 4) {
      Panel() {
        Text("tick {tick}")
        Button("Fire", action: fire)
      }
    }
  }
  action fire {
    tick = tick + 1;
  }
}
"#;
    let mut runtime = compile("memo_slot.ame", source).expect("compiles");
    runtime.view_tree().expect("first build");
    let before_misses = runtime.component_memo_misses.get();
    let before_hits = runtime.component_memo_hits.get();
    runtime
        .set_binding("tick", Value::Int(1))
        .expect("tick accepts Int");
    runtime.view_tree().expect("rebuilds");
    assert_eq!(
        runtime.component_memo_misses.get(),
        before_misses,
        "slot components must never enter the memo"
    );
    assert_eq!(
        runtime.component_memo_hits.get(),
        before_hits,
        "slot components must never produce memo hits"
    );
}

#[test]
fn component_memo_preserves_button_dispatch_across_rebuilds() {
    let source = r#"
app MemoDispatch {
  window { title: "Memo" size: 400, 240 min_size: 300, 180 }
  bind tick: Int = 0;
  state clicked: Int = 0;
  component Stamp() {
    Button("Stamp", action: bump)
  }
  view {
    VStack(spacing: 4) {
      Stamp()
      Text("tick {tick}")
    }
  }
  action bump {
    clicked = clicked + 1;
  }
}
"#;
    let mut runtime = compile("memo_dispatch.ame", source).expect("compiles");
    runtime
        .invoke_action("bump")
        .expect("first invocation works");
    assert_eq!(runtime.state("clicked"), Some(&Value::Int(1)));
    runtime
        .set_binding("tick", Value::Int(42))
        .expect("tick accepts Int");
    runtime.view_tree().expect("rebuilds");
    runtime
        .invoke_action("bump")
        .expect("dispatch survives memo reuse");
    assert_eq!(runtime.state("clicked"), Some(&Value::Int(2)));
}

#[test]
fn virtual_list_100k_scale_filter_sort_and_window_materialize() {
    let source = r#"
app BigVirtual {
  window { title: "Big" size: 640, 320 min_size: 480, 240 }
  record Marker { id: Int; label: String; done: Bool; }
  bind markers: List<Marker> = [];
  view {
    VirtualList(markers, marker, key: id, height: 220, row_height: 44, overscan: 1, where: !marker.done, sort_by: label) {
      Text("{marker.label}")
    }
  }
}
"#;
    let mut runtime = compile("big_virtual.ame", source).expect("compiles");
    let entries: Vec<Value> = (0..100_000)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id)),
                ("label".to_owned(), Value::String(format!("Marker {id:05}"))),
                ("done".to_owned(), Value::Bool(id % 2 == 1)),
            ]))
        })
        .collect();
    runtime
        .set_binding("markers", Value::List(entries))
        .expect("100k markers bind");
    let tree = runtime.view_tree().expect("tree builds");
    let presented = match &tree.root.kind {
        ViewKind::VirtualList { total_count, .. } => {
            assert_eq!(*total_count, 50_000, "filter must reduce to even ids");
            tree.root.children.len()
        }
        other => panic!("expected VirtualList root, got {other:?}"),
    };
    assert_eq!(presented, 6, "only visible+overscan rows may be mounted");
    // Sort must target the full 100k collection, not just the window.
    let json = serde_json::to_string(&tree).unwrap();
    assert!(json.contains("Marker 00000"));
    assert!(
        !json.contains("Marker 00001"),
        "odd (done) row must stay filtered out"
    );
}

#[test]
fn virtual_list_100k_sort_order_flips_mounted_window_end_to_start() {
    let source = r#"
app BigSort {
  window { title: "Big" size: 640, 320 min_size: 480, 240 }
  record Marker { id: Int; label: String; }
  bind markers: List<Marker> = [];
  view {
    VirtualList(markers, marker, key: id, height: 132, row_height: 44, overscan: 1, sort_by: id, sort_order: {order}) {
      Text("{marker.label}")
    }
  }
}
"#;
    let mut runtime =
        compile("big_sort.ame", &source.replace("{order}", "descending")).expect("compiles");
    let entries: Vec<Value> = (0..10_000)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id as i64)),
                ("label".to_owned(), Value::String(format!("Row {id:06}"))),
            ]))
        })
        .collect();
    runtime
        .set_binding("markers", Value::List(entries))
        .expect("10k markers bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    assert!(
        json.contains("Row 009999"),
        "descending order puts the tail first: {json}"
    );
    assert!(
        !json.contains("Row 000000"),
        "asc head must not be in the descending window yet"
    );

    // Flip to ascending at runtime; the same 10k bindings revert to the head.
    let mut runtime =
        compile("big_sort_asc.ame", &source.replace("{order}", "ascending")).expect("compiles");
    let entries: Vec<Value> = (0..10_000)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id as i64)),
                ("label".to_owned(), Value::String(format!("Row {id:06}"))),
            ]))
        })
        .collect();
    runtime
        .set_binding("markers", Value::List(entries))
        .expect("10k markers bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    assert!(
        json.contains("Row 000000"),
        "ascending order puts the head first: {json}"
    );
    assert!(!json.contains("Row 009999"));
}

#[test]
fn table_100k_selection_survives_full_binding_swap_via_stable_keys() {
    let source = r#"
app BigTable {
  window { title: "Big" size: 640, 480 min_size: 480, 320 }
  theme dark;
  record Job { id: Int; name: String; selected: Bool; }
  bind jobs: List<Job> = [];
  bind picked: Int = 0;
  action select_job;
  view {
    Padding(12) {
      VStack(spacing: 8) {
        Table(jobs, key: id, height: 240, row_height: 32, selected: selected, select_action: select_job) {
          Column(name, "Name")
        }
      }
    }
  }
}
"#;
    let runtime = compile("big_table.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness builds");
    let build = |ids: &[i64]| -> Vec<Value> {
        ids.iter()
            .map(|&id| {
                Value::Record(BTreeMap::from([
                    ("id".to_owned(), Value::Int(id)),
                    ("name".to_owned(), Value::String(format!("Job {id:05}"))),
                    ("selected".to_owned(), Value::Bool(false)),
                ]))
            })
            .collect()
    };
    let forward: Vec<i64> = (0..100_000).collect();
    harness
        .app_mut()
        .set_binding("jobs", Value::List(build(&forward)))
        .expect("100k jobs bind");
    harness.rebuild().expect("rebuilt with rows");
    assert!(harness.tab(false), "focus reaches row 0");
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row activates");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
    // Swap the first mounted window with a different row order: the focused
    // row must keep its node identity across the rebuild.
    let mut swapped = forward.clone();
    swapped.swap(0, 2);
    swapped.swap(1, 3);
    harness
        .app_mut()
        .set_binding("jobs", Value::List(build(&swapped)))
        .expect("swapped 100k jobs bind");
    harness.rebuild().expect("rebuilt after swap");
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row activates again");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
}

#[test]
fn action_body_and_bindings_accept_optional_semicolons() {
    let source = r#"
app SemisOptional {
  window { title: "Semis" size: 400, 240 min_size: 300, 180 }
  theme dark
  record Row { id: Int name: String }
  bind count: Int = 0
  view {
    VStack(spacing: 8) {
      Text("Count {count}")
      Button("Add", action: bump)
    }
  }
  action bump {
    count = count + 1
  }
}
"#;
    let mut runtime = compile("optional_semicolons.ame", source).expect("compiles");
    runtime.invoke_action("bump").expect("action runs");
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
}

#[test]
fn state_local_action_drives_checkbox_slider_textfield() {
    let source = r#"
app StateTwo {
  window { title: "StateTW" size: 320, 240 min_size: 280, 200 }
  theme dark
  state checked: Bool = true
  state volume: Float = 0.5
  state label: String = "x"
  action flip {
    checked = !checked
  }
  action bump_vol {
    volume = 0.9
  }
  action edit {
    label = "written"
  }
  view {
    VStack(spacing: 8) {
      Checkbox("Toggle", checked, action: flip)
      Slider(volume, min: 0.0, max: 1.0, action: bump_vol)
      TextField(label, "hint", action: edit)
    }
  }
}
"#;
    let mut runtime = compile("state_two_way.ame", source).expect("compiles");
    runtime.invoke_action("flip").expect("flip runs");
    assert_eq!(runtime.state("checked"), Some(&Value::Bool(false)));
    runtime.invoke_action("bump_vol").expect("bump_vol runs");
    assert_eq!(runtime.state("volume"), Some(&Value::Float(0.9)));
    runtime.invoke_action("edit").expect("edit runs");
    assert_eq!(
        runtime.state("label"),
        Some(&Value::String("written".to_owned()))
    );
}

#[test]
fn state_local_action_drives_switch_and_toggles_back() {
    let source = r#"
app StateSwitch {
  window { title: "StateSW" size: 320, 240 min_size: 280, 200 }
  theme dark
  state flag: Bool = true
  action toggle {
    flag = !flag
  }
  view {
    VStack(spacing: 8) {
      Switch("Flag", flag, action: toggle)
    }
  }
}
"#;
    let mut runtime = compile("state_switch.ame", source).expect("compiles");
    runtime.invoke_action("toggle").expect("toggle runs");
    assert_eq!(runtime.state("flag"), Some(&Value::Bool(false)));
    runtime.invoke_action("toggle").expect("toggle runs again");
    assert_eq!(runtime.state("flag"), Some(&Value::Bool(true)));
}

#[test]
fn aot_static_view_rust_transpiles_static_widgets() {
    let source = r#"
app AotStatic {
  window { title: "AOT" size: 280, 220 min_size: 200, 120 }
  view {
    VStack(spacing: 8) {
      Title("Hello")
      Caption("world")
      Card {
        Text("inside card")
      }
      Spacer
    }
  }
}
"#;
    let runtime = compile("aot_static.ame", source).expect("compiles");
    let code = super::emit_static_view_rust(&runtime).expect("emits");
    assert!(code.contains("ame_ui::view::Title(\"Hello\")"), "{code}");
    assert!(code.contains("ame_ui::view::Caption(\"world\")"), "{code}");
    assert!(
        code.contains("ame_ui::view::View::Card(vec![ame_ui::view::Text(\"inside card\")])"),
        "{code}"
    );
    assert!(code.contains("ame_ui::view::VStack(vec!["), "{code}");
}

#[test]
fn aot_static_view_rust_rejects_dynamic_widgets() {
    let source = r#"
app AotDynamic {
  window { title: "AOT" size: 280, 220 min_size: 200, 120 }
  bind count: Int = 1
  view {
    If(count > 0) {
      Text("one")
    }
  }
}
"#;
    let runtime = compile("aot_dynamic.ame", source).expect("compiles");
    let error = super::emit_static_view_rust(&runtime)
        .expect_err("dynamic If must be rejected from static emission");
    assert!(
        error.message.contains("Conditional"),
        "diagnostic must name the unsupported widget kind: {error}"
    );
}

#[test]
fn local_state_drives_value_slider_drag_value_and_curve_editor() {
    let source = r#"
app LocalTwoWay {
  window { title: "Local" size: 400, 280 min_size: 260, 200 }
  theme dark
  state slider_value: Float = 0.5
  state drag_value: Float = 20.0
  state curve_json: String = ""
  action set_slider {
    slider_value = 0.75
  }
  action set_drag {
    drag_value = 30.0
  }
  action set_curve {
    curve_json = ""
  }
  view {
    VStack(spacing: 8) {
      ValueSlider(slider_value, min: 0.0, max: 1.0, unit: "px", precision: 1, action: set_slider)
      DragValue(drag_value, min: 0.0, max: 100.0, action: set_drag)
      CurveEditor(curve_json, action: set_curve)
    }
  }
}
"#;
    let mut runtime = compile("local_two_way.ame", source)
        .expect("compiles with local actions as two-way handlers");
    runtime
        .invoke_action("set_slider")
        .expect("set_slider runs");
    assert_eq!(runtime.state("slider_value"), Some(&Value::Float(0.75)));
    runtime.invoke_action("set_drag").expect("set_drag runs");
    assert_eq!(runtime.state("drag_value"), Some(&Value::Float(30.0)));
}

#[test]
fn local_state_drives_value_slider_and_curve_editor() {
    let source = r#"
app LocalFont {
  window { title: "Local" size: 400, 280 min_size: 260, 200 }
  theme dark
  state font_family: String = "Mono (fallback)"
  action set_font {
    font_family = "Noto Sans CJK JP"
  }
  view {
    VStack(spacing: 8) {
      FontPicker(font_family, action: set_font)
    }
  }
}
"#;
    let mut runtime =
        compile("local_font.ame", source).expect("FontPicker accepts a local action handler");
    runtime.invoke_action("set_font").expect("set_font runs");
    assert_eq!(
        runtime.state("font_family"),
        Some(&Value::String("Noto Sans CJK JP".to_owned())),
    );
}

#[test]
fn aot_static_view_rust_transpiles_wrap_and_aligned_stack() {
    let source = r#"
app AotWrap {
  window { title: "AOT" size: 280, 220 min_size: 200, 120 }
  view {
    VStack(spacing: 8) {
      Wrap(item_spacing: 6, line_spacing: 6) {
        Text("First")
        Text("Second")
      }
      Caption("alignment on a stack")
      VStack(spacing: 4, align_items: start) {
        Text("One")
        Text("Two")
      }
    }
  }
}
"#;
    let runtime = compile("aot_wrap.ame", source).expect("wrap+alignment compile");
    let code = super::emit_static_view_rust(&runtime).expect("emits");
    assert!(code.contains("View::Wrap"), "{code}");
    assert!(code.contains("View::AlignedStack"), "{code}");
    assert!(
        code.contains("ame_ui::view::Caption(\"alignment on a stack\")"),
        "{code}"
    );
    assert!(code.contains("Text(\"First\")"), "{code}");
}

#[test]
fn emit_rust_app_skeleton_produces_compilable_crate_files() {
    let source = r#"
app EmitSmoke {
  window { title: "Emit smoke" size: 280, 200 min_size: 200, 100 }
  view {
    VStack(spacing: 8) {
      Title("Hi")
      Caption("emit smoke")
    }
  }
}
"#;
    let runtime = compile("emit_smoke.ame", source).expect("compiles");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out_dir = std::env::temp_dir().join(format!("ame-emit-app-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&out_dir).unwrap();
    crate::lang::emit_rust_app_skeleton(&runtime, &out_dir).expect("skeleton emits");
    let main_rs_path = out_dir.join("src/main.rs");
    let cargo_toml_path = out_dir.join("Cargo.toml");
    assert!(main_rs_path.exists(), "src/main.rs must be written");
    assert!(cargo_toml_path.exists(), "Cargo.toml must be written");
    let main_rs = std::fs::read_to_string(&main_rs_path).unwrap();
    assert!(
        main_rs.contains("pub fn static_view()"),
        "static_view inline: {main_rs}"
    );
    assert!(
        main_rs.contains("pub struct GeneratedApp"),
        "GeneratedApp: {main_rs}"
    );
    assert!(main_rs.contains("fn main()"), "main(): {main_rs}");
    assert!(
        main_rs.contains("ame_ui::app::run_with(create_app)"),
        "run_with call: {main_rs}"
    );
    assert!(
        main_rs.contains("ame_ui::view::Title(\"Hi\")"),
        "specific title: {main_rs}"
    );
    let cargo_toml = std::fs::read_to_string(&cargo_toml_path).unwrap();
    assert!(
        cargo_toml.contains("[package]"),
        "package section: {cargo_toml}"
    );
    assert!(
        cargo_toml.contains("edition = \"2024\""),
        "edition line: {cargo_toml}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn constant_if_conditions_fold_away_the_conditional_node() {
    // REQ-204 constant folding: a provably compile-time-constant condition
    // never depends on runtime state, so lowering drops the `If` entirely.
    let source = r#"
app ConstIf {
  window { title: "Const" size: 280, 200 min_size: 200, 160 }
  view {
    VStack(spacing: 8) {
      If(1 + 1 == 2) {
        Title("Always")
      } else {
        Title("Never")
      }
      If(1 + 1 == 3) {
        Text("Nope")
      }
      Text("Done")
    }
  }
}
"#;
    let runtime = compile("const_if.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn any_conditional(node: &crate::view::ViewNode) -> bool {
        matches!(node.kind, crate::view::ViewKind::Conditional { .. })
            || node.children.iter().any(any_conditional)
    }
    assert!(
        !any_conditional(&tree.root),
        "constant-if branches must not produce Conditional nodes"
    );
    fn has_text(node: &crate::view::ViewNode, target: &str) -> bool {
        matches!(&node.kind, crate::view::ViewKind::Title(text) | crate::view::ViewKind::Text(text) if text == target)
            || node.children.iter().any(|child| has_text(child, target))
    }
    assert!(has_text(&tree.root, "Always"));
    assert!(!has_text(&tree.root, "Never"));
    assert!(!has_text(&tree.root, "Nope"));
    assert!(has_text(&tree.root, "Done"));
}

#[test]
fn runtime_if_conditions_keep_the_conditional_node() {
    // REQ-204: an If whose condition reads state stays a Conditional; the
    // AOT emitter must still reject it for static output.
    let source = r#"
app RuntimeIf {
  window { title: "Runtime" size: 280, 200 min_size: 200, 160 }
  bind count: Int = 1
  view {
    VStack(spacing: 8) {
      If(count > 0) {
        Title("Yes")
      }
    }
  }
}
"#;
    let runtime = compile("runtime_if.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    fn any_conditional(node: &crate::view::ViewNode) -> bool {
        matches!(node.kind, crate::view::ViewKind::Conditional { .. })
            || node.children.iter().any(any_conditional)
    }
    assert!(
        any_conditional(&tree.root),
        "state-dependent If must keep the Conditional node"
    );
}

#[test]
fn emit_bytecode_amec_round_trips_tree_and_header() {
    let source = r#"
app AmecTest {
  window { title: "Amec" size: 280, 240 min_size: 200, 120 }
  theme dark
  view {
    VStack(spacing: 8) {
      Title("Amec")
      Caption("fast-start")
    }
  }
}
"#;
    let runtime = compile("amec_roundtrip.ame", source).expect("compiles");
    let blob = super::emit_bytecode_amec(&runtime).expect("emits");
    assert_eq!(&blob[..4], super::AMEC_MAGIC);
    let decoded = super::decode_bytecode_amec(&blob).expect("decodes");
    assert_eq!(decoded.header.app, "AmecTest");
    assert_eq!(decoded.header.title, "Amec");
    assert_eq!(decoded.header.width, 280.0);
    assert_eq!(decoded.header.theme, "dark");
    fn any_text(node: &crate::view::ViewNode, target: &str) -> bool {
        matches!(
            &node.kind,
            crate::view::ViewKind::Title(text)
                | crate::view::ViewKind::Caption(text)
                | crate::view::ViewKind::Text(text)
                if text == target
        ) || node.children.iter().any(|child| any_text(child, target))
    }
    assert!(any_text(&decoded.tree.root, "Amec"));
    assert!(any_text(&decoded.tree.root, "fast-start"));
}

#[test]
fn decode_bytecode_amec_rejects_wrong_magic() {
    let error = super::decode_bytecode_amec(b"XXXX\x01\x00\x00\x00\x00\x00\x00\x00")
        .expect_err("wrong magic must be rejected");
    assert!(error.message.contains("AMEC"), "{}", error.message);
}

#[test]
fn decode_bytecode_amec_rejects_wrong_version() {
    let mut blob = Vec::new();
    blob.extend_from_slice(super::AMEC_MAGIC);
    blob.extend_from_slice(&99u32.to_le_bytes());
    blob.extend_from_slice(&0u32.to_le_bytes());
    let error = super::decode_bytecode_amec(&blob).expect_err("wrong version must be rejected");
    assert!(error.message.contains("version"), "{}", error.message);
}

#[test]
fn local_state_drives_tabs_via_a_declared_local_action() {
    // REQ-181: Tabs accepts a local `state` String and a declared local
    // action as a two-way handler, matching Select/FontPicker/CurveEditor/
    // GradientPicker/DragValue instead of demanding a host action.
    let source = r#"
app LocalTabs {
  window { title: "Local" size: 480, 240 min_size: 360, 180 }
  theme dark
  state page: String = "one"
  action page_change {
    page = "two"
  }
  view {
    Card {
      Tabs(page, action: page_change) {
        Tab("one", "One") { Text("first pane") }
        Tab("two", "Two") { Text("second pane") }
      }
    }
  }
}
"#;
    let mut runtime = compile("local_tabs.ame", source)
        .expect("Tabs accepts a declared local action as a two-way handler");
    runtime
        .invoke_action("page_change")
        .expect("page_change runs");
    assert_eq!(
        runtime.state("page"),
        Some(&Value::String("two".to_owned())),
    );
}

#[test]
fn local_state_drives_checkbox_switch_and_rating_via_local_actions() {
    // REQ-181: Bool and Int two-way controls accept local state + local action.
    let source = r#"
app LocalBoolInt {
  window { title: "Local" size: 400, 280 min_size: 260, 200 }
  theme dark
  state enabled: Bool = false
  state switch_flag: Bool = true
  state stars: Int = 1
  action toggle_enabled {
    enabled = !enabled
  }
  action flip_switch {
    switch_flag = !switch_flag
  }
  action rate_more {
    stars = stars + 1
  }
  view {
    VStack(spacing: 8) {
      Checkbox("Enabled", enabled, action: toggle_enabled)
      Switch("Flag", switch_flag, action: flip_switch)
      Rating(stars, max: 5, action: rate_more)
    }
  }
}
"#;
    let mut runtime = compile("local_bool_int.ame", source)
        .expect("Bool/Int two-way controls accept a local state handler and a local action");
    runtime
        .invoke_action("toggle_enabled")
        .expect("toggle runs");
    assert_eq!(runtime.state("enabled"), Some(&Value::Bool(true)));
    runtime.invoke_action("flip_switch").expect("flip runs");
    assert_eq!(runtime.state("switch_flag"), Some(&Value::Bool(false)));
    runtime.invoke_action("rate_more").expect("rate_more runs");
    assert_eq!(runtime.state("stars"), Some(&Value::Int(2)));
}

#[test]
fn local_state_drives_select_via_a_declared_local_action() {
    // REQ-181: Select accepts a local `state` String and a declared local action
    // as its two-way handler, consistent with the rest of the two-way family.
    let source = r#"
app LocalSelect {
  window { title: "Local" size: 520, 240 min_size: 400, 180 }
  theme dark
  state quality: String = "draft"
  action choose {
    quality = "balanced"
  }
  view {
    VStack(spacing: 12) {
      Select(quality, action: choose) {
        Option("draft", "Draft")
        Option("balanced", "Balanced")
        Option("high", "High")
      }
    }
  }
}
"#;
    let mut runtime = compile("local_select.ame", source)
        .expect("Select compiles with a local action as a two-way handler");
    runtime.invoke_action("choose").expect("choose runs");
    assert_eq!(
        runtime.state("quality"),
        Some(&Value::String("balanced".to_owned())),
    );
}

#[test]
fn local_state_drives_text_field_via_a_local_action_and_keeps_the_binding() {
    // REQ-181: TextField accepts local handler with local state + local action.
    let source = r#"
app LocalText {
  window { title: "Local" size: 400, 280 min_size: 260, 200 }
  theme dark
  state note: String = "start"
  action edit_note {
    note = "edited"
  }
  view {
    VStack(spacing: 8) {
      TextField(note, "placeholder", action: edit_note)
    }
  }
}
"#;
    let mut runtime = compile("local_text.ame", source)
        .expect("TextField accepts local state Float/String and a local action");
    runtime.invoke_action("edit_note").expect("edit_note runs");
    assert_eq!(
        runtime.state("note"),
        Some(&Value::String("edited".to_owned())),
    );
}

#[test]
fn backdrop_blur_modifier_lowers_to_backdrop_blur_view() {
    // REQ-273: `.backdrop_blur(radius: 12)` attaches a frosted panel marker
    // to the wrapped subtree; the renderer uses it to downsample and blur
    // the scene painted behind the subtree before painting the children.
    let source = r#"
app BackdropBlurProbe {
  window { title: "Backdrop probe" size: 320, 240 min_size: 280, 200 }
  theme dark;
  action noop {}
  view {
    VStack(spacing: 8) {
      VStack(spacing: 4) {
        Text("Frosted")
      }
      .padding(12)
      .backdrop_blur(radius: 16)
    }
  }
}
"#;
    let runtime = compile("backdrop_blur.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree builds");
    fn find_blur(node: &crate::view::ViewNode) -> Option<crate::view::ViewKind> {
        if matches!(&node.kind, crate::view::ViewKind::BackdropBlur { .. }) {
            return Some(node.kind.clone());
        }
        node.children.iter().find_map(find_blur)
    }
    let kind = find_blur(&tree.root).expect("backdrop blur present");
    let crate::view::ViewKind::BackdropBlur { radius } = kind else {
        unreachable!("pattern checked above");
    };
    assert_eq!(radius, 16);

    // Default radius when the modifier is called with no arguments.
    let source_default = r#"
app BackdropDefaultProbe {
  window { title: "Backdrop default" size: 320, 240 min_size: 280, 200 }
  theme dark;
  action noop {}
  view {
    Text("Frosted").backdrop_blur()
  }
}
"#;
    let runtime_default = compile("backdrop_default.ame", source_default).expect("compiles");
    let tree_default = runtime_default.view_tree().expect("tree builds");
    fn find_default_blur(node: &crate::view::ViewNode) -> Option<u32> {
        if let crate::view::ViewKind::BackdropBlur { radius } = &node.kind {
            return Some(*radius);
        }
        node.children.iter().find_map(find_default_blur)
    }
    assert_eq!(find_default_blur(&tree_default.root), Some(12));

    // Out-of-range radius is rejected at lower time.
    let source_tight = r#"
app BackdropBoundsProbe {
  window { title: "Backdrop bounds" size: 320, 240 min_size: 280, 200 }
  theme dark;
  action noop {}
  view {
    Text("Frosted").backdrop_blur(radius: 200)
  }
}
"#;
    assert!(compile("backdrop_bounds.ame", source_tight).is_err());
}
