use super::*;

fn focused_area(value: &str) -> (WidgetRenderer, ViewId) {
    let context = crate::state::StateContext::default();
    let mut states = context.view_state_store();
    let built = crate::view::View::TextArea(crate::view::TextAreaView::new(value, "Body"))
        .build()
        .expect("text area builds");
    let id = built.tree.root.id;
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            Viewport {
                width: 320,
                height: 180,
            },
            &mut states,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("draws");
    assert!(renderer.move_focus(false));
    (renderer, id)
}

fn set_editor(
    renderer: &mut WidgetRenderer,
    cursor: usize,
    anchor: usize,
    block: Option<Vec<std::ops::Range<usize>>>,
) {
    let field = renderer.focused_field().expect("focused");
    field.editor.update(|editor| {
        editor.cursor = cursor;
        editor.anchor = anchor;
        editor.block_selection = block;
    });
}

#[test]
fn block_selection_backspace_deletes_every_column_range() {
    let (mut renderer, id) = focused_area("abc\ndef\nghi");
    set_editor(&mut renderer, 0, 0, Some(vec![0..1, 4..5]));
    let edited = renderer
        .edit_key("Named(Backspace)", KeyModifiers::default())
        .expect("block delete changes the value");
    assert_eq!(edited, (id, "bc\nef\nghi".to_owned()));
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
fn caret_navigation_clears_a_block_selection() {
    let (mut renderer, _) = focused_area("abc\ndef");
    set_editor(&mut renderer, 0, 0, Some(vec![0..1, 4..5]));
    renderer.edit_key("Named(ArrowRight)", KeyModifiers::default());
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert_eq!(editor.cursor, 1);
    assert!(editor.block_selection.is_none());
    assert!(editor.block_selection_anchor.is_none());
}

#[test]
fn undo_clears_stale_vertical_preferred_x() {
    let (mut renderer, id) = focused_area("abc\ndef");
    set_editor(&mut renderer, 2, 2, None);
    assert_eq!(
        renderer.insert_text("X"),
        Some((id, "abXc\ndef".to_owned()))
    );
    renderer
        .focused_field()
        .expect("focused")
        .editor
        .update(|editor| editor.preferred_x = Some(72.0));
    assert!(
        renderer
            .edit_key(
                "z",
                KeyModifiers {
                    control: true,
                    ..Default::default()
                },
            )
            .is_some()
    );
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert_eq!(editor.preferred_x, None);
}

#[test]
fn super_delete_removes_to_the_end_of_the_current_line() {
    let (mut renderer, id) = focused_area("first\nsecond");
    set_editor(&mut renderer, 2, 2, None);
    let edited = renderer
        .edit_key(
            "Named(Delete)",
            KeyModifiers {
                super_key: true,
                ..Default::default()
            },
        )
        .expect("super delete changes the value");
    assert_eq!(edited, (id, "fi\nsecond".to_owned()));
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert_eq!(editor.cursor, 2);
}

#[test]
fn super_right_at_a_line_break_advances_to_the_next_line_end() {
    let (mut renderer, _) = focused_area("first\nsecond");
    set_editor(&mut renderer, 5, 5, None);
    renderer.edit_key(
        "Named(ArrowRight)",
        KeyModifiers {
            super_key: true,
            ..Default::default()
        },
    );
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert_eq!(editor.cursor, "first\nsecond".len());
}
