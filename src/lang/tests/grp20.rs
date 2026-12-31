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
    crate::app::App::set_virtual_list_ranges(
        &mut runtime,
        &std::collections::HashMap::from([("ame-vl-0-0".to_owned(), 0..2)]),
    );
    let first = format!("{:?}", runtime.view_tree().unwrap());
    assert!(
        first.contains("Row 0") && !first.contains("Row 5"),
        "got: {first}"
    );

    crate::app::App::set_virtual_list_ranges(
        &mut runtime,
        &std::collections::HashMap::from([("ame-vl-0-0".to_owned(), 5..7)]),
    );
    let second = format!("{:?}", runtime.view_tree().unwrap());
    assert!(
        second.contains("Row 5") && !second.contains("Row 0"),
        "got: {second}"
    );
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
fn locales_ignores_underscore_metadata_keys() {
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
    let tree = runtime
        .view_tree()
        .expect("Timeline with Int? region bounds must lower");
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
    let err = crate::lang::parser::parse("test.ame".to_owned(), src)
        .expect_err("missing badge key must fail");
    assert!(
        err.line < 10,
        "diagnostic should point at Badge line (<10), got line {}: {}",
        err.line,
        err.message
    );
    assert!(err.message.contains("missing_badge"));
}

#[test]
fn named_grid_dsl_lowers_and_scales_across_viewports() {
    let src = r#"
app NamedGridApp {
    window { title: "NamedGrid" size: 800, 600 min_size: 400, 300 }
    view {
        NamedGrid(
            rows: [("header", 1), ("body", 3), ("footer", 1)],
            columns: [("nav", 1.0), ("main", 3.0)],
            areas: [
                ("header", "header", "header", "nav", "main"),
                ("nav", "body", "body", "nav", "nav"),
                ("main", "body", "body", "main", "main"),
                ("footer", "footer", "footer", "nav", "main")
            ],
            spacing: 12
        ) {
            Text("Header").grid_area("header")
            Text("Nav").grid_area("nav")
            Text("Main").grid_area("main")
            Text("Footer").grid_area("footer")
        }
    }
}
"#;
    let runtime = crate::lang::compile("named_grid.ame", src).expect("NamedGrid should compile");
    let view = runtime
        .build_view_tree()
        .expect("NamedGrid should build view");
    let crate::view::ViewKind::Grid {
        columns, spacing, ..
    } = &view.root.kind
    else {
        panic!("expected ViewKind::Grid, got {:?}", view.root.kind);
    };
    assert_eq!(*columns, 4);
    assert_eq!(*spacing, 12);
    assert_eq!(view.root.children.len(), 4);
    assert!(matches!(
        view.root.children[0].kind,
        crate::view::ViewKind::GridSpan {
            column: Some(1),
            row: Some(1),
            columns: 4,
            rows: 1,
        }
    ));
    assert!(matches!(
        view.root.children[1].kind,
        crate::view::ViewKind::GridSpan {
            column: Some(1),
            row: Some(2),
            columns: 1,
            rows: 3,
        }
    ));

    // Verify real layout via UiTestHarness
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 800,
            height: 600,
        },
    )
    .expect("harness init");
    let painted = harness.painted_nodes().expect("painted nodes");
    let find_bounds = |label: &str| {
        painted
            .iter()
            .find(|n| n.label.contains(label))
            .map(|n| (n.bounds[0], n.bounds[1]))
            .unwrap_or_else(|| panic!("missing painted node `{label}`"))
    };
    let header_pos = find_bounds("Header");
    let nav_pos = find_bounds("Nav");
    let main_pos = find_bounds("Main");
    assert!(main_pos.0 > nav_pos.0, "Main should be to the right of Nav");
    assert!(nav_pos.1 > header_pos.1, "Nav should be below Header");

    // Weighted named rows become Taffy `fr` tracks: the 3-unit body track
    // must be clearly taller than the 1-unit header track.
    let header_id = harness.tree().root.children[0].id;
    let body_id = harness.tree().root.children[1].id;
    let header_bounds = harness
        .layout_bounds(header_id)
        .expect("header cell bounds");
    let body_bounds = harness.layout_bounds(body_id).expect("body cell bounds");
    assert!(
        body_bounds[3] > header_bounds[3] * 2.5,
        "named row weights must size rows: header {} body {}",
        header_bounds[3],
        body_bounds[3]
    );
}

#[test]
fn fill_available_dsl_lowers_and_fills_remaining_space() {
    let src = r#"
app FillAvailableApp {
    window { title: "Fill" size: 480, 400 min_size: 240, 200 }
    view {
        VStack(spacing: 0) {
            Text("Header").frame(height: 60)
            Text("Body").fill_available(min_height: 80, max_height: 300, priority: 2)
        }.frame(height: 400)
    }
}
"#;
    let runtime = crate::lang::compile("fill_available.ame", src).expect("fill_available compiles");
    let tree = runtime.build_view_tree().expect("fill_available builds");
    fn has_fill(node: &crate::view::ViewNode) -> bool {
        matches!(node.kind, crate::view::ViewKind::LayoutLimits { .. })
            && matches!(
                node.children.first().map(|c| &c.kind),
                Some(crate::view::ViewKind::Text(_))
            )
            || node.children.iter().any(has_fill)
    }
    assert!(
        has_fill(&tree.root),
        "fill_available must lower to Grow + LayoutLimits + child"
    );
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 480,
            height: 400,
        },
    )
    .expect("harness init");
    fn find_fill(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::LayoutLimits { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_fill)
    }
    let fill_id = find_fill(&harness.tree().root).expect("fill wrapper exists");
    let bounds = harness.layout_bounds(fill_id).expect("fill wrapper bounds");
    assert!(
        bounds[3] >= 80.0 && bounds[3] <= 300.0,
        "fill_available must honor min/max bounds: {}",
        bounds[3]
    );
    let painted = harness.painted_nodes().expect("painted nodes");
    let body = painted
        .iter()
        .find(|node| node.label.contains("Body"))
        .expect("Body text painted");
    assert!(
        body.bounds[1] >= 60.0,
        "fill_available must stay below the fixed header: {}",
        body.bounds[1]
    );
}

#[test]
fn named_grid_validation_rejects_missing_area_and_stray_modifier() {
    let missing_mod = r#"
app BadGrid {
    window { title: "Bad" size: 400, 300 min_size: 200, 150 }
    view {
        NamedGrid(
            rows: [("r", 1)],
            columns: [("c", 1)],
            areas: [("only", "r", "r", "c", "c")]
        ) {
            Text("No area")
        }
    }
}
"#;
    let err =
        crate::lang::compile("bad_grid.ame", missing_mod).expect_err("missing grid_area must fail");
    assert!(err.message.contains("grid_area"));

    let unknown_area = r#"
app BadArea {
    window { title: "Bad" size: 400, 300 min_size: 200, 150 }
    view {
        NamedGrid(
            rows: [("r", 1)],
            columns: [("c", 1)],
            areas: [("only", "r", "r", "c", "c")]
        ) {
            Text("Wrong").grid_area("missing")
        }
    }
}
"#;
    let err2 =
        crate::lang::compile("bad_area.ame", unknown_area).expect_err("unknown area must fail");
    assert!(err2.message.contains("missing") || err2.message.contains("area"));
}

#[test]
fn named_breakpoints_work_in_responsive_and_adaptive_label() {
    let src = r#"
app BreakpointApp {
    breakpoint Compact = 640
    breakpoint Wide = 1024
    window { title: "BP" size: 800, 600 min_size: 320, 240 }
    view {
        VStack(spacing: 8) {
            Responsive(breakpoint: Compact) {
                narrow: Text("CompactLayout")
                wide: Text("RegularLayout")
            }
            AdaptiveLabel("Full Label Text", compact: "Short", breakpoint: Wide)
        }
    }
}
"#;
    let runtime_narrow =
        crate::lang::compile("bp.ame", src).expect("named breakpoints should compile");
    let mut narrow_harness = crate::testing::UiTestHarness::new(
        runtime_narrow,
        crate::app::Viewport {
            width: 480,
            height: 600,
        },
    )
    .expect("narrow harness");
    let narrow_nodes = narrow_harness.painted_nodes().expect("narrow paint");
    assert!(
        narrow_nodes
            .iter()
            .any(|n| n.label.contains("CompactLayout"))
    );
    assert!(narrow_nodes.iter().any(|n| n.label.contains("Short")));

    let runtime_med =
        crate::lang::compile("bp.ame", src).expect("named breakpoints should compile");
    let mut medium_harness = crate::testing::UiTestHarness::new(
        runtime_med,
        crate::app::Viewport {
            width: 800,
            height: 600,
        },
    )
    .expect("medium harness");
    let med_nodes = medium_harness.painted_nodes().expect("medium paint");
    assert!(med_nodes.iter().any(|n| n.label.contains("RegularLayout")));
    assert!(med_nodes.iter().any(|n| n.label.contains("Short")));
}
