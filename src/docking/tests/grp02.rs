use super::*;

#[test]
fn rejected_floating_window_request_rolls_back_the_detach() {
    use crate::app::WindowManager;

    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [(
            "document",
            DockLayout::single("document", "document_tabs").unwrap(),
        )],
    )
    .unwrap();
    let original = group.layout_state().get();
    let windows = WindowManager::new(|_| false);

    assert_eq!(
        group.detach_panel_to_floating_window(
            "document",
            "floating_document",
            "document",
            640,
            240,
            &windows,
        ),
        Err(DockError::WindowOpenNotQueued("floating_document".into()))
    );
    assert_eq!(group.layout_state().get(), original);
    assert!(group.take_emptied_workspace_keys().is_empty());
}

#[test]
fn failed_detach_preserves_every_workspace() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(&context, [("main", layout())]).unwrap();
    let original = group.layout_state().get();

    assert!(matches!(
        group.detach_panel_to_new_workspace("main", "bad/key", "assets"),
        Err(DockError::InvalidWorkspaceKey(key)) if key == "bad/key"
    ));
    assert!(matches!(
        group.detach_panel_to_new_workspace("main", "floating", "missing"),
        Err(DockError::MissingPanel(panel)) if panel == "missing"
    ));
    assert_eq!(group.layout_state().get(), original);
    assert!(group.take_emptied_workspace_keys().is_empty());
}

#[test]
fn workspace_group_rejects_duplicate_panel_ids_without_mutating_state() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [("main", DockLayout::single("scene", "main_tabs").unwrap())],
    )
    .unwrap();
    let original = group.layout_state().get();

    assert!(matches!(
        group.insert_workspace(
            "tools",
            DockLayout::single("scene", "tools_tabs").unwrap()
        ),
        Err(DockError::DuplicatePanelId(panel)) if panel == "scene"
    ));
    assert_eq!(group.layout_state().get(), original);
}

#[test]
fn drop_event_decoder_uses_dock_group_and_panel_ids() {
    let action = DockAction::from_drop_event(
        "ame.dock.group.inspector",
        &ActionValue::Drop {
            payload: "ame.dock.panel.scene".into(),
            position: DropPosition::Inside,
        },
    );
    assert_eq!(
        action,
        Some(DockAction::DropPanel {
            tab_group: "inspector".into(),
            panel: "scene".into(),
            position: DropPosition::Inside,
        })
    );
    assert!(
        DockAction::from_drop_event(
            "other.action",
            &ActionValue::Drop {
                payload: "scene".into(),
                position: DropPosition::Inside,
            },
        )
        .is_none()
    );
    assert!(
        DockAction::from_drop_event(
            "ame.dock.group.inspector",
            &ActionValue::Drop {
                payload: "unrelated.internal.payload".into(),
                position: DropPosition::Inside,
            },
        )
        .is_none()
    );
}

#[test]
fn apply_drop_action_turns_center_drops_into_tabs_and_edge_drops_into_splits() {
    let mut layout = layout();
    layout
        .apply_action(DockAction::DropPanel {
            tab_group: "right_tabs".into(),
            panel: "assets".into(),
            position: DropPosition::Inside,
        })
        .unwrap();
    assert!(matches!(layout.root(), DockNode::Split { second, .. }
            if matches!(&**second, DockNode::Tabs { id, panels, active }
                if id == "right_tabs" && panels == &["inspector", "assets"] && active == "assets")));

    layout
        .apply_action(DockAction::DropPanel {
            tab_group: "right_tabs".into(),
            panel: "scene".into(),
            position: DropPosition::Before,
        })
        .unwrap();
    layout.validate().unwrap();
    assert!(
        matches!(layout.root(), DockNode::Split { id, axis: StackAxis::Vertical, first, second, .. }
            if id == "dock_split_1"
                && matches!(&**first, DockNode::Tabs { id, panels, .. }
                    if id == "dock_tabs_1" && panels == &["scene"])
                && matches!(&**second, DockNode::Tabs { id, panels, .. }
                    if id == "right_tabs" && panels == &["inspector", "assets"]))
    );
}

#[test]
fn directional_drop_actions_create_horizontal_and_vertical_splits() {
    let cases = [
        (DropPosition::Left, StackAxis::Horizontal, true),
        (DropPosition::Right, StackAxis::Horizontal, false),
        (DropPosition::Top, StackAxis::Vertical, true),
        (DropPosition::Bottom, StackAxis::Vertical, false),
    ];

    for (position, expected_axis, new_panel_first) in cases {
        let mut layout = layout();
        layout
            .apply_action(DockAction::DropPanel {
                tab_group: "right_tabs".into(),
                panel: "scene".into(),
                position,
            })
            .unwrap();
        layout.validate().unwrap();

        let DockNode::Split { second, .. } = layout.root() else {
            panic!("targeted right tab group should remain in the root's second branch");
        };
        let DockNode::Split {
            axis,
            first,
            second,
            ..
        } = second.as_ref()
        else {
            panic!("directional drop should split the target tab group");
        };
        assert_eq!(*axis, expected_axis, "wrong split axis for {position:?}");
        let contains_scene =
            |node: &DockNode| matches!(node, DockNode::Tabs { panels, .. } if panels == &["scene"]);
        assert!(
            contains_scene(if new_panel_first { first } else { second }),
            "wrong split side for {position:?}"
        );
    }
}

#[test]
fn dock_view_uses_active_content_and_dispatches_tabs() {
    use crate::{
        app::Viewport,
        testing::UiTestHarness,
        view::{ViewKind, ViewNode},
    };
    let layout = DockLayout::tabs(
        "main_tabs",
        ["one".to_owned(), "two".to_owned()],
        Some("one".into()),
    )
    .unwrap();
    let actions = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let callback = std::rc::Rc::clone(&actions);
    let mut preview = UiTestHarness::from_view_factory(
        move || {
            let callback = std::rc::Rc::clone(&callback);
            layout
                .to_view(
                    HashMap::from([
                        (
                            "one".into(),
                            DockPanel {
                                title: "One".into(),
                                content: View::Text("first".into()),
                            },
                        ),
                        (
                            "two".into(),
                            DockPanel {
                                title: "Two".into(),
                                content: View::Text("second".into()),
                            },
                        ),
                    ]),
                    move |action| callback.borrow_mut().push(action),
                )
                .unwrap()
        },
        Viewport {
            width: 500,
            height: 320,
        },
        1.0,
    )
    .unwrap();

    fn contains_text(node: &ViewNode, target: &str) -> bool {
        matches!(&node.kind, ViewKind::Text(text) if text == target)
            || node
                .children
                .iter()
                .any(|child| contains_text(child, target))
    }
    assert!(contains_text(&preview.tree().root, "first"));
    assert!(!contains_text(&preview.tree().root, "second"));
    let button = preview.find_button("Two").unwrap();
    let bounds = preview.button_bounds(button).unwrap();
    preview
        .click(
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + bounds[3] * 0.5),
        )
        .unwrap();
    assert_eq!(
        actions.borrow().as_slice(),
        &[DockAction::ActivatePanel {
            tab_group: "main_tabs".into(),
            panel: "two".into(),
        }]
    );

    let close = preview.find_button("×").unwrap();
    let bounds = preview.button_bounds(close).unwrap();
    preview
        .click(
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + bounds[3] * 0.5),
        )
        .unwrap();
    assert_eq!(
        actions.borrow().last(),
        Some(&DockAction::ClosePanel {
            panel: "one".into(),
        })
    );
}

#[test]
fn state_backed_workspace_rebuilds_after_tab_activation() {
    use crate::{
        app::{StateContext, Viewport},
        testing::UiTestHarness,
        view::{View, ViewKind, ViewNode},
    };

    fn contains_text(node: &ViewNode, target: &str) -> bool {
        matches!(&node.kind, ViewKind::Text(text) if text == target)
            || node
                .children
                .iter()
                .any(|child| contains_text(child, target))
    }

    let context = StateContext::default();
    let workspace = DockWorkspace::new(
        &context,
        DockLayout::tabs("main_tabs", ["one", "two"], None).unwrap(),
    );
    let app_workspace = workspace.clone();
    let mut harness = UiTestHarness::from_view_factory(
        move || {
            app_workspace
                .to_view(HashMap::from([
                    (
                        "one".into(),
                        DockPanel::new("One", View::Text("First panel".into())),
                    ),
                    (
                        "two".into(),
                        DockPanel::new("Two", View::Text("Second panel".into())),
                    ),
                ]))
                .unwrap()
        },
        Viewport {
            width: 600,
            height: 400,
        },
        1.0,
    )
    .unwrap();

    assert!(contains_text(&harness.tree().root, "First panel"));
    let button = harness.find_button("Two").unwrap();
    let bounds = harness.button_bounds(button).unwrap();
    harness
        .click(
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + bounds[3] * 0.5),
        )
        .unwrap();

    assert!(contains_text(&harness.tree().root, "Second panel"));
    assert!(matches!(
        workspace.layout_state().get().root(),
        DockNode::Tabs { active, .. } if active == "two"
    ));
    assert_eq!(workspace.take_error(), None);
}

#[test]
fn headless_drag_from_dock_tab_applies_the_drop_to_the_persisted_layout() {
    use crate::{
        app::{App, Viewport},
        event::AmeEvent,
        testing::UiTestHarness,
        view::{View, ViewKind},
    };
    use std::{cell::RefCell, rc::Rc};

    struct Workspace(Rc<RefCell<DockLayout>>);
    impl App for Workspace {
        fn view(&mut self) -> View {
            self.0
                .borrow()
                .to_view(
                    HashMap::from([
                        (
                            "scene".into(),
                            DockPanel::new("Scene", View::Text("Scene content".into())),
                        ),
                        (
                            "inspector".into(),
                            DockPanel::new("Inspector", View::Text("Inspector content".into())),
                        ),
                    ]),
                    |_| {},
                )
                .unwrap()
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::ActionInvoked {
                action_id,
                value: Some(value),
                ..
            } = event
                && let Some(action) = DockAction::from_drop_event(action_id, value)
            {
                self.0.borrow_mut().apply_action(action).unwrap();
            }
        }
    }

    fn find_node(node: &crate::view::ViewNode, source: bool) -> Option<crate::view::ViewId> {
        let found = if source {
            matches!(&node.kind, ViewKind::DragSource { payload, .. } if payload == "ame.dock.panel.scene")
        } else {
            matches!(&node.kind, ViewKind::DropTarget { .. })
        };
        found.then_some(node.id).or_else(|| {
            node.children
                .iter()
                .find_map(|child| find_node(child, source))
        })
    }

    let layout = Rc::new(RefCell::new(
        DockLayout::tabs("main_tabs", ["scene", "inspector"], Some("scene".into())).unwrap(),
    ));
    let mut harness = UiTestHarness::new(
        Workspace(Rc::clone(&layout)),
        Viewport {
            width: 720,
            height: 480,
        },
    )
    .unwrap();
    let source = find_node(&harness.tree().root, true).unwrap();
    let target = find_node(&harness.tree().root, false).unwrap();
    let target_bounds = harness.layout_metrics(target).unwrap().bounds;
    let x = target_bounds[0] + target_bounds[2] * 0.5;
    let y = target_bounds[1] + target_bounds[3] * 0.1;

    assert!(
        harness
            .drag_and_drop(source, f64::from(x), f64::from(y))
            .unwrap()
    );
    layout.borrow().validate().unwrap();
    assert!(matches!(layout.borrow().root(), DockNode::Split {
            axis: StackAxis::Vertical,
            first,
            second,
            ..
        } if matches!(&**first, DockNode::Tabs { panels, active, .. }
            if panels == &["scene"] && active == "scene")
            && matches!(&**second, DockNode::Tabs { panels, .. }
                if panels == &["inspector"])));
}

#[test]
fn dock_panel_temporary_maximize_and_restore_preserves_split_topology() {
    use std::cell::RefCell;
    use std::rc::Rc;

    struct DockApp(Rc<RefCell<DockLayout>>);
    impl crate::app::App for DockApp {
        fn view(&mut self) -> View {
            let mut panels = HashMap::new();
            panels.insert(
                "timeline".to_owned(),
                DockPanel::new("Timeline", View::Text("T".into())),
            );
            panels.insert(
                "inspector".to_owned(),
                DockPanel::new("Inspector", View::Text("I".into())),
            );
            self.0.borrow().to_view(panels, |_| {}).unwrap()
        }
    }

    let layout = Rc::new(RefCell::new(
        DockLayout::split(
            "main_split",
            StackAxis::Horizontal,
            0.35,
            DockLayout::single("timeline", "left").unwrap(),
            DockLayout::single("inspector", "right").unwrap(),
        )
        .unwrap(),
    ));
    let original_root = layout.borrow().root().clone();

    // Maximize "timeline"
    assert!(
        layout
            .borrow_mut()
            .toggle_maximize_panel("timeline")
            .unwrap()
    );
    assert_eq!(layout.borrow().maximized_panel(), Some("timeline"));
    assert_eq!(layout.borrow().root(), &original_root);

    let harness = crate::testing::UiTestHarness::new(
        DockApp(Rc::clone(&layout)),
        crate::app::Viewport {
            width: 600,
            height: 400,
        },
    )
    .unwrap();
    let texts = harness.texts();
    assert!(texts.iter().any(|t| t == "Timeline"));
    assert!(!texts.iter().any(|t| t == "Inspector"));

    // Restore back to split layout without losing ratio or nodes
    assert!(
        !layout
            .borrow_mut()
            .toggle_maximize_panel("timeline")
            .unwrap()
    );
    assert_eq!(layout.borrow().maximized_panel(), None);
    assert_eq!(layout.borrow().root(), &original_root);

    let harness = crate::testing::UiTestHarness::new(
        DockApp(Rc::clone(&layout)),
        crate::app::Viewport {
            width: 600,
            height: 400,
        },
    )
    .unwrap();
    let texts = harness.texts();
    assert!(texts.iter().any(|t| t == "Timeline"));
    assert!(texts.iter().any(|t| t == "Inspector"));
}

#[test]
fn reinserting_a_workspace_key_clears_its_pending_emptied_close_request() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [("floating", DockLayout::single("panel", "tabs").unwrap())],
    )
    .unwrap();

    group
        .apply_action(
            "floating",
            DockAction::ClosePanel {
                panel: "panel".into(),
            },
        )
        .unwrap();
    assert!(!group.layout_state().get().contains_key("floating"));

    group
        .insert_workspace(
            "floating",
            DockLayout::single("fresh", "fresh_tabs").unwrap(),
        )
        .unwrap();
    assert!(
        group.take_emptied_workspace_keys().is_empty(),
        "a re-created workspace key must not keep the close request from its previous occupant"
    );
}
