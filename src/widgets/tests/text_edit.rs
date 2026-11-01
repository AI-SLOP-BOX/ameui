use super::*;

#[test]
fn clear_button_emits_empty_value_and_supports_undo() {
    let (mut renderer, id) = focused_editor("hello", 5, 5);
    renderer.text_field_bounds[0].clear_button_bounds = Some([200.0, 8.0, 28.0, 28.0]);

    assert_eq!(
        renderer.clear_text_field_at(214.0, 22.0),
        Some((id, String::new()))
    );
    assert_eq!(renderer.focused_text_value().as_deref(), Some(""));
    assert_eq!(
        renderer.edit_key("z", primary_modifiers()),
        Some((id, "hello".to_owned()))
    );
}

#[test]
fn clear_button_hit_region_tracks_scaled_text_field_paint() {
    let tree = View::TextField(
        TextFieldView::new("hello", "Search")
            .prefix("https://")
            .suffix(".com")
            .clearable(true),
    )
    .scale(1.5)
    .build()
    .expect("scaled adorned field builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scaled adorned field renders");
    let [x, y, width, height] = renderer.text_field_bounds[0]
        .clear_button_bounds
        .expect("nonempty clearable field has a clear affordance");
    assert_eq!(
        renderer.clear_text_field_at(f64::from(x + width * 0.5), f64::from(y + height * 0.5)),
        Some((tree.root.children[0].id, String::new()))
    );
}

#[test]
fn stepped_slider_snaps_pointer_and_keyboard_changes() {
    let tree = View::Slider(crate::view::SliderView::new(50.0, 0.0, 100.0).step(5.0))
        .build()
        .expect("stepped slider builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("stepped slider renders");
    let bounds = renderer.slider_bounds[0].clone();
    renderer.focused_slider = Some(bounds.identity.clone());
    let track = SliderTrackGeometry::new(bounds.x, bounds.width);
    assert_eq!(
        renderer.begin_slider_drag(
            f64::from(track.position_at(0.537)),
            f64::from(bounds.y + 12.0)
        ),
        Some((bounds.id, 55.0))
    );
    renderer.end_slider_drag();
    assert_eq!(
        renderer.adjust_focused_slider(1.0, false),
        Some((bounds.id, 60.0))
    );
}

#[test]
fn password_mask_preserves_grapheme_count_and_caret_boundaries() {
    let secret = "A🍣か\u{3099}";
    let masked = mask_password_text(secret);
    assert_eq!(masked, "•••");
    assert_eq!(mask_password_offset(secret, secret.len()), masked.len());
    assert_eq!(mask_password_offset(secret, "A🍣".len()), "••".len());
}

#[test]
fn password_rendering_does_not_keep_plaintext_in_text_caches() {
    let secret = "S0methingPrivate";
    let tree = View::TextField(TextFieldView::new(secret, "Password").password(true))
        .build()
        .expect("password field tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("password field renders");

    assert!(
        renderer
            .text_buffers
            .keys()
            .all(|(text, _)| !text.contains(secret))
    );
    assert!(
        renderer
            .text_measurements
            .keys()
            .all(|(text, _, _)| !text.contains(secret))
    );
    assert!(
        renderer
            .text_baselines
            .keys()
            .all(|text| !text.contains(secret))
    );
}

#[test]
fn selected_password_text_is_never_exported_for_copy_or_cut() {
    let secret = "very secret";
    let tree = View::TextField(TextFieldView::new(secret, "Password").password(true))
        .build()
        .expect("password field tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("password field renders");
    renderer.focused_text_field = Some(tree.root.identity.clone());
    renderer.text_field_bounds[0].editor.update(|editor| {
        editor.anchor = 0;
        editor.cursor = secret.len();
    });

    assert_eq!(renderer.selected_text(), None);
}

#[test]
fn focused_password_field_uses_password_ime_purpose() {
    let tree = View::TextField(TextFieldView::new("secret", "Password").password(true))
        .build()
        .expect("password field tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("password field renders");

    let bounds = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(bounds.x + bounds.width * 0.5),
        f64::from(bounds.y + bounds.height * 0.5),
    ));
    assert!(renderer.focused_text_editable());
    assert!(renderer.focused_text_password());

    renderer.focused_text_field = None;
    assert!(!renderer.focused_text_password());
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
fn mixed_bidi_arrow_left_moves_in_visual_glyph_order() {
    let value = "abc אבג xyz";
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let tree = View::TextField(TextFieldView::new(value, "Text"))
        .build()
        .expect("mixed-direction field builds")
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
        .expect("mixed-direction field renders");
    let cursor = value.find('א').unwrap() + 'א'.len_utf8();
    let field = renderer.text_field_bounds[0].clone();
    renderer.focused_text_field = Some(field.identity.clone());
    field.editor.update(|editor| {
        editor.cursor = cursor;
        editor.anchor = cursor;
        editor.cursor_affinity = Affinity::Before;
        editor.anchor_affinity = Affinity::Before;
    });
    let before = renderer
        .text_field_cursor_position(
            value,
            field.width - 24.0,
            cursor,
            Theme::light().typography.input_size as f32,
            0.0,
            Affinity::Before,
        )
        .unwrap();

    assert_eq!(
        renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default()),
        None
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    let after = renderer
        .text_field_cursor_position(
            value,
            field.width - 24.0,
            editor.cursor,
            Theme::light().typography.input_size as f32,
            0.0,
            editor.cursor_affinity,
        )
        .unwrap();
    assert!(
        after < before,
        "visual left moved from x={before} to x={after}"
    );
}

#[test]
fn selecting_a_text_field_line_selects_the_entire_value() {
    let value = "Ame line selection";
    let tree = View::TextField(TextFieldView::new(value, "Label"))
        .build()
        .expect("text field tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("text field draws");
    let bounds = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(bounds.x + bounds.width * 0.5),
        f64::from(bounds.y + bounds.height * 0.5)
    ));
    assert!(renderer.select_line_at(
        f64::from(bounds.x + bounds.width * 0.5),
        f64::from(bounds.y + bounds.height * 0.5)
    ));
    assert_eq!(renderer.selected_text().as_deref(), Some(value));
}

#[test]
fn selectable_text_supports_pointer_selection_and_copy_without_becoming_editable() {
    let value = "Copyable static text";
    let tree = View::SelectableText(value.to_owned())
        .build()
        .expect("selectable text tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("selectable text renders");
    let bounds = renderer.text_field_bounds[0].clone();
    let x = f64::from(bounds.x + bounds.width * 0.5);
    let y = f64::from(bounds.y + bounds.height * 0.5);

    assert!(renderer.set_focus_at(x, y));
    assert!(!renderer.focused_text_editable());
    assert!(renderer.focused_text_selectable());
    assert!(renderer.select_line_at(x, y));
    assert_eq!(renderer.selected_text().as_deref(), Some(value));

    // A retained text display list must not strand stale interaction metadata:
    // SelectableText needs fresh bounds after every repaint to keep focus/copy live.
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("repainted selectable text renders");
    assert_eq!(renderer.text_field_bounds.len(), 1);
    assert!(renderer.focused_text_selectable());
    assert_eq!(renderer.selected_text().as_deref(), Some(value));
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
fn ime_preedit_handles_emoji_and_combining_grapheme_boundaries() {
    let original = "A🍣か\u{3099}Z";
    let selection_start = "A".len();
    let selection_end = "A🍣".len();
    let (mut renderer, id) = focused_editor(original, selection_end, selection_start);
    let preedit = "👩‍💻か\u{3099}🍺";

    assert!(renderer.update_preedit(preedit.to_owned(), Some((0, "👩‍💻".len())),));
    let field = renderer.focused_field().unwrap().clone();
    let (display, caret) = compose_preedit(&field.value, &field.editor.get());
    assert_eq!(display, "A👩‍💻か\u{3099}🍺か\u{3099}Z");
    assert_eq!(caret, selection_start + "👩‍💻".len());
    assert_eq!(
        field.value, original,
        "preedit must leave committed text intact"
    );

    assert_eq!(renderer.insert_text(preedit), Some((id, display.clone())));
    assert_eq!(
        renderer.edit_key("Named(Backspace)", KeyModifiers::default()),
        Some((id, "A👩‍💻か\u{3099}か\u{3099}Z".to_owned()))
    );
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
        renderer.edit_key("z", primary_modifiers()),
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
        renderer.edit_key("z", primary_modifiers()),
        Some((id, "note".to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!((editor.cursor, editor.anchor), (4, 4));
    assert_eq!(
        renderer.edit_key("y", primary_modifiers()),
        Some((id, "note!".to_owned()))
    );
    let editor = renderer.focused_field().unwrap().editor.get();
    assert_eq!((editor.cursor, editor.anchor), (5, 5));
    assert_eq!(
        renderer.edit_key("Named(Backspace)", KeyModifiers::default()),
        Some((id, "note".to_owned()))
    );
    assert_eq!(
        renderer.edit_key("z", primary_modifiers()),
        Some((id, "note!".to_owned()))
    );
    renderer.insert_text("?");
    assert_eq!(
        renderer.edit_key("y", primary_modifiers()),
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
        renderer.edit_key("z", primary_modifiers()),
        Some((id, String::new())),
        "one undo removes the consecutive typing run"
    );
    assert_eq!(
        renderer.edit_key(
            "z",
            KeyModifiers {
                shift: true,
                ..primary_modifiers()
            }
        ),
        Some((id, "hi".to_owned()))
    );

    renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default());
    assert_eq!(renderer.insert_text("!"), Some((id, "h!i".to_owned())));
    assert_eq!(
        renderer.edit_key("z", primary_modifiers()),
        Some((id, "hi".to_owned())),
        "cursor movement starts a separate undo group"
    );
}

#[test]
fn grouped_typing_in_large_document_keeps_one_undo_snapshot() {
    let original = "a".repeat(32 * 1024);
    let end = original.len();
    let (mut renderer, id) = focused_editor(&original, end, end);

    assert_eq!(
        renderer.insert_text("b"),
        Some((id, format!("{original}b")))
    );
    assert_eq!(
        renderer.insert_text("c"),
        Some((id, format!("{original}bc")))
    );
    assert_eq!(renderer.focused_field().unwrap().editor.get().undo.len(), 1);
    assert_eq!(
        renderer.edit_key("z", primary_modifiers()),
        Some((id, original)),
        "one undo restores the large document before the typing run"
    );
}

#[test]
fn typing_pause_and_word_boundary_split_undo_groups() {
    let (mut renderer, id) = focused_editor("", 0, 0);
    assert_eq!(renderer.insert_text("a"), Some((id, "a".to_owned())));
    assert_eq!(renderer.insert_text("b"), Some((id, "ab".to_owned())));
    assert_eq!(renderer.insert_text(" "), Some((id, "ab ".to_owned())));
    assert_eq!(renderer.insert_text("c"), Some((id, "ab c".to_owned())));
    assert_eq!(
        renderer.edit_key("z", primary_modifiers()),
        Some((id, "ab ".to_owned()))
    );
    assert_eq!(
        renderer.edit_key("z", primary_modifiers()),
        Some((id, "ab".to_owned()))
    );

    let editor = renderer.focused_field().unwrap().editor.clone();
    editor.update(|state| {
        state.last_insert = Some(Instant::now() - std::time::Duration::from_millis(751));
    });
    assert_eq!(renderer.insert_text("d"), Some((id, "abd".to_owned())));
    assert_eq!(
        renderer.edit_key("z", primary_modifiers()),
        Some((id, "ab".to_owned()))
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
                cursor_affinity: Affinity::Before,
                anchor_affinity: Affinity::Before,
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
            cursor_affinity: Affinity::Before,
            anchor_affinity: Affinity::Before,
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
    let text = "界".repeat(40);
    let cursor = 45;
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
    renderer.edit_key("Named(Home)", primary_modifiers());
    assert_eq!(renderer.focused_field().unwrap().editor.get().cursor, 0);
    renderer.edit_key("Named(End)", primary_modifiers());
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
    assert!((ime_y - 36.3).abs() < 0.1);
    let (_, _, line_height) = renderer.ime_cursor_geometry().unwrap();
    let expected =
        f64::from(renderer.theme.typography.input_size) * f64::from(TEXT_LINE_HEIGHT_FACTOR);
    assert!((line_height - expected).abs() < 0.1);
    assert!(renderer.select_to_point(40.0, 44.0));
    assert_eq!(renderer.selected_text().as_deref(), Some("sec"));
}

#[test]
fn slider_thumb_positions_and_drag_fractions_share_one_geometry() {
    for width in [1.0, 31.0, 32.0, 336.0] {
        let geometry = SliderTrackGeometry::new(100.0, width);
        for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let thumb_center = geometry.position_at(fraction);
            assert_eq!(
                geometry.fraction_at(f64::from(thumb_center)),
                Some(fraction),
                "thumb center must map back to the painted value at width {width}"
            );
        }
        assert_eq!(
            geometry.fraction_at(f64::from(geometry.start - 100.0)),
            Some(0.0)
        );
        assert_eq!(
            geometry.fraction_at(f64::from(geometry.start + geometry.length + 100.0)),
            Some(1.0)
        );
    }
    assert_eq!(
        SliderTrackGeometry::new(0.0, 100.0).fraction_at(f64::NAN),
        None
    );
}

#[test]
fn clicking_the_painted_slider_thumb_center_preserves_its_value() {
    let tree = View::Slider(crate::view::SliderView::new(0.5, 0.0, 1.0))
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("slider frame draws");

    let bounds = renderer.slider_bounds[0].clone();
    let track = SliderTrackGeometry::new(bounds.x, bounds.width);
    let thumb_center = track.position_at(0.5);
    let center_y = bounds.y + bounds.height * 0.5;

    assert_eq!(
        renderer.begin_slider_drag(f64::from(thumb_center), f64::from(center_y)),
        None,
        "pressing the thumb center must not emit a spurious value change"
    );
    assert_eq!(renderer.slider_bounds[0].value, 0.5);
    assert!(renderer.active_slider.is_some());
}

#[test]
fn text_area_pointer_hit_testing_uses_soft_wrapped_visual_lines() {
    let value = "abcdefghijklmno";
    let (mut renderer, _) = focused_area(value, 0, 0);
    let mut field = renderer.text_field_bounds[0].clone();
    field.width = 100.0;
    field.content_width = 76.0;
    renderer.text_field_bounds[0].width = 100.0;
    renderer.text_field_bounds[0].content_width = 76.0;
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
    let content_height = renderer.text_area_content_height(&value, field.width - 24.0, 18.0);
    let max_scroll = (content_height - (field.height - 24.0)).max(0.0);
    assert!((field.editor.get().vertical_scroll - max_scroll).abs() < 0.1);
    assert!(!renderer.scroll_at(120.0, 80.0, -10.0));
}

#[test]
fn text_area_vertical_navigation_moves_between_soft_wrapped_rows() {
    let value = "abcdefghijklmno";
    let (mut renderer, _) = focused_area(value, 10, 10);
    renderer.text_field_bounds[0].width = 100.0;
    renderer.text_field_bounds[0].content_width = 76.0;
    let field = renderer.text_field_bounds[0].clone();
    renderer.edit_key("Named(ArrowUp)", KeyModifiers::default());
    assert!(field.editor.get().cursor < 10);
    assert!(field.editor.get().preferred_x.is_some());
}

#[test]
fn drawing_text_area_keeps_the_caret_visible_in_long_content() {
    let value = (0..30)
        .map(|index| format!("備考 {index}: この行は縦方向のスクロール確認用です"))
        .collect::<Vec<_>>()
        .join("\n");
    let tree = View::TextArea(crate::view::TextAreaView::new(&value, ""))
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let editor = states
        .state_for(&tree.root.identity, TextEditorState::default())
        .expect("editor state initializes");
    editor.update(|state| {
        state.cursor = value.len();
        state.anchor = value.len();
    });
    let mut renderer = WidgetRenderer::new();
    renderer.focused_text_field = Some(tree.root.identity.clone());
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 180,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("long TextArea draws");
    assert!(editor.get().vertical_scroll > 0.0);
}

#[test]
fn long_text_field_scrolls_to_caret_and_maps_clicks_through_offset() {
    let value = "0123456789".repeat(60);
    let tree = View::TextField(TextFieldView::new(&value, "Search"))
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let viewport = crate::app::Viewport {
        width: 420,
        height: 200,
    };
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial frame draws");
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(field.x + field.width - 16.0),
        f64::from(field.y + field.height / 2.0)
    ));
    field.editor.update(|editor| {
        editor.cursor = value.len();
        editor.anchor = value.len();
    });
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("long value frame draws");

    let field = renderer.text_field_bounds[0].clone();
    let editor = field.editor.get();
    let content_width = field.width - 24.0;
    let caret_x = renderer.measure_text(&value, 18.0).0;
    assert!(editor.horizontal_scroll > 0.0);
    assert!(caret_x - editor.horizontal_scroll >= 0.0);
    assert!(
        caret_x - editor.horizontal_scroll <= content_width + 1.0,
        "caret={caret_x}, scroll={}, content={content_width}, field_width={}",
        editor.horizontal_scroll,
        field.width,
    );
    let ime_x = renderer.ime_cursor_location().unwrap().0;
    assert!(ime_x <= f64::from(field.x + field.width - 12.0));
    assert!(
        renderer.select_to(f64::from(field.x + 12.0)),
        "clicking the scrolled input should move the caret from the end; cursor={}, scroll={}, field={:?}",
        field.editor.get().cursor,
        field.editor.get().horizontal_scroll,
        (field.x, field.width, field.y, field.height),
    );
    let clicked_cursor = field.editor.get().cursor;
    assert!(
        clicked_cursor > 0 && clicked_cursor < value.len(),
        "click should map through horizontal scroll; cursor={clicked_cursor}, length={}, scroll={}, field={:?}",
        value.len(),
        field.editor.get().horizontal_scroll,
        (field.x, field.width, field.y, field.height),
    );
    let WidgetRenderer {
        font_system,
        text_buffers,
        ..
    } = &mut renderer;
    let mut buffer = text_buffers
        .get_mut(&(value, 18))
        .expect("text field buffer is retained")
        .borrow_with(font_system);
    assert_eq!(
        buffer.layout_runs().count(),
        1,
        "single-line input must not wrap"
    );
}

#[test]
fn shift_arrow_selects_by_grapheme_and_plain_arrow_collapses_selection() {
    let (mut renderer, id) = focused_editor("a🙂b", 5, 5);
    assert_eq!(
        renderer.edit_key(
            "Named(ArrowLeft)",
            KeyModifiers {
                shift: true,
                ..Default::default()
            }
        ),
        None
    );
    let selected = renderer.text_field_bounds[0].editor.get();
    assert_eq!(selected.cursor, 1);
    assert_eq!(selected.anchor, 5);
    assert_eq!(
        renderer.edit_key("Named(ArrowLeft)", KeyModifiers::default()),
        None
    );
    let collapsed = renderer.text_field_bounds[0].editor.get();
    assert_eq!(collapsed.cursor, 1);
    assert_eq!(collapsed.anchor, 1);
    assert_eq!(renderer.insert_text("語"), Some((id, "a語🙂b".to_owned())));
}
