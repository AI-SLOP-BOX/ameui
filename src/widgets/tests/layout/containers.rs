use super::*;

#[test]
fn root_column_grow_uses_the_remaining_window_height() {
    let tree = View::VStack(vec![
        View::Text("Header".to_owned()),
        View::Text("Flexible body".to_owned()).grow(1),
    ])
    .build()
    .expect("root column builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 800,
                height: 600,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("root column draws");

    let root = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.id])
        .expect("root column has bounds");
    let flexible = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&tree.root.children[1].id])
        .expect("flexible child has bounds");
    assert!((root.size.height - 572.0).abs() < 1.0);
    assert!(
        flexible.size.height > 500.0,
        "grow child should receive the window's remaining height, got {}",
        flexible.size.height
    );
}
