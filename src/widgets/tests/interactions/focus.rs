use super::super::*;

#[test]
fn explicit_tab_order_overrides_tree_order_and_keeps_ties_stable() {
    let view = View::VStack(vec![
        View::Button(crate::view::ButtonView::new("First")).tab_order(20),
        View::Button(crate::view::ButtonView::new("Second")).tab_order(10),
        View::Button(crate::view::ButtonView::new("Third")).tab_order(10),
        View::Button(crate::view::ButtonView::new("Unspecified")),
    ]);
    let tree = view.build().expect("tree builds").tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 320,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("tree draws");

    let label_for = |id| {
        fn find(node: &ViewNode, id: crate::view::ViewId) -> Option<String> {
            if node.id == id
                && let ViewKind::Button { label, .. } = &node.kind
            {
                return Some(label.clone());
            }
            node.children.iter().find_map(|child| find(child, id))
        }
        find(&tree.root, id).expect("focus target maps to a button")
    };
    let labels = renderer
        .focus_order
        .iter()
        .map(|target| label_for(target.id))
        .collect::<Vec<_>>();
    assert_eq!(labels, ["Second", "Third", "First", "Unspecified"]);
}

#[test]
fn focus_policy_filters_tab_targets_and_pointer_focus_independently() {
    let view = View::VStack(vec![
        View::Button(crate::view::ButtonView::new("Strong")),
        View::Button(crate::view::ButtonView::new("Tab only"))
            .focus_policy(crate::view::FocusPolicy::TabOnly),
        View::Button(crate::view::ButtonView::new("Click only"))
            .focus_policy(crate::view::FocusPolicy::ClickOnly),
        View::Button(crate::view::ButtonView::new("None"))
            .focus_policy(crate::view::FocusPolicy::None),
    ]);
    let tree = view.build().expect("tree builds").tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 320,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("tree draws");

    let labels = renderer
        .focus_order
        .iter()
        .map(
            |target| match &tree.root.children[target.id.0 as usize - 1].kind {
                ViewKind::Button { label, .. } => label.as_str(),
                _ => unreachable!("focus targets in this test are buttons"),
            },
        )
        .collect::<Vec<_>>();
    assert_eq!(labels, ["Strong", "Tab only", "Click only", "None"]);
    assert!(renderer.move_focus(false));
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[0].identity)
    );
    assert!(renderer.move_focus(false));
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[1].identity)
    );
    assert!(renderer.move_focus(false));
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[0].identity)
    );

    let tab_only = renderer.focus_order[1].identity.clone();
    let tab_only_bounds = renderer
        .button_bounds
        .iter()
        .find(|bounds| bounds.identity == tab_only)
        .map(|bounds| {
            (
                f64::from(bounds.x + bounds.width / 2.0),
                f64::from(bounds.y + bounds.height / 2.0),
            )
        })
        .unwrap();
    renderer.set_focus_at(tab_only_bounds.0, tab_only_bounds.1);
    assert_ne!(renderer.focused_identity(), Some(&tab_only));
}

#[test]
fn directional_focus_uses_nearest_geometry_without_wrapping() {
    let button =
        |label| View::Button(crate::view::ButtonView::new(label)).frame(Some(80), Some(40));
    let view = View::VStack(vec![
        View::HStack(vec![button("A"), button("B")]),
        View::HStack(vec![button("C"), button("D")]),
    ]);
    let tree = view.build().expect("tree builds").tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 320,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("tree draws");

    let label_for = |id| {
        fn find(node: &ViewNode, id: crate::view::ViewId) -> Option<String> {
            if node.id == id
                && let ViewKind::Button { label, .. } = &node.kind
            {
                return Some(label.clone());
            }
            node.children.iter().find_map(|child| find(child, id))
        }
        find(&tree.root, id).expect("focus target maps to a button")
    };
    let focused_label = |renderer: &WidgetRenderer| {
        let identity = renderer.focused_identity().expect("a view is focused");
        let target = renderer
            .focus_order
            .iter()
            .find(|target| &target.identity == identity)
            .expect("focused view is a traversal target");
        label_for(target.id)
    };
    assert!(renderer.move_focus(false));
    assert_eq!(focused_label(&renderer), "A");
    assert!(renderer.move_focus_direction(1, 0));
    assert_eq!(focused_label(&renderer), "B");
    assert!(renderer.move_focus_direction(0, 1));
    assert_eq!(focused_label(&renderer), "D");
    assert!(!renderer.move_focus_direction(0, 1));
}

#[test]
fn focus_moves_to_the_next_stable_control_when_focused_node_is_removed() {
    fn page(include_middle: bool) -> View {
        let mut children = vec![(
            crate::view::StableKey::from("first"),
            View::Button(crate::view::ButtonView::new("First")),
        )];
        if include_middle {
            children.push((
                crate::view::StableKey::from("middle"),
                View::Button(crate::view::ButtonView::new("Middle")),
            ));
        }
        children.push((
            crate::view::StableKey::from("last"),
            View::Button(crate::view::ButtonView::new("Last")),
        ));
        View::keyed_zstack(children)
    }

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 360,
        height: 240,
    };
    let theme = Theme::light();
    let initial_tree = page(true).build().expect("initial tree builds").tree;
    renderer
        .draw(
            &mut Scene::new(),
            &initial_tree,
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("initial tree draws");

    assert!(renderer.move_focus(false));
    assert!(renderer.move_focus(false));
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[1].identity),
        "the middle control receives focus before it is removed"
    );

    let updated_tree = page(false).build().expect("updated tree builds").tree;
    renderer
        .draw(
            &mut Scene::new(),
            &updated_tree,
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("updated tree draws");

    assert_eq!(renderer.focus_order.len(), 2);
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[1].identity),
        "focus advances to the next surviving keyed control"
    );
}

#[test]
fn focus_recovery_stays_inside_a_trap_scope_when_the_next_old_target_is_outside() {
    fn page(include_last_scoped: bool) -> View {
        let mut scoped = vec![(
            crate::view::StableKey::from("first"),
            View::Button(crate::view::ButtonView::new("First")),
        )];
        if include_last_scoped {
            scoped.push((
                crate::view::StableKey::from("last"),
                View::Button(crate::view::ButtonView::new("Last")),
            ));
        }
        View::VStack(vec![
            View::focus_scope(View::keyed_zstack(scoped), true),
            View::Button(crate::view::ButtonView::new("Outside")),
        ])
    }

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 360,
        height: 240,
    };
    let theme = Theme::light();
    let initial_tree = page(true).build().expect("initial tree builds").tree;
    renderer
        .draw(
            &mut Scene::new(),
            &initial_tree,
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("initial tree draws");

    assert!(renderer.move_focus(false));
    assert!(renderer.move_focus(false));
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[1].identity),
        "the last scoped control is focused before it is removed"
    );

    let updated_tree = page(false).build().expect("updated tree builds").tree;
    renderer
        .draw(
            &mut Scene::new(),
            &updated_tree,
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("updated tree draws");

    assert_eq!(renderer.focus_order.len(), 2);
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[0].identity),
        "focus wraps to the surviving scoped control instead of escaping"
    );
}
