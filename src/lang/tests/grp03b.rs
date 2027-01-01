use super::*;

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
    assert!(diagnostic.message.contains("button tone/variant must be"));
    assert_eq!(diagnostic.source, "invalid_button.ame");
}

#[test]
fn typed_conditional_expressions_work_on_button_and_icon_button_enum_args() {
    let source = r#"
app ConditionalEnumArgs {
  window { title: "Buttons" size: 640, 480 min_size: 400, 300 }
  state selected: Bool = false;
  state compact: Bool = false;
  state count: Int = 1;
  action select {
    selected = !selected;
    compact = !compact;
  }
  view {
    VStack(spacing: 8) {
      Button("Selected", action: select, tone: selected ? primary : ghost, size: compact ? small : large)
      IconButton("check", action: select, tone: selected ? secondary : destructive, size: compact ? small : regular)
    }
  }
}
"#;
    let mut runtime = compile("conditional_enum_args.ame", source).unwrap();
    let initial = runtime.view_tree().unwrap();
    assert!(matches!(
        initial.root.children[0].kind,
        crate::view::ViewKind::Button {
            tone: ButtonTone::Ghost,
            size: ButtonSize::Large,
            ..
        }
    ));
    assert!(matches!(
        initial.root.children[1].kind,
        crate::view::ViewKind::Button {
            tone: ButtonTone::Destructive,
            size: ButtonSize::Regular,
            ..
        }
    ));

    runtime.invoke_action("select").unwrap();
    let toggled = runtime.view_tree().unwrap();
    assert!(matches!(
        toggled.root.children[0].kind,
        crate::view::ViewKind::Button {
            tone: ButtonTone::Primary,
            size: ButtonSize::Small,
            ..
        }
    ));
    assert!(matches!(
        toggled.root.children[1].kind,
        crate::view::ViewKind::Button {
            tone: ButtonTone::Secondary,
            size: ButtonSize::Small,
            ..
        }
    ));

    let invalid_tone = source.replace("selected ? primary : ghost", "selected ? primary : neon");
    let err = compile("invalid_cond_tone.ame", &invalid_tone).unwrap_err();
    assert!(err.message.contains("button tone/variant must be"));

    let invalid_size = source.replace("compact ? small : large", "compact ? small : huge");
    let err = compile("invalid_cond_size.ame", &invalid_size).unwrap_err();
    assert!(err.message.contains("button size must be"));

    let non_bool_cond = source.replace("selected ? primary : ghost", "count ? primary : ghost");
    let err = compile("non_bool_cond.ame", &non_bool_cond).unwrap_err();
    assert!(err.message.contains("Bool"));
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
    let (text, size) =
        find_sized(&tree.root).expect("the sized expression text must lower to a TextSized view");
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
fn named_svg_assets_are_reusable_across_sizes_and_tints() {
    let source = r##"
app SvgAssets {
  window { title: "SvgAssets" size: 640, 480 min_size: 400, 300 }
  svg HomeIcon = "<svg viewBox=\"0 0 24 24\"><path d=\"M3 12l9-9 9 9\"/></svg>";
  const BADGE_ICON: String = "<svg viewBox=\"0 0 16 16\"><circle cx=\"8\" cy=\"8\" r=\"6\"/></svg>";
  state accent: String = "#38BDF8";
  view {
    VStack(spacing: 8) {
      SvgAsset(HomeIcon, size: 20)
      SvgAsset(HomeIcon, size: 32, color: accent)
      SvgAsset(HomeIcon, width: 40, height: 18, primary: "#FF0000", secondary: "#00FF00")
      SvgAsset(BADGE_ICON, size: 24)
      Svg(BADGE_ICON, 24, 24)
      Svg("<svg viewBox=\"0 0 16 16\"><rect width=\"16\" height=\"16\"/></svg>", 16, 16)
    }
  }
}
"##;
    let runtime = compile("svg_assets.ame", source).unwrap();
    let tree = runtime.view_tree().unwrap();
    assert_eq!(tree.root.children.len(), 6);

    assert!(matches!(
        &tree.root.children[0].kind,
        crate::view::ViewKind::Svg {
            width: 20,
            height: 20,
            primary: None,
            secondary: None,
            ..
        }
    ));
    assert!(matches!(
        &tree.root.children[1].kind,
        crate::view::ViewKind::Svg {
            width: 32,
            height: 32,
            primary: Some(p),
            secondary: None,
            ..
        } if p == "#38BDF8"
    ));
    assert!(matches!(
        &tree.root.children[2].kind,
        crate::view::ViewKind::Svg {
            width: 40,
            height: 18,
            primary: Some(p),
            secondary: Some(s),
            ..
        } if p == "#FF0000" && s == "#00FF00"
    ));
    assert!(matches!(
        &tree.root.children[3].kind,
        crate::view::ViewKind::Svg {
            width: 24,
            height: 24,
            ..
        }
    ));
    assert!(matches!(
        &tree.root.children[4].kind,
        crate::view::ViewKind::Svg {
            width: 24,
            height: 24,
            ..
        }
    ));
    assert!(matches!(
        &tree.root.children[5].kind,
        crate::view::ViewKind::Svg {
            width: 16,
            height: 16,
            ..
        }
    ));

    let missing = source.replace(
        "SvgAsset(HomeIcon, size: 20)",
        "SvgAsset(MissingIcon, size: 20)",
    );
    let err = compile("missing_svg_asset.ame", &missing).unwrap_err();
    assert!(err.message.contains("unknown SVG asset"));

    let conflict_dim = source.replace(
        "SvgAsset(HomeIcon, size: 20)",
        "SvgAsset(HomeIcon, size: 20, width: 24)",
    );
    let err = compile("conflict_dim.ame", &conflict_dim).unwrap_err();
    assert!(
        err.message
            .contains("conflicts with an earlier dimension option")
    );
}

#[test]
fn state_path_and_binding_handle_update_runtime_bindings_in_o1() {
    let source = r#"
app HandleBinding {
  window { title: "Handle" size: 640, 480 min_size: 400, 300 }
  bind opacity: Float = 0.25;
  view { Text("Opacity: {opacity}") }
}
"#;
    let mut runtime = compile("handle_binding.ame", source).unwrap();
    let path = crate::retained_tree::StatePath::from_dotted("opacity");
    let handle = runtime.resolve_state_path(&path).expect("binding handle");
    assert_eq!(
        runtime.get_binding_by_handle(handle),
        Some(&Value::Float(0.25))
    );
    assert!(
        !runtime
            .set_binding_by_handle(handle, Value::Float(0.25))
            .unwrap()
    );
    assert!(
        runtime
            .set_binding_by_handle(handle, Value::Float(0.75))
            .unwrap()
    );
    assert_eq!(
        runtime.get_binding_by_handle(handle),
        Some(&Value::Float(0.75))
    );
    let tree = runtime.view_tree().unwrap();
    assert!(matches!(&tree.root.kind, crate::view::ViewKind::Text(t) if t == "Opacity: 0.75"));
}

#[test]
fn action_state_updates_refresh_binding_arena_handles() {
    let source = r#"
app ActionArenaProbe {
  window { title: "Arena" size: 640, 480 min_size: 400, 300 }
  bind count: Int = 0;
  action bump { count = 1; }
  view { Text("count: {count}") }
}
"#;
    let mut runtime = compile("action_arena_probe.ame", source).unwrap();
    let path = crate::retained_tree::StatePath::from_dotted("count");
    let handle = runtime.resolve_state_path(&path).expect("binding handle");
    assert_eq!(runtime.get_binding_by_handle(handle), Some(&Value::Int(0)));
    runtime.invoke_action("bump").expect("action runs");
    assert_eq!(
        runtime.get_binding_by_handle(handle),
        Some(&Value::Int(1)),
        "action state update must refresh binding arena"
    );
    assert!(
        runtime
            .set_binding_by_handle(handle, Value::Int(0))
            .unwrap(),
        "stale arena value must not swallow the host write"
    );
    assert_eq!(runtime.binding("count"), Some(&Value::Int(0)));
}
