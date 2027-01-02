use super::*;

const SOURCE: &str = r#"
app PruneProbe {
  window { title: "Prune" size: 320, 200 min_size: 200, 120 }
  bind show: Bool = true;
  view {
VStack(spacing: 12) {
  If(show) { Text("branch body") }
}
  }
}
"#;

fn path_of_text(tree: &crate::view::ViewTree, text: &str) -> crate::view::NodePath {
    fn walk(
        node: &crate::view::ViewNode,
        text: &str,
        found: &mut Option<crate::view::NodePath>,
    ) {
        if let ViewKind::Text(value) = &node.kind
            && value == text
        {
            *found = Some(node.identity.clone());
        }
        for child in &node.children {
            walk(child, text, found);
        }
    }
    let mut found = None;
    walk(&tree.root, text, &mut found);
    found.expect("text node is in the tree")
}

fn draw_tree(
    renderer: &mut WidgetRenderer,
    tree: &crate::view::ViewTree,
    states: &mut crate::state::ViewStateStore,
) {
    renderer
        .draw(
            &mut Scene::new(),
            tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("draws");
}

#[test]
fn paint_drops_view_state_for_nodes_that_left_the_tree() {
    let mut runtime = crate::lang::compile("prune_probe.ame", SOURCE).expect("compiles");
    let shown = runtime.view_tree().expect("shown tree");
    let branch_path = path_of_text(&shown, "branch body");
    let pressed_path = button_pressed_path(&branch_path);
    let mut states = crate::state::StateContext::default().view_state_store();
    let mut renderer = WidgetRenderer::default();
    draw_tree(&mut renderer, &shown, &mut states);

    states
        .state_for(&branch_path, 0_u32)
        .unwrap()
        .set(7);
    states
        .state_for(&pressed_path, false)
        .unwrap()
        .set(true);

    runtime
        .set_binding("show", crate::lang::Value::Bool(false))
        .expect("binding updates");
    let hidden = runtime.view_tree().expect("hidden tree");
    draw_tree(&mut renderer, &hidden, &mut states);

    assert!(states.existing::<u32>(&branch_path).is_none());
    assert!(states.existing::<bool>(&pressed_path).is_none());

    // The branch returns with a fresh default, not the stale value.
    runtime
        .set_binding("show", crate::lang::Value::Bool(true))
        .expect("binding updates");
    let shown_again = runtime.view_tree().expect("shown tree again");
    draw_tree(&mut renderer, &shown_again, &mut states);
    assert_eq!(states.state_for(&branch_path, 0_u32).unwrap().get(), 0);
}

#[test]
fn mounted_node_state_survives_an_unrelated_tree_change() {
    let mut runtime = crate::lang::compile("prune_probe.ame", SOURCE).expect("compiles");
    let shown = runtime.view_tree().expect("shown tree");
    let branch_path = path_of_text(&shown, "branch body");
    let mut states = crate::state::StateContext::default().view_state_store();
    let mut renderer = WidgetRenderer::default();
    draw_tree(&mut renderer, &shown, &mut states);
    states
        .state_for(&branch_path, 0_u32)
        .unwrap()
        .set(9);

    // Appending a sibling changes the tree while the branch keeps its
    // structural path (slot 0 under the VStack).
    let sibling = r#"
app PruneProbe {
  window { title: "Prune" size: 320, 200 min_size: 200, 120 }
  bind show: Bool = true;
  view {
VStack(spacing: 12) {
  If(show) { Text("branch body") }
  Text("new sibling")
}
  }
}
"#;
    let mut rebuilt = crate::lang::compile("prune_probe.ame", sibling).expect("compiles");
    let tree_with_sibling = rebuilt.view_tree().expect("shown tree");
    draw_tree(&mut renderer, &tree_with_sibling, &mut states);
    assert_eq!(states.state_for(&branch_path, 0_u32).unwrap().get(), 9);
}
