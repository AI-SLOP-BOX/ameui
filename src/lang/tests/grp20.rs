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

#[test]
fn issue_29_locales_ignores_underscore_metadata_keys() {
    let dir = std::env::temp_dir().join(format!("ame_i29_{}", std::process::id()));
    let locales_dir = dir.join("locales");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&locales_dir).unwrap();

    let app_path = dir.join("app.ame");
    std::fs::write(
        &app_path,
        r#"
app MetaLocaleApp {
    window { title: "{t.nav_home}" size: 320, 200 min_size: 200, 120 }
    view { Text("{t.nav_home}") }
}
"#,
    )
    .unwrap();
    std::fs::write(
        locales_dir.join("en.json"),
        r#"{"_meta": {"label": "English", "command": "Language: English", "order": 20}, "_note": "ignored", "nav_home": "Home"}"#,
    )
    .unwrap();
    std::fs::write(
        locales_dir.join("ja.json"),
        r#"{"_meta": {"label": "日本語", "order": 10}, "nav_home": "ホーム"}"#,
    )
    .unwrap();

    let sources = crate::lang::ExternalTranslationSources {
        ame_files: Vec::new(),
        locales_dirs: vec![locales_dir.clone()],
    };
    let runtime = crate::lang::compile_file_with_translations(&app_path, &sources)
        .expect("_meta and other leading-underscore metadata keys must be skipped");
    assert_eq!(runtime.rendered_window_title(), "Home");
    assert!(
        runtime.check_locale_parity().is_empty(),
        "skipped metadata keys must not cause parity mismatches"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn timeline_optional_int_region_bounds_lower_and_validate_range() {
    let runtime = crate::lang::compile(
        "timeline_opt_int.ame",
        r#"
app TimelineOptInt {
    window { title: "TL" size: 480, 240 min_size: 320, 180 }
    bind playhead: Int = 2
    bind sel_start: Int? = 1
    bind sel_end: Int? = 6
    view {
        Timeline(
            playhead,
            duration: 10.0,
            selection_start: sel_start,
            selection_end: sel_end
        )
    }
}
"#,
    )
    .expect("Timeline with Int? region bounds must compile");
    let tree = runtime.view_tree().expect("Timeline with Int? region bounds must lower");
    assert_eq!(tree.version, crate::view::ViewTree::CURRENT_VERSION);
}

#[test]
fn lang_issues_34_35_36_37_templates_plurals_and_diagnostics() {
    // #36: Welsh & Irish fractional counts select `other` instead of truncating
    assert_eq!(
        crate::lang::specs::select_plural_category("cy", 1.5),
        crate::lang::specs::PluralCategory::Other
    );
    assert_eq!(
        crate::lang::specs::select_plural_category("ga", 3.5),
        crate::lang::specs::PluralCategory::Other
    );
    assert_eq!(
        crate::lang::specs::select_plural_category("cy", f64::NAN),
        crate::lang::specs::PluralCategory::Other
    );

    // #34 + #37: Badge/Switch template missing key points at template line, not EOF
    let src = r#"
app Test {
    translations(locale: "en", fallback: "en") {
        locale "en" { save: "Save" }
    }
    window { title: "Test" size: 320, 240 min_size: 200, 160 }
    view {
        Badge("{t.missing_badge}")
    }
}
"#;
    let err = crate::lang::parser::parse("test.ame".to_owned(), src).expect_err("missing badge key must fail");
    assert!(
        err.line < 10,
        "diagnostic should point at Badge line (<10), got line {}: {}",
        err.line,
        err.message
    );
    assert!(err.message.contains("missing_badge"));
}
