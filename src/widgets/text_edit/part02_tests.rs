use super::*;

#[test]
fn visual_line_edge_uses_the_field_font_size() {
    let mut renderer = WidgetRenderer::new();
    let text = "alpha beta gamma delta epsilon zeta";
    let small = renderer
        .text_area_visual_line_edge(text, 120.0, 0, 6.0, true)
        .expect("small layout");
    let large = renderer
        .text_area_visual_line_edge(text, 120.0, 0, 40.0, true)
        .expect("large layout");
    assert_eq!(small, text.len());
    assert!(
        large < text.len(),
        "large text should wrap to a shorter first line, got {large}"
    );
}

#[test]
fn multiline_click_stores_the_shaped_cursor_affinity() {
    let mut renderer = WidgetRenderer::new();
    let context = crate::state::StateContext::default();
    let mut states = context.view_state_store();
    let tree = crate::view::View::TextArea(crate::view::TextAreaView::new(
        "alpha beta gamma delta epsilon zeta",
        "Body",
    ))
    .build()
    .expect("text area builds")
    .tree;
    renderer
        .draw(
            &mut vello::Scene::new(),
            &tree,
            Viewport {
                width: 260,
                height: 140,
            },
            &mut states,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("draws");
    assert!(renderer.move_focus(false));
    let field = renderer.focused_field().expect("focused").clone();
    renderer.cursor_index_at(
        &field,
        f64::from(field.x + field.width - 14.0),
        f64::from(field.y + 12.0 + field.font_size * 0.5),
    );
    let editor = renderer.focused_field().expect("focused").editor.get();
    assert_eq!(editor.cursor_affinity, Affinity::After);
    assert_eq!(editor.anchor_affinity, Affinity::After);
}
