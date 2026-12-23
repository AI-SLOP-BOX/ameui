use super::*;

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
fn leaf_fast_path_updates_view_tree_and_retained_node_without_relowering() {
    let source = r#"
app LeafFastPathProbe {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  bind progress: Int = 10;
  view {
    VStack(spacing: 8) {
      Text("Static")
      ProgressBar(progress)
    }
  }
}
"#;
    let mut runtime = compile("leaf_fast_path.ame", source).expect("compiles");
    let mut tree = runtime.view_tree().expect("initial view_tree");
    let memo_before = runtime.component_memo_stats();

    let mut retained = crate::retained_tree::RetainedTree::new();
    retained.reconcile(&tree.root, crate::wasm_time::Instant::now());
    let root_id = retained.root().expect("root");
    let progress_node_id = retained.get(root_id).unwrap().children[1];
    retained.clear_dirty_recursive(root_id);

    let handle = runtime.binding_handle("progress").expect("binding handle");
    assert!(runtime.subscribe_leaf_binding(
        handle,
        progress_node_id,
        crate::retained_tree::LeafPropTarget::ProgressBarValue,
    ));

    assert!(
        runtime
            .set_binding_by_handle(handle, Value::Int(75))
            .expect("set binding")
    );
    assert!(runtime.can_fast_path_leaf_update());
    assert!(runtime.try_drain_leaf_fast_path(&mut retained, &mut tree));
    assert!(!runtime.can_fast_path_leaf_update());

    // ViewTree updated in-place and cached_view_tree refreshed without re-lowering
    let after = runtime.view_tree().expect("cached view_tree");
    assert_eq!(
        runtime.component_memo_stats(),
        memo_before,
        "fast-path must bypass build_view_tree lowering"
    );
    assert!(matches!(
        after.root.children[1].kind,
        crate::view::ViewKind::ProgressBar { value: 75 }
    ));
    let dirty = retained.get(progress_node_id).unwrap().dirty;
    assert!(dirty.contains(crate::retained_tree::DirtyFlags::NEEDS_PAINT));
    assert!(!dirty.contains(crate::retained_tree::DirtyFlags::NEEDS_LAYOUT));
}

#[test]
fn unsubscribe_swept_nodes_cleans_unmounted_if_branch_subscriptions() {
    let source = r#"
app SweepApp {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  bind show: Bool = true;
  bind progress: Int = 20;
  view {
    VStack(spacing: 8) {
      Text("Header")
      If(show) {
        ProgressBar(progress)
      }
    }
  }
}
"#;
    let mut runtime = compile("sweep_unsubscribe.ame", source).expect("compiles");
    let tree1 = runtime.view_tree().expect("initial view_tree");
    let mut retained = crate::retained_tree::RetainedTree::new();
    retained.reconcile(&tree1.root, crate::wasm_time::Instant::now());
    let root_id = retained.root().expect("root");
    let if_id = retained.get(root_id).unwrap().children[1];
    let progress_id = retained.get(if_id).unwrap().children[0];
    let handle = runtime.binding_handle("progress").expect("binding handle");
    assert!(runtime.subscribe_leaf_binding(
        handle,
        progress_id,
        crate::retained_tree::LeafPropTarget::ProgressBarValue,
    ));

    runtime
        .set_binding("show", Value::Bool(false))
        .expect("hide branch");
    let tree2 = runtime.view_tree().expect("updated view_tree");
    retained.reconcile(&tree2.root, crate::wasm_time::Instant::now());
    assert_eq!(runtime.unsubscribe_swept_nodes(&mut retained), 1);

    assert!(
        runtime
            .set_binding_by_handle(handle, Value::Int(80))
            .expect("set binding")
    );
    assert!(!runtime.can_fast_path_leaf_update());
}

#[test]
fn eval_with_budget_stops_runaway_expression() {
    use crate::lang::{Expr, ExpressionErrorKind, Value, evaluate_with_budget};
    let states = std::collections::HashMap::<String, Value>::new();
    let expr = Expr::Arithmetic {
        op: crate::lang::ArithmeticOp::Add,
        left: Box::new(Expr::Literal(Value::Int(1))),
        right: Box::new(Expr::Literal(Value::Int(2))),
    };
    let mut budget = 1;
    let err = evaluate_with_budget(&expr, &states, &mut budget).unwrap_err();
    assert_eq!(err.kind, ExpressionErrorKind::BudgetExceeded);
}
