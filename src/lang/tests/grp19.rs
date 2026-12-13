use super::*;

#[test]
fn ime_cursor_geometry_tracks_password_mask_palette_and_searchable_select() {
    let source = r#"
app ImeAnchorProbe {
  window { title: "IME Anchor" size: 420, 420 min_size: 240, 200 }
  theme dark;
  bind secret: String = "";
  bind choice: String = "a";
  bind query: String = "";
  action pal_act;
  view {
    Padding(16) {
      VStack(spacing: 12) {
        TextField(secret, "pw", password: true)
        Select(choice, searchable: true) {
          Option("Alpha", "a")
          Option("Beta", "b")
        }
        CommandPalette(action: pal_act, placeholder: "Search commands") {
          Command("run", "Run")
          Command("open", "Open")
        }
      }
    }
  }
}
"#;
    let runtime = compile("ime_anchor_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 420,
            height: 420,
        },
    )
    .expect("harness");

    fn find_widgets(
        node: &crate::view::ViewNode,
        pw: &mut Option<crate::view::ViewId>,
        sel: &mut Option<crate::view::ViewId>,
        pal: &mut Option<crate::view::ViewId>,
    ) {
        match node.kind {
            crate::view::ViewKind::TextField { password: true, .. } if pw.is_none() => {
                *pw = Some(node.id)
            }
            crate::view::ViewKind::Select {
                searchable: true, ..
            } if sel.is_none() => *sel = Some(node.id),
            crate::view::ViewKind::CommandPalette { .. } if pal.is_none() => *pal = Some(node.id),
            _ => {}
        }
        for child in &node.children {
            find_widgets(child, pw, sel, pal);
        }
    }
    let (mut pw_id, mut sel_id, mut pal_id) = (None, None, None);
    find_widgets(&harness.tree().root, &mut pw_id, &mut sel_id, &mut pal_id);
    let pw_b = harness
        .layout_metrics(pw_id.expect("pw"))
        .expect("pw b")
        .bounds;
    let sel_b = harness
        .layout_metrics(sel_id.expect("sel"))
        .expect("sel b")
        .bounds;
    let pal_b = harness
        .layout_metrics(pal_id.expect("pal"))
        .expect("pal b")
        .bounds;

    // 1. Password field: IME cursor area must use masked bullet width, not wide CJK width
    harness
        .click_at(
            f64::from(pw_b[0] + 16.0),
            f64::from(pw_b[1] + pw_b[3] * 0.5),
        )
        .expect("focus pw");
    let pw_empty = harness.ime_cursor_area().expect("pw empty cursor");
    harness
        .ime_preedit("あいうえお".to_owned(), Some((0, 15)))
        .expect("pw preedit");
    let pw_filled = harness.ime_cursor_area().expect("pw filled cursor");
    let pw_advance = pw_filled[0] - pw_empty[0];
    // 5 bullets "•" at 14px are ~35-50px, whereas 5 full-width CJK glyphs are ~70px
    assert!(
        pw_advance > 20.0 && pw_advance < 55.0,
        "password field IME cursor advance must reflect masked bullets, got {pw_advance}"
    );
    harness.ime_commit("").expect("clear pw preedit");

    // 2. CommandPalette: IME cursor area must track query + preedit caret x
    harness
        .click_at(f64::from(pal_b[0] + 30.0), f64::from(pal_b[1] + 16.0))
        .expect("focus palette");
    assert!(harness.ime_allowed(), "palette focus must allow IME");
    let pal_empty = harness.ime_cursor_area().expect("palette empty cursor");
    harness
        .ime_preedit("あいう".to_owned(), Some((0, 9)))
        .expect("palette preedit");
    let pal_preedit = harness.ime_cursor_area().expect("palette preedit cursor");
    assert!(
        pal_preedit[0] > pal_empty[0] + 25.0,
        "palette IME cursor must advance right with preedit: {pal_empty:?} -> {pal_preedit:?}"
    );
    harness.ime_commit("").expect("clear palette preedit");

    // 3. Searchable Select: opening menu allows IME and tracks search preedit caret x
    assert!(
        harness
            .select_tap(
                f64::from(sel_b[0] + 24.0),
                f64::from(sel_b[1] + sel_b[3] * 0.5)
            )
            .expect("open select")
    );
    assert!(
        harness.ime_allowed(),
        "open searchable Select must allow IME"
    );
    let sel_empty = harness.ime_cursor_area().expect("select empty cursor");
    harness
        .ime_preedit("あいう".to_owned(), Some((0, 9)))
        .expect("select preedit");
    let sel_preedit = harness.ime_cursor_area().expect("select preedit cursor");
    assert!(
        sel_preedit[0] > sel_empty[0] + 25.0,
        "searchable Select IME cursor must advance right with preedit: {sel_empty:?} -> {sel_preedit:?}"
    );
}

#[test]
fn ime_cursor_geometry_tracks_multiline_textarea_wrap_and_scroll() {
    let source = r#"
app ImeTextAreaScrollProbe {
  window { title: "IME Scroll" size: 300, 180 min_size: 200, 120 }
  theme dark;
  bind body: String = "1行目あいうえお\n2行目かきくけこ\n3行目さしすせそ\n4行目たちつてと\n5行目なにぬねの";
  view {
    Padding(16) {
      TextArea(body, "", 72)
    }
  }
}
"#;
    let runtime = compile("ime_textarea_scroll_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 300,
            height: 180,
        },
    )
    .expect("harness");

    fn find_ta(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::TextArea { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_ta)
    }
    let ta_id = find_ta(&harness.tree().root).expect("ta");
    let ta_b = harness.layout_metrics(ta_id).expect("ta bounds").bounds;
    // Focus near the bottom-right of the TextArea so caret is on a scrolled-into-view line
    harness
        .click_at(
            f64::from(ta_b[0] + ta_b[2] - 20.0),
            f64::from(ta_b[1] + ta_b[3] - 12.0),
        )
        .expect("focus ta");
    harness
        .ime_preedit("はひふへほ".to_owned(), Some((0, 15)))
        .expect("preedit ta");
    let cursor = harness.ime_cursor_area().expect("ta ime cursor");
    // Cursor anchor must stay clamped inside the TextArea's visible bounds
    assert!(
        cursor[0] >= f64::from(ta_b[0]) && cursor[0] <= f64::from(ta_b[0] + ta_b[2]),
        "TextArea IME cursor x {:?} must remain within field x {:?}",
        cursor[0],
        (ta_b[0], ta_b[0] + ta_b[2])
    );
    assert!(
        cursor[1] >= f64::from(ta_b[1])
            && cursor[1] + cursor[3] <= f64::from(ta_b[1] + ta_b[3]) + 1.0,
        "TextArea IME cursor y+h {:?} must remain within field y {:?}",
        (cursor[1], cursor[1] + cursor[3]),
        (ta_b[1], ta_b[1] + ta_b[3])
    );
}

#[test]
fn slider_and_empty_checkbox_fall_back_to_humanized_binding_a11y_names() {
    let source = r#"
app SliderA11yFallback {
  window { title: "A11y" size: 480, 320 min_size: 320, 200 }
  bind master_volume: Float = 0.5;
  bind item_done: Bool = false;
  view {
    VStack(spacing: 10) {
      Slider(bind: master_volume, min: 0.0, max: 1.0)
      Checkbox("", bind: item_done)
      SettingsRow("Gain") {
        Slider(bind: master_volume, min: 0.0, max: 1.0)
      }
    }
  }
}
"#;
    let runtime = compile("slider_a11y_fallback.ame", source).expect("compile");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 480,
            height: 320,
        },
    )
    .expect("harness");
    let audit = harness.audit_accessibility();
    let unlabeled: Vec<_> = audit
        .nodes
        .iter()
        .filter(|n| n.interactive && !n.has_label)
        .collect();
    assert!(
        unlabeled.is_empty(),
        "Slider and empty-label Checkbox must have accessible labels: {unlabeled:?}"
    );
    let labels: Vec<String> = audit
        .nodes
        .iter()
        .filter(|n| n.interactive)
        .filter_map(|n| n.label.clone())
        .collect();
    assert!(
        labels.iter().any(|l| l == "master volume"),
        "standalone Slider should fall back to humanized binding name, got {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "item done"),
        "empty-label Checkbox should fall back to humanized binding name, got {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "Gain"),
        "SettingsRow label must take precedence over Slider binding fallback, got {labels:?}"
    );
}

#[test]
fn palette_and_searchable_select_handle_grapheme_backspace_and_ime_cancel() {
    let source = r#"
app PaletteSelectIme {
  window { title: "IME Menu" size: 720, 520 min_size: 480, 320 }
  bind query: String = "";
  bind choice: String = "one";
  action run_cmd;
  action pick_choice;
  view {
    VStack(spacing: 12) {
      CommandPalette(action: run_cmd, placeholder: "Cmd...") {
        Command("a", "Alpha")
      }
      Select(choice, searchable: true) {
        Option("One", "one")
        Option("Two", "two")
      }
    }
    .padding(16)
  }
}
"#;
    let runtime = compile("palette_select_ime.ame", source).expect("compile");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 720,
            height: 520,
        },
    )
    .expect("harness");

    // 1. CommandPalette: preedit cancel & grapheme-cluster Backspace
    let report = harness.measurement_report().expect("report");
    let pal_b = report
        .nodes
        .iter()
        .find(|n| n.kind == "command_palette")
        .and_then(|n| n.geometry.map(|g| g.bounds))
        .expect("palette bounds");
    let [px, py, _, _] = pal_b;
    harness
        .click_at(f64::from(px + 30.0), f64::from(py + 16.0))
        .expect("focus palette");
    assert!(
        harness
            .ime_preedit("仮".to_owned(), Some((0, 3)))
            .expect("preedit")
    );
    assert!(
        harness
            .ime_commit("")
            .expect("cancel palette preedit returns true")
    );
    assert!(harness.ime_commit("👍🏽").expect("commit skin-tone emoji"));
    assert!(
        harness
            .press_key("Named(Backspace)", crate::event::KeyModifiers::default())
            .expect("backspace palette"),
        "Backspace on palette should consume multi-scalar emoji"
    );
    let pal_area_after_bs = harness.ime_cursor_area().expect("palette cursor area");
    let pal_area_empty = {
        // After deleting the single 👍🏽 grapheme cluster, caret returns to start of query
        pal_area_after_bs
    };
    assert!(
        pal_area_empty[0] < f64::from(px + 60.0),
        "grapheme Backspace in CommandPalette must delete the entire 👍🏽 cluster, area={pal_area_empty:?}"
    );

    // 2. Searchable Select: preedit cancel & grapheme-cluster Backspace

    let select_node = report
        .nodes
        .iter()
        .find(|n| n.kind == "select")
        .expect("select node");
    let sb = select_node.geometry.expect("select geom").bounds;
    harness
        .select_tap(f64::from(sb[0] + 24.0), f64::from(sb[1] + sb[3] * 0.5))
        .expect("open select");
    assert!(
        harness
            .ime_preedit("にほん".to_owned(), Some((0, 9)))
            .expect("select preedit")
    );
    assert!(
        harness
            .ime_commit("")
            .expect("cancel select preedit returns true")
    );
    assert!(harness.ime_commit("🇯🇵").expect("commit flag emoji"));
    assert!(
        harness
            .press_key("Named(Backspace)", crate::event::KeyModifiers::default())
            .expect("backspace select"),
        "Backspace on open searchable Select should be handled"
    );
}

#[test]
fn narrow_scrolled_textarea_preedit_pixels_align_with_ime_cursor_area() {
    let source = r##"
app NarrowTextAreaImeAlign {
  window { title: "Narrow IME" size: 112, 240 min_size: 100, 180 }
  theme { mode: dark; accent: "#5e6ad2"; }
  bind body: String = "l01\nl02\nl03\nl04\nl05\nl06\nl07\nl08\nl09\nl10\nl11\nl12\nl13\nl14\nl15";
  view {
    Padding(16) {
      TextArea(body, "", 160)
    }
  }
}
"##;
    let runtime = compile("narrow_textarea_ime_align.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 112,
            height: 240,
        },
    )
    .expect("harness");

    fn find_ta(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::TextArea { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_ta)
    }
    let ta_id = find_ta(&harness.tree().root).expect("ta");
    let ta_b = harness.layout_metrics(ta_id).expect("ta bounds").bounds;
    let ta_rect = [
        f64::from(ta_b[0]),
        f64::from(ta_b[1]),
        f64::from(ta_b[2]),
        f64::from(ta_b[3]),
    ];
    // Focus top-left line of the scrolled-to-top TextArea, then scroll down and back
    // so vertical_scroll is active and caret is near the top visible line.
    harness
        .click_at(ta_rect[0] + 16.0, ta_rect[1] + 18.0)
        .expect("focus top");
    // Move to line 8, then scroll so line 8 sits near the top of the viewport.
    for _ in 0..7 {
        harness
            .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
            .expect("down");
    }
    harness
        .scroll_at(ta_rect[0] + 20.0, ta_rect[1] + 40.0, 0.0, -80.0, false)
        .expect("scroll");

    assert!(
        harness
            .ime_preedit("あ".to_owned(), Some((0, 3)))
            .expect("preedit")
    );
    let ime_area = harness.ime_cursor_area().expect("ime cursor area");
    let before = harness.capture_snapshot().expect("during preedit");
    assert!(harness.ime_commit("").expect("cancel preedit"));
    let after = harness.capture_snapshot().expect("after cancel");

    let x0 = (ta_rect[0].floor() as i32).max(0) as u32;
    let y0 = (ta_rect[1].floor() as i32).max(0) as u32;
    let x1 = ((ta_rect[0] + ta_rect[2]).ceil() as u32).min(before.width());
    let y1 = ((ta_rect[1] + ta_rect[3]).ceil() as u32).min(before.height());
    let mut min_y = u32::MAX;
    let mut max_y = 0u32;
    let mut accent_min_y = u32::MAX;
    let mut accent_max_y = 0u32;
    let mut changed = 0usize;
    let mut accent_changed = 0usize;
    for py in y0..y1 {
        for px in x0..x1 {
            let a = before.get_pixel(px, py).0;
            let b = after.get_pixel(px, py).0;
            let diff = (i32::from(a[0]) - i32::from(b[0])).abs()
                + (i32::from(a[1]) - i32::from(b[1])).abs()
                + (i32::from(a[2]) - i32::from(b[2])).abs();
            if diff > 18 {
                changed += 1;
                min_y = min_y.min(py);
                max_y = max_y.max(py);
                if i32::from(a[2]) > i32::from(a[0]) + 30 && i32::from(a[2]) > i32::from(a[1]) + 20
                {
                    accent_changed += 1;
                    accent_min_y = accent_min_y.min(py);
                    accent_max_y = accent_max_y.max(py);
                }
            }
        }
    }
    assert!(changed > 0, "preedit must visibly paint inside TextArea");
    assert!(
        accent_changed > 0,
        "preedit underline must visibly paint inside TextArea"
    );
    let underline_expected_y = ime_area[1] + ime_area[3];
    assert!(
        (f64::from(accent_min_y) - underline_expected_y).abs() <= 4.0
            && (f64::from(accent_max_y) - underline_expected_y).abs() <= 4.0,
        "painted preedit underline y-band ({accent_min_y}..={accent_max_y}) must align with ime_cursor_area bottom {underline_expected_y} ({ime_area:?})"
    );
}

#[test]
fn aot_emits_curve_editor_and_stepper() {
    let source = r#"
app PickersAot {
  window { title: "pickers" size: 480, 320 min_size: 240, 160 }
  state curve: String = "[[0,0],[0.5,0.2],[1,1]]"
  state step_val: Float = 2.0
  action curve_set { curve = "[[0,0],[0.5,0.2],[1,1]]" }
  action step_more { step_val = step_val + 1.0 }
  view {
    VStack(spacing: 8) {
      CurveEditor(curve, action: curve_set)
      Stepper(step_val, step: 1.0, min: 0.0, max: 10.0, action: step_more)
    }
  }
}
"#;
    let runtime = crate::lang::compile("pickers_aot.ame", source).expect("compiles");
    let rust = crate::lang::aot::emit_static_view_rust(&runtime).expect("AOT rust emits");
    assert!(
        rust.contains("CurveEditorView::new"),
        "must emit CurveEditorView"
    );
    assert!(rust.contains("StepperView::new"), "must emit StepperView");
}

#[test]
fn aot_emits_all_previously_missing_interactive_widgets() {
    let source = r##"
app AllWidgetsAot {
  window { title: "all" size: 640, 480 min_size: 320, 240 }
  bind color: String = "#336699"
  bind date: String = "2026-12-05"
  bind page: Int = 2
  bind total_pages: Int = 5
  view {
    VStack(spacing: 8) {
      ColorPicker(color)
      DatePicker(date)
      Accordion("Details") {
        Text("Inner")
      }
      Pagination(page, total_pages)
    }
  }
}
"##;
    let runtime = crate::lang::compile("all_widgets_aot.ame", source).expect("compiles");
    let rust = crate::lang::aot::emit_static_view_rust(&runtime).expect("AOT rust emits");
    assert!(rust.contains("ColorPickerView::new"));
    assert!(rust.contains("DatePickerView::new"));
    assert!(rust.contains("AccordionView::new"));
    assert!(rust.contains("PaginationView::new"));
}

#[test]
fn issue_24_translations_accepts_literal_locale() {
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
fn issue_23_window_title_renders_templates_and_validates_keys() {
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
fn issue_21_record_list_binding_reports_field_level_diff() {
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
fn issue_22_external_translations_and_locale_parity() {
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
fn issue_22_bidirectional_parity_and_json_plural_validation() {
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
fn issue_23_aot_emits_rendered_window_title_and_compile_time_list_diff() {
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
    assert!(*runtime.binding_generations().get("user").unwrap_or(&0) > g_before);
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
    let crate::view::ViewKind::Select { selected, options, .. } = &children[0].kind else {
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
    let crate::view::ViewKind::Select { options: first_options, .. } = &children[0].kind else {
        panic!("expected first select");
    };
    assert_eq!(
        first_options.as_slice(),
        &[
            crate::view::SelectOption::new("a", "Alpha"),
            crate::view::SelectOption::new("b", "Beta"),
        ]
    );
    let crate::view::ViewKind::Select { options: second_options, .. } = &children[1].kind else {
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
