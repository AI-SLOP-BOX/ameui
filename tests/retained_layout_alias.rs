use ame_ui::{
    Theme, View,
    app::{StateContext, Viewport},
    view::StableKey,
    widgets::WidgetRenderer,
};
use vello::Scene;

#[test]
fn removing_flattened_grid_items_keeps_shared_layout_nodes_valid() {
    let make_tree = |labels: &[&str]| {
        View::grid(
            3,
            12,
            vec![View::ForEach(
                labels
                    .iter()
                    .enumerate()
                    .map(|(index, label)| {
                        (
                            StableKey::String(format!("item-{index}")),
                            View::Card(vec![View::Text((*label).to_owned())]),
                        )
                    })
                    .collect(),
            )],
        )
        .build()
        .expect("tree builds")
        .tree
    };

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = Viewport {
        width: 900,
        height: 600,
    };
    renderer
        .draw(
            &mut Scene::new(),
            &make_tree(&["One", "Two", "Three"]),
            viewport,
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("initial grid renders");

    renderer
        .draw(
            &mut Scene::new(),
            &make_tree(&["One"]),
            viewport,
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("removed ForEach aliases must not remove their shared grid node");
}
