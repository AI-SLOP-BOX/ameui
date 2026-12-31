use super::*;

#[test]
fn password_hit_testing_uses_masked_glyph_widths() {
    let make = |value: &str| {
        let (mut renderer, _) = focused_editor(value, value.len(), value.len());
        renderer.text_field_bounds[0].password = true;
        renderer
    };
    let mut narrow = make("iiii");
    let mut wide = make("WWWW");
    let narrow_field = narrow.text_field_bounds[0].clone();
    let mut wide_field = wide.text_field_bounds[0].clone();
    wide_field.x = narrow_field.x;
    for offset in [14.0, 22.0, 30.0, 38.0, 46.0] {
        let narrow_cursor = narrow.cursor_index_at(&narrow_field, f64::from(offset), 20.0);
        let wide_cursor = wide.cursor_index_at(&wide_field, f64::from(offset), 20.0);
        assert_eq!(
            narrow_cursor, wide_cursor,
            "masked password cursor must not depend on plaintext glyph widths at x={offset}"
        );
    }
}

#[test]
fn empty_insert_does_not_delete_block_selection() {
    let (mut renderer, id) = focused_area("abc\ndef", 0, 0);
    let field = renderer.focused_field().expect("focused").clone();
    field.editor.update(|editor| {
        editor.block_selection = Some(vec![0..1, 4..5]);
    });
    assert_eq!(renderer.insert_text(""), None);
    assert_eq!(renderer.insert_text("\u{0000}"), None);
    let field = renderer.focused_field().expect("focused").clone();
    assert_eq!(field.value, "abc\ndef");
    assert_eq!(field.editor.get().block_selection, Some(vec![0..1, 4..5]));
    assert_eq!(
        renderer
            .insert_text("X")
            .map(|(changed_id, value)| (changed_id, value)),
        Some((id, "Xbc\nXef".to_owned()))
    );
}

#[test]
fn clicking_a_text_field_clears_an_existing_block_selection() {
    let (mut renderer, _) = focused_area("abc\ndef", 1, 1);
    renderer
        .focused_field()
        .expect("focused")
        .editor
        .update(|editor| {
            editor.block_selection = Some(vec![0..1, 4..5]);
            editor.block_selection_anchor = Some((10.0, 10.0));
        });
    assert!(!renderer.set_focus_at(20.0, 20.0));
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert!(editor.block_selection.is_none());
    assert!(editor.block_selection_anchor.is_none());
}

#[test]
fn select_to_point_repaints_when_only_the_block_selection_changes() {
    let (mut renderer, _) = focused_area("abc\ndef", 0, 0);
    let _ = renderer.select_to_point(20.0, 20.0);
    let cursor = renderer
        .focused_field()
        .expect("focused")
        .editor
        .get()
        .cursor;
    renderer
        .focused_field()
        .expect("focused")
        .editor
        .update(|editor| {
            editor.cursor = cursor;
            editor.anchor = cursor;
            editor.block_selection = Some(vec![0..1, 4..5]);
            editor.block_selection_anchor = Some((10.0, 10.0));
        });
    renderer.scene_cache_valid = true;
    assert!(renderer.select_to_point(20.0, 20.0));
    assert!(!renderer.scene_cache_valid);
    assert!(
        renderer
            .focused_field()
            .expect("focused")
            .editor
            .get()
            .block_selection
            .is_none()
    );
}

#[test]
fn block_selection_copy_preserves_blank_rows_and_order() {
    let (mut renderer, _) = focused_area("ab\n\ncd", 0, 0);
    renderer
        .focused_field()
        .expect("focused")
        .editor
        .update(|editor| {
            editor.block_selection = Some(vec![4..5, 0..1, 3..3]);
        });
    assert_eq!(renderer.selected_text().as_deref(), Some("a\n\nc"));

    renderer
        .focused_field()
        .expect("focused")
        .editor
        .update(|editor| {
            editor.block_selection = Some(vec![2..2, 4..4]);
        });
    assert_eq!(renderer.selected_text(), None);
}

#[test]
fn delete_selection_clears_stale_vertical_preferred_x() {
    let (mut renderer, id) = focused_area("abcdef", 4, 2);
    renderer
        .focused_field()
        .expect("focused")
        .editor
        .update(|editor| {
            editor.preferred_x = Some(72.0);
        });
    assert_eq!(renderer.delete_selection(), Some((id, "abef".to_owned())));
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert_eq!(editor.preferred_x, None);
    assert!(editor.block_selection.is_none());

    let (mut renderer, _) = focused_area("abc\ndef", 0, 0);
    renderer
        .focused_field()
        .expect("focused")
        .editor
        .update(|editor| {
            editor.block_selection = Some(vec![0..1, 4..5]);
            editor.preferred_x = Some(72.0);
        });
    assert!(renderer.delete_selection().is_some());
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert_eq!(editor.preferred_x, None);
}

#[test]
fn programmatic_focus_change_clears_old_ime_preedit() {
    let (mut renderer, _) = focused_area("abc", 3, 3);
    let field = renderer.focused_field().expect("focused").clone();
    assert!(renderer.update_preedit("にほ".to_owned(), Some((0, 6))));
    renderer.set_focused_text_field(None);
    let editor = field.editor.get();
    assert!(editor.preedit.is_empty());
    assert_eq!(editor.preedit_cursor, None);
}

#[test]
fn palette_set_query_repaints_when_it_only_clears_preedit() {
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let palette_id = crate::view::ViewId(910);
    let identity =
        crate::view::NodePath::default().child_key(crate::view::StableKey::from(910_u64));
    renderer.palette_bounds.push(CommandPaletteBounds {
        id: palette_id,
        identity: identity.clone(),
        commands: vec![crate::view::CommandEntry::new("cmd.run", "Run")],
        autofocus: false,
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 160.0,
        clips: Vec::new(),
        ime_cursor_rect: None,
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    let state = states
        .state_for(&identity, crate::view::CommandPaletteState::default())
        .expect("palette state");
    state.set(crate::view::CommandPaletteState {
        query: "abc".to_owned(),
        selected: 0,
        recent: Vec::new(),
    });
    renderer.active_palette = Some(identity);
    renderer.palette_preedit = "にほ".to_owned();
    renderer.scene_cache_valid = true;
    assert!(renderer.palette_set_query(&mut states, palette_id, "abc"));
    assert!(!renderer.scene_cache_valid);
    assert!(renderer.palette_preedit.is_empty());
    assert_eq!(state.get().selected, 0);
}

#[test]
fn repro_2586_borderless_autofocus() {
    let tree = View::TextField(
        TextFieldView::new("", "検索または URL を入力")
            .autofocus(true)
            .borderless(true),
    )
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::light();
    let viewport = Viewport { width: 320.0, height: 120.0 };
    let mut renderer = WidgetRenderer::new();
    let mut s1 = vello::Scene::new();
    renderer.draw(&mut s1, &tree, viewport, &mut states, &theme, 1.0).expect("draw1");
    eprintln!("after frame1 focused={:?} caret_visible={} overlay={:?} followup={}",
        renderer.focused_text_field.is_some(), renderer.caret_visible,
        renderer.last_focused_caret_overlay.is_some(), renderer.followup_redraw_requested);
    let mut s2 = vello::Scene::new();
    renderer.draw(&mut s2, &tree, viewport, &mut states, &theme, 1.0).expect("draw2");
    eprintln!("after frame2 focused={:?} caret_visible={} overlay={:?} tags1={} tags2={}",
        renderer.focused_text_field.is_some(), renderer.caret_visible,
        renderer.last_focused_caret_overlay.is_some(),
        s1.encoding().draw_tags.len(), s2.encoding().draw_tags.len());
    if let Some(o) = &renderer.last_focused_caret_overlay {
        eprintln!("overlay caret_rect={:?} clip_rect={:?} covering={:?}", o.caret_rect, o.clip_rect, renderer.active_text_covering_rects);
    }
    if let Some(b) = renderer.text_field_bounds.first() {
        eprintln!("field bounds x={} y={} w={} h={}", b.x, b.y, b.width, b.height);
    }
}
