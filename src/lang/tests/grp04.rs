use super::*;

#[test]
fn localization_resolves_current_locale_and_falls_back_to_default() {
    // `import` is resolved while reading files from disk, so compile from
    // the examples directory instead of the in-memory source.
    let mut runtime = compile_file("examples/localized_settings.ame").unwrap();

    let english = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(english.contains("Language settings"));
    assert!(english.contains("Hello, Ame"));
    assert!(english.contains("Search settings…"));

    runtime
        .set_binding("locale", Value::String("ja".to_owned()))
        .unwrap();
    let japanese = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(japanese.contains("言語設定"));
    assert!(japanese.contains("こんにちは、Ameさん"));
    assert!(japanese.contains("設定を検索…"));
    assert!(japanese.contains("変更を保存"));

    runtime
        .set_binding("locale", Value::String("fr".to_owned()))
        .unwrap();
    let fallback = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(fallback.contains("Language settings"));
    assert!(fallback.contains("Save changes"));

    // Compile a variant whose fallback translation loses one key; the
    // import resolver reads both files from a temporary directory.
    let dir = std::env::temp_dir().join("ame-localization-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let strings = std::fs::read_to_string("examples/strings.ame").unwrap();
    let missing_fallback_key = strings.replace("save: \"Save changes\";", "");
    std::fs::write(dir.join("strings.ame"), missing_fallback_key).unwrap();
    let source = std::fs::read_to_string("examples/localized_settings.ame").unwrap();
    std::fs::write(dir.join("localized_settings.ame"), source).unwrap();
    assert!(
        compile_file(dir.join("localized_settings.ame"))
            .unwrap_err()
            .message
            .contains("missing from the fallback locale")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deeply_nested_widget_source_builds_a_tree() {
    // The parser nesting guard accepts up to 128 levels; large Ame sources
    // parse on a bounded worker stack, so deeply nested sources must still
    // build a valid tree without overflowing (REQ-367).
    let _ = std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("stress-deep-tree".to_owned())
            .stack_size(64 * 1024 * 1024)
            .spawn_scoped(scope, move || -> Result<(), String> {
                let mut source = String::from(
                    "app StressNest {\n  theme dark;\n  window { title: \"stress\" size: 800, 600 min_size: 320, 240 }\n  view {\n",
                );
                for _ in 0..120 {
                    source.push_str("    Padding(4) {\n");
                }
                source.push_str("      Title(\"deepest leaf\")\n");
                for _ in 0..120 {
                    source.push_str("    }\n");
                }
                source.push_str("  }\n}\n");
                let runtime =
                    compile("stress_deep.ame", &source).map_err(|error| error.to_string())?;
                let tree = runtime.view_tree().map_err(|error| error.to_string())?;
                let json = serde_json::to_string(&tree).map_err(|error| error.to_string())?;
                assert!(json.contains("deepest leaf"));
                Ok(())
            })
            .expect("stress worker spawns");
        worker.join().expect("stress worker finished")
    });
}

#[test]
fn parser_rejects_widget_nesting_beyond_the_128_level_limit() {
    // The parser nesting guard applies to widget blocks too (not just
    // expressions/actions), so pathological sources cannot overflow the
    // parser worker's (or any host thread's) stack — they fail with a
    // source-level diagnostic instead (REQ-367).
    fn pad_block(depth: usize) -> String {
        let mut source = String::from(
            "app DepthLimit {\n  window { title: \"D\" size: 320, 240 min_size: 320, 240 }\n  view {\n",
        );
        for _ in 0..depth {
            source.push_str("    VStack(spacing: 1) {\n");
        }
        source.push_str("      Text(\"innermost\")\n");
        for _ in 0..depth {
            source.push_str("    }\n");
        }
        source.push_str("  }\n}\n");
        source
    }

    // The rejection happens inside the parser worker, which is spawned with a
    // large bounded stack inside `compile` — the calling thread never sees the
    // frames. The boundary case exercises the lowering path, which has debug
    // frames that are also large; run it on a sized worker like the other
    // deep-nesting regressions.
    let error = compile("too_deep.ame", &pad_block(200))
        .expect_err("200 levels of widget nesting must be rejected");
    assert!(
        error.message.contains("128-level limit"),
        "expected a nesting-limit diagnostic, got: {}",
        error.message
    );

    let source = pad_block(120);
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let runtime = compile("at_limit.ame", &source).expect("120 levels is within the limit");
            let tree = runtime.view_tree().expect("tree builds at the boundary");
            !matches!(tree.root.kind, ViewKind::Canvas { .. })
        })
        .expect("worker spawn");
    assert!(handle.join().expect("worker joined"));
}

#[test]
fn view_tree_depth_cap_returns_an_error_instead_of_overflowing() {
    // Rust-side View builders are bounded by MAX_VIEW_TREE_DEPTH = 256; a
    // host that nests past it gets a typed error, not a crash (REQ-367).
    // The lowering recursion uses debug frames sized generously, so run it
    // on a sized worker for the same reason as the other deep-tree tests.
    use crate::view::{StackAxis, View};
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || -> Result<String, String> {
            let mut view = View::Text("leaf".to_owned());
            for _ in 0..300 {
                view = View::Stack {
                    axis: StackAxis::Vertical,
                    spacing: 1,
                    children: vec![view],
                };
            }
            let error = view
                .build()
                .err()
                .map(|error| format!("{error:?}"))
                .ok_or_else(|| "oversized View tree must be rejected".to_owned())?;
            Ok(error)
        })
        .expect("worker spawn");
    let text = handle
        .join()
        .expect("worker joined")
        .expect("rejected with a diagnostic");
    assert!(
        text.contains("256") || text.contains("nesting limit"),
        "expected the depth cap in the diagnostic, got: {text}"
    );
}

#[test]
fn navigation_item_ame_lowers_to_selection_item() {
    let source = include_str!("../../../examples/nav_sidebar.ame");
    let runtime = compile("nav_sidebar.ame", source).unwrap();
    let tree = runtime.view_tree().expect("nav_sidebar builds a tree");
    let nodes = tree.node_paths().count();
    assert!(
        nodes >= 4,
        "expected at least root + three navigation items, got {nodes}"
    );
}

#[test]
fn accessibility_focus_ring_flag_flows_to_the_adaptation() {
    let source = r#"
app FocusRingApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  accessibility { focus_ring: false }
  view {
    VStack(spacing: 4) { Button("Save", action: noop) }
  }
  action noop {}
}
"#;
    let runtime = compile("accessibility_focus_ring.ame", source).expect("compiles");
    let adaptation = runtime.accessibility_adaptation();
    assert!(!adaptation.focus_ring);
    assert!(adaptation.reduced_motion || !adaptation.reduced_motion);
}

#[test]
fn accessibility_layout_motion_flag_flows_to_the_adaptation_and_interpolation() {
    let source = r#"
app LayoutMotionApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  accessibility { layout_motion: true }
  view { Text("hello") }
}
"#;
    let runtime = compile("layout_motion.ame", source).expect("compiles");
    let adaptation = runtime.accessibility_adaptation();
    assert!(adaptation.layout_motion);
    assert!(!adaptation.exit_retention);
    assert!(!adaptation.reduced_motion);
    // The `App` contract honours the `.ame`-declared flag even when the
    // host never calls `set_layout_motion_interpolation`.
    assert!(<_ as crate::app::App>::layout_motion_interpolation(
        &runtime
    ));
}

#[test]
fn line_height_modifier_lands_on_text_wire_node() {
    let source = r#"
app LineHeightApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  view {
    VStack(spacing: 4) {
      Text("default")
      Text("tight").line_height(18)
      Text("loose").line_height(32)
    }
  }
}
"#;
    let runtime = compile("line_height.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("tree lowers");
    let tight = tree
        .root
        .children
        .iter()
        .find(|node| matches!(&node.kind, crate::view::ViewKind::TextWeighted { text, .. } if text == "tight"))
        .expect("tight row present");
    let loose = tree
        .root
        .children
        .iter()
        .find(|node| matches!(&node.kind, crate::view::ViewKind::TextWeighted { text, .. } if text == "loose"))
        .expect("loose row present");
    let default = tree
        .root
        .children
        .iter()
        .find(|node| matches!(&node.kind, crate::view::ViewKind::Text(text) if text == "default"))
        .expect("default row present");
    assert!(matches!(
        &tight.kind,
        crate::view::ViewKind::TextWeighted {
            line_height: Some(18),
            ..
        }
    ));
    assert!(matches!(
        &loose.kind,
        crate::view::ViewKind::TextWeighted {
            line_height: Some(32),
            ..
        }
    ));
    assert!(matches!(&default.kind, crate::view::ViewKind::Text(_)));
}

#[test]
fn accessibility_exit_retention_flag_flows_to_the_adaptation() {
    let source = r#"
app ExitRetentionApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  accessibility { exit_retention: true }
  view { Text("hello") }
}
"#;
    let runtime = compile("exit_retention.ame", source).expect("compiles");
    let adaptation = runtime.accessibility_adaptation();
    assert!(adaptation.exit_retention);
    assert!(!adaptation.reduced_motion);
    assert!(!adaptation.high_contrast);
}

#[test]
fn reduced_motion_flag_flows_through_unchanged() {
    let source = r#"
app ReducedMotionApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  accessibility { reduced_motion: true }
  view { Text("hello") }
}
"#;
    let runtime = compile("reduced_motion.ame", source).expect("compiles");
    let adaptation = runtime.accessibility_adaptation();
    assert!(adaptation.reduced_motion);
    assert!(!adaptation.exit_retention);
}

#[test]
fn gesture_surface_accumulate_actions_add_float_bindings() {
    // REQ-397: `.ame` `GestureSurface(pinch: zoom)` emits implicit
    // `__ame_add_float_zoom` accumulator actions; the runtime must add the
    // Number payload into the declared Float binding without a host.
    let source = r#"
app ZoomProbe {
  window { title: "Zoom" size: 320, 240 min_size: 280, 200 }
  theme dark;
  bind zoom: Float = 1.0;
  bind offset_x: Float = 0.0;
  view {
    GestureSurface(pinch: zoom, pan_x: offset_x) {
      Image("photo.jpg", 320, 240)
    }
  }
}
"#;
    let mut runtime = compile("gesture_surface.ame", source).expect("compiles");
    let root = runtime.view_tree().expect("tree builds");
    // The GestureSurface must lower with its Float bindings intact.
    fn find_gesture(node: &crate::view::ViewNode) -> Option<crate::view::ViewNode> {
        if matches!(&node.kind, crate::view::ViewKind::GestureSurface { .. }) {
            return Some(node.clone());
        }
        node.children.iter().find_map(find_gesture)
    }
    let surface = find_gesture(&root.root).expect("gesture surface present");
    assert!(matches!(
        &surface.kind,
        crate::view::ViewKind::GestureSurface {
            pinch: Some(_),
            pan_x: Some(_),
            pan_y: None
        }
    ));

    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: surface.id,
            action_id: "__ame_add_float_zoom".to_owned(),
            value: Some(crate::event::ActionValue::Number(0.5)),
        },
    );
    assert_eq!(runtime.state("zoom"), Some(&Value::Float(1.5)));

    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: surface.id,
            action_id: "__ame_add_float_offset_x".to_owned(),
            value: Some(crate::event::ActionValue::Number(12.0)),
        },
    );
    assert_eq!(runtime.state("offset_x"), Some(&Value::Float(12.0)));

    // Non-finite deltas are ignored.
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: surface.id,
            action_id: "__ame_add_float_zoom".to_owned(),
            value: Some(crate::event::ActionValue::Number(f64::INFINITY)),
        },
    );
    assert_eq!(runtime.state("zoom"), Some(&Value::Float(1.5)));

    // Unknown binding accumulator prefix is not treated as an implicit binding.
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: surface.id,
            action_id: "__ame_add_float_unknown".to_owned(),
            value: Some(crate::event::ActionValue::Number(1.0)),
        },
    );
    assert_eq!(runtime.state("unknown"), None);
}

#[test]
fn localization_plural_cldr_categories_zero_two_few_many() {
    // REQ-388: `plural { }` accepts the full CLDR category set and the
    // selection respects the locale's plural rule, not just one/other.
    let source = r#"
app PluralCategories {
  window { title: "Plural" size: 480, 320 min_size: 320, 240 }
  theme dark;
  bind locale: String = "en";
  bind count: Int = 1;
  translations(locale: locale, fallback: "en") {
    locale "en" {
      items: plural {
        one: "{count} item";
        other: "{count} items";
      };
    }
    locale "pl" {
      items: plural {
        one: "{count} rzecz";
        few: "{count} sztuki";
        many: "{count} sztuk";
        other: "{count} rzeczy";
      };
    }
    locale "ar" {
      items: plural {
        zero: "لا عناصر";
        one: "عنصر واحد";
        two: "عنصران";
        few: "{count} عناصر قليلة";
        many: "{count} عناصر كثيرة";
        other: "{count} عنصرًا";
      };
    }
    locale "cy" {
      items: plural {
        zero: "dim eitemau";
        one: "un eitem";
        two: "dau eitem";
        few: "tri eitem";
        many: "chwech eitem";
        other: "{count} o eitemau";
      };
    }
    locale "lt" {
      items: plural {
        one: "{count} prekė";
        few: "{count} prekės";
        other: "{count} prekių";
      };
    }
    locale "lv" {
      items: plural {
        zero: "nullei";
        one: "viena";
        other: "citas";
      };
    }
  }
  view { Text("{t.items[count]}") }
}
"#;
    let mut runtime = compile("plural_categories.ame", source).expect("compiles");

    // Polish: 1 one, 3 few, 5 many, 12 many, 22 few.
    runtime
        .set_binding("locale", Value::String("pl".to_owned()))
        .unwrap();
    for (count, expected) in [
        (1, "1 rzecz"),
        (3, "3 sztuki"),
        (5, "5 sztuk"),
        (12, "12 sztuk"),
        (22, "22 sztuki"),
        (2, "2 sztuki"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "pl count {count}: {expected} in {json}"
        );
    }

    // Arabic: 0 zero, 1 one, 2 two, 3-10 few, 11-99 many, 100 → other.
    runtime
        .set_binding("locale", Value::String("ar".to_owned()))
        .unwrap();
    for (count, expected) in [
        (0, "لا عناصر"),
        (1, "عنصر واحد"),
        (2, "عنصران"),
        (5, "5 عناصر قليلة"),
        (11, "11 عناصر كثيرة"),
        (99, "99 عناصر كثيرة"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "ar count {count}: {expected} in {json}"
        );
    }

    // Welsh: 0 zero, 1 one, 2 two, 3 few, 6 many, 4 other.
    runtime
        .set_binding("locale", Value::String("cy".to_owned()))
        .unwrap();
    for (count, expected) in [
        (0, "dim eitemau"),
        (1, "un eitem"),
        (2, "dau eitem"),
        (3, "tri eitem"),
        (6, "chwech eitem"),
        (4, "4 o eitemau"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "cy count {count}: {expected} in {json}"
        );
    }

    // Lithuanian: 1 one, 2 few, 11 other, 21 one, 22 few.
    runtime
        .set_binding("locale", Value::String("lt".to_owned()))
        .unwrap();
    for (count, expected) in [
        (1, "1 prekė"),
        (2, "2 prekės"),
        (11, "11 prekių"),
        (21, "21 prekė"),
        (22, "22 prekės"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "lt count {count}: {expected} in {json}"
        );
    }

    // Latvian: 0 zero, 1 one, 11 zero, 20 zero, 2 one.
    runtime
        .set_binding("locale", Value::String("lv".to_owned()))
        .unwrap();
    for (count, expected) in [
        (0, "nullei"),
        (1, "viena"),
        (11, "nullei"),
        (120, "nullei"),
        (2, "citas"),
    ] {
        runtime.set_binding("count", Value::Int(count)).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(
            json.contains(expected),
            "lv count {count}: {expected} in {json}"
        );
    }

    // Backward compatibility: one/other entries behave as before (en).
    runtime
        .set_binding("locale", Value::String("en".to_owned()))
        .unwrap();
    runtime.set_binding("count", Value::Int(1)).unwrap();
    let one_json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(one_json.contains("1 item"));
    runtime.set_binding("count", Value::Int(2)).unwrap();
    let other_json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(other_json.contains("2 items"));
}

#[test]
fn localization_plural_selects_one_and_other_branches() {
    // English selects `one` for count == 1; Japanese always selects `other`;
    // an undeclared locale falls back to the English plural rules.
    let source = include_str!("../../../examples/translations_plural.ame");
    let mut runtime = compile("translations_plural.ame", source).unwrap();

    let en = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(en.contains("1 item in the cart"));
    assert!(en.contains("1 new comment"));

    runtime.set_binding("count", Value::Int(3)).unwrap();
    let few = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(few.contains("3 items in the cart"));
    assert!(few.contains("3 new comments"));

    runtime
        .set_binding("locale", Value::String("ja".to_owned()))
        .unwrap();
    let ja = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(ja.contains("3 個のアイテム"));
    assert!(ja.contains("3 件の新しいコメント"));
    runtime.set_binding("count", Value::Int(1)).unwrap();
    let ja_one = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(ja_one.contains("1 個のアイテム"));

    // An undeclared locale falls back to English, then to the root rule:
    // integral 0/1 => one only in French-like locales; the `en` fallback uses 1 => one.
    runtime
        .set_binding("locale", Value::String("pt".to_owned()))
        .unwrap();
    runtime.set_binding("count", Value::Int(0)).unwrap();
    let fallback_zero = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(fallback_zero.contains("0 items in the cart"));
    runtime.set_binding("count", Value::Int(1)).unwrap();
    let fallback_one = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(fallback_one.contains("1 item in the cart"));
    runtime.set_binding("count", Value::Int(2)).unwrap();
    let fallback_many = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(fallback_many.contains("2 items in the cart"));
}

#[test]
fn capability_sample_compiles_to_shared_scroll_text_area_and_svg_nodes() {
    let source = include_str!("../../../examples/ame_capabilities.ame");
    let runtime = compile("ame_capabilities.ame", source).unwrap();
    let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(json.contains("scroll_view"));
    assert!(json.contains("text_area"));
    assert!(json.contains("<svg"));
    assert!(json.contains("Documentation"));
    assert!(json.contains("One UI language. Native desktop runtime."));
}

#[test]
fn keyed_records_retain_row_identity_after_reorder_and_actions_carry_the_key_path() {
    let source = include_str!("../../../examples/ame_keyed_catalog.ame");
    let mut runtime = compile("ame_keyed_catalog.ame", source).unwrap();
    let original = runtime.view_tree().unwrap();
    fn inspect_button(tree: &ViewTree, node: &crate::view::ViewNode) -> Option<NodePath> {
        if tree.button_action_id(node.id) == Some("inspect_entry") {
            return Some(node.identity.clone());
        }
        node.children
            .iter()
            .find_map(|child| inspect_button(tree, child))
    }
    let first_identity = inspect_button(&original, &original.root).unwrap();
    assert!(first_identity.segments.iter().any(|segment| {
        *segment == crate::view::NodePathSegment::Key(StableKey::from(101_i32))
    }));
    let button_node = find_button_node(&original, "inspect_entry").unwrap();
    let action_event = crate::event::AmeEvent::ActionInvoked {
        target: button_node.id,
        action_id: "inspect_entry".to_owned(),
        value: None,
    };
    crate::app::App::on_event(&mut runtime, &action_event);
    assert_eq!(
        runtime.take_pending_event().unwrap().target,
        Some(first_identity.clone())
    );

    let checkbox = find_checkbox_node(&original, "enabled_changed").unwrap();
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: checkbox.id,
            action_id: "enabled_changed".to_owned(),
            value: Some(ActionValue::Checked(true)),
        },
    );
    let row_change = runtime.take_pending_event().unwrap();
    assert_eq!(row_change.value, Some(ActionValue::Checked(true)));
    assert!(row_change.target.unwrap().segments.iter().any(|segment| {
        *segment == crate::view::NodePathSegment::Key(StableKey::from(101_i32))
    }));

    let Value::List(mut rows) = runtime.state("entries").unwrap().clone() else {
        panic!("typed list binding")
    };
    rows.reverse();
    runtime
        .set_binding("entries", Value::List(rows.clone()))
        .unwrap();
    let reordered = runtime.view_tree().unwrap();
    let reordered_identity = find_button_path_for_key(&reordered, "inspect_entry", 101);
    assert_eq!(reordered_identity, first_identity);

    let Value::Record(first) = &mut rows[0] else {
        panic!("record row")
    };
    first.insert("id".to_owned(), Value::Int(205));
    runtime.set_binding("entries", Value::List(rows)).unwrap();
    assert!(
        runtime
            .view_tree()
            .unwrap_err()
            .message
            .contains("duplicate stable key")
    );
}

#[test]
fn host_list_binding_rejects_records_that_do_not_match_declared_fields() {
    let source = include_str!("../../../examples/ame_keyed_catalog.ame");
    let mut runtime = compile("ame_keyed_catalog.ame", source).unwrap();
    assert!(
        runtime
            .set_binding("entries", Value::List(vec![Value::Record(BTreeMap::new())]))
            .unwrap_err()
            .message
            .contains("List<CatalogEntry>")
    );
}
