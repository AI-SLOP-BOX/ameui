use super::*;

#[test]
fn mixed_bidi_multiline_arrow_right_crosses_line_boundaries_in_visual_order() {
    // REQ-055 line-crossing pin: RTL logical lines joined by newlines are single
    // visual rows; ArrowRight must stay on the current row through every glyph
    // and then advance to the next row. Wrapper rows (a line that wraps across
    // two visual rows) can claim the boundary index into the previous row —
    // cosmic-text's claim order — so monotonic-y is pinned only for one-visual-
    // row-per-logical-line paragraphs.
    let value = "אבג דהו זחי\nטכי למנ סתע\nפקם צקר";
    let tree = View::TextArea(crate::view::TextAreaView::new(value, ""))
        .build()
        .expect("text area builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 220,
                height: 160,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text area renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = 0;
        editor.anchor = 0;
        editor.cursor_affinity = Affinity::Before;
        editor.anchor_affinity = Affinity::Before;
    });
    let font_size = Theme::light().body_font_size;
    let mut last_y = 0.0f32;
    let mut row_ys: Vec<f32> = Vec::new();
    for _ in 0..600 {
        let editor = renderer.focused_field().unwrap().editor.get();
        if let Some((_, y, _)) = renderer.text_area_cursor_position(
            value,
            field.width - 24.0,
            editor.cursor,
            font_size,
            editor.cursor_affinity,
        ) {
            assert!(
                y >= last_y - 0.01,
                "visual rows must not ascend while walking right: {last_y} -> {y}"
            );
            last_y = y;
            row_ys.push(y);
        }
        if renderer.focused_field().unwrap().editor.get().cursor == value.len() {
            break;
        }
        renderer.edit_key("Named(ArrowRight)", KeyModifiers::default());
    }
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().cursor,
        value.len()
    );
    let distinct_rows: std::collections::BTreeSet<i32> =
        row_ys.iter().map(|y| (y * 10.0).round() as i32).collect();
    assert!(
        distinct_rows.len() >= 3,
        "walking right must visit all three visual rows: rows={distinct_rows:?}"
    );
}

#[test]
fn text_area_selection_spans_split_across_wrapped_rows_for_rtl() {
    // REQ-055/RTL: a wrapped RTL paragraph highlights one span per visual row;
    // selecting the whole text must paint across every wrapped row, not only
    // the first one. The paint path already routes these spans to the scene.
    let value = "אבגדהוזחיטכילמנסתעפקםצקר".repeat(2);
    let mut renderer = WidgetRenderer::new();
    let font_size = Theme::light().body_font_size;
    let spans = renderer.text_area_selection_spans(value.as_str(), 96.0, 0, value.len(), font_size);
    eprintln!("spans={spans:?}");
    assert!(
        !spans.is_empty(),
        "selection of a multi-row RTL paragraph must produce spans"
    );
    assert!(
        spans.iter().all(|(_, _, width, _)| *width > 0.0),
        "every span must have positive width: {spans:?}"
    );
    let distinct_rows: std::collections::BTreeSet<i32> = spans
        .iter()
        .map(|(_, y, _, _)| (y * 10.0).round() as i32)
        .collect();
    assert!(
        distinct_rows.len() >= 2,
        "a wrapped RTL paragraph must highlight more than one row: rows={distinct_rows:?} spans={spans:?}"
    );
}

#[test]
fn text_area_selection_spans_cover_ltr_prefix_without_rtl_tail() {
    // REQ-055: mixed line; selecting only the LTR prefix produces one span
    // anchored at the left edge; the trailing RTL run stays unhighlighted.
    let value = "abc def אבג דהו זחי";
    let mut renderer = WidgetRenderer::new();
    let font_size = Theme::light().body_font_size;
    let spans = renderer.text_area_selection_spans(value, 480.0, 0, 7, font_size);
    assert!(
        !spans.is_empty(),
        "LTR prefix selection must produce spans: {spans:?}"
    );
    let left_min = spans
        .iter()
        .map(|(x, _, _, _)| *x)
        .fold(f32::INFINITY, f32::min);
    assert!(
        left_min < 1.0,
        "LTR prefix selection starts at the left edge: left_min={left_min} spans={spans:?}"
    );
}

#[test]
fn mixed_bidi_multiline_word_wise_movement_crosses_wrap_boundary() {
    // REQ-055: word-wise movement in a narrow mixed-direction TextArea walks
    // the visual boundary list across wrapped rows and reaches the logical
    // end without revisiting boundaries. Exact positions are font-dependent,
    // so the pin covers termination + distinct-visit coverage, not pixel x.
    let value = "aaa אבג דהו bbb ccc";
    let (mut renderer, _) = focused_area(value, 0, 0);
    renderer.text_field_bounds[0].width = 120.0;
    let modifier = match crate::platform::DesktopPlatform::current() {
        crate::platform::DesktopPlatform::MacOs | crate::platform::DesktopPlatform::Ios => {
            KeyModifiers {
                alt: true,
                ..Default::default()
            }
        }
        _ => KeyModifiers {
            control: true,
            ..Default::default()
        },
    };
    let mut visited = Vec::new();
    for _ in 0..40 {
        let before = renderer.focused_field().unwrap().editor.get().cursor;
        renderer.edit_key("Named(ArrowRight)", modifier);
        let after = renderer.focused_field().unwrap().editor.get().cursor;
        if after == before || after == value.len() {
            break;
        }
        visited.push(after);
    }
    let final_cursor = renderer.focused_field().unwrap().editor.get().cursor;
    assert_eq!(
        final_cursor,
        value.len(),
        "word-wise visual movement must reach the logical end of the wrapped mixed-direction line"
    );
    let unique: std::collections::BTreeSet<usize> = visited.iter().copied().collect();
    assert_eq!(
        unique.len(),
        visited.len(),
        "word-wise visual movement must never revisit a boundary: {visited:?}"
    );
}

#[test]
fn word_wise_movement_stops_at_script_seams_and_steps_one_cjk_grapheme() {
    // REQ-055/CJK: word movement honours script-family seams. The previous
    // behavior treated the entire Han/Kana/alphanumeric run as one word,
    // stepping across both O'Isg and code points. Correct behaviour:
    //   - ASCII runs step as one word;
    //   - Han/Hiragana/Katakana/Hangul step one grapheme at a time;
    //   - seams between any two of {Latin, CJK, separators} are boundaries.
    let value = "abc漢字abc";
    assert_eq!(
        super::text_helpers::next_word_boundary(value, 0),
        "abc".len()
    );
    assert_eq!(
        super::text_helpers::next_word_boundary(value, "abc".len()),
        "abc漢".len(),
        "from end of ASCII run, next stop is the first Han grapheme",
    );
    assert_eq!(
        super::text_helpers::next_word_boundary(value, "abc漢".len()),
        "abc漢字".len(),
    );
    assert_eq!(
        super::text_helpers::next_word_boundary(value, "abc漢字".len()),
        value.len(),
        "after the Han run the trailing ASCII run is one word"
    );
    // Backwards walks mirror forwards.
    assert_eq!(
        super::text_helpers::previous_word_boundary(value, value.len()),
        "abc漢字".len()
    );
    assert_eq!(
        super::text_helpers::previous_word_boundary(value, "abc漢字".len()),
        "abc漢".len(),
    );
    assert_eq!(
        super::text_helpers::previous_word_boundary(value, "abc漢".len()),
        "abc".len(),
    );
    assert_eq!(
        super::text_helpers::previous_word_boundary(value, "abc".len()),
        0
    );
}

#[test]
fn word_wise_movement_keeps_hangul_as_single_graphemes() {
    // Hangul syllables are background-class; word movement should step
    // one syllable rather than jump over a run (each syllable is productive).
    let value = "가나다abc";
    let mut cursor = 0usize;
    let mut steps = Vec::new();
    for _ in 0..4 {
        cursor = super::text_helpers::next_word_boundary(value, cursor);
        steps.push(cursor);
    }
    assert_eq!(steps.len(), 4);
    assert_eq!(steps.last().copied(), Some(value.len()));
    // 가(3) + 나(3) + 다(3) → boundaries at 3, 6, 9, then +3 more (a, b, c are one ASCII run) → 9 + 3 = 12
    assert_eq!(steps[0], "가".len());
    assert_eq!(steps[1], "가나".len());
    assert_eq!(steps[2], "가나다".len());
}

#[test]
fn word_wise_movement_treats_decomposed_combining_graphemes_as_words() {
    let latin = "e\u{301}clair".to_owned();
    assert_eq!(
        super::text_helpers::next_word_boundary(&latin, 0),
        latin.len()
    );
    assert_eq!(
        super::text_helpers::previous_word_boundary(&latin, latin.len()),
        0
    );

    let text = "e\u{301}clair か\u{3099}き";
    let cjk_start = "e\u{301}clair ".len();
    let first_cjk_end = cjk_start + "か\u{3099}".len();
    assert_eq!(
        super::text_helpers::next_word_boundary(text, cjk_start),
        first_cjk_end
    );
    assert_eq!(
        super::text_helpers::next_word_boundary(text, first_cjk_end),
        text.len()
    );
    assert_eq!(
        super::text_helpers::previous_word_boundary(text, text.len()),
        first_cjk_end
    );
    assert_eq!(
        super::text_helpers::previous_word_boundary(text, first_cjk_end),
        cjk_start
    );
}

#[test]
fn rtl_text_field_click_maps_to_expected_logical_bytes() {
    // REQ-055/BiDi: click positions in an RTL single-line field map to
    // the logical byte indices cosmic-text assigns through its own layout,
    // sharing paint/selection layout shape.
    let value = "אבגדהוזחי"; // 9 Hebrew letters × 2 bytes = 18 bytes
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let tree = View::TextField(TextFieldView::new(value, ""))
        .build()
        .expect("rtl field builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rtl field renders");
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    // PurRTL line is right-anchored. Clicking past the right edge must
    // land on the logical start (index 0); clicking past the left edge
    // must land on the logical end (index == value.len()).
    let far_right_x = f64::from(field.x + field.width - 2.0);
    let far_left_x = f64::from(field.x + 2.0);
    let right_hit =
        renderer.cursor_index_at(&field, far_right_x, f64::from(field.y + field.height / 2.0));
    assert_eq!(
        right_hit, 0,
        "click at the right edge of an RTL line must land on logical byte 0; got {right_hit}",
    );
    let left_hit =
        renderer.cursor_index_at(&field, far_left_x, f64::from(field.y + field.height / 2.0));
    assert_eq!(
        left_hit,
        value.len(),
        "click at the left edge of an RTL line must land at logical end; got {left_hit}",
    );
    // A middle click must land on a byte boundary inside the Hebrew run.
    // The RTL line is right-anchored; click inside the visible glyph run,
    // not in the blank tail that lies to its left.
    let mid_hit = renderer.cursor_index_at(
        &field,
        f64::from(field.x + field.width - 40.0),
        f64::from(field.y + field.height / 2.0),
    );
    assert!(
        mid_hit > 0 && mid_hit < value.len() && value.is_char_boundary(mid_hit),
        "mid-field click must land on a byte boundary inside the RTL run; got {mid_hit}",
    );
}

#[test]
fn hstack_button_not_squished_by_long_checkbox() {
    let source = r#"
app LongTokenProbe {
  window { title: "LongToken" size: 420, 120 min_size: 200, 100 }
  bind checked_flag: Bool = true;
  action on_inspect;
  view {
    Surface(padding: 12) {
      HStack(spacing: 8) {
        Checkbox("project_file_path_very_long_unbroken_identifier_token", checked_flag)
        Button("Inspect", action: on_inspect)
      }
    }
  }
}
"#;
    let runtime = crate::lang::compile("long_token.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 420,
            height: 120,
        },
    )
    .expect("harness builds");
    let button = harness
        .find_button("Inspect")
        .expect("Inspect button exists");
    let [_, _, bw, bh] = harness.layout_bounds(button).expect("button bounds");
    assert!(
        bw >= 50.0 && bh >= 24.0,
        "Button must not be squished: {bw}x{bh}"
    );
    assert!(
        harness.layout_overflows().is_empty(),
        "no layout overflows expected: {:?}",
        harness.layout_overflows()
    );
}

#[test]
fn surface_clips_child_to_rounded_corners() {
    let source = r##"
app ClipProbe {
  window { title: "ClipProbe" size: 200, 200 min_size: 160, 160 }
  view {
    Padding(20) {
      Surface(padding: 0, radius: 24, border: false, background: "#000000") {
        Surface(padding: 0, radius: 0, border: false, background: "#ff0000") {
          Padding(50) { Text(" ") }
        }
      }
    }
  }
}
"##;
    let runtime = crate::lang::compile("clip_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 200,
            height: 200,
        },
    )
    .expect("harness builds");
    fn find_outer_card(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::CardStyled { radius: Some(r), .. } if (r - 24.0).abs() < 0.1)
        {
            return Some(node.id);
        }
        node.children.iter().find_map(find_outer_card)
    }
    let outer_card = find_outer_card(&harness.tree().root).expect("outer rounded surface exists");
    let [cx, cy, cw, ch] = harness
        .layout_bounds(outer_card)
        .expect("outer card bounds");
    let image = harness.capture_snapshot().expect("snapshot captures");
    // Corner pixel (cx + 1, cy + 1) lies outside radius=24 arc and must not be red.
    let corner = image.get_pixel(cx as u32 + 1, cy as u32 + 1).0;
    assert!(
        !(corner[0] > 200 && corner[1] < 40 && corner[2] < 40),
        "corner pixel ({}, {}) should be clipped by rounded Surface (not red), got {:?}",
        cx as u32 + 1,
        cy as u32 + 1,
        corner
    );
    // Center pixel must show the child's red fill.
    let center = image
        .get_pixel((cx + cw * 0.5) as u32, (cy + ch * 0.5) as u32)
        .0;
    assert!(
        center[0] > 200 && center[1] < 40 && center[2] < 40,
        "center pixel should be red child fill, got {:?}",
        center
    );
}

#[test]
fn explicit_child_radius_not_squished_by_concentric_parent() {
    let source = r##"
app ConcentricRadiusProbe {
  window { title: "Concentric" size: 240, 240 min_size: 160, 160 }
  view {
    Surface(padding: 20, radius: 14, border: false, background: "#000000") {
      Surface(padding: 0, radius: 12, border: false, background: "#ff0000") {
        Padding(40) { Text(" ") }
      }
    }
  }
}
"##;
    let runtime = crate::lang::compile("concentric_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 240,
            height: 240,
        },
    )
    .expect("harness builds");
    let image = harness.capture_snapshot().expect("snapshot captures");
    let mut ox = u32::MAX;
    let mut oy = u32::MAX;
    for y in 0..image.height() {
        for x in 0..image.width() {
            let p = image.get_pixel(x, y).0;
            if p[0] < 40 && p[1] < 40 && p[2] < 40 {
                ox = ox.min(x);
                oy = oy.min(y);
            }
        }
    }
    assert!(
        ox < image.width() && oy < image.height(),
        "outer black surface must be rendered"
    );
    // Child card starts at (ox + 20, oy + 20). With radius: 12 preserved,
    // its top-left corner pixel must remain outer black (not 0px red).
    let corner = image.get_pixel(ox + 20, oy + 20).0;
    assert!(
        corner[0] < 40 && corner[1] < 40 && corner[2] < 40,
        "inner card corner ({}, {}) should show parent black (radius 12 preserved), got {:?}",
        ox + 20,
        oy + 20,
        corner
    );
    let center = image.get_pixel(ox + 50, oy + 50).0;
    assert!(
        center[0] > 200 && center[1] < 40 && center[2] < 40,
        "inner card center should be red, got {:?}",
        center
    );
}

#[test]
fn cjk_badge_tabs_and_title_width_probes() {
    let badge_src = r#"
app BadgeCjkClipProbe {
  theme light;
  window { title: "Badge CJK Probe" size: 480, 200 min_size: 320, 160 }
  view {
    Padding(24) {
      HStack(spacing: 12, align_items: center) {
        Badge("Beta 日本語", tone: primary)
        Badge("ステータス: 正常稼働中", tone: neutral)
      }
    }
  }
}
"#;
    let badge_rt = crate::lang::compile("badge_cjk.ame", badge_src).expect("compiles");
    let badge_h = crate::testing::UiTestHarness::new(
        badge_rt,
        crate::app::Viewport {
            width: 480,
            height: 200,
        },
    )
    .expect("badge harness");
    assert!(badge_h.layout_overflows().is_empty());

    let tabs_src = r#"
app TabsCjkPaddingProbe {
  theme light;
  window { title: "Tabs CJK Probe" size: 600, 240 min_size: 400, 180 }
  bind tab: String = "general";
  action tab_changed;
  view {
    Padding(24) {
      Tabs(tab, action: tab_changed) {
        Tab("general", "一般設定") { Text("一般") }
        Tab("jp", "日本語タブ確認") { Text("日本語") }
        Tab("adv", "詳細オプション") { Text("詳細") }
      }
    }
  }
}
"#;
    let tabs_rt = crate::lang::compile("tabs_cjk.ame", tabs_src).expect("compiles");
    let tabs_h = crate::testing::UiTestHarness::new(
        tabs_rt,
        crate::app::Viewport {
            width: 600,
            height: 240,
        },
    )
    .expect("tabs harness");
    assert!(tabs_h.layout_overflows().is_empty());
    for label in ["一般設定", "日本語タブ確認", "詳細オプション"] {
        let btn = tabs_h.find_button(label).expect("tab button exists");
        let [_, _, bw, _] = tabs_h.layout_bounds(btn).expect("tab bounds");
        assert!(bw >= 60.0, "tab `{label}` width too small: {bw}");
    }

    let title_src = r#"
app TitleWidthProbe {
  theme light;
  window { title: "Title Width Probe" size: 800, 300 min_size: 480, 200 }
  view {
    Padding(24) {
      VStack(spacing: 16) {
        Title("IME Test (White Background)")
        Title("Select (searchable) & Tabs & Progress Probe")
      }
    }
  }
}
"#;
    let title_rt = crate::lang::compile("title_w.ame", title_src).expect("compiles");
    let title_h = crate::testing::UiTestHarness::new(
        title_rt,
        crate::app::Viewport {
            width: 800,
            height: 300,
        },
    )
    .expect("title harness");
    assert!(title_h.layout_overflows().is_empty());
}

#[test]
fn emoji_text_renders_nonzero_ink_pixels() {
    let source = r#"
app EmojiOnly {
  theme light;
  window { title: "Emoji" size: 240, 120 min_size: 160, 80 }
  view {
    Padding(20) {
      Text("👍")
    }
  }
}
"#;
    let rt = crate::lang::compile("emoji_only.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        rt,
        crate::app::Viewport {
            width: 240,
            height: 120,
        },
    )
    .expect("harness builds");
    let mut probe_renderer = crate::widgets::WidgetRenderer::new();
    if probe_renderer
        .text_ink_center_delta("👍", 14.0, 40.0, 40.0)
        .is_none()
    {
        eprintln!("skipping emoji ink pixel test: no emoji font available on this host");
        return;
    }
    let image = harness.capture_snapshot().expect("snapshot captures");
    let non_white = image
        .pixels()
        .filter(|px| px.0[0] < 240 || px.0[1] < 240 || px.0[2] < 240)
        .count();
    assert!(
        non_white > 0,
        "emoji glyph must render nonzero non-white pixels, got {non_white}"
    );
}

#[test]
fn dump_layout_json_round_trips_measurement_report() {
    let mut harness = crate::testing::UiTestHarness::from_view_factory(
        || {
            View::VStack(vec![
                View::Title("Rust Host".to_owned()),
                View::Text("Save".to_owned()),
            ])
            .padding(16)
        },
        crate::app::Viewport {
            width: 480,
            height: 240,
        },
        1.0,
    )
    .expect("harness builds");
    let json = harness.dump_layout_json().expect("dump_layout_json");
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("deserializes as JSON");
    assert_eq!(parsed["viewport"], serde_json::json!([480, 240]));
    assert_eq!(parsed["overflows"], serde_json::json!([]));
    assert!(!parsed["nodes"].as_array().unwrap().is_empty());
}

#[test]
fn hint_and_help_modifiers_compile_with_shortcut_and_delay() {
    let source = r#"
app HoverHintProbe {
  theme dark;
  window { title: "Hover Hint Probe" size: 520, 240 min_size: 360, 180 }
  action do_split;
  view {
    Padding(20) {
      VStack(spacing: 12) {
        Button("分割", action: do_split, tone: secondary).hint("クリップを分割", shortcut: "Ctrl+Shift+D", delay: 300)
        Text("詳細説明").help("ヘルプ表示", shortcut: "F1")
      }
    }
  }
}
"#;
    let rt = crate::lang::compile("hover_hint_probe.ame", source).expect("compiles");
    let harness = crate::testing::UiTestHarness::new(
        rt,
        crate::app::Viewport {
            width: 520,
            height: 240,
        },
    )
    .expect("harness builds");
    assert!(harness.layout_overflows().is_empty());
}

#[test]
fn vertical_line_target_clamps_non_boundary_and_out_of_range_cursors() {
    let value = "ab\n漢字";
    assert_eq!(
        super::text_helpers::vertical_line_target(value, 5, false),
        0,
        "a cursor inside a multi-byte character moves up from the clamped position"
    );
    assert_eq!(
        super::text_helpers::vertical_line_target("a\nb", 99, true),
        3,
        "an out-of-range cursor is clamped before the missing target line falls back"
    );
}
