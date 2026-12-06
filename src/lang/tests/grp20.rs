use super::*;

#[test]
fn nested_component_with_virtual_list_bypasses_outer_memo_on_window_push() {
    let source = r#"
app NestedMemoVL {
    record Item { id: String; label: String }
    bind items: List<Item> = []
    component InnerList() {
        VirtualList(items, item, key: id, height: 120, row_height: 24, overscan: 0) {
            Text("{item.label}")
        }
    }
    component OuterShell() {
        VStack(spacing: 4) {
            InnerList()
        }
    }
    window { title: "NestedMemoVL" size: 320, 200 min_size: 200, 120 }
    view { OuterShell() }
}
"#;
    let mut runtime = compile("nested_memo_vl.ame", source).unwrap();
    let rows: Vec<Value> = (0..10)
        .map(|i| {
            Value::Record(std::collections::BTreeMap::from([
                ("id".to_owned(), Value::String(format!("id-{i}"))),
                ("label".to_owned(), Value::String(format!("Row {i}"))),
            ]))
        })
        .collect();
    runtime.set_binding("items", Value::List(rows)).unwrap();
    crate::app::App::set_virtual_list_ranges(&mut runtime, &std::collections::HashMap::from([("ame-vl-0-0".to_owned(), 0..2)]));
    let first = format!("{:?}", runtime.view_tree().unwrap());
    assert!(first.contains("Row 0") && !first.contains("Row 5"), "got: {first}");

    crate::app::App::set_virtual_list_ranges(&mut runtime, &std::collections::HashMap::from([("ame-vl-0-0".to_owned(), 5..7)]));
    let second = format!("{:?}", runtime.view_tree().unwrap());
    assert!(second.contains("Row 5") && !second.contains("Row 0"), "got: {second}");
}

#[test]
fn tree_negative_depth_and_spaced_translation_placeholder_stay_safe() {
    let source = r#"
app TreeDepthAndSpacedI18n {
    record Node {
        id: String
        depth: Int
        label: String
        has_children: Bool
        expanded: Bool
        selected: Bool
    }
    bind ui_locale: String = "en"
    bind nodes: List<Node> = []
    translations(locale: ui_locale, fallback: "en") {
        locale "en" { header: "English Header" }
        locale "ja" { header: "日本語ヘッダ" }
    }
    component Header() { Text("{ t.header }") }
    window { title: "TreeSafe" size: 320, 240 min_size: 200, 160 }
    action select_node {}
    action toggle_node {}
    view {
        VStack(spacing: 4) {
            Header()
            Tree(nodes, height: 120, row_height: 24, key: id, depth: depth, label: label, has_children: has_children, expanded: expanded, selected: selected, select_action: select_node, toggle_action: toggle_node)
        }
    }
}
"#;
    let mut runtime = compile("tree_neg_depth.ame", source).unwrap();
    runtime
        .set_binding(
            "nodes",
            Value::List(vec![Value::Record(std::collections::BTreeMap::from([
                ("id".to_owned(), Value::String("n1".into())),
                ("depth".to_owned(), Value::Int(1)),
                ("label".to_owned(), Value::String("Root".into())),
                ("has_children".to_owned(), Value::Bool(false)),
                ("expanded".to_owned(), Value::Bool(false)),
                ("selected".to_owned(), Value::Bool(false)),
            ]))]),
        )
        .unwrap();
    let tree_en = format!("{:?}", runtime.view_tree().unwrap());
    assert!(tree_en.contains("English Header") && tree_en.contains("Root"));

    runtime
        .set_binding("ui_locale", Value::String("ja".into()))
        .unwrap();
    let tree_ja = format!("{:?}", runtime.view_tree().unwrap());
    assert!(
        tree_ja.contains("日本語ヘッダ") && !tree_ja.contains("English Header"),
        "got: {tree_ja}"
    );
}
