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

fn layout_node_for(
    renderer: &WidgetRenderer,
    tree: &crate::view::ViewTree,
    predicate: impl Fn(&crate::view::ViewKind) -> bool + Copy,
) -> crate::layout::LayoutBox {
    fn find(
        node: &crate::view::ViewNode,
        predicate: &dyn Fn(&crate::view::ViewKind) -> bool,
    ) -> Option<crate::view::ViewId> {
        if predicate(&node.kind) {
            return Some(node.id);
        }
        node.children.iter().find_map(|child| find(child, predicate))
    }
    let id = find(&tree.root, &predicate).expect("layout node exists");
    let layout_node = renderer.layout_nodes[&id];
    renderer
        .layout_tree
        .layout(layout_node)
        .expect("node has layout bounds")
}

#[test]
fn fill_available_keeps_its_hard_minimum_below_a_fixed_header() {
    use crate::view::{StackAxis, View};
    let tree = View::Stack {
        axis: StackAxis::Vertical,
        spacing: 0,
        children: vec![
            View::Text("Header".to_owned()).frame(Some(400), Some(150)),
            View::Text("Body".to_owned()).fill_available(
                Some(10),
                Some(300),
                Some(80),
                Some(300),
                2,
            ),
        ],
    }
    .frame(Some(400), Some(200))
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
                width: 480,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame draws");
    let limits = layout_node_for(&renderer, &tree, |kind| {
        matches!(kind, crate::view::ViewKind::LayoutLimits { .. })
    });
    assert!(
        limits.size.height >= 79.5,
        "fill_available min_height must survive Grow, got {}",
        limits.size.height
    );
    assert!(
        limits.size.height <= 80.5,
        "the minimum floor should win over remaining space, got {}",
        limits.size.height
    );
}

#[test]
fn relative_width_constrains_a_long_text_leaf_to_its_fraction() {
    use crate::view::View;
    let long_text = "word ".repeat(80);
    let tree = View::Frame {
        width: Some(400),
        height: Some(300),
        animation: None,
        child: Box::new(
            View::Text(long_text)
                .relative_width(0.5, Some(40), Some(200)),
        ),
    }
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
                width: 480,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame draws");
    let wrapper = layout_node_for(&renderer, &tree, |kind| {
        matches!(kind, crate::view::ViewKind::RelativeWidth { .. })
    });
    let text = layout_node_for(&renderer, &tree, |kind| {
        matches!(kind, crate::view::ViewKind::Text(_))
    });
    assert!(
        (wrapper.size.width - 200.0).abs() <= 1.0,
        "RelativeWidth must resolve the 0.5 fraction, got {}",
        wrapper.size.width
    );
    assert!(
        text.size.width <= wrapper.size.width + 0.5,
        "long text must wrap to the relative width ({}) instead of overflowing with {}",
        wrapper.size.width,
        text.size.width
    );
}
