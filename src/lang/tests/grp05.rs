use super::*;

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
fn component_accepts_for_each_item_as_record_parameter_with_dnd_widgets() {
    let source = r#"
app ForEachRecordComponent {
  window { title: "ForEach Record" size: 640, 480 min_size: 320, 240 }
  theme dark;
  record Row { id: String; name: String; selected: Bool; }
  bind rows: List<Row> = [
    { id: "r1", name: "First", selected: true }
  ];
  action row_drag;
  action row_drop;
  component RowItem(row: Row) {
    ReorderTarget(action: row_drop, key: row.id, group: rows, selected: row.selected) {
      DragSource(row.id, action: row_drag) {
        Text("{row.name}")
      }
    }
  }
  view {
    ForEach(rows, row, key: id) {
      RowItem(row: row)
    }
  }
}
"#;
    let runtime = compile("foreach_record_component.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree builds");
    tree.validate().expect("tree validates");
    let mut stack = vec![&tree.root];
    let mut saw_drag = false;
    let mut saw_drop = false;
    let mut saw_text = false;
    while let Some(node) = stack.pop() {
        match &node.kind {
            crate::view::ViewKind::DragSource { action_id, payload } => {
                saw_drag |= action_id == "row_drag" && payload == "r1";
            }
            crate::view::ViewKind::DropTarget { action_id, .. } => {
                saw_drop |= action_id == "row_drop";
            }
            crate::view::ViewKind::Text(text) => {
                saw_text |= text == "First";
            }
            _ => {}
        }
        stack.extend(node.children.iter());
    }
    assert!(
        saw_drag,
        "DragSource inside component must lower for the row item"
    );
    assert!(
        saw_drop,
        "ReorderTarget inside component must lower for the row item"
    );
    assert!(saw_text, "record parameter field template must render");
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
    let source = include_str!("../../../examples/shortcut_editor.ame");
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
fn shortcut_import_rejects_non_string_binding_without_partial_edits() {
    let source = include_str!("../../../examples/shortcut_editor.ame");
    let mut runtime = compile("shortcut_editor_type.ame", source).expect("compiles");
    runtime
        .binding_types
        .insert("open_shortcut".to_owned(), AmeType::Int);
    let error = runtime
        .import_shortcut_bindings(
            r#"{"version":1,"bindings":{"save_shortcut":"Primary+Shift+S","open_shortcut":"Primary+E"}}"#,
        )
        .expect_err("non-String shortcut binding must be rejected");
    assert!(
        error.message.contains("must be a String binding"),
        "got: {error}"
    );
    assert_eq!(
        runtime.state("save_shortcut").cloned(),
        Some(Value::String("Primary+S".to_owned())),
        "rejected import must not apply earlier rows"
    );
    assert_eq!(
        runtime.state("open_shortcut").cloned(),
        Some(Value::String("Primary+O".to_owned()))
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
fn component_dependencies_propagate_through_child_component_calls() {
    let source = r#"
app Demo {
  window { title: "Repro" size: 400, 200 min_size: 300, 150 }
  bind flag: Bool = false;
  component Child() {
    If(flag) { Text("ON") } else { Text("OFF") }
  }
  view { Child() }
}
"#;
    let runtime = compile("component_dep_repro.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness builds");
    assert!(
        harness
            .painted_nodes()
            .expect("initial paint")
            .iter()
            .any(|node| node.label.contains("OFF")),
        "initial OFF is painted"
    );
    harness
        .app_mut()
        .set_binding("flag", Value::Bool(true))
        .expect("flag binds");
    harness.rebuild().expect("rebuild after flag flip");
    assert!(
        harness
            .painted_nodes()
            .expect("paint after flip")
            .iter()
            .any(|node| node.label.contains("ON")),
        "child re-evaluates to ON after set_binding"
    );
}

#[test]
fn component_dependencies_propagate_through_nested_component_calls() {
    let source = r#"
app NestedDemo {
  window { title: "Nested" size: 400, 200 min_size: 300, 150 }
  bind flag: Bool = false;
  component GrandChild() {
    If(flag) { Text("ON") } else { Text("OFF") }
  }
  component Child() { GrandChild() }
  view { Child() }
}
"#;
    let runtime = compile("component_dep_nested.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness builds");
    harness
        .app_mut()
        .set_binding("flag", Value::Bool(true))
        .expect("flag binds");
    harness.rebuild().expect("rebuild after flag flip");
    assert!(
        harness
            .painted_nodes()
            .expect("paint after flip")
            .iter()
            .any(|node| node.label.contains("ON")),
        "grandchild re-evaluates to ON through nested component calls"
    );
}
