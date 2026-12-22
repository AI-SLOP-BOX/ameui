//! REQ-525: `TextField(..., select_stem: true)` selects the filename stem on
//! first focus so inline rename replaces the base name but keeps its extension.

use super::*;

fn draw(renderer: &mut WidgetRenderer, states: &mut ViewStateStore, tree: &ViewTree) {
    renderer
        .draw(
            &mut vello::Scene::new(),
            tree,
            crate::app::Viewport {
                width: 480,
                height: 100,
            },
            states,
            &Theme::light(),
            1.0,
        )
        .expect("field paints");
}

#[test]
fn select_stem_selects_basename_and_typing_keeps_extension() {
    let tree = View::TextField(TextFieldView::new("render_final.png", "Name").select_stem(true))
        .build()
        .expect("field builds")
        .tree;
    let identity = tree.root.identity.clone();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();

    // First (unfocused) frame creates the editor state in its default state.
    draw(&mut renderer, &mut states, &tree);

    // Taking focus must select "render_final", not the ".png" extension.
    renderer.focused_text_field = Some(identity);
    renderer.invalidate_paint_cache();
    draw(&mut renderer, &mut states, &tree);
    assert_eq!(
        renderer.focused_selection_range(),
        Some((0, "render_final".len())),
        "first focus must select only the stem"
    );

    // Typing with the selection active replaces the base name only.
    let (_, value) = renderer
        .insert_text("final_v2")
        .expect("insert replaces selection");
    assert_eq!(value, "final_v2.png");
}

#[test]
fn select_stem_is_not_reapplied_after_the_first_focus() {
    let tree = View::TextField(TextFieldView::new("a.png", "Name").select_stem(true))
        .build()
        .expect("field builds")
        .tree;
    let identity = tree.root.identity.clone();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();

    draw(&mut renderer, &mut states, &tree);
    renderer.focused_text_field = Some(identity.clone());
    renderer.invalidate_paint_cache();
    draw(&mut renderer, &mut states, &tree);
    assert_eq!(renderer.focused_selection_range(), Some((0, 1)));

    // Move the caret deliberately; a later repaint must not reselect the stem.
    renderer
        .text_field_bounds
        .first()
        .expect("field bounds exist")
        .editor
        .update(|editor| {
            editor.cursor = 3;
            editor.anchor = 3;
        });
    renderer.invalidate_paint_cache();
    draw(&mut renderer, &mut states, &tree);
    assert_eq!(renderer.focused_selection_range(), Some((3, 3)));
}
