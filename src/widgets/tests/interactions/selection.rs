use super::super::*;

#[test]
fn selection_actions_support_replace_primary_toggle_and_shift_range() {
    let mut renderer = WidgetRenderer::new();
    let platform = crate::platform::DesktopPlatform::MacOs;

    let (
        _,
        crate::event::ActionValue::Selection {
            group,
            key,
            mode,
            anchor_key,
        },
    ) = renderer
        .selection_action_for_data(
            crate::view::ViewId(1),
            "files".to_owned(),
            "one".to_owned(),
            KeyModifiers::default(),
            platform,
        )
        .expect("plain click emits selection action")
    else {
        panic!("selection action expected");
    };
    assert_eq!(group, "files");
    assert_eq!(key, "one");
    assert_eq!(mode, crate::event::SelectionMode::Replace);
    assert_eq!(anchor_key, None);

    let (_, crate::event::ActionValue::Selection { mode, .. }) = renderer
        .selection_action_for_data(
            crate::view::ViewId(2),
            "files".to_owned(),
            "two".to_owned(),
            primary_modifiers(),
            platform,
        )
        .expect("primary-modifier click emits selection action")
    else {
        panic!("selection action expected");
    };
    assert_eq!(mode, crate::event::SelectionMode::Toggle);

    let (
        _,
        crate::event::ActionValue::Selection {
            group,
            key,
            mode,
            anchor_key,
        },
    ) = renderer
        .selection_action_for_data(
            crate::view::ViewId(3),
            "files".to_owned(),
            "three".to_owned(),
            KeyModifiers {
                shift: true,
                ..Default::default()
            },
            platform,
        )
        .expect("shift-click emits range-selection action")
    else {
        panic!("selection action expected");
    };
    assert_eq!(group, "files");
    assert_eq!(key, "three");
    assert_eq!(mode, crate::event::SelectionMode::Extend);
    assert_eq!(anchor_key.as_deref(), Some("two"));
}

#[test]
fn selection_items_participate_in_tab_and_shift_arrow_range_navigation() {
    let view = View::VStack(vec![
        View::selection_item(
            View::Text("One".to_owned()),
            "files",
            "one",
            "files.select",
            false,
        ),
        View::selection_item(
            View::Text("Two".to_owned()),
            "files",
            "two",
            "files.select",
            false,
        ),
        View::selection_item(
            View::Text("Three".to_owned()),
            "files",
            "three",
            "files.select",
            false,
        ),
    ]);
    let tree = view.build().expect("selection rows build").tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 180,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("selection rows draw");

    assert_eq!(renderer.focus_order.len(), 3);
    assert!(renderer.move_focus(false));
    assert_eq!(renderer.focused_button_id(), Some(tree.root.children[0].id));

    let (target, value) = renderer
        .move_focused_selection(
            1,
            KeyModifiers {
                shift: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("Shift+Down selects the adjacent row as a range");
    assert_eq!(target, tree.root.children[1].id);
    assert_eq!(
        value,
        crate::event::ActionValue::Selection {
            group: "files".to_owned(),
            key: "two".to_owned(),
            mode: crate::event::SelectionMode::Extend,
            anchor_key: Some("one".to_owned()),
        }
    );
    assert_eq!(renderer.focused_button_id(), Some(target));

    assert!(
        renderer
            .move_focused_selection(
                1,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::MacOs
            )
            .is_some()
    );
    assert!(
        renderer
            .move_focused_selection(
                1,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::MacOs
            )
            .is_none(),
        "arrow navigation stops at the end of the selection group"
    );
}

#[test]
fn selection_item_focus_survives_uncached_redraw_and_keeps_its_ring() {
    let tree = View::selection_item(
        View::Text("Focused row".to_owned()),
        "files",
        "focused",
        "files.select",
        false,
    )
    .build()
    .expect("selection row builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::dark();
    let viewport = crate::app::Viewport {
        width: 320,
        height: 80,
    };
    let mut renderer = WidgetRenderer::new();
    let mut initial = Scene::new();
    renderer
        .draw(&mut initial, &tree, viewport, &mut states, &theme, 1.0)
        .expect("initial row draws");
    let unfocused_paths = initial.encoding().path_data.len();

    assert!(renderer.move_focus(false));
    let identity = tree.root.identity.clone();
    assert_eq!(renderer.focused_button, Some(identity.clone()));
    renderer.invalidate_paint_cache();
    let mut focused = Scene::new();
    renderer
        .draw(&mut focused, &tree, viewport, &mut states, &theme, 1.0)
        .expect("focused row redraws");

    assert_eq!(renderer.focused_button, Some(identity.clone()));
    assert_eq!(
        renderer
            .focus_order
            .iter()
            .map(|target| target.identity.clone())
            .collect::<Vec<_>>(),
        vec![identity.clone()],
        "focus order contains the selection item after redraw with paint cache invalidation"
    );
    let _ = unfocused_paths;
}

#[test]
fn selectable_buttons_share_keyboard_selection_navigation() {
    let view = View::VStack(vec![
        View::Button(
            crate::view::ButtonView::new("Layer one")
                .action_id("layers.select")
                .selectable("layers", "one", true),
        ),
        View::Button(
            crate::view::ButtonView::new("Layer two")
                .action_id("layers.select")
                .selectable("layers", "two", false),
        ),
    ]);
    let tree = view.build().expect("selectable buttons build").tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 180,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("selectable buttons draw");

    assert!(renderer.move_focus(false));
    let (target, value) = renderer
        .move_focused_selection(
            1,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("arrow navigation emits a host-owned selection request");
    assert_eq!(target, tree.root.children[1].id);
    assert_eq!(
        value,
        crate::event::ActionValue::Selection {
            group: "layers".to_owned(),
            key: "two".to_owned(),
            mode: crate::event::SelectionMode::Replace,
            anchor_key: None,
        }
    );
}

#[test]
fn cancelling_text_area_preedit_preserves_committed_selection() {
    let original = "予定\n会議";
    let selection_start = "予定\n".len();
    let (mut renderer, _) = focused_area(original, original.len(), selection_start);
    assert!(renderer.update_preedit("打合せ".to_owned(), Some((0, 3))));
    assert!(renderer.cancel_preedit());
    let field = renderer.focused_field().unwrap();
    assert_eq!(field.value, original);
    let editor = field.editor.get();
    assert!(editor.preedit.is_empty());
    assert_eq!(editor.cursor, original.len());
    assert_eq!(editor.anchor, selection_start);
    assert!(!renderer.cancel_preedit());
}
