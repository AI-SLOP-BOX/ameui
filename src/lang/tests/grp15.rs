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
