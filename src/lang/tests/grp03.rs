use super::*;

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
fn text_expression_with_size_argument_lowers_sized_text() {
    let source = r#"
app TextExpressionSize {
  window { title: "Text size" size: 640, 480 min_size: 400, 300 }
  bind message: String = "こんにちは";
  view {
    Padding(12) {
      VStack(spacing: 8) {
        Text(message, size: 13)
        Text(message)
      }
    }
  }
}
"#;
    let runtime = compile("text_expression_size.ame", source)
        .expect("a variable first argument with a literal size must compile");
    fn find_sized(node: &crate::view::ViewNode) -> Option<(&String, u32)> {
        if let crate::view::ViewKind::TextSized { text, size, .. } = &node.kind {
            return Some((text, *size));
        }
        node.children.iter().find_map(find_sized)
    }
    let tree = runtime.view_tree().expect("the view tree must lower");
    let (text, size) = find_sized(&tree.root)
        .expect("the sized expression text must lower to a TextSized view");
    assert_eq!(text, "こんにちは");
    assert_eq!(size, 13);
}

#[test]
fn line_comments_between_widgets_do_not_break_the_list() {
    let source = r#"
app WidgetListComments {
  window { title: "Comments" size: 640, 480 min_size: 400, 300 }
  view {
    Padding(12) {
      VStack(spacing: 8) {
        // a standalone comment between widgets
        Text("最初") // trailing comment
        // another standalone comment
        Text("次")
      }
    }
  }
}
"#;
    let runtime = compile("widget_list_comments.ame", source)
        .expect("comments inside widget lists must be ignored by the lexer");
    let tree = runtime.view_tree().unwrap();
    fn texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) | crate::view::ViewKind::Title(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            texts(child, out);
        }
    }
    let mut found = Vec::new();
    texts(&tree.root, &mut found);
    assert_eq!(found, ["最初", "次"]);
}

#[test]
fn component_action_parameter_wires_the_call_sites_action() {
    let source = r#"
app ActionParam {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  state count: Int = 0;
  component PillButton(on_press: Action) {
    Button("押す", action: on_press)
  }
  view {
    Padding(12) {
      VStack(spacing: 8) {
        PillButton(on_press: increment)
        PillButton(on_press: decrement)
      }
    }
  }
  action increment {
    count = count + 1;
  }
  action decrement {
    count = count - 1;
  }
}
"#;
    let mut runtime = compile("action_param.ame", source)
        .expect("an Action component parameter with declared actions must compile");
    let tree = runtime.view_tree().expect("the view tree must lower");
    fn button_ids(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Button { action_id, .. } = &node.kind {
            out.push(action_id.as_deref().unwrap_or("<none>").to_owned());
        }
        for child in &node.children {
            button_ids(child, out);
        }
    }
    let mut ids = Vec::new();
    button_ids(&tree.root, &mut ids);
    assert_eq!(ids, ["increment", "decrement"]);
    runtime.invoke_action("increment").unwrap();
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
}

#[test]
fn component_action_parameter_rejects_an_unknown_action() {
    let source = r#"
app ActionParamUnknown {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  component PillButton(on_press: Action) {
    Button("押す", action: on_press)
  }
  view {
    PillButton(on_press: no_such_action)
  }
}
"#;
    let error = compile("action_param_unknown.ame", source)
        .expect_err("an Action argument must name a declared or host action");
    assert!(
        error.to_string().contains("unknown action `no_such_action`"),
        "diagnostic must point at the unknown action name; got {error}"
    );
}

#[test]
fn component_action_parameter_rejects_a_value_expression() {
    let source = r#"
app ActionParamValue {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  bind label_text: String = "作成";
  action create;
  component PillButton(on_press: Action) {
    Button("押す", action: on_press)
  }
  view {
    PillButton(on_press: "create")
  }
}
"#;
    let error = compile("action_param_value.ame", source)
        .expect_err("an Action argument must be a bare action name");
    assert!(
        error.to_string().contains("expects Action: pass an action name"),
        "diagnostic must reject expression-valued Action arguments; got {error}"
    );
}

#[test]
fn action_parameter_cannot_be_optional_and_action_cannot_be_a_state_type() {
    let optional_source = r#"
app ActionOptional {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  action noop;
  component PillButton(on_press: Action?) {
    Button("押す", action: on_press)
  }
  view {
    PillButton(on_press: noop)
  }
}
"#;
    let error = compile("action_optional.ame", optional_source)
        .expect_err("Action parameters cannot be optional");
    assert!(
        error.to_string().contains("cannot be optional"),
        "diagnostic must reject `Action?`; got {error}"
    );

    let state_source = r#"
app ActionState {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  state handler: Action = "noop";
  view {
    Text("x")
  }
}
"#;
    let error =
        compile("action_state.ame", state_source).expect_err("Action is not a state type");
    assert!(
        error.to_string().contains("unknown state type `Action`"),
        "diagnostic must reject Action state declarations; got {error}"
    );
}

#[test]
fn action_parameter_passes_through_nested_components() {
    let source = r#"
app ActionParamNested {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  action outer_action;
  component Inner(on_press: Action) {
    Button("内側", action: on_press)
  }
  component Outer(on_press: Action) {
    Inner(on_press: on_press)
  }
  view {
    Outer(on_press: outer_action)
  }
}
"#;
    let runtime = compile("action_param_nested.ame", source)
        .expect("an Action parameter passed through nested components must compile");
    let tree = runtime.view_tree().expect("the view tree must lower");
    fn button_id(node: &crate::view::ViewNode) -> Option<String> {
        if let crate::view::ViewKind::Button { action_id, .. } = &node.kind {
            return action_id.clone();
        }
        node.children.iter().find_map(button_id)
    }
    assert_eq!(
        button_id(&tree.root).as_deref(),
        Some("outer_action"),
        "the innermost button must carry the outermost call site's action"
    );
}

#[test]
fn action_parameter_shadows_a_same_named_app_action_in_the_body() {
    let source = r#"
app ActionParamShadow {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  action on_press;
  component Pill(on_press: Action) {
    Button("影", action: on_press)
  }
  view {
    Pill(on_press: on_press)
  }
}
"#;
    let runtime = compile("action_param_shadow.ame", source)
        .expect("a parameter shadowing a same-named app action must compile");
    let tree = runtime.view_tree().unwrap();
    fn button_id(node: &crate::view::ViewNode) -> Option<String> {
        if let crate::view::ViewKind::Button { action_id, .. } = &node.kind {
            return action_id.clone();
        }
        node.children.iter().find_map(button_id)
    }
    // The parameter wins: the call site passes the same-named app action, so
    // both readings agree here — and the wire resolves to the caller's action.
    assert_eq!(button_id(&tree.root).as_deref(), Some("on_press"));
}
