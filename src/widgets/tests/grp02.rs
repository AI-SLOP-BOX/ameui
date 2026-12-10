use super::*;

#[test]
fn constrained_row_reflows_text_height_and_reuses_the_correct_measurement() {
    let text = "界".repeat(150);
    let tree = View::HStack(vec![
        View::Text(text),
        View::Button(crate::view::ButtonView::new("Open settings")),
    ])
    .build()
    .expect("tree builds")
    .tree;
    fn find_text(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Text(_)) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_text)
    }
    let text_id = find_text(&tree.root).expect("text node is present");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let narrow = crate::app::Viewport {
        width: 1200,
        height: 300,
    };
    renderer
        .draw(&mut scene, &tree, narrow, &mut states, &Theme::light(), 1.0)
        .expect("narrow frame draws");
    let text_layout = renderer.layout_nodes[&text_id];
    let narrow_bounds = renderer.layout_tree.layout(text_layout).unwrap();
    let narrow_height = narrow_bounds.size.height;
    assert!(narrow_height > 30.0, "text should wrap: {narrow_bounds:?}");

    renderer
        .draw_with_layout_reuse(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 1800,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("wide frame reflows");
    let wide_bounds = renderer.layout_tree.layout(text_layout).unwrap();
    assert!(
        wide_bounds.size.height < narrow_height,
        "wide layout should reduce wrapped text height: {wide_bounds:?}"
    );
}

#[test]
fn measured_caption_height_accounts_for_wrapped_latin_text() {
    let mut renderer = WidgetRenderer::new();
    let text = "Collect small ideas here before they disappear.";
    let (_, one_line_height) = renderer.measure_text(text, 13.0);
    let (_, wrapped_height) = renderer.measure_text_wrapped(text, 13.0, 220.0);

    assert!(
        wrapped_height > one_line_height,
        "wrapped height {wrapped_height} must exceed intrinsic line height {one_line_height}"
    );
}

#[test]
fn nested_card_caption_uses_its_constrained_wrapped_height() {
    let caption = "Collect small ideas here before they disappear.";
    let tree = View::Frame {
        width: Some(280),
        height: None,
        animation: None,
        child: Box::new(View::Card(vec![View::Stack {
            axis: crate::view::StackAxis::Vertical,
            spacing: 4,
            children: vec![View::ScrollView {
                height: 180,
                follow_bottom: false,
                scroll_to: None,
                children: vec![View::Stack {
                    axis: crate::view::StackAxis::Vertical,
                    spacing: 4,
                    children: vec![
                        View::Button(crate::view::ButtonView::new("Ideas for later")),
                        View::Caption(caption.to_owned()),
                    ],
                }],
            }],
        }])),
    }
    .build()
    .expect("tree builds")
    .tree;
    fn find_caption(node: &ViewNode, caption: &str) -> Option<ViewId> {
        if matches!(&node.kind, ViewKind::Caption(value) if value == caption) {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_caption(child, caption))
    }
    let caption_id = find_caption(&tree.root, caption).expect("caption is present");
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 300,
            },
            &mut StateContext::default().view_state_store(),
            &Theme::light(),
            1.0,
        )
        .expect("frame draws");
    let bounds = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&caption_id])
        .unwrap();
    assert!(
        bounds.size.width <= 232.0,
        "scroll content exceeded card width: {bounds:?}"
    );
    assert!(
        bounds.size.height > 17.0,
        "caption did not wrap: {bounds:?}"
    );
}

#[test]
fn cursor_moves_by_grapheme_not_inside_a_combining_character() {
    let text = "か\u{3099}";
    assert_eq!(previous_boundary(text, text.len()), 0);
    assert_eq!(next_boundary(text, 0), text.len());
    assert_eq!(clamp_boundary(text, 3), 0);
    assert_eq!(clamp_boundary("abc", 3), 3);
    assert_eq!(previous_boundary("abc", 3), 2);
}

#[test]
fn req366_text_field_paint_uses_cj_safe_minimum_height() {
    let tree = crate::view::View::TextField(crate::view::TextFieldView::new(
        "フォルダー名",
        "placeholder",
    ))
    .build()
    .expect("tree builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 120,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text field paints");
    // REQ-366: CJK ink must never clip; the single-line field reserves a full
    // line box at 16px body type (min 28px control height).
    let text_field = renderer
        .text_field_bounds
        .first()
        .expect("a text field bounds entry is pushed");
    assert!(
        text_field.height >= 28.0,
        "single-line TextField reserves a CJK-safe height, got {}",
        text_field.height
    );
}

#[test]
fn ime_preedit_is_composed_without_changing_committed_text() {
    let committed = "タスク";
    let editor = TextEditorState {
        cursor: "タ".len(),
        anchor: "タ".len(),
        preedit: "にゅう".to_owned(),
        preedit_cursor: Some((0, "にゅ".len())),
        horizontal_scroll: 0.0,
        ..Default::default()
    };

    let (display, caret) = compose_preedit(committed, &editor);

    assert_eq!(display, "タにゅうスク");
    assert_eq!(caret, "タにゅ".len());
    assert_eq!(committed, "タスク");
}

#[test]
fn ime_commit_replaces_selection_only_after_preedit_is_committed() {
    let (mut renderer, id) = focused_editor("a🙂b", 5, 1);
    assert!(renderer.update_preedit("にほん".to_owned(), Some((3, 9))));
    assert_eq!(renderer.text_field_bounds[0].value, "a🙂b");
    let (preview, _) = compose_preedit(
        &renderer.text_field_bounds[0].value,
        &renderer.text_field_bounds[0].editor.get(),
    );
    assert_eq!(preview, "aにほんb");

    assert_eq!(
        renderer.insert_text("日本語"),
        Some((id, "a日本語b".to_owned()))
    );
    let field = &renderer.text_field_bounds[0];
    let editor = field.editor.get();
    assert!(editor.preedit.is_empty());
    assert_eq!(editor.cursor, "a日本語".len());
    assert_eq!(editor.anchor, editor.cursor);
}

#[test]
fn text_area_ime_preedit_positions_caret_and_commit_replaces_selection() {
    let original = "予定\n会議";
    let selection_start = "予定\n".len();
    let (mut renderer, id) = focused_area(original, original.len(), selection_start);

    assert!(renderer.update_preedit("打合せ".to_owned(), Some((0, "打".len()))));
    let field = renderer.focused_field().unwrap().clone();
    assert_eq!(
        field.value, original,
        "preedit must not mutate committed text"
    );
    let (display, caret) = compose_preedit(&field.value, &field.editor.get());
    assert_eq!(display, "予定\n打合せ");
    assert_eq!(caret, selection_start + "打".len());
    let (_, ime_y) = renderer.ime_cursor_location().expect("IME caret exists");
    assert!(
        ime_y > 24.0,
        "IME caret should stay on the second line: {ime_y}"
    );

    assert_eq!(
        renderer.insert_text("打ち合わせ"),
        Some((id, "予定\n打ち合わせ".to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert!(editor.preedit.is_empty());
    assert_eq!(editor.cursor, "予定\n打ち合わせ".len());
    assert_eq!(editor.anchor, editor.cursor);

    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, original.to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!(editor.cursor, original.len());
    assert_eq!(editor.anchor, selection_start);
}

#[test]
fn text_area_resize_preserves_ime_preedit_cursor_and_selection() {
    let value = "予定の確認\n議事録を作るために担当者へ連絡する";
    let selection_start = "予定の確認\n議事録".len();
    let tree = View::TextArea(TextAreaView::new(value, "").height(240))
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.focused_text_field = Some(tree.root.identity.clone());
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 700,
                height: 500,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial wide frame draws");
    let field = renderer.focused_field().expect("TextArea is focused");
    let wide_width = field.width;
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = selection_start;
    });
    assert!(renderer.update_preedit("会議".to_owned(), Some((0, "会".len()))));

    renderer
        .draw_with_layout_reuse(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 500,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("narrow resized frame draws");

    let field = renderer.focused_field().expect("focus survives resize");
    assert!(
        field.width < wide_width,
        "TextArea width should respond to resize"
    );
    let editor = field.editor.get();
    assert_eq!(
        field.value, value,
        "IME preedit must not commit during resize"
    );
    assert_eq!(editor.cursor, value.len());
    assert_eq!(editor.anchor, selection_start);
    assert_eq!(editor.preedit, "会議");
    assert_eq!(editor.preedit_cursor, Some((0, "会".len())));
    assert!(renderer.ime_cursor_location().is_some());
}

#[test]
fn cancelling_text_area_preedit_preserves_committed_selection() {
    let original = "予定\n会議";
    let selection_start = "予定\n".len();
    let (mut renderer, _) = focused_area(original, original.len(), selection_start);
    assert!(renderer.update_preedit("打合せ".to_owned(), Some((0, 3))));
    assert!(renderer.cancel_preedit());
    let field = renderer.focused_field().unwrap();
    assert_eq!(field.value, original);
    let editor = field.editor.get();
    assert!(editor.preedit.is_empty());
    assert_eq!(editor.cursor, original.len());
    assert_eq!(editor.anchor, selection_start);
    assert!(!renderer.cancel_preedit());
}

#[test]
fn sub_one_scale_factor_is_preserved_for_rasterization() {
    assert_eq!(usable_scale_factor(0.8), 0.8);
    assert_eq!(usable_scale_factor(f32::NAN), 1.0);
}

#[test]
fn insertion_replaces_grapheme_selection_and_backspace_stays_on_boundaries() {
    let (mut renderer, id) = focused_editor("a🙂b", 5, 1);
    assert_eq!(renderer.insert_text("語"), Some((id, "a語b".to_owned())));
    let (changed_id, value) = renderer
        .edit_key("Named(Backspace)", KeyModifiers::default())
        .expect("backspace changes text");
    assert_eq!(changed_id, id);
    assert_eq!(value, "ab");
    let editor = renderer.text_field_bounds[0].editor.get();
    assert_eq!(editor.cursor, 1);
    assert_eq!(editor.anchor, 1);
}

#[test]
fn single_line_input_filters_line_breaks_and_other_controls() {
    let (mut renderer, id) = focused_editor("", 0, 0);
    assert_eq!(
        renderer.insert_text("hello\nworld\t\u{0000}"),
        Some((id, "helloworld".to_owned()))
    );
}

#[test]
fn horizontal_text_scroll_keeps_the_caret_visible_and_clamps_after_deletion() {
    assert_eq!(visible_text_scroll(0.0, 1200.0, 1200.0, 240.0, true), 960.0);
    assert_eq!(visible_text_scroll(960.0, 80.0, 1200.0, 240.0, true), 80.0);
    assert_eq!(visible_text_scroll(960.0, 40.0, 100.0, 240.0, true), 0.0);
    assert_eq!(visible_text_scroll(960.0, 40.0, 100.0, 240.0, false), 0.0);
}

#[test]
fn text_editing_supports_undo_redo_and_new_edits_clear_redo() {
    let (mut renderer, id) = focused_editor("note", 4, 4);
    assert_eq!(renderer.insert_text("!"), Some((id, "note!".to_owned())));
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, "note".to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!((editor.cursor, editor.anchor), (4, 4));
    assert_eq!(
        renderer.edit_key(
            "y",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, "note!".to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!((editor.cursor, editor.anchor), (5, 5));
    assert_eq!(
        renderer.edit_key("Named(Backspace)", KeyModifiers::default()),
        Some((id, "note".to_owned()))
    );
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, "note!".to_owned()))
    );
    renderer.insert_text("?");
    assert_eq!(
        renderer.edit_key(
            "y",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        None,
        "a new edit after undo invalidates the redo branch"
    );
}

#[test]
fn consecutive_typing_is_grouped_until_the_cursor_moves() {
    let (mut renderer, id) = focused_editor("", 0, 0);
    assert_eq!(renderer.insert_text("h"), Some((id, "h".to_owned())));
    assert_eq!(renderer.insert_text("i"), Some((id, "hi".to_owned())));
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, String::new())),
        "one undo removes the consecutive typing run"
    );
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                shift: true,
                ..Default::default()
            }
        ),
        Some((id, "hi".to_owned()))
    );

    renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default());
    assert_eq!(renderer.insert_text("!"), Some((id, "h!i".to_owned())));
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        ),
        Some((id, "hi".to_owned())),
        "cursor movement starts a separate undo group"
    );
}

#[test]
fn text_edit_history_is_bounded() {
    let mut history = Vec::new();
    for index in 0..TEXT_EDIT_HISTORY_LIMIT + 1 {
        push_text_history(
            &mut history,
            TextEditSnapshot {
                value: index.to_string(),
                cursor: 0,
                anchor: 0,
                cursor_affinity: crate::widgets::Affinity::Before,
                anchor_affinity: crate::widgets::Affinity::Before,
            },
        );
    }
    assert_eq!(history.len(), TEXT_EDIT_HISTORY_LIMIT);
    assert_eq!(history.first().unwrap().value, "1");
    push_text_history(
        &mut history,
        TextEditSnapshot {
            value: "x".repeat(TEXT_EDIT_HISTORY_BYTE_LIMIT + 1),
            cursor: 0,
            anchor: 0,
            cursor_affinity: crate::widgets::Affinity::Before,
            anchor_affinity: crate::widgets::Affinity::Before,
        },
    );
    assert!(
        history.iter().map(|entry| entry.value.len()).sum::<usize>()
            <= TEXT_EDIT_HISTORY_BYTE_LIMIT
    );
}

#[test]
fn text_area_preserves_line_breaks_and_moves_within_logical_lines() {
    let (mut renderer, id) = focused_area("alpha\nbeta", 5, 5);
    assert_eq!(
        renderer.insert_text("\ngamma"),
        Some((id, "alpha\ngamma\nbeta".to_owned()))
    );
    assert_eq!(
        renderer.edit_key("Named(Home)", KeyModifiers::default()),
        None
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 6);
    assert_eq!(renderer.focused_field().unwrap().editor.get().anchor, 6);
    assert_eq!(
        renderer.edit_key("Named(End)", KeyModifiers::default()),
        None
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 11);
    assert_eq!(renderer.focused_field().unwrap().editor.get().anchor, 11);
    assert_eq!(
        renderer.edit_key("Named(ArrowUp)", KeyModifiers::default()),
        None
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 5);
    assert_eq!(
        renderer.insert_text("\n"),
        Some((id, "alpha\n\ngamma\nbeta".to_owned()))
    );
}

#[test]
fn text_area_home_end_follow_wrapped_visual_rows_and_document_modifiers() {
    let text = format!("header\n{}", "界".repeat(80));
    let cursor = 20;
    let (mut renderer, _) = focused_area(&text, cursor, cursor);

    assert_eq!(
        renderer.edit_key("Named(Home)", KeyModifiers::default()),
        None
    );
    let visual_start = renderer.focused_field().unwrap().editor.get().cursor;
    assert!(visual_start > 0 && visual_start < cursor, "{visual_start}");
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().anchor,
        visual_start
    );

    let (mut renderer, _) = focused_area(&text, cursor, cursor);
    renderer.edit_key("Named(End)", KeyModifiers::default());
    let visual_end = renderer.focused_field().unwrap().editor.get().cursor;
    assert!(
        visual_end > cursor && visual_end < text.len(),
        "{visual_end}"
    );
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().anchor,
        visual_end
    );

    let (mut renderer, _) = focused_area(&text, cursor, cursor);
    renderer.edit_key(
        "Named(Home)",
        KeyModifiers {
            shift: true,
            ..Default::default()
        },
    );
    let selection = renderer.focused_field().unwrap().editor.get();
    assert_eq!(selection.anchor, cursor);
    assert!(selection.cursor < selection.anchor);

    let (mut renderer, _) = focused_area(&text, cursor, cursor);
    renderer.edit_key(
        "Named(Home)",
        KeyModifiers {
            control: true,
            ..Default::default()
        },
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 0);
    renderer.edit_key(
        "Named(End)",
        KeyModifiers {
            control: true,
            ..Default::default()
        },
    );
    assert_eq!(
        renderer.focused_field().unwrap().editor.get().cursor,
        text.len()
    );
}

#[test]
fn text_area_selection_and_caret_use_the_cosmic_text_layout() {
    let (mut renderer, _) = focused_area("first\nsecond", 6, 6);
    let (ime_x, ime_y) = renderer.ime_cursor_location().unwrap();
    assert!((ime_x - 13.0).abs() < 2.0);
    assert!((ime_y - 33.6).abs() < 0.1);
    assert!(renderer.select_to_point(40.0, 44.0));
    assert_eq!(renderer.selected_text().as_deref(), Some("sec"));
}

#[test]
fn text_area_pointer_hit_testing_uses_soft_wrapped_visual_lines() {
    let value = "abcdefghijklmno";
    let (mut renderer, _) = focused_area(value, 0, 0);
    let mut field = renderer.text_field_bounds[0].clone();
    field.width = 100.0;
    renderer.text_field_bounds[0].width = 100.0;
    let cursor = renderer.cursor_index_at(&field, 13.0, 46.0);
    assert!(
        cursor > 0,
        "second visual line should map past the first byte"
    );
    assert!(
        cursor < value.len(),
        "hit near the start of the wrapped row"
    );
    assert!(value.is_char_boundary(cursor));
    let spans = renderer.text_area_selection_spans(value, 76.0, 0, value.len(), 18.0);
    assert!(
        spans.len() >= 2,
        "selection should span visual wrapped rows"
    );
}

#[test]
fn text_area_scroll_is_bounded_and_pointer_mapping_tracks_the_viewport() {
    let value = (0..24)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    let (mut renderer, _) = focused_area(&value, value.len(), value.len());
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.scroll_at(120.0, 80.0, -48.0));
    let scroll = field.editor.get().vertical_scroll;
    assert!(scroll > 0.0);
    let moved_cursor = renderer.cursor_index_at(&field, 16.0, 16.0);
    assert!(
        moved_cursor > 0,
        "top viewport hit should follow scrolled text"
    );
    assert!(renderer.scroll_at(120.0, 80.0, -10_000.0));
    let content_height =
        renderer.text_area_content_height(&value, field.width - 24.0, field.font_size);
    let max_scroll = (content_height - (field.height - 24.0)).max(0.0);
    eprintln!(
        "DBG scroll={} max_scroll={} content_height={} field_h={} font={}",
        field.editor.get().vertical_scroll,
        max_scroll,
        content_height,
        field.height,
        field.font_size
    );
    assert!((field.editor.get().vertical_scroll - max_scroll).abs() < 0.1);
    assert!(!renderer.scroll_at(120.0, 80.0, -10.0));
}

#[test]
fn ime_preedit_commit_delete_and_insert_stay_at_caret() {
    let original = "ameui エディタテスト\n2行目: 漢字とEnglishの混在\n3行目: スクロール後";
    let line2_end = "ameui エディタテスト\n2行目: 漢字とEnglishの混在".len();
    let (mut renderer, id) = focused_area(original, line2_end, line2_end);
    renderer.text_field_bounds[0].width = 600.0;
    let (before_x, before_y) = renderer
        .ime_cursor_location()
        .expect("IME cursor before preedit");

    // 1. Preedit at end of Line 2
    assert!(renderer.update_preedit("さっきまでです".to_owned(), Some((0, "さっきまで".len()))));
    let (ime_x, ime_y) = renderer
        .ime_cursor_location()
        .expect("IME cursor during preedit");
    assert!(
        ime_x > before_x && ime_x > 100.0,
        "ime_x={ime_x} before_x={before_x}"
    );
    assert!(
        (ime_y - before_y).abs() < 1.0,
        "ime_y={ime_y} before_y={before_y}"
    );

    // 2. Commit preedit -> caret lands right after "です"
    let after_commit =
        "ameui エディタテスト\n2行目: 漢字とEnglishの混在さっきまでです\n3行目: スクロール後";
    assert_eq!(
        renderer.insert_text("さっきまでです"),
        Some((id, after_commit.to_owned()))
    );
    // Sync field value as the app binding update would
    renderer
        .focused_field()
        .unwrap()
        .editor
        .update(|e| e.cursor = line2_end + "さっきまでです".len());
    let (mut renderer, id) = focused_area(
        after_commit,
        line2_end + "さっきまでです".len(),
        line2_end + "さっきまでです".len(),
    );

    // 3. Backspace at | deletes the last character ("す") right at the caret
    let after_bs =
        "ameui エディタテスト\n2行目: 漢字とEnglishの混在さっきまでで\n3行目: スクロール後";
    assert_eq!(
        renderer.edit_key("Named(Backspace)", KeyModifiers::default()),
        Some((id, after_bs.to_owned()))
    );

    // 4. Typing at | inserts right at the caret
    let (mut renderer, id) = focused_area(
        after_bs,
        line2_end + "さっきまでで".len(),
        line2_end + "さっきまでで".len(),
    );
    let after_insert =
        "ameui エディタテスト\n2行目: 漢字とEnglishの混在さっきまででかな\n3行目: スクロール後";
    assert_eq!(
        renderer.insert_text("かな"),
        Some((id, after_insert.to_owned()))
    );

    // 5. Forward Delete at | (before "\n3行目") removes the newline right after the caret
    let (mut renderer, id) = focused_area(
        after_insert,
        line2_end + "さっきまででかな".len(),
        line2_end + "さっきまででかな".len(),
    );
    let after_del =
        "ameui エディタテスト\n2行目: 漢字とEnglishの混在さっきまででかな3行目: スクロール後";
    assert_eq!(
        renderer.edit_key("Named(Delete)", KeyModifiers::default()),
        Some((id, after_del.to_owned()))
    );
}

#[test]
fn modal_overlay_clears_stepper_hit_bounds_behind_scrim() {
    let base = View::Stepper(crate::view::StepperView::new(1.0, 1.0, 0.0, 10.0));
    let modal = View::Overlay {
        base: Box::new(base),
        foreground: Box::new(View::Text("Modal".to_owned())),
        dismiss_action_id: None,
    };
    let built = modal.build().expect("tree builds");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &built.tree,
            crate::app::Viewport {
                width: 600,
                height: 400,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draws");
    assert!(
        renderer.stepper_bounds.is_empty(),
        "modal overlay must clear base stepper hit bounds behind the scrim"
    );
}
