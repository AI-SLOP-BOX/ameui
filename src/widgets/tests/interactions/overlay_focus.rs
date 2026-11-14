use super::super::*;

#[test]
fn tooltip_bubble_height_tracks_wrapped_text_after_width_clamping() {
    let mut renderer = WidgetRenderer::new();
    let font_size = 13.0;
    let text = "A detailed tooltip explains the keyboard shortcut and what this control changes.";
    let (_, single_line_height) = renderer.measure_text(text, font_size);

    let metrics = renderer.tooltip_bubble_metrics(text, font_size, 800);

    assert_eq!(metrics.width, 320.0, "long tooltip width is capped");
    assert!(
        metrics.text_height > single_line_height,
        "wrapped content needs more than one line: {metrics:?}, single line {single_line_height}"
    );
    assert_eq!(metrics.height, metrics.text_height + 14.0);
}

#[test]
fn reentering_hover_target_cancels_its_pending_delayed_exit() {
    let tree = View::Text("Hover area".to_owned())
        .on_hover_with_exit_delay(Some("entered".to_owned()), Some("exited".to_owned()), 300)
        .build()
        .expect("hover tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 240,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("hover target draws");
    let bounds = &renderer.hover_action_bounds[0];
    let (x, y) = (
        f64::from(bounds.x + bounds.width / 2.0),
        f64::from(bounds.y + bounds.height / 2.0),
    );
    assert!(renderer.update_hover(x, y));
    assert_eq!(renderer.take_hover_actions().len(), 1);

    renderer.clear_hover();
    let stale_deadline = renderer
        .hover_exit_deadline()
        .expect("leaving starts the delayed exit");
    assert!(renderer.update_hover(x, y));
    assert_eq!(renderer.hover_exit_deadline(), None);
    assert!(
        !renderer.activate_hover_exits_if_due(stale_deadline + std::time::Duration::from_millis(1))
    );
    assert!(renderer.take_hover_actions().is_empty());
}

#[test]
fn overlay_modality_and_escape_dismissal_are_independent() {
    let identity = crate::view::NodePath::default();
    let mut renderer = WidgetRenderer::new();
    renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
        id: ViewId(7),
        identity: identity.clone(),
        x: 0.0,
        y: 0.0,
        width: 300.0,
        height: 200.0,
        content_x: 80.0,
        content_y: 50.0,
        content_width: 140.0,
        content_height: 100.0,
        modal: false,
        escape_dismiss: true,
    });
    assert_eq!(renderer.active_overlay_dismiss_target(), Some(ViewId(7)));
    renderer.begin_overlay_dismiss(20.0, 20.0);
    assert_eq!(renderer.end_overlay_dismiss(20.0, 20.0), None);

    renderer.overlay_dismiss_bounds[0].modal = true;
    renderer.overlay_dismiss_bounds[0].escape_dismiss = false;
    assert_eq!(renderer.active_overlay_dismiss_target(), None);
    renderer.begin_overlay_dismiss(20.0, 20.0);
    assert_eq!(renderer.end_overlay_dismiss(20.0, 20.0), Some(ViewId(7)));
}

#[test]
fn modal_overlay_restores_focus_after_it_is_removed() {
    let identity = crate::view::NodePath {
        segments: vec![crate::view::NodePathSegment::Slot(2)],
    };
    let mut renderer = WidgetRenderer::new();
    renderer.modal_overlay_active = true;
    renderer.overlay_focus_restore = Some(identity.clone());
    renderer.focus_order.push(FocusTarget {
        id: ViewId(3),
        identity: identity.clone(),
        is_text_field: false,
        is_slider: false,
        is_split_pane: false,
        is_drag_source: false,

        is_pagination: false,
    });

    renderer.restore_overlay_focus();
    assert_eq!(renderer.focused_button, None);

    renderer.modal_overlay_active = false;
    renderer.restore_overlay_focus();
    assert_eq!(renderer.focused_button, Some(identity));
}

#[test]
fn closing_nested_modal_restores_focus_to_its_parent_modal() {
    use crate::view::NodePathSegment::Slot;

    let root_overlay = crate::view::NodePath {
        segments: vec![Slot(0)],
    };
    let nested_overlay = crate::view::NodePath {
        segments: vec![Slot(0), Slot(1)],
    };
    let parent_scope = crate::view::NodePath {
        segments: vec![Slot(0), Slot(2)],
    };
    let parent_trigger = crate::view::NodePath {
        segments: vec![Slot(0), Slot(2), Slot(3)],
    };
    let app_focus = crate::view::NodePath {
        segments: vec![Slot(4)],
    };
    let mut renderer = WidgetRenderer::new();
    renderer.modal_overlay_active = true;
    renderer.modal_interaction_scope = Some(parent_scope);
    renderer.modal_focus_returns = vec![
        (root_overlay.clone(), Some(app_focus)),
        (nested_overlay, Some(parent_trigger.clone())),
    ];
    renderer
        .rendered_modal_focus_returns
        .push((root_overlay, Some(crate::view::NodePath::default())));
    renderer.focus_order.push(FocusTarget {
        id: ViewId(13),
        identity: parent_trigger.clone(),
        is_text_field: false,
        is_slider: false,
        is_split_pane: false,
        is_drag_source: false,

        is_pagination: false,
    });

    renderer.finish_modal_focus_frame();
    renderer.restore_overlay_focus();

    assert_eq!(renderer.focused_button, Some(parent_trigger));
    assert!(renderer.modal_overlay_active);
}

#[test]
fn nested_modal_close_restores_parent_focus_across_rendered_frames() {
    use crate::app::Viewport;
    use crate::view::{ButtonView, View};

    fn make_tree(inner_modal: bool) -> crate::view::ViewTree {
        let inner = View::managed_overlay(
            View::Button(ButtonView::new("Open details").action_id("open_details")),
            View::Button(ButtonView::new("Details").action_id("details")),
            Some("close_details".to_owned()),
            inner_modal,
            true,
            true,
        );
        View::managed_overlay(
            View::Button(ButtonView::new("Background").action_id("background")),
            View::VStack(vec![inner, View::Button(ButtonView::new("Outer action"))]),
            Some("close_outer".to_owned()),
            true,
            true,
            true,
        )
        .build()
        .expect("nested modal view builds")
        .tree
    }

    let viewport = Viewport {
        width: 720,
        height: 480,
    };
    let theme = Theme::light();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let initial = make_tree(false);
    renderer
        .draw(&mut scene, &initial, viewport, &mut states, &theme, 1.0)
        .expect("outer modal with parent scope renders");
    fn find_action(node: &crate::view::ViewNode, action: &str) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Button { action_id, .. } if action_id.as_deref() == Some(action))
        {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_action(child, action))
    }
    let trigger_id =
        find_action(&initial.root, "open_details").expect("parent modal trigger exists");
    assert!(
        renderer.focus_accessibility_node(trigger_id),
        "parent trigger can receive focus"
    );
    let trigger_identity = renderer
        .focused_button
        .clone()
        .expect("parent trigger is focused");

    let opened = make_tree(true);
    renderer
        .draw(&mut scene, &opened, viewport, &mut states, &theme, 1.0)
        .expect("nested modal opens in a rendered frame");
    assert_eq!(
        renderer.modal_focus_returns.len(),
        2,
        "both overlay levels record their return focus"
    );
    assert_eq!(
        renderer.modal_focus_returns[1].1,
        Some(trigger_identity.clone())
    );

    let closed = make_tree(false);
    renderer
        .draw(&mut scene, &closed, viewport, &mut states, &theme, 1.0)
        .expect("nested modal closes in a rendered frame");
    assert_eq!(renderer.focused_button, Some(trigger_identity));
    assert!(
        renderer.modal_overlay_active,
        "the parent modal remains active after the child closes"
    );
}

#[test]
fn non_modal_overlay_keeps_base_controls_in_the_hit_targets() {
    use crate::app::Viewport;

    for (modal, expected_buttons) in [(false, 2), (true, 1)] {
        let tree = View::managed_overlay(
            View::Button(crate::view::ButtonView::new("Background").action_id("background")),
            View::Button(crate::view::ButtonView::new("Dialog").action_id("dialog")),
            Some("dismiss".to_owned()),
            modal,
            true,
            true,
        )
        .build()
        .expect("overlay tree builds")
        .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                Viewport {
                    width: 480,
                    height: 320,
                },
                &mut states,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("overlay frame draws");

        assert_eq!(renderer.button_bounds.len(), expected_buttons);
        assert_eq!(renderer.focus_order.len(), expected_buttons);
        let actions = renderer
            .button_bounds
            .iter()
            .filter_map(|button| tree.button_action_id(button.id))
            .collect::<Vec<_>>();
        assert!(actions.contains(&"dialog"));
        assert_eq!(actions.contains(&"background"), !modal);

        let focus_actions = renderer
            .focus_order
            .iter()
            .filter_map(|target| tree.button_action_id(target.id))
            .collect::<Vec<_>>();
        assert!(focus_actions.contains(&"dialog"));
        assert_eq!(focus_actions.contains(&"background"), !modal);
        if modal {
            assert!(renderer.move_focus(false));
            let dialog = renderer.focused_button.clone();
            assert!(dialog.is_some());
            assert!(renderer.move_focus(false));
            assert_eq!(renderer.focused_button, dialog);
            assert!(renderer.move_focus(true));
            assert_eq!(renderer.focused_button, dialog);
        }
    }
}

#[test]
fn modal_overlay_removes_every_background_pointer_and_focus_target() {
    use crate::app::Viewport;
    use crate::view::{StackAxis, View};

    let background = View::VStack(vec![
        View::drag_source(
            "drag_background",
            "payload",
            View::Button(crate::view::ButtonView::new("Drag")),
        )
        .on_hover(
            Some("hover_enter".to_owned()),
            Some("hover_exit".to_owned()),
        )
        .on_focus(
            Some("focus_enter".to_owned()),
            Some("focus_exit".to_owned()),
        ),
        View::drop_target(
            "drop_background",
            View::Button(crate::view::ButtonView::new("Drop")),
        ),
        View::selection_item(
            View::Button(crate::view::ButtonView::new("Select")),
            "background",
            "item",
            "select_background",
            false,
        ),
        View::Card(vec![View::Button(crate::view::ButtonView::new("Card"))]),
        View::SplitPane {
            axis: StackAxis::Horizontal,
            ratio: 0.5,
            animation: None,
            action_id: Some("resize_background".to_owned()),
            on_change: None,
            first: Box::new(View::Button(crate::view::ButtonView::new("First"))),
            second: Box::new(View::Button(crate::view::ButtonView::new("Second"))),
        },
    ]);
    let tree = View::managed_overlay(
        background,
        View::Button(crate::view::ButtonView::new("Dialog")),
        Some("dismiss".to_owned()),
        true,
        true,
        true,
    )
    .build()
    .expect("modal overlay tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 800,
                height: 700,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("modal overlay frame draws");

    assert_eq!(
        renderer.button_bounds.len(),
        1,
        "only the dialog button is hit-testable"
    );
    assert!(renderer.selection_bounds.is_empty());
    assert!(renderer.card_bounds.is_empty());
    assert!(renderer.split_pane_bounds.is_empty());
    assert!(renderer.drag_source_bounds.is_empty());
    assert!(renderer.drop_target_bounds.is_empty());
    assert!(renderer.hover_action_bounds.is_empty());
    assert!(renderer.focus_action_bounds.is_empty());
}

#[test]
fn nested_modal_removes_later_sibling_hit_targets() {
    use crate::app::Viewport;
    use crate::view::View;

    let nested = View::managed_overlay(
        View::Button(crate::view::ButtonView::new("Nested background").action_id("nested_base")),
        View::Button(crate::view::ButtonView::new("Nested dialog").action_id("nested_dialog")),
        Some("nested_dismiss".to_owned()),
        true,
        true,
        true,
    );
    let tree = View::managed_overlay(
        View::Button(crate::view::ButtonView::new("Outer background").action_id("outer_base")),
        View::VStack(vec![
            nested,
            View::Button(crate::view::ButtonView::new("After nested dialog").action_id("sibling")),
        ]),
        Some("outer_dismiss".to_owned()),
        true,
        true,
        true,
    )
    .build()
    .expect("nested modal tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 640,
                height: 420,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("nested modal frame draws");

    let actions = renderer
        .button_bounds
        .iter()
        .filter_map(|button| tree.button_action_id(button.id))
        .collect::<Vec<_>>();
    assert_eq!(actions, ["nested_dialog"]);
    assert_eq!(renderer.focus_order.len(), 1);
    assert!(
        renderer
            .focus_order
            .iter()
            .all(|target| tree.button_action_id(target.id) == Some("nested_dialog"))
    );
}

#[test]
fn focused_view_opens_its_context_menu_for_keyboard_activation() {
    let tree = View::context_menu(
        View::Button(crate::view::ButtonView::new("File")),
        vec![crate::view::ContextMenuItem::new("rename", "Rename")],
    )
    .build()
    .expect("context menu tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("context menu tree draws");
    let button = renderer
        .button_bounds
        .first()
        .expect("button has focus bounds")
        .clone();
    let menu_target = renderer
        .context_menu_bounds
        .first()
        .expect("context menu has an action target")
        .id;
    assert!(renderer.set_focus_at(
        f64::from(button.x + button.width * 0.5),
        f64::from(button.y + button.height * 0.5),
    ));

    assert!(renderer.open_context_menu_for_focused());
    assert!(renderer.context_menu_open());
    let (target, action) = renderer
        .activate_context_menu_selection()
        .expect("first enabled item activates");
    assert_eq!(target, menu_target);
    assert_eq!(action, "rename");
}

#[test]
fn scaled_context_menu_rows_keep_paint_and_pointer_hit_geometry_aligned() {
    let tree = View::context_menu(
        View::Button(crate::view::ButtonView::new("File")),
        vec![crate::view::ContextMenuItem::new("rename", "Rename")],
    )
    .build()
    .expect("context menu tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut theme = Theme::light();
    theme.typography.body_size = 24;
    let viewport = crate::app::Viewport {
        width: 360,
        height: 240,
    };
    renderer
        .draw(&mut Scene::new(), &tree, viewport, &mut states, &theme, 1.0)
        .expect("scaled menu target draws");
    let target = renderer.context_menu_bounds[0].clone();
    let x = target.x + target.width * 0.5;
    let y = target.y + target.height * 0.5;
    assert!(renderer.open_context_menu_at(f64::from(x), f64::from(y)));
    renderer
        .draw(&mut Scene::new(), &tree, viewport, &mut states, &theme, 1.0)
        .expect("scaled context menu opens");

    let row_height = crate::widgets::menu_item_row_height(24.0);
    let open = renderer.open_context_menu.clone().expect("menu stays open");
    let (consumed, action) = renderer.activate_context_menu_at(
        f64::from(open.x + 16.0),
        f64::from(open.y + 6.0 + row_height * 0.5),
    );
    assert!(consumed);
    assert_eq!(action.map(|(_, action)| action), Some("rename".to_owned()));
}

#[test]
fn context_menu_keyboard_navigation_skips_separators() {
    let identity = crate::view::NodePath::default();
    let mut renderer = WidgetRenderer::new();
    renderer.context_menu_bounds.push(ContextMenuBounds {
        id: ViewId(7),
        identity: identity.clone(),
        items: vec![
            crate::view::ContextMenuItem::new("copy", "Copy"),
            crate::view::ContextMenuItem::separator(),
            crate::view::ContextMenuItem::new("delete", "Delete"),
        ],
        x: 0.0,
        y: 0.0,
        width: 220.0,
        height: 120.0,
        clips: vec![],
    });
    renderer.open_context_menu = Some(OpenContextMenu {
        identity,
        anchor_x: 0.0,
        anchor_y: 0.0,
        x: 0.0,
        y: 0.0,
        width: 220.0,
        height: 120.0,
        selected: 0,
        submenu_path: vec![],
        menu_starts: vec![0],
        panels: vec![],
    });

    assert!(renderer.move_context_menu_selection(1));
    assert_eq!(renderer.open_context_menu.as_ref().unwrap().selected, 2);
    assert_eq!(
        renderer.activate_context_menu_selection(),
        Some((ViewId(7), "delete".into()))
    );
}

#[test]
fn context_menu_submenus_navigate_and_return_to_parent() {
    let identity = crate::view::NodePath::default();
    let mut renderer = WidgetRenderer::new();
    renderer.context_menu_bounds.push(ContextMenuBounds {
        id: ViewId(9),
        identity: identity.clone(),
        items: vec![
            crate::view::ContextMenuItem::new("copy", "Copy"),
            crate::view::ContextMenuItem::submenu(
                "Edit",
                [
                    crate::view::ContextMenuItem::new("rename", "Rename"),
                    crate::view::ContextMenuItem::submenu(
                        "More",
                        [crate::view::ContextMenuItem::new("duplicate", "Duplicate")],
                    ),
                ],
            ),
        ],
        x: 0.0,
        y: 0.0,
        width: 220.0,
        height: 120.0,
        clips: vec![],
    });
    renderer.open_context_menu = Some(OpenContextMenu {
        identity,
        anchor_x: 0.0,
        anchor_y: 0.0,
        x: 0.0,
        y: 0.0,
        width: 220.0,
        height: 120.0,
        selected: 0,
        submenu_path: vec![],
        menu_starts: vec![0],
        panels: vec![],
    });

    assert!(renderer.move_context_menu_selection(1));
    assert_eq!(renderer.open_context_menu.as_ref().unwrap().selected, 1);
    assert!(renderer.open_selected_context_submenu());
    assert_eq!(
        renderer.open_context_menu.as_ref().unwrap().submenu_path,
        [1]
    );
    assert!(renderer.move_context_menu_selection(1));
    assert!(renderer.open_selected_context_submenu());
    assert_eq!(
        renderer.open_context_menu.as_ref().unwrap().submenu_path,
        [1, 1]
    );
    assert!(renderer.collapse_context_submenu());
    assert_eq!(
        renderer.open_context_menu.as_ref().unwrap().submenu_path,
        [1]
    );
    assert!(renderer.move_context_menu_selection(-1));
    assert_eq!(
        renderer.activate_context_menu_selection(),
        Some((ViewId(9), "rename".into()))
    );
}

#[test]
fn context_menu_paints_and_pointer_opens_a_nested_panel() {
    use crate::app::Viewport;

    let tree = crate::view::View::context_menu(
        crate::view::View::Button(crate::view::ButtonView::new("Target")),
        vec![crate::view::ContextMenuItem::submenu(
            "More",
            [crate::view::ContextMenuItem::new("leaf", "Leaf action")],
        )],
    )
    .build()
    .expect("nested menu tree validates")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            Viewport {
                width: 640,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("context target draws");
    let target = renderer.context_menu_bounds[0].clone();
    assert!(renderer.open_context_menu_at(f64::from(target.x + 4.0), f64::from(target.y + 4.0)));
    renderer
        .draw(
            &mut scene,
            &tree,
            Viewport {
                width: 640,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("root context menu draws");
    let root_panel = renderer.open_context_menu.as_ref().unwrap().panels[0].clone();
    let row_height =
        crate::widgets::menu_item_row_height(Theme::light().typography.body_size as f32);
    assert_eq!(
        renderer.activate_context_menu_at(
            f64::from(root_panel.x + 20.0),
            f64::from(root_panel.y + 6.0 + row_height * 0.5),
        ),
        (true, None)
    );
    renderer
        .draw(
            &mut scene,
            &tree,
            Viewport {
                width: 640,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("submenu panel draws");
    let open = renderer.open_context_menu.as_ref().unwrap();
    assert_eq!(open.panels.len(), 2);
    assert_eq!(open.submenu_path, [0]);
    assert!(open.panels[1].x >= open.panels[0].x + open.panels[0].width - 2.0);

    renderer.open_context_menu.as_mut().unwrap().anchor_x = 620.0;
    renderer.invalidate_paint_cache();
    renderer
        .draw(
            &mut scene,
            &tree,
            Viewport {
                width: 640,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("submenus flip at the viewport edge");
    let panels = &renderer.open_context_menu.as_ref().unwrap().panels;
    assert!(panels[1].x + panels[1].width <= 640.0);
    assert!(panels[1].x < panels[0].x);
    let leaf = panels[1].clone();
    assert_eq!(
        renderer.activate_context_menu_at(
            f64::from(leaf.x + 20.0),
            f64::from(leaf.y + 6.0 + row_height * 0.5),
        ),
        (
            true,
            Some((renderer.context_menu_bounds[0].id, "leaf".to_owned()))
        )
    );
}

#[test]
fn generic_tooltip_uses_its_delay_for_any_view() {
    let tree = View::tooltip("Additional help", 240, View::Text("Help target".to_owned()))
        .build()
        .expect("tooltip tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 360,
        height: 240,
    };
    let theme = Theme::light();
    let mut initial_scene = Scene::new();
    renderer
        .draw(
            &mut initial_scene,
            &tree,
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("tooltip tree draws");
    let initial_encoding = initial_scene.encoding();
    let initial_encoding_size = initial_encoding.draw_data.len()
        + initial_encoding.draw_tags.len()
        + initial_encoding.path_data.len()
        + initial_encoding.path_tags.len();
    let bounds = renderer
        .tooltip_bounds
        .first()
        .expect("generic tooltip is registered for hover")
        .clone();

    assert!(renderer.update_hover(
        f64::from(bounds.x + bounds.width * 0.5),
        f64::from(bounds.y + bounds.height * 0.5),
    ));
    let deadline = renderer
        .tooltip_deadline()
        .expect("hover starts the requested delay");
    assert!(!renderer.activate_tooltip_if_due(deadline - std::time::Duration::from_millis(1)));
    assert!(renderer.activate_tooltip_if_due(deadline));
    assert_eq!(renderer.visible_tooltip.as_ref(), Some(&bounds.identity));
    let mut tooltip_scene = Scene::new();
    renderer
        .draw(
            &mut tooltip_scene,
            &tree,
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("visible tooltip paints");
    let tooltip_encoding = tooltip_scene.encoding();
    let tooltip_encoding_size = tooltip_encoding.draw_data.len()
        + tooltip_encoding.draw_tags.len()
        + tooltip_encoding.path_data.len()
        + tooltip_encoding.path_tags.len();
    assert!(tooltip_encoding_size > initial_encoding_size);
}

#[test]
fn notification_toast_paints_on_status_change_and_expires_without_retriggering() {
    fn toast_tree(status: &str) -> crate::view::ViewTree {
        crate::view::View::notification_toast(
            crate::view::View::Text("Save project".to_owned()),
            status,
            (status == "content").then(|| "Project saved".to_owned()),
            1_000,
        )
        .build()
        .expect("toast view builds")
        .tree
    }

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 480,
        height: 320,
    };
    let theme = Theme::light();
    let mut initial_scene = Scene::new();
    renderer
        .draw(
            &mut initial_scene,
            &toast_tree("loading"),
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("initial toast state draws without a notification");
    assert!(renderer.toast_bounds.is_empty());

    let mut toast_scene = Scene::new();
    renderer
        .draw(
            &mut toast_scene,
            &toast_tree("content"),
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("success status draws its notification");
    assert_eq!(renderer.toast_bounds.len(), 1);
    let toast_encoding = toast_scene.encoding();
    assert!(!toast_encoding.draw_data.is_empty());
    let deadline = renderer
        .tooltip_deadline()
        .expect("active toast schedules its expiration");
    assert_eq!(renderer.active_toasts.len(), 1);
    assert!(
        !renderer.activate_tooltip_if_due(deadline - std::time::Duration::from_millis(1)),
        "a toast must remain active until its exact expiration deadline"
    );
    assert_eq!(renderer.active_toasts.len(), 1);
    assert!(renderer.activate_tooltip_if_due(deadline));
    assert!(renderer.active_toasts.is_empty());

    let mut expired_scene = Scene::new();
    renderer
        .draw(
            &mut expired_scene,
            &toast_tree("content"),
            viewport,
            &mut states,
            &theme,
            1.0,
        )
        .expect("expired notification remains dismissed");
    assert!(renderer.toast_bounds.is_empty());
}

#[test]
fn keyboard_focus_shows_generic_tooltip_after_its_declared_delay() {
    let tree = View::tooltip(
        "Keyboard help",
        180,
        View::Button(crate::view::ButtonView::new("Save")),
    )
    .build()
    .expect("tooltip tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("tooltip tree draws");
    let tooltip_identity = renderer
        .tooltip_bounds
        .first()
        .expect("generic tooltip is registered")
        .identity
        .clone();

    assert!(renderer.move_focus(false));
    let deadline = renderer
        .tooltip_deadline()
        .expect("keyboard focus starts the declared tooltip delay");
    renderer.clear_hover();
    assert_eq!(
        renderer.tooltip_deadline(),
        Some(deadline),
        "pointer leave must not discard the keyboard-focus tooltip timer"
    );
    assert!(!renderer.activate_tooltip_if_due(deadline - std::time::Duration::from_millis(1)));
    assert!(renderer.activate_tooltip_if_due(deadline));
    assert_eq!(renderer.visible_tooltip.as_ref(), Some(&tooltip_identity));
    renderer.clear_hover();
    assert_eq!(
        renderer.visible_tooltip.as_ref(),
        Some(&tooltip_identity),
        "pointer leave must not hide a tooltip belonging to focused content"
    );
    assert!(renderer.clear_hover_immediately());
    assert_eq!(renderer.tooltip_deadline(), None);
    assert_eq!(renderer.visible_tooltip, None);
}

#[test]
fn trapped_focus_scope_cycles_only_while_focus_is_inside() {
    let tree = View::VStack(vec![
        View::focus_scope(
            View::VStack(vec![
                View::Button(crate::view::ButtonView::new("First")),
                View::Button(crate::view::ButtonView::new("Second")),
            ]),
            true,
        ),
        View::Button(crate::view::ButtonView::new("Outside")),
    ])
    .build()
    .expect("focus scope tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("focus scope tree draws");
    assert_eq!(renderer.focus_scope_bounds.len(), 1);
    assert_eq!(renderer.focus_order.len(), 3);

    let outside = renderer.button_bounds[2].clone();
    assert!(renderer.set_focus_at(
        f64::from(outside.x + outside.width * 0.5),
        f64::from(outside.y + outside.height * 0.5),
    ));
    assert!(renderer.move_focus(true));
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[1].identity),
        "reverse tab from outside enters the scope at its last control"
    );
    assert!(renderer.move_focus(false));
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[0].identity),
        "forward tab wraps to the first control instead of escaping"
    );
    assert!(renderer.move_focus(true));
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[1].identity),
        "reverse tab wraps to the last control instead of escaping"
    );
}

#[test]
fn pointer_focus_and_tab_order_match_rendered_controls() {
    let tree = View::VStack(vec![
        View::Button(crate::view::ButtonView::new("Save")),
        View::Button(crate::view::ButtonView::new("Unavailable").disabled(true)),
        View::Checkbox(crate::view::CheckboxView::new("Unavailable toggle", false).disabled(true)),
        View::Checkbox(crate::view::CheckboxView::new("Keep in sync", true)),
        View::TextField(TextFieldView::new("draft", "Title")),
    ])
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
                width: 420,
                height: 260,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame draws");
    let button = renderer.button_bounds[0].clone();
    let unavailable = renderer.button_bounds[1].clone();
    let unavailable_checkbox = renderer.button_bounds[2].clone();
    let checkbox = renderer.button_bounds[3].clone();
    let field = renderer.text_field_bounds[0].clone();
    assert!(renderer.set_focus_at(
        f64::from(field.x + 16.0),
        f64::from(field.y + field.height / 2.0)
    ));
    assert_eq!(renderer.focused_text_field_id(), Some(field.id));
    assert!(renderer.move_focus(false));
    assert_eq!(renderer.focused_button_id(), Some(button.id));
    assert!(renderer.press_focused_button());
    assert!(button.pressed.get());
    assert!(renderer.release_focused_button());
    assert!(!button.pressed.get());
    assert!(renderer.move_focus(false));
    assert_eq!(renderer.focused_button_id(), Some(checkbox.id));
    assert!(renderer.move_focus(false));
    assert_eq!(renderer.focused_text_field_id(), Some(field.id));
    let unavailable_x = f64::from(unavailable.x + unavailable.width / 2.0);
    let unavailable_y = f64::from(unavailable.y + unavailable.height / 2.0);
    let unavailable_checkbox_x =
        f64::from(unavailable_checkbox.x + unavailable_checkbox.width / 2.0);
    let unavailable_checkbox_y =
        f64::from(unavailable_checkbox.y + unavailable_checkbox.height / 2.0);
    assert_eq!(renderer.button_at(unavailable_x, unavailable_y), None);
    assert_eq!(
        renderer.button_at(unavailable_checkbox_x, unavailable_checkbox_y),
        None
    );
    assert_eq!(
        renderer.begin_button_press(unavailable_x, unavailable_y),
        None
    );
    assert_eq!(
        renderer.begin_button_press(unavailable_checkbox_x, unavailable_checkbox_y),
        None
    );
    let button_x = f64::from(button.x + button.width / 2.0);
    let button_y = f64::from(button.y + button.height / 2.0);
    assert_eq!(
        renderer.begin_button_press(button_x, button_y),
        Some(button.id)
    );
    assert_eq!(
        renderer.end_button_press(button_x, button_y),
        Some(button.id)
    );
    assert_eq!(
        renderer.button_at(
            f64::from(checkbox.x + checkbox.width / 2.0),
            f64::from(checkbox.y + checkbox.height / 2.0)
        ),
        Some(checkbox.id)
    );
    assert_eq!(
        renderer.button_at(
            f64::from(button.x + button.width / 2.0),
            f64::from(button.y + button.height / 2.0)
        ),
        Some(button.id)
    );
}

#[test]
fn overlay_modal_foreground_centers_inside_viewport_and_clears_title_bar() {
    let tree = View::overlay_with_dismissal(
        View::Text("Base content".to_owned()),
        View::Text("Modal dialog".to_owned()).frame(Some(200), Some(100)),
        "close-modal",
    )
    .build()
    .expect("overlay tree builds")
    .tree;

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 800,
                height: 600,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("overlay draws");

    // Check overlay dismiss bounds
    assert_eq!(renderer.overlay_dismiss_bounds.len(), 1);
    let dismiss = renderer.overlay_dismiss_bounds[0].clone();
    assert_eq!(dismiss.content_width, 200.0);
    assert_eq!(dismiss.content_height, 100.0);
    // Modal should be horizontally and vertically centered in the client area (height 600 - 28 = 572).
    // Expected center y: 28.0 + (572 - 100) / 2 = 28.0 + 236 = 264.0.
    assert!(
        dismiss.content_y >= 200.0 && dismiss.content_y <= 300.0,
        "modal should be vertically centered, got content_y = {}",
        dismiss.content_y
    );
    // Centered modal must clear macOS title bar (y >= 28.0).
    assert!(
        dismiss.content_y >= 28.0,
        "modal should clear title bar (content_y={})",
        dismiss.content_y
    );

    // Clicking inside the modal dialog does not trigger dismissal
    renderer.begin_overlay_dismiss(
        dismiss.content_x as f64 + 10.0,
        dismiss.content_y as f64 + 10.0,
    );
    assert_eq!(
        renderer.end_overlay_dismiss(
            dismiss.content_x as f64 + 10.0,
            dismiss.content_y as f64 + 10.0
        ),
        None
    );

    // Clicking outside the modal dialog (on the backdrop scrim) triggers dismissal
    renderer.begin_overlay_dismiss(50.0, 50.0);
    assert_eq!(renderer.end_overlay_dismiss(50.0, 50.0), Some(dismiss.id));
}

#[test]
fn modal_overlay_tab_order_wraps_only_through_foreground_controls() {
    let tree = View::overlay_with_dismissal(
        View::VStack(vec![View::Button(crate::view::ButtonView::new(
            "Background action",
        ))]),
        View::VStack(vec![
            View::Button(crate::view::ButtonView::new("Cancel")),
            View::Button(crate::view::ButtonView::new("Confirm")),
        ]),
        "dismiss-modal",
    )
    .build()
    .expect("modal tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 640,
                height: 480,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("modal tree draws");

    assert_eq!(renderer.focus_order.len(), 2);
    assert_eq!(renderer.button_bounds.len(), 2);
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
    assert!(renderer.move_focus(true));
    assert_eq!(
        renderer.focused_identity(),
        Some(&renderer.focus_order[1].identity)
    );
}

#[test]
fn modal_overlay_absorbs_wheel_events_over_background_scroll_views() {
    let background = View::ScrollView {
        height: 360,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: (0..40)
            .map(|index| View::Text(format!("Background row {index}")))
            .collect(),
    };
    let tree = View::overlay_with_dismissal(
        background,
        View::Card(vec![View::Text("Modal content".to_owned())]),
        "dismiss-modal",
    )
    .build()
    .expect("modal tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 640,
                height: 480,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("modal tree draws");

    assert!(renderer.scroll_bounds.is_empty());
    assert!(
        !renderer.scroll_at(320.0, 240.0, -120.0),
        "a wheel event over a modal with no scrollable content is absorbed"
    );
}

#[test]
fn settings_overlay_keeps_heading_scroll_view_and_footer_inside_small_viewport() {
    use crate::app::Viewport;

    // Kagari's settings panel reproduced its clipping with a 620px dialog cap
    // and a 420px scroll region. Keep those requested bounds here; only the
    // scroll region may yield when the whole dialog must fit a short window.
    let scroll = View::ScrollView {
        height: 420,
        follow_bottom: false,
        scroll_to: None,
        id: Some("settings-scroll".to_owned()),
        children: (0..20)
            .map(|index| View::Text(format!("Setting row {index}")))
            .collect(),
    }
    .grow(1);
    let dialog = View::VStack(vec![
        View::Text("Settings".to_owned()).frame(None, Some(48)),
        scroll,
        View::Text("Apply settings".to_owned()).frame(None, Some(56)),
    ])
    .padding(16)
    .max_width(900)
    .layout_limits(None, None, None, Some(620));
    let tree = View::overlay(View::Text("Background".to_owned()), dialog)
        .build()
        .expect("settings overlay tree builds")
        .tree;

    fn find_bounds(
        renderer: &WidgetRenderer,
        node: &crate::view::ViewNode,
        parent_x: f32,
        parent_y: f32,
        matches: &impl Fn(&crate::view::ViewNode) -> bool,
    ) -> Option<[f32; 4]> {
        let local = renderer.layout_bounds(node.id)?;
        let bounds = [parent_x + local[0], parent_y + local[1], local[2], local[3]];
        if matches(node) {
            return Some(bounds);
        }
        node.children
            .iter()
            .find_map(|child| find_bounds(renderer, child, bounds[0], bounds[1], matches))
    }

    let mut states = StateContext::default().view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 520,
                height: 360,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("settings overlay draws in a compact viewport");

    // layout_bounds() is parent-relative, so accumulate ancestor positions to
    // compare the heading, scroll viewport, and footer in drawable-window space.
    let heading = find_bounds(
        &renderer,
        &tree.root,
        0.0,
        0.0,
        &|node| matches!(&node.kind, ViewKind::Text(text) if text == "Settings"),
    )
    .expect("heading is laid out");
    let scroll = find_bounds(&renderer, &tree.root, 0.0, 0.0, &|node| {
        matches!(node.kind, ViewKind::ScrollView { .. })
    })
    .expect("settings scroll viewport is laid out");
    let footer = find_bounds(
        &renderer,
        &tree.root,
        0.0,
        0.0,
        &|node| matches!(&node.kind, ViewKind::Text(text) if text == "Apply settings"),
    )
    .expect("footer is laid out");

    // The winit surface already represents the drawable client viewport. The
    // modal must fit from y=0 without reserving the macOS title bar a second time.
    assert!(heading[1] >= 0.0 && heading[1] + heading[3] <= 360.0);
    assert!(scroll[1] >= heading[1] + heading[3]);
    assert!(scroll[1] + scroll[3] <= footer[1] + 0.1);
    assert!(footer[1] + footer[3] <= 360.0);
    assert!(scroll[3] < 420.0, "scroll area must shrink to its viewport");
}
