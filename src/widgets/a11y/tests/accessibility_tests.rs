use super::*;
use crate::view::{KnobView, StackAxis, TimelineView, View};

fn node_by_label<'a>(
    update: &'a accesskit::TreeUpdate,
    label: &str,
) -> Option<&'a accesskit::Node> {
    update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(label))
        .map(|(_, node)| node)
}

#[test]
fn knob_exposes_slider_role_value_and_actions_without_wrapper_role() {
    for tree in [
        View::Knob(KnobView::new(25.0, 0.0, 100.0).step(5.0).name("Gain"))
            .build()
            .expect("knob builds")
            .tree,
        KnobView::new(25.0, 0.0, 100.0)
            .step(5.0)
            .name("Gain")
            .into_accessible()
            .build()
            .expect("knob builds")
            .tree,
    ] {
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(&tree, "Knob", &HashMap::new());
        let node = node_by_label(&update, "Gain").expect("knob node");
        assert_eq!(node.role(), accesskit::Role::Slider);
        assert!(node.supports_action(accesskit::Action::Focus));
        assert!(node.supports_action(accesskit::Action::Increment));
        assert!(node.supports_action(accesskit::Action::Decrement));
        assert_eq!(node.numeric_value(), Some(25.0));
        assert_eq!(node.min_numeric_value(), Some(0.0));
        assert_eq!(node.max_numeric_value(), Some(100.0));
    }
}

#[test]
fn timeline_exposes_slider_role_value_and_actions() {
    let tree = View::Timeline(TimelineView::new(2.0, 10.0, 80))
        .build()
        .expect("timeline builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Timeline", &HashMap::new());
    let node = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::Slider)
        .map(|(_, node)| node)
        .expect("timeline slider node");
    assert_eq!(node.label(), Some("Timeline"));
    assert!(node.supports_action(accesskit::Action::Focus));
    assert!(node.supports_action(accesskit::Action::Increment));
    assert!(node.supports_action(accesskit::Action::Decrement));
    assert_eq!(node.numeric_value(), Some(2.0));
    assert_eq!(node.min_numeric_value(), Some(0.0));
    assert_eq!(node.max_numeric_value(), Some(10.0));
}

#[test]
fn split_pane_exposes_splitter_role_and_actions() {
    let tree = crate::view::SplitPane(
        StackAxis::Horizontal,
        0.5,
        View::Text("left".to_owned()),
        View::Text("right".to_owned()),
    )
    .build()
    .expect("split pane builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Split", &HashMap::new());
    let node = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::Splitter)
        .map(|(_, node)| node)
        .expect("split pane splitter node");
    assert_eq!(node.label(), Some("Split pane"));
    assert!(node.supports_action(accesskit::Action::Focus));
    assert!(node.supports_action(accesskit::Action::Increment));
    assert!(node.supports_action(accesskit::Action::Decrement));
    assert_eq!(node.numeric_value(), Some(0.5));
}
