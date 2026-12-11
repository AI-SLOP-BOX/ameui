use super::*;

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
    let source = include_str!("../../../examples/saved_searches_runtime.ame");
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
fn virtual_list_inside_memoized_component_reflects_host_window_push() {
    // REQ-231: a component body that lowers to a windowed VirtualList must not
    // be memoized — a host range push does not bump binding generations, so a
    // stale memo hit would replay rows from the old window.
    let source = r#"
app MemoWindow {
  window { title: "MemoWindow" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  component RowList() {
    VirtualList(rows, row, key: id, height: 200, row_height: 20, overscan: 1) { Text(row.label) }
  }
  view { RowList() }
}
"#;
    let mut runtime = compile("memo_window.ame", source).expect("compiles");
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
    fn find_list(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(node.kind, ViewKind::VirtualList { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_list)
    }
    let first = runtime.view_tree().expect("first tree");
    let first_list = find_list(&first.root).expect("virtual list lowered");
    assert!(matches!(
        first_list.kind,
        ViewKind::VirtualList { start_index: 0, .. }
    ));

    crate::app::App::set_virtual_list_ranges(
        &mut runtime,
        &HashMap::from([("ame-vl-0-0".to_owned(), 400..411)]),
    );
    let windowed = runtime.view_tree().expect("tree after window push");
    let list = find_list(&windowed.root).expect("virtual list still lowered");
    assert!(
        matches!(
            list.kind,
            ViewKind::VirtualList {
                start_index: 400,
                ..
            }
        ),
        "memoized component must reflect the host window push (REQ-231), got {:?}",
        list.kind
    );
    assert!(format!("{:?}", list.children[0].identity).contains("400"));
}

#[test]
fn virtual_list_without_grid_options_lowers_with_grid_none() {
    let source = r#"
app ListPlain {
  window { title: "Plain" size: 480, 320 min_size: 240, 160 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [{ id: 1, label: "One" }];
  view { VirtualList(rows, row, key: id, height: 200, row_height: 40, overscan: 1) { Text(row.label) } }
}
"#;
    let runtime = compile("plain_vl.ame", source).expect("valid source");
    let tree = runtime.view_tree().expect("tree builds");
    assert!(matches!(
        tree.root.kind,
        ViewKind::VirtualList { grid: None, .. }
    ));
}

#[test]
fn stack_and_wrap_reject_spacing_over_16384() {
    let stack_src = r#"
app HugeStack {
  window { title: "T" size: 400, 300 min_size: 200, 150 }
  view { VStack(spacing: 16385) { Text("hi") } }
}
"#;
    let err = compile("huge_stack.ame", stack_src)
        .expect_err("Stack spacing > 16384 must fail")
        .to_string();
    assert!(
        err.contains("16384"),
        "expected 16384 limit diagnostic, got: {err}"
    );

    let wrap_src = r#"
app HugeWrap {
  window { title: "T" size: 400, 300 min_size: 200, 150 }
  view { Wrap(item_spacing: 16385, line_spacing: 4) { Text("hi") } }
}
"#;
    let err = compile("huge_wrap.ame", wrap_src)
        .expect_err("Wrap spacing > 16384 must fail")
        .to_string();
    assert!(
        err.contains("16384"),
        "expected 16384 limit diagnostic, got: {err}"
    );
}
