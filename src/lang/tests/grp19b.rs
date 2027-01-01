use super::*;

#[test]
fn translations_accepts_literal_locale() {
    let source = r#"
app LiteralLocaleApp {
    component Greeting() { Text("{t.hello}") }
    window { title: "{t.hello}" size: 320, 200 min_size: 200, 120 }
    translations(locale: "ja", fallback: "en") {
        locale "en" { hello: "Hello" }
        locale "ja" { hello: "こんにちは" }
    }
    view {
        VStack(spacing: 4) {
            Text("{t.hello}")
            Greeting()
        }
    }
}
"#;
    let mut runtime = crate::lang::compile("literal_locale.ame", source).unwrap();
    assert_eq!(runtime.rendered_window_title(), "こんにちは");
    let debug_ja = format!("{:?}", runtime.view_tree().unwrap());
    assert!(debug_ja.contains("こんにちは"), "got {debug_ja}");

    // Switch ja -> en and verify both view_tree (including memoized component) and title update.
    runtime.set_locale_preference("en");
    assert_eq!(runtime.rendered_window_title(), "Hello");
    let debug_en = format!("{:?}", runtime.view_tree().unwrap());
    assert!(
        debug_en.contains("Hello") && !debug_en.contains("こんにちは"),
        "got {debug_en}"
    );

    // Switch back en -> ja to verify reverse direction.
    runtime.set_locale_preference("ja");
    assert_eq!(runtime.rendered_window_title(), "こんにちは");
    let debug_ja2 = format!("{:?}", runtime.view_tree().unwrap());
    assert!(
        debug_ja2.contains("こんにちは") && !debug_ja2.contains("Hello"),
        "got {debug_ja2}"
    );
}

#[test]
fn window_title_renders_templates_and_validates_keys() {
    let source = r#"
app TitleTemplateApp {
    bind doc: String = "Notes"
    bind ui_locale: String = "en"
    window { title: "{t.prefix}: {doc}" size: 320, 200 min_size: 200, 120 }
    translations(locale: ui_locale, fallback: "en") {
        locale "en" { prefix: "Editor" }
        locale "ja" { prefix: "エディタ" }
    }
    view { Text("ok") }
}
"#;
    let mut runtime = crate::lang::compile("window_title_tpl.ame", source).unwrap();
    assert_eq!(
        crate::app::App::window_title(&runtime).as_deref(),
        Some("Editor: Notes")
    );
    assert_eq!(
        crate::app::App::window_config(&runtime).title,
        "Editor: Notes"
    );
    runtime
        .set_binding("ui_locale", crate::lang::Value::String("ja".to_owned()))
        .unwrap();
    runtime
        .set_binding("doc", crate::lang::Value::String("Draft".to_owned()))
        .unwrap();
    assert_eq!(
        crate::app::App::window_title(&runtime).as_deref(),
        Some("エディタ: Draft")
    );

    let bad_source = r#"
app BadTitleApp {
    window { title: "{t.missing_title}" size: 320, 200 min_size: 200, 120 }
    translations(locale: "en", fallback: "en") {
        locale "en" { other: "Other" }
    }
    view { Text("ok") }
}
"#;
    let err = crate::lang::compile("bad_title.ame", bad_source).unwrap_err();
    assert!(
        err.message.contains("missing_title"),
        "expected missing_title error, got: {err}"
    );
}

#[test]
fn record_list_binding_reports_field_level_diff() {
    let source = r#"
app ListDiagApp {
    record Item {
        id: String
        kind: String
    }
    bind items: List<Item> = []
    window { title: "ListDiag" size: 320, 200 min_size: 200, 120 }
    view { Text("ok") }
}
"#;
    let mut runtime = crate::lang::compile("list_diag.ame", source).unwrap();

    // Missing field
    let missing = crate::lang::Value::List(vec![crate::lang::Value::Record(
        std::collections::BTreeMap::from([(
            "id".to_owned(),
            crate::lang::Value::String("1".into()),
        )]),
    )]);
    let err = runtime.set_binding("items", missing).unwrap_err();
    assert!(
        err.message.contains("[0]: missing field `kind`"),
        "unexpected error: {err}"
    );

    // Extra field
    let extra = crate::lang::Value::List(vec![crate::lang::Value::Record(
        std::collections::BTreeMap::from([
            ("id".to_owned(), crate::lang::Value::String("1".into())),
            ("kind".to_owned(), crate::lang::Value::String("a".into())),
            ("extra".to_owned(), crate::lang::Value::Int(42)),
        ]),
    )]);
    let err = runtime.set_binding("items", extra).unwrap_err();
    assert!(
        err.message.contains("[0]: unexpected field `extra`"),
        "unexpected error: {err}"
    );

    // Wrong type on element 1
    let wrong_type = crate::lang::Value::List(vec![
        crate::lang::Value::Record(std::collections::BTreeMap::from([
            ("id".to_owned(), crate::lang::Value::String("1".into())),
            ("kind".to_owned(), crate::lang::Value::String("a".into())),
        ])),
        crate::lang::Value::Record(std::collections::BTreeMap::from([
            ("id".to_owned(), crate::lang::Value::String("2".into())),
            ("kind".to_owned(), crate::lang::Value::Int(99)),
        ])),
    ]);
    let err = runtime.set_binding("items", wrong_type).unwrap_err();
    assert!(
        err.message.contains("[1].kind: expected String, got Int"),
        "unexpected error: {err}"
    );
}

#[test]
fn external_translations_and_locale_parity() {
    let dir = std::env::temp_dir().join(format!("ame_i22_{}", std::process::id()));
    let locales_dir = dir.join("locales");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&locales_dir).unwrap();

    let app_path = dir.join("app.ame");
    std::fs::write(
        &app_path,
        r#"
app ExtI18nApp {
    window { title: "{t.title}" size: 320, 200 min_size: 200, 120 }
    view { Text("{t.greeting}") }
}
"#,
    )
    .unwrap();
    std::fs::write(
        locales_dir.join("en.json"),
        r#"{"title": "App", "greeting": "Hello", "only_en": "English"}"#,
    )
    .unwrap();
    std::fs::write(locales_dir.join("ja.json"), r#"{"title": "アプリ"}"#).unwrap();

    let sources = crate::lang::ExternalTranslationSources {
        ame_files: Vec::new(),
        locales_dirs: vec![locales_dir.clone()],
    };
    let runtime = crate::lang::compile_file_with_translations(&app_path, &sources).unwrap();
    assert_eq!(runtime.rendered_window_title(), "App");
    let parity = runtime.check_locale_parity();
    assert_eq!(parity.len(), 1);
    assert_eq!(parity[0].locale, "ja");
    assert_eq!(parity[0].missing_keys, vec!["greeting", "only_en"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bidirectional_parity_and_json_plural_validation() {
    let dir = std::env::temp_dir().join(format!("ame_i22_bidir_{}", std::process::id()));
    let locales_dir = dir.join("locales");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&locales_dir).unwrap();

    let app_path = dir.join("app.ame");
    std::fs::write(
        &app_path,
        r#"
app BidirI18nApp {
    bind count: Int = 2
    bind user: String = "Ame"
    window { title: "{{t.escaped}} {t.title}" size: 320, 200 min_size: 200, 120 }
    view { Text("{t.greet} {t.items[count]}") }
}
"#,
    )
    .unwrap();
    std::fs::write(
        locales_dir.join("en.json"),
        r#"{
            "title": "App",
            "greet": "Hello {user}",
            "items": {"one": "1 item", "other": "{count} items"},
            "only_en": "English"
        }"#,
    )
    .unwrap();
    std::fs::write(
        locales_dir.join("ja.json"),
        r#"{
            "title": "アプリ",
            "greet": "こんにちは",
            "items": "アイテム",
            "only_ja": "余分"
        }"#,
    )
    .unwrap();

    let sources = crate::lang::ExternalTranslationSources {
        ame_files: Vec::new(),
        locales_dirs: vec![locales_dir.clone()],
    };
    let runtime = crate::lang::compile_file_with_translations(&app_path, &sources).unwrap();
    assert_eq!(runtime.rendered_window_title(), "{t.escaped} App");
    let parity = runtime.check_locale_parity();
    assert_eq!(parity.len(), 1);
    assert_eq!(parity[0].locale, "ja");
    assert_eq!(parity[0].missing_keys, vec!["only_en"]);
    assert_eq!(parity[0].extra_keys, vec!["only_ja"]);
    assert_eq!(parity[0].kind_mismatches, vec!["items"]);
    assert_eq!(parity[0].placeholder_mismatches, vec!["greet"]);

    // Invalid plural branch type in JSON must fail instead of being silently ignored.
    std::fs::write(
        locales_dir.join("ja.json"),
        r#"{"items": {"one": 123, "other": "{count}件"}}"#,
    )
    .unwrap();
    let err = crate::lang::compile_file_with_translations(&app_path, &sources).unwrap_err();
    assert!(err.message.contains("must be a string"), "got: {err}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn aot_emits_rendered_window_title_and_compile_time_list_diff() {
    let source = r#"
app AotTitleApp {
    bind doc: String = "Spec"
    window { title: "{t.prefix}: {doc}" size: 320, 200 min_size: 200, 120 }
    translations(locale: "en", fallback: "en") {
        locale "en" { prefix: "Editor" }
    }
    view { Text("ok") }
}
"#;
    let runtime = crate::lang::compile("aot_title.ame", source).unwrap();
    let out_dir = std::env::temp_dir().join(format!("ame_aot_title_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out_dir);
    crate::lang::aot::emit_rust_app_skeleton(&runtime, &out_dir).unwrap();
    let main_rs = std::fs::read_to_string(out_dir.join("src/main.rs")).unwrap();
    assert!(
        main_rs.contains("title: \"Editor: Spec\".to_owned()"),
        "got:\n{main_rs}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);

    let bad_list_init = r#"
app BadListInit {
    record Item {
        id: String
        kind: String
    }
    state items: List<Item> = [{ id: "1", kind: 42 }]
    window { title: "Bad" size: 320, 200 min_size: 200, 120 }
    view { Text("ok") }
}
"#;
    let err = crate::lang::compile("bad_list_init.ame", bad_list_init).unwrap_err();
    assert!(
        err.message.contains("[0].kind: expected String, got Int"),
        "got: {err}"
    );
}

#[test]
fn apply_list_patch_and_nested_binding_generations_stay_consistent() {
    let source = r#"
app PatchGenApp {
    record Row { id: String; weight: Float }
    record User { name: String; age: Int }
    bind rows: List<Row> = []
    bind user: User = { name: "A", age: 10 }
    component UserAge() { Text("{user.age}") }
    window { title: "PatchGen" size: 320, 200 min_size: 200, 120 }
    view { VStack(spacing: 4) { Text("{user.name}") UserAge() } }
}
"#;
    let mut runtime = crate::lang::compile("patch_gen.ame", source).unwrap();
    let rec = |id: &str, w: crate::lang::Value| {
        crate::lang::Value::Record(std::collections::BTreeMap::from([
            ("id".to_owned(), crate::lang::Value::String(id.into())),
            ("weight".to_owned(), w),
        ]))
    };
    let nan_err = runtime
        .apply_list_patch(
            "rows",
            &[crate::lang::ListEdit::Insert {
                index: 0,
                record: rec("1", crate::lang::Value::Float(f64::NAN)),
            }],
        )
        .unwrap_err();
    assert!(
        nan_err.message.contains("non-finite Float"),
        "got: {nan_err}"
    );
    assert_eq!(
        runtime
            .apply_list_patch(
                "rows",
                &[crate::lang::ListEdit::Insert {
                    index: 0,
                    record: rec("1", crate::lang::Value::Int(3))
                }]
            )
            .unwrap(),
        1
    );
    let _ = runtime.view_tree().unwrap();
    let g_before = *runtime.binding_generations().get("user").unwrap_or(&0);
    runtime
        .set_binding("user.age", crate::lang::Value::Int(42))
        .unwrap();
    assert_eq!(
        *runtime.binding_generations().get("user").unwrap_or(&0),
        g_before + 1,
        "a nested binding update bumps each ancestor generation exactly once"
    );
    assert!(format!("{:?}", runtime.view_tree().unwrap()).contains("42"));
}

#[test]
fn select_dynamic_options_foreach_list_record_and_selection() {
    let source = r#"
app DynamicSelectApp {
  window { title: "Dynamic Select" size: 420, 180 min_size: 320, 120 }
  state mode = "1"
  state choices: List<Record> = [{value: "0", label: "Basic"}, {value: "1", label: "Turbulence"}]
  action mode_changed;
  view {
    VStack(spacing: 8) {
      Select(mode, action: mode_changed) {
        ForEach(choices, choice, key: value) { Option(choice.value, choice.label) }
      }
    }
  }
}
"#;
    let runtime = compile("dynamic_select_foreach.ame", source).expect("compile");
    let view = runtime.view_tree().expect("view tree");
    let children = &view.root.children;
    let crate::view::ViewKind::Select {
        selected, options, ..
    } = &children[0].kind
    else {
        panic!("expected select child");
    };
    assert_eq!(selected, "1");
    assert_eq!(
        options.as_slice(),
        &[
            crate::view::SelectOption::new("0", "Basic"),
            crate::view::SelectOption::new("1", "Turbulence"),
        ]
    );
}

#[test]
fn select_dynamic_options_keyboard_and_a11y() {
    let source = r#"
app DynamicSelectKeyboard {
  window { title: "Dynamic Select Kbd" size: 420, 180 min_size: 320, 120 }
  bind mode: String = "1";
  state choices: List<Record> = [{value: "0", label: "Basic"}, {value: "1", label: "Turbulence"}]
  view {
    VStack(spacing: 8) {
      Select(mode, searchable: true) {
        ForEach(choices, choice, key: value) { Option(choice.value, choice.label) }
      }
    }
    .padding(12)
  }
}
"#;
    let runtime = compile("dynamic_select_kbd.ame", source).expect("compile");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 420,
            height: 180,
        },
    )
    .expect("harness");
    let report = harness.measurement_report().expect("report");
    let select_node = report
        .nodes
        .iter()
        .find(|n| n.kind == "select")
        .expect("select node");
    let [sx, sy, sw, sh] = select_node.geometry.expect("select geom").bounds;
    assert!(
        harness
            .select_tap(f64::from(sx + sw * 0.5), f64::from(sy + sh * 0.5))
            .expect("open select")
    );
    assert!(harness.ime_commit("Basic").expect("filter Basic"));
    assert!(
        harness
            .press_key("Named(Enter)", crate::event::KeyModifiers::default())
            .expect("enter commit")
    );
    assert_eq!(
        harness.app().state("mode"),
        Some(&crate::lang::Value::String("0".to_owned()))
    );
    let updated_report = harness.measurement_report().expect("updated report");
    let updated_select = updated_report
        .nodes
        .iter()
        .find(|n| n.kind == "select")
        .expect("updated select node");
    assert_eq!(updated_select.label.as_deref(), Some("0"));
}

#[test]
fn select_dynamic_options_source_if_and_errors() {
    let source = r#"
app DynamicSelectVariants {
  window { title: "Variants" size: 420, 220 min_size: 320, 160 }
  record Choice { id: String; label: String }
  state mode = "a"
  state show_extra = true
  state choices: List<Choice> = [{id: "a", label: "Alpha"}, {id: "b", label: "Beta"}]
  action mode_changed;
  view {
    VStack(spacing: 8) {
      Select(mode, options: choices, action: mode_changed)
      Select(mode, action: mode_changed) {
        Option("a", "Alpha")
        If(show_extra) {
          Option("c", "Gamma")
        } else {
          Option("d", "Delta")
        }
      }
    }
  }
}
"#;
    let runtime = compile("dynamic_select_variants.ame", source).expect("compile");
    let view = runtime.view_tree().expect("view tree");
    let children = &view.root.children;
    let crate::view::ViewKind::Select {
        options: first_options,
        ..
    } = &children[0].kind
    else {
        panic!("expected first select");
    };
    assert_eq!(
        first_options.as_slice(),
        &[
            crate::view::SelectOption::new("a", "Alpha"),
            crate::view::SelectOption::new("b", "Beta"),
        ]
    );
    let crate::view::ViewKind::Select {
        options: second_options,
        ..
    } = &children[1].kind
    else {
        panic!("expected second select");
    };
    assert_eq!(
        second_options.as_slice(),
        &[
            crate::view::SelectOption::new("a", "Alpha"),
            crate::view::SelectOption::new("c", "Gamma"),
        ]
    );

    let dup_source = r#"
app DupSelect {
  window { title: "Dup" size: 420, 180 min_size: 320, 120 }
  state mode = "0"
  state choices: List<Record> = [{value: "0", label: "A"}, {value: "0", label: "B"}]
  action mode_changed;
  view {
    VStack(spacing: 8) {
      Select(mode, options: choices, action: mode_changed)
    }
  }
}
"#;
    let dup_runtime = compile("dup_select.ame", dup_source).expect("compile");
    let err = dup_runtime.view_tree().expect_err("duplicate id must fail");
    assert!(err.message.contains("duplicate option ID"), "got: {err}");

    let both_source = r#"
app BothSelect {
  window { title: "Both" size: 420, 180 min_size: 320, 120 }
  state mode = "0"
  state choices: List<Record> = [{value: "0", label: "A"}]
  action mode_changed;
  view {
    VStack(spacing: 8) {
      Select(mode, options: choices, action: mode_changed) {
        Option("0", "A")
      }
    }
  }
}
"#;
    let both_err = compile("both_select.ame", both_source).expect_err("must reject both");
    assert!(
        both_err.message.contains("cannot specify both"),
        "got: {both_err}"
    );
}

#[test]
fn parent_binding_update_bumps_descendant_generations_and_refreshes_arena() {
    let source = r#"
app NestedGenerationApp {
  window { title: "Nested Gen" size: 320, 200 min_size: 200, 120 }
  record Name { first: String; last: String }
  record Profile { name: Name; age: Int }
  bind profile: Profile = { name: { first: "A", last: "Z" }, age: 10 };
  view { Text("{profile.name.first}") }
}
"#;
    let mut runtime = compile("nested_generation.ame", source).expect("compiles");
    let before_first = *runtime
        .binding_generations()
        .get("profile.name.first")
        .unwrap_or(&0);
    let before_name = *runtime
        .binding_generations()
        .get("profile.name")
        .unwrap_or(&0);
    let resolved = runtime
        .resolve_state_path(&crate::retained_tree::StatePath::from_dotted(
            "profile.name.first",
        ))
        .expect("nested state path resolves through its root binding");
    let first_handle = runtime
        .binding_handle("profile.name.first")
        .expect("nested binding handle");
    assert_eq!(first_handle, resolved);
    assert_eq!(
        runtime.get_binding_by_handle(first_handle),
        Some(&crate::lang::Value::String("A".to_owned()))
    );

    let next_name = crate::lang::Value::Record(std::collections::BTreeMap::from([
        (
            "first".to_owned(),
            crate::lang::Value::String("B".to_owned()),
        ),
        (
            "last".to_owned(),
            crate::lang::Value::String("Z".to_owned()),
        ),
    ]));
    runtime
        .set_binding("profile.name", next_name)
        .expect("nested record binding accepts the replacement");

    assert!(
        *runtime
            .binding_generations()
            .get("profile.name.first")
            .unwrap_or(&0)
            > before_first,
        "changing a parent record must bump descendant generations"
    );
    assert!(
        *runtime
            .binding_generations()
            .get("profile.name")
            .unwrap_or(&0)
            > before_name
    );
    assert_eq!(
        runtime.get_binding_by_handle(first_handle),
        Some(&crate::lang::Value::String("B".to_owned())),
        "descendant binding arena handles must refresh after a parent update"
    );

    let root_handle = runtime.binding_handle("profile").expect("root handle");
    let before_first_again = *runtime
        .binding_generations()
        .get("profile.name.first")
        .unwrap_or(&0);
    runtime
        .set_binding(
            "profile",
            crate::lang::Value::Record(std::collections::BTreeMap::from([
                (
                    "name".to_owned(),
                    crate::lang::Value::Record(std::collections::BTreeMap::from([
                        (
                            "first".to_owned(),
                            crate::lang::Value::String("C".to_owned()),
                        ),
                        (
                            "last".to_owned(),
                            crate::lang::Value::String("Z".to_owned()),
                        ),
                    ])),
                ),
                ("age".to_owned(), crate::lang::Value::Int(11)),
            ])),
        )
        .expect("root record binding accepts the replacement");
    assert!(
        *runtime
            .binding_generations()
            .get("profile.name.first")
            .unwrap_or(&0)
            > before_first_again
    );
    assert_eq!(
        runtime.get_binding_by_handle(first_handle),
        Some(&crate::lang::Value::String("C".to_owned()))
    );
    assert_eq!(
        runtime.get_binding_by_handle(root_handle),
        runtime.binding("profile"),
        "root arena handle stays in sync with state"
    );
}

#[test]
fn nested_component_calls_hit_the_component_memo() {
    let source = r#"
app NestedMemoApp {
  window { title: "Nested Memo" size: 320, 200 min_size: 200, 120 }
  bind tick: Int = 0;
  bind label: String = "stable";
  component Inner() { Text("{label}") }
  component Outer() {
    VStack(spacing: 4) {
      Inner()
      Text("tick {tick}")
    }
  }
  view { Outer() }
}
"#;
    let mut runtime = compile("nested_memo.ame", source).expect("compiles");
    runtime.view_tree().expect("first build");
    let hits_before = runtime.component_memo_hits.get();
    runtime
        .set_binding("tick", crate::lang::Value::Int(1))
        .expect("tick accepts Int");
    runtime.view_tree().expect("rebuild");
    assert!(
        runtime.component_memo_hits.get() > hits_before,
        "inner component memo must stay reusable across outer rebuilds"
    );
}

#[test]
fn component_memo_is_used_inside_list_rows() {
    let source = r#"
app ListMemoApp {
  window { title: "List Memo" size: 320, 200 min_size: 200, 120 }
  bind tick: Int = 0;
  record Row { id: Int; label: String }
  bind rows: List<Row> = [{ id: 1, label: "alpha" }, { id: 2, label: "beta" }];
  component RowLabel(text: String) { Text("{text}") }
  view {
    VStack(spacing: 4) {
      ForEach(rows, row, key: id) { RowLabel(text: row.label) }
      Text("tick {tick}")
    }
  }
}
"#;
    let mut runtime = compile("list_memo.ame", source).expect("compiles");
    runtime.view_tree().expect("first build");
    let hits_before = runtime.component_memo_hits.get();
    runtime
        .set_binding("tick", crate::lang::Value::Int(1))
        .expect("tick accepts Int");
    runtime.view_tree().expect("rebuild");
    assert!(
        runtime.component_memo_hits.get() > hits_before,
        "component calls inside ForEach rows must share the memo"
    );
}

#[test]
fn native_menu_translation_keys_must_exist_in_fallback() {
    let src = r#"
app MenuMissingKey {
    translations(locale: "en", fallback: "en") {
        locale "en" { save: "Save" }
    }
    window { title: "Menu" size: 320, 200 min_size: 200, 120 }
    action save;
    menu "File" {
        item "{t.missing_menu}" action save;
    }
    view { Text("ok") }
}
"#;
    let err = crate::lang::parser::parse("menu_missing.ame".to_owned(), src)
        .expect_err("native menu label with a key missing from the fallback must fail");
    assert!(err.message.contains("missing_menu"), "got: {err}");
}
