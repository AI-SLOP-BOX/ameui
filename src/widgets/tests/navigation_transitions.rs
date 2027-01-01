use super::*;
use crate::view::{
    ButtonView, Easing, SelectOption, SelectView, View, ViewTree,
};

fn draw_tree(renderer: &mut WidgetRenderer, tree: &ViewTree, states: &mut ViewStateStore) {
    renderer
        .draw(
            &mut Scene::new(),
            tree,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
            states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
}

#[test]
fn inactive_navigation_page_exposes_no_pointer_or_focus_targets() {
    let tree = View::ZStack(vec![
        View::Button(ButtonView::new("Old").action_id("old_page_action"))
            .navigation_page(false, 0, 240, Easing::EaseOut),
        View::Text("Current page".to_owned()),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    draw_tree(&mut renderer, &tree, &mut states);

    assert!(
        renderer
            .button_bounds
            .iter()
            .all(|bounds| bounds.action_id.as_deref() != Some("old_page_action")),
        "an inactive navigation page must not register pointer hit targets"
    );
    assert!(
        renderer.focus_order.is_empty(),
        "an inactive navigation page must not register focus targets"
    );
}

#[test]
fn programmatic_focus_request_respects_the_active_focus_trap() {
    let tree = View::VStack(vec![
        View::Button(ButtonView::new("Background").action_id("bg_action")),
        View::Select(SelectView::new(
            "a",
            [SelectOption::new("a", "Alpha"), SelectOption::new("b", "Beta")],
        )),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    draw_tree(&mut renderer, &tree, &mut states);

    let select_identity = renderer
        .select_bounds
        .first()
        .expect("select painted")
        .identity
        .clone();
    let background_identity = renderer
        .button_bounds
        .iter()
        .find(|bounds| bounds.action_id.as_deref() == Some("bg_action"))
        .expect("background button painted")
        .identity
        .clone();

    // An open dropdown owns the keyboard focus trap.
    renderer.open_select = Some(select_identity);
    assert!(
        !renderer.request_focus_by_path(&background_identity),
        "a programmatic focus request must not escape an active focus trap"
    );
    assert_ne!(
        renderer.focused_button.as_ref(),
        Some(&background_identity),
        "the occluded control must not receive focus"
    );
}
