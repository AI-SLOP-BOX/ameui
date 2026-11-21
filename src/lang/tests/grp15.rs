use super::*;

#[test]
fn ame_static_block_lowers_into_retained_scene_marker() {
    // REQ-386: the `static { ... }` DSL block lowers to a real Static node.
    let source = r#"
app StaticDsl {
  window { title: "StaticDsl" size: 400, 240 min_size: 240, 160 }
  view {
    VStack(spacing: 8) {
      static {
        Card { Text("retained") }
      }
      Text("live")
    }
  }
}
"#;
    let runtime = compile("static_dsl.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree builds");
    fn has_static(node: &crate::view::ViewNode) -> bool {
        matches!(node.kind, crate::view::ViewKind::Static) || node.children.iter().any(has_static)
    }
    assert!(
        has_static(&tree.root),
        "static block must lower to a Static node (REQ-386)"
    );
}

#[test]
fn req473_virtual_list_empty_slot_renders_only_when_empty() {
    let source = r#"
app EmptySlotProbe {
  window { title: "EmptySlot" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view {
    VirtualList(rows, row, key: id, height: 200, row_height: 24, overscan: 1, empty: Text("No rows yet")) {
      Text(row.label)
    }
  }
}
"#;
    fn collect_texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            collect_texts(child, out);
        }
    }

    // Empty source list: the empty-state text must appear in the lowered tree.
    let empty_runtime =
        compile("empty_slot_empty.ame", source).expect("empty slot source compiles");
    let empty_tree = empty_runtime.view_tree().expect("empty tree builds");
    let mut empty_texts = Vec::new();
    collect_texts(&empty_tree.root, &mut empty_texts);
    assert!(
        empty_texts.iter().any(|text| text == "No rows yet"),
        "empty list must render the empty widget's content: {empty_texts:?}"
    );

    // Non-empty source list: the empty-state text must not appear.
    let non_empty_source = source.replace(
        "bind rows: List<Row> = [];",
        "bind rows: List<Row> = [{ id: 1, label: \"A row\" }];",
    );
    let non_empty_runtime = compile("empty_slot_nonempty.ame", &non_empty_source)
        .expect("non-empty slot source compiles");
    let non_empty_tree = non_empty_runtime
        .view_tree()
        .expect("non-empty tree builds");
    let mut non_empty_texts = Vec::new();
    collect_texts(&non_empty_tree.root, &mut non_empty_texts);
    assert!(
        !non_empty_texts.iter().any(|text| text == "No rows yet"),
        "non-empty list must not render the empty widget's content: {non_empty_texts:?}"
    );
    assert!(
        non_empty_texts.iter().any(|text| text == "A row"),
        "non-empty list must still render its rows: {non_empty_texts:?}"
    );
}

#[test]
fn unknown_dot_modifier_is_a_diagnostic_not_a_panic() {
    // REQ-484: unknown .modifier() names must be a normal diagnostic, never an
    // internal panic (the parser worker converts panics to a distinct message).
    for modifier in [
        "unknown_mod",
        "max_lines",
        "clip",
        "z_index",
        "accessibility_name",
    ] {
        let source = format!(
            "app UnknownMod {{ window {{ title: \"U\" size: 400, 200 min_size: 240, 160 }} view {{ Text(\"Hello\").{modifier}() }} }}"
        );
        let result = compile("unknown_mod.ame", &source);
        match result {
            Ok(_) => panic!(".{modifier}() should not compile"),
            Err(diagnostic) => {
                let message = format!("{diagnostic:?}");
                assert!(
                    !message.contains("panicked"),
                    ".{modifier}() must not panic: {message}"
                );
                assert!(
                    message.contains("modifier"),
                    ".{modifier}() must report an unknown modifier: {message}"
                );
            }
        }
    }
}

/// REQ-492 pin: a host-owned `Float` binding handed to a Slider can carry a
/// value outside the declared range (a stale config value, or a value written
/// mid-animation). Lowering must sanitize the value given to the view tree
/// instead of failing the whole tree build, while leaving the binding itself
/// untouched. The bound value is read from `states` at lowering time, so a
/// bad initial literal or a later host write both flow through the same path.
#[test]
fn slider_binding_outside_range_is_clamped_at_lowering() {
    fn slider_value(tree: &ViewTree) -> f32 {
        fn find(node: &crate::view::ViewNode) -> Option<f32> {
            if let ViewKind::Slider { value, .. } = &node.kind {
                return Some(*value);
            }
            node.children.iter().find_map(find)
        }
        find(&tree.root).expect("lowered tree contains a Slider")
    }

    fn source(value: &str) -> String {
        format!(
            r#"
app SliderClampProbe {{
  window {{ title: "P" size: 400, 200 min_size: 240, 140 }}
  bind x: Float = {value};
  view {{
    Slider(x, min: 0.0, max: 1.0)
  }}
}}
"#
        )
    }

    // Above the maximum: the tree still builds and the lowered value lands
    // inside [0, 1] (the binding itself remains 999.0).
    let runtime = compile("slider_over.ame", &source("999.0")).expect("over-range compiles");
    let tree = runtime.view_tree().expect("over-range tree builds");
    let clamped = slider_value(&tree);
    assert!(
        clamped.is_finite() && (0.0..=1.0).contains(&clamped),
        "over-range Slider value must be clamped into [0, 1], got {clamped}"
    );
    assert_eq!(
        runtime.state("x"),
        Some(&Value::Float(999.0)),
        "the binding itself must stay unchanged"
    );

    // Below the minimum: same clamp-on-lower behaviour.
    let runtime = compile("slider_under.ame", &source("-5.0")).expect("under-range compiles");
    let tree = runtime.view_tree().expect("under-range tree builds");
    let clamped = slider_value(&tree);
    assert!(
        clamped.is_finite() && (0.0..=1.0).contains(&clamped),
        "under-range Slider value must be clamped into [0, 1], got {clamped}"
    );

    // Non-finite (NaN): the view tree must still build with a finite, in-range
    // fallback value. Set the state directly because `set_binding` intentionally
    // rejects non-finite numbers before they can reach lowering.
    let mut runtime = compile("slider_nan.ame", &source("0.25")).expect("nan source compiles");
    runtime
        .states
        .insert("x".to_owned(), Value::Float(f64::NAN));
    runtime.invalidate_view_tree();
    let tree = runtime.view_tree().expect("NaN tree builds");
    let clamped = slider_value(&tree);
    assert!(
        clamped.is_finite() && (0.0..=1.0).contains(&clamped),
        "NaN Slider value must fall back into [0, 1], got {clamped}"
    );
}

/// REQ-487 pin: a host-owned `String` binding handed to a ColorPicker can hold
/// an arbitrary string ("not-a-color"). Lowering must sanitize the color given
/// to the view tree instead of failing the whole tree build (the headless
/// `amec measure` layout failure), while leaving the binding itself untouched.
#[test]
fn color_picker_invalid_color_string_falls_back_at_lowering() {
    fn picker_color(tree: &ViewTree) -> String {
        fn find(node: &crate::view::ViewNode) -> Option<String> {
            if let ViewKind::ColorPicker { color, .. } = &node.kind {
                return Some(color.clone());
            }
            node.children.iter().find_map(find)
        }
        find(&tree.root).expect("lowered tree contains a ColorPicker")
    }

    fn source(color: &str) -> String {
        format!(
            r#"
app ColorPickerBadProbe {{
  window {{ title: "P" size: 400, 200 min_size: 240, 140 }}
  bind col: String = "{color}";
  view {{
    ColorPicker(col)
  }}
}}
"#
        )
    }

    // Invalid literal: check passes, and lowering must still build a tree whose
    // picker color is a valid #RRGGBB (the binding itself remains unchanged).
    let runtime = compile("color_picker_bad.ame", &source("not-a-color"))
        .expect("invalid color literal still compiles");
    let tree = runtime
        .view_tree()
        .expect("invalid color must not fail the tree build");
    let fallback = picker_color(&tree);
    assert!(
        crate::view::is_valid_hex_color(&fallback),
        "invalid ColorPicker string must fall back to a valid #RRGGBB color, got {fallback}"
    );
    assert_eq!(
        runtime.state("col"),
        Some(&Value::String("not-a-color".to_owned())),
        "the binding itself must stay unchanged"
    );

    // A valid color must pass through byte-for-byte unchanged.
    let runtime = compile("color_picker_valid.ame", &source("#3355FF"))
        .expect("valid color literal compiles");
    let tree = runtime.view_tree().expect("valid color tree builds");
    assert_eq!(
        picker_color(&tree),
        "#3355FF",
        "a valid #RRGGBB color must pass through unchanged"
    );
}

/// REQ-469 pin: the `.ame` MenuBar DSL must lower through the existing
/// `crate::view::MenuBar` Rust API into real view-tree menu nodes (a labelled
/// menu header button plus one context-menu item per declared action).
#[test]
fn req469_menubar_dsl_lowers_to_view_tree_menu_nodes() {
    let source = r#"
app MenuBarDsl {
  window { title: "MenuBarDsl" size: 640, 480 min_size: 320, 240 }
  action new;
  action open;
  view {
    MenuBar {
      MenuBarMenu("File") {
        MenuBarItem("New", action: new)
        MenuBarItem("Open", action: open)
      }
    }
  }
}
"#;
    let runtime = compile("menubar_dsl.ame", source).expect("MenuBar DSL compiles");
    let tree = runtime.view_tree().expect("view tree builds");

    fn find_menu_bar(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if node
            .accessibility
            .as_ref()
            .and_then(|properties| properties.name.as_deref())
            == Some("MenuBar")
        {
            return Some(node);
        }
        node.children.iter().find_map(find_menu_bar)
    }
    fn collect_menu_facts(
        node: &crate::view::ViewNode,
        headers: &mut Vec<String>,
        items: &mut Vec<(String, String)>,
    ) {
        if let ViewKind::Button { label, .. } = &node.kind {
            headers.push(label.clone());
        }
        if let ViewKind::ContextMenu { items: menu_items } = &node.kind {
            items.extend(
                menu_items
                    .iter()
                    .map(|item| (item.label.clone(), item.action_id.clone())),
            );
        }
        for child in &node.children {
            collect_menu_facts(child, headers, items);
        }
    }

    let bar = find_menu_bar(&tree.root).expect("MenuBar node is present in the view tree");
    assert!(matches!(bar.kind, ViewKind::HStack));
    let mut headers = Vec::new();
    let mut items = Vec::new();
    collect_menu_facts(bar, &mut headers, &mut items);
    assert_eq!(headers, vec!["File".to_owned()], "menu header label");
    assert_eq!(
        items,
        vec![
            ("New".to_owned(), "new".to_owned()),
            ("Open".to_owned(), "open".to_owned()),
        ],
        "context-menu item labels and action ids"
    );

    // Menu item actions are validated just like any other widget action.
    let invalid = source.replace("  action open;\n", "");
    let diagnostic = compile("menubar_invalid.ame", &invalid)
        .expect_err("undeclared MenuBarItem action is rejected");
    assert!(
        diagnostic
            .message
            .contains("MenuBarItem requires declared action `open`"),
        "expected a MenuBar action diagnostic, got {}",
        diagnostic.message
    );
}

#[test]
fn req471_gradient_picker_rejects_css_color_first_form_at_check() {
    // REQ-471: the CSS-like "color position%" stop order is ambiguous with the
    // DSL's canonical "<pos>% #RRGGBB" form. A static initializer using it must
    // be rejected at check time with a diagnostic that names the expected form.
    const BAD_GRADIENT: &str = "linear-gradient(90deg, #ff0000 0%, #0000ff 100%)";
    const GOOD_GRADIENT: &str = "linear-gradient(90deg, 0% #ff0000, 100% #0000ff)";
    let source = format!(
        r#"
app GradientFormatBase {{
  window {{ title: "GradientFormatBase" size: 480, 200 min_size: 320, 160 }}
  bind grad: String = "{BAD_GRADIENT}";
  action gradient_changed;
  view {{
    GradientPicker(grad, action: gradient_changed)
  }}
}}
"#
    );

    let diagnostic = compile("gradient_ambiguous.ame", &source)
        .expect_err("ambiguous CSS-like gradient must fail check/compile");
    assert!(
        diagnostic.message.contains("linear-gradient"),
        "diagnostic must name the gradient format: {}",
        diagnostic.message
    );
    assert!(
        diagnostic.message.contains("<angle>deg") && diagnostic.message.contains("% #RRGGBB"),
        "diagnostic must spell out the expected compact format, got: {}",
        diagnostic.message
    );

    // The canonical compact form still compiles and lowers to a picker.
    let valid_source = source.replace(BAD_GRADIENT, GOOD_GRADIENT);
    let runtime =
        compile("gradient_canonical.ame", &valid_source).expect("canonical form compiles");
    let tree = runtime.view_tree().expect("canonical form lowers");
    fn has_picker(node: &crate::view::ViewNode) -> bool {
        matches!(node.kind, ViewKind::GradientPicker { .. }) || node.children.iter().any(has_picker)
    }
    assert!(
        has_picker(&tree.root),
        "canonical form must still produce a GradientPicker"
    );
}
