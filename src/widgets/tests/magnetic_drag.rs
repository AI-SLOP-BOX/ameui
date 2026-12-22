//! REQ-452: a dragged point near another element's edge snaps exactly onto it
//! and emits an alignment guide.

use super::*;

fn draw(renderer: &mut WidgetRenderer, states: &mut ViewStateStore, tree: &ViewTree) {
    renderer
        .draw(
            &mut vello::Scene::new(),
            tree,
            crate::app::Viewport {
                width: 480,
                height: 240,
            },
            states,
            &Theme::light(),
            1.0,
        )
        .expect("cards paint");
}

fn two_cards() -> ViewTree {
    View::HStack(vec![
        View::Card(vec![View::Text("A".to_owned())]).frame(Some(100), Some(80)),
        View::Card(vec![View::Text("B".to_owned())]).frame(Some(100), Some(80)),
    ])
    .build()
    .expect("tree builds")
    .tree
}

#[test]
fn dragging_near_a_card_edge_snaps_to_it() {
    let tree = two_cards();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    draw(&mut renderer, &mut states, &tree);
    assert!(
        !renderer.card_bounds.is_empty(),
        "cards registered paint bounds"
    );

    let target = renderer.card_bounds[1].x;
    let (snapped_x, snapped_y, guides) = renderer.snap_drag_point(target - 3.0, 40.0, 6.0);
    assert_eq!(snapped_x, target, "drag must snap exactly to the card edge");
    let _ = snapped_y;
    assert!(
        guides.iter().any(|guide| (guide.0 - target).abs() < 0.001),
        "a vertical alignment guide must be emitted: {guides:?}"
    );
}

#[test]
fn dragging_far_from_all_edges_is_not_snapped() {
    let tree = two_cards();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    draw(&mut renderer, &mut states, &tree);

    let (snapped_x, _, guides) = renderer.snap_drag_point(-500.0, -500.0, 6.0);
    assert_eq!(snapped_x, -500.0);
    assert!(guides.is_empty());
}
