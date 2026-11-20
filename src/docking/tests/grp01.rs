use super::*;

#[test]
fn layout_round_trips_and_rejects_duplicate_panel_ids() {
    let layout = layout();
    let serialized = layout.to_json().unwrap();
    assert_eq!(DockLayout::from_json(&serialized).unwrap(), layout);
    let mut unsupported: serde_json::Value = serde_json::from_str(&serialized).unwrap();
    unsupported["version"] = serde_json::json!(2);
    assert!(matches!(
        DockLayout::from_json(&unsupported.to_string()),
        Err(DockError::UnsupportedVersion(2))
    ));
    let invalid = DockNode::Tabs {
        id: "tabs".into(),
        panels: vec!["same".into(), "same".into()],
        active: "same".into(),
    };
    assert!(matches!(
        DockLayout::from_root(invalid),
        Err(DockError::DuplicatePanelId(_))
    ));
}

#[test]
fn moving_and_splitting_panels_preserves_unique_valid_tree() {
    let mut layout = layout();
    layout.dock_as_tab("assets", "right_tabs").unwrap();
    assert!(matches!(layout.root(), DockNode::Split { first, .. }
            if matches!(&**first, DockNode::Tabs { panels, active, .. }
                if panels == &["scene"] && active == "scene")));
    layout
        .split_group(
            "assets",
            "left_tabs",
            StackAxis::Vertical,
            DockSide::After,
            "asset_split",
            "asset_tabs",
        )
        .unwrap();
    layout.validate().unwrap();
    assert_eq!(
        find_panel_group(layout.root(), "assets"),
        Some("asset_tabs")
    );
}

#[test]
fn moving_lone_panel_into_sibling_collapses_the_empty_split_branch() {
    let mut layout = DockLayout::split(
        "root",
        StackAxis::Horizontal,
        0.5,
        DockLayout::single("left", "left_tabs").unwrap(),
        DockLayout::single("right", "right_tabs").unwrap(),
    )
    .unwrap();

    layout
        .apply_action(DockAction::DropPanel {
            tab_group: "left_tabs".into(),
            panel: "right".into(),
            position: DropPosition::Inside,
        })
        .unwrap();

    assert!(
        matches!(layout.root(), DockNode::Tabs { id, panels, active }
        if id == "left_tabs" && panels == &["left", "right"] && active == "right")
    );
    layout.validate().unwrap();
}

#[test]
fn closed_panel_can_be_reopened_and_registered_views_may_be_supplied() {
    let mut layout = DockLayout::tabs("tabs", ["one", "two"], Some("one".into())).unwrap();
    layout
        .apply_action(DockAction::ClosePanel {
            panel: "one".into(),
        })
        .unwrap();
    assert!(
        matches!(layout.root(), DockNode::Tabs { panels, active, .. }
        if panels == &["two"] && active == "two")
    );

    layout.open_panel("one", "tabs").unwrap();
    assert!(
        matches!(layout.root(), DockNode::Tabs { panels, active, .. }
        if panels == &["two", "one"] && active == "one")
    );
    let panels = HashMap::from([
        (
            "one".into(),
            DockPanel::new("One", View::Text("one".into())),
        ),
        (
            "two".into(),
            DockPanel::new("Two", View::Text("two".into())),
        ),
    ]);
    layout.to_view(panels, |_| {}).unwrap();
}

#[test]
fn dock_header_lists_closed_registered_panels_in_its_open_selector() {
    use crate::{
        app::Viewport,
        testing::UiTestHarness,
        view::{View, ViewKind, ViewNode},
    };

    let mut layout = DockLayout::tabs("tabs", ["one", "two"], Some("one".into())).unwrap();
    layout.remove_panel("one").unwrap();
    let actions = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let action_log = std::rc::Rc::clone(&actions);
    let mut preview = UiTestHarness::from_view_factory(
        move || {
            let action_log = std::rc::Rc::clone(&action_log);
            layout
                .to_view(
                    HashMap::from([
                        (
                            "one".into(),
                            DockPanel::new("One", View::Text("First".into())),
                        ),
                        (
                            "two".into(),
                            DockPanel::new("Two", View::Text("Second".into())),
                        ),
                    ]),
                    move |action| action_log.borrow_mut().push(action),
                )
                .unwrap()
        },
        Viewport {
            width: 500,
            height: 300,
        },
        1.0,
    )
    .unwrap();

    fn closed_panel_selector(node: &ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, ViewKind::Select { options, .. }
            if options.iter().any(|option| option.id == "one" && option.label == "One"))
        {
            return Some(node.id);
        }
        node.children.iter().find_map(closed_panel_selector)
    }
    let selector = closed_panel_selector(&preview.tree().root).unwrap();
    assert!(preview.choose_select_option(selector, "one").unwrap());
    assert_eq!(
        actions.borrow().as_slice(),
        &[DockAction::OpenPanel {
            tab_group: "tabs".into(),
            panel: "one".into(),
        }]
    );
}

#[test]
fn closing_the_last_panel_removes_its_workspace_and_requests_window_close() {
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

    assert!(group.layout_state().get().is_empty());
    assert_eq!(group.take_emptied_workspace_keys(), vec!["floating"]);
}

#[test]
fn splitting_a_tab_out_of_its_own_group_keeps_the_other_tabs() {
    let mut layout = DockLayout::tabs("tabs", ["scene", "assets"], Some("scene".into())).unwrap();
    layout
        .split_group(
            "assets",
            "tabs",
            StackAxis::Vertical,
            DockSide::After,
            "split",
            "asset_tabs",
        )
        .unwrap();
    assert_eq!(
        find_panel_group(layout.root(), "assets"),
        Some("asset_tabs")
    );
    assert_eq!(find_panel_group(layout.root(), "scene"), Some("tabs"));
    layout.validate().unwrap();
}

#[test]
fn removing_panels_collapses_splits_and_resize_is_bounded() {
    let mut layout = layout();
    layout.resize_split("root_split", 4.0).unwrap();
    assert!(matches!(layout.root(), DockNode::Split { ratio, .. } if *ratio == 0.95));
    layout.remove_panel("scene").unwrap();
    layout.remove_panel("assets").unwrap();
    assert!(!matches!(layout.root(), DockNode::Split { id, .. } if id == "root_split"));
    layout.validate().unwrap();
}

#[test]
fn invalid_dock_operation_leaves_the_previous_layout_intact() {
    let mut layout = layout();
    let original = layout.clone();
    let error = layout.split_group(
        "scene",
        "right_tabs",
        StackAxis::Vertical,
        DockSide::Before,
        "new_split",
        "right_tabs",
    );
    assert!(matches!(error, Err(DockError::DuplicateNodeId(_))));
    assert_eq!(layout, original);
}

#[test]
fn cross_window_transfer_moves_tab_atomically_and_keeps_source_valid() {
    let source = layout();
    let destination = DockLayout::tabs("main_tabs", ["timeline"], None).unwrap();

    let (remaining_source, next_destination) = source
        .transfer_panel_to(&destination, "assets", "main_tabs", DropPosition::Inside)
        .unwrap();

    let remaining_source = remaining_source.expect("source still has two panels");
    remaining_source.validate().unwrap();
    next_destination.validate().unwrap();
    assert_eq!(find_panel_group(remaining_source.root(), "assets"), None);
    assert_eq!(
        find_panel_group(remaining_source.root(), "scene"),
        Some("left_tabs")
    );
    assert!(
        matches!(next_destination.root(), DockNode::Tabs { panels, active, .. }
            if panels == &["timeline", "assets"] && active == "assets")
    );
    assert_eq!(
        destination,
        DockLayout::tabs("main_tabs", ["timeline"], None).unwrap()
    );
}

#[test]
fn cross_window_transfer_of_last_panel_returns_an_empty_source_slot() {
    let source = DockLayout::single("document", "document_tabs").unwrap();
    let destination = DockLayout::single("scene", "scene_tabs").unwrap();

    let (remaining_source, next_destination) = source
        .transfer_panel_to(&destination, "document", "scene_tabs", DropPosition::Right)
        .unwrap();

    assert!(remaining_source.is_none());
    assert!(matches!(next_destination.root(), DockNode::Split {
            axis: StackAxis::Horizontal,
            first,
            second,
            ..
        } if matches!(&**first, DockNode::Tabs { panels, .. } if panels == &["scene"])
            && matches!(&**second, DockNode::Tabs { panels, .. } if panels == &["document"])));
    next_destination.validate().unwrap();
}

#[test]
fn floating_panel_can_be_redocked_into_main_window_by_drop_action() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [
            ("main", DockLayout::single("scene", "main_tabs").unwrap()),
            (
                "floating",
                DockLayout::single("timeline", "floating_tabs").unwrap(),
            ),
        ],
    )
    .unwrap();

    group
        .apply_action(
            "main",
            DockAction::DropPanel {
                tab_group: "main_tabs".into(),
                panel: "timeline".into(),
                position: DropPosition::Inside,
            },
        )
        .unwrap();

    let layouts = group.layout_state().get();
    assert!(!layouts.contains_key("floating"));
    assert!(
        matches!(layouts["main"].root(), DockNode::Tabs { panels, active, .. }
        if panels == &["scene", "timeline"] && active == "timeline")
    );
    assert_eq!(group.take_emptied_workspace_keys(), vec!["floating"]);
}

#[test]
fn failed_cross_window_transfer_leaves_both_layout_inputs_unchanged() {
    let source = layout();
    let destination = DockLayout::single("scene", "scene_tabs").unwrap();
    let original_source = source.clone();
    let original_destination = destination.clone();

    assert!(matches!(
        source.transfer_panel_to(&destination, "assets", "missing", DropPosition::Inside),
        Err(DockError::MissingTabGroup(group)) if group == "missing"
    ));
    assert_eq!(source, original_source);
    assert_eq!(destination, original_destination);
}

#[test]
fn cross_window_transfer_rejects_a_panel_already_in_destination() {
    let source = DockLayout::single("scene", "source_tabs").unwrap();
    let destination = DockLayout::single("scene", "destination_tabs").unwrap();

    assert_eq!(
        source.transfer_panel_to(
            &destination,
            "scene",
            "destination_tabs",
            DropPosition::Inside
        ),
        Err(DockError::DuplicatePanelId("scene".into()))
    );
}

#[test]
fn workspace_group_applies_drop_actions_from_sibling_windows_atomically() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [
            ("main", layout()),
            (
                "tools",
                DockLayout::single("timeline", "tool_tabs").unwrap(),
            ),
        ],
    )
    .unwrap();

    group
        .apply_action(
            "tools",
            DockAction::DropPanel {
                tab_group: "tool_tabs".into(),
                panel: "assets".into(),
                position: DropPosition::Inside,
            },
        )
        .unwrap();

    let layouts = group.layout_state().get();
    assert!(
        matches!(layouts["main"].root(), DockNode::Split { first, .. }
            if matches!(&**first, DockNode::Tabs { panels, active, .. }
                if panels == &["scene"] && active == "scene"))
    );
    assert!(
        matches!(layouts["tools"].root(), DockNode::Tabs { panels, active, .. }
            if panels == &["timeline", "assets"] && active == "assets")
    );
    for layout in layouts.values() {
        layout.validate().unwrap();
    }
    assert!(group.take_emptied_workspace_keys().is_empty());
}

#[test]
fn workspace_group_reports_when_a_drop_empties_a_window() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [
            (
                "document",
                DockLayout::single("document", "document_tabs").unwrap(),
            ),
            ("main", DockLayout::single("scene", "scene_tabs").unwrap()),
        ],
    )
    .unwrap();

    group
        .apply_action(
            "main",
            DockAction::DropPanel {
                tab_group: "scene_tabs".into(),
                panel: "document".into(),
                position: DropPosition::Inside,
            },
        )
        .unwrap();

    assert_eq!(group.take_emptied_workspace_keys(), ["document"]);
    assert!(group.take_emptied_workspace_keys().is_empty());
}

#[test]
fn emptied_window_close_requests_can_be_retried_through_the_manager() {
    use crate::app::{WindowCommand, WindowManager};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [
            (
                "document",
                DockLayout::single("document", "document_tabs").unwrap(),
            ),
            ("main", DockLayout::single("scene", "scene_tabs").unwrap()),
        ],
    )
    .unwrap();
    group
        .transfer_panel(
            "document",
            "main",
            "document",
            "scene_tabs",
            DropPosition::Inside,
        )
        .unwrap();

    let attempts = Arc::new(AtomicUsize::new(0));
    let closed = Arc::new(Mutex::new(Vec::new()));
    let manager_attempts = Arc::clone(&attempts);
    let manager_closed = Arc::clone(&closed);
    let manager = WindowManager::new(move |command| match command {
        WindowCommand::Close(key) => {
            if manager_attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                false
            } else {
                manager_closed.lock().unwrap().push(key);
                true
            }
        }
        _ => false,
    });

    assert_eq!(
        group.request_close_emptied_workspaces(&manager),
        ["document"]
    );
    assert!(closed.lock().unwrap().is_empty());
    assert!(group.request_close_emptied_workspaces(&manager).is_empty());
    assert_eq!(*closed.lock().unwrap(), ["document"]);
}

#[test]
fn workspace_group_removes_a_window_when_its_last_panel_moves() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [
            (
                "document",
                DockLayout::single("document", "document_tabs").unwrap(),
            ),
            ("main", DockLayout::single("scene", "scene_tabs").unwrap()),
        ],
    )
    .unwrap();

    assert!(
        group
            .transfer_panel(
                "document",
                "main",
                "document",
                "scene_tabs",
                DropPosition::Right
            )
            .unwrap()
    );
    assert_eq!(group.take_emptied_workspace_keys(), ["document"]);

    let layouts = group.layout_state().get();
    assert!(!layouts.contains_key("document"));
    assert!(
        matches!(layouts["main"].root(), DockNode::Split { second, .. }
            if matches!(&**second, DockNode::Tabs { panels, .. } if panels == &["document"]))
    );
}

#[test]
fn workspace_group_detaches_a_panel_into_a_new_floating_workspace() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(&context, [("main", layout())]).unwrap();

    assert!(
        !group
            .detach_panel_to_new_workspace("main", "floating_assets", "assets")
            .unwrap()
    );

    let layouts = group.layout_state().get();
    assert!(
        matches!(layouts["main"].root(), DockNode::Split { first, .. }
            if matches!(&**first, DockNode::Tabs { panels, .. } if panels == &["scene"]))
    );
    assert!(
        matches!(layouts["floating_assets"].root(), DockNode::Tabs { id, panels, active }
            if id == "floating_tabs" && panels == &["assets"] && active == "assets")
    );
    assert!(group.take_emptied_workspace_keys().is_empty());
    group.workspace("floating_assets").unwrap();
}

#[test]
fn detached_dock_panel_can_be_transferred_back_to_its_main_workspace() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(&context, [("main", layout())]).unwrap();

    assert!(
        !group
            .detach_panel_to_new_workspace("main", "floating-assets", "assets")
            .unwrap()
    );
    assert!(
        group
            .transfer_panel(
                "floating-assets",
                "main",
                "assets",
                "right_tabs",
                DropPosition::Inside,
            )
            .unwrap()
    );

    let layouts = group.layout_state().get();
    assert!(!layouts.contains_key("floating-assets"));
    assert!(layouts["main"].contains_panel("assets"));
    assert_eq!(
        find_panel_group(layouts["main"].root(), "assets"),
        Some("right_tabs")
    );
    assert_eq!(group.take_emptied_workspace_keys(), ["floating-assets"]);
}

#[test]
fn detaching_a_last_panel_removes_and_reports_the_source_workspace() {
    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [(
            "document",
            DockLayout::single("document", "document_tabs").unwrap(),
        )],
    )
    .unwrap();

    assert!(
        group
            .detach_panel_to_new_workspace("document", "floating_document", "document")
            .unwrap()
    );
    let layouts = group.layout_state().get();
    assert!(!layouts.contains_key("document"));
    assert!(layouts["floating_document"].contains_panel("document"));
    assert_eq!(group.take_emptied_workspace_keys(), ["document"]);
}

#[test]
fn detach_to_floating_window_queues_placement_and_closes_an_empty_source() {
    use crate::app::{WindowCommand, WindowManager};
    use std::sync::{Arc, Mutex};

    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [(
            "document",
            DockLayout::single("document", "document_tabs").unwrap(),
        )],
    )
    .unwrap();
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let windows = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });
    assert!(
        group
            .detach_panel_to_floating_window(
                "document",
                "floating_document",
                "document",
                640,
                240,
                &windows,
            )
            .unwrap()
    );

    let commands = commands.lock().unwrap();
    assert!(matches!(commands.as_slice(), [
            WindowCommand::OpenAtPhysical { key, x: 640, y: 240 },
            WindowCommand::Close(source),
        ] if key == "floating_document" && source == "document"));
    assert!(
        !group
            .layout_state()
            .with(|layouts| layouts.contains_key("document"))
    );
    assert!(
        group
            .layout_state()
            .with(|layouts| layouts["floating_document"].contains_panel("document"))
    );
    assert!(group.take_emptied_workspace_keys().is_empty());
}

#[test]
fn outside_drop_ignores_other_payloads_and_allocates_a_free_float_key() {
    use crate::app::{WindowCommand, WindowManager};
    use std::sync::{Arc, Mutex};

    let context = StateContext::default();
    let group = DockWorkspaceGroup::new(
        &context,
        [
            ("main", layout()),
            (
                "floating-1",
                DockLayout::single("notes", "notes_tabs").unwrap(),
            ),
        ],
    )
    .unwrap();
    let commands = Arc::new(Mutex::new(Vec::new()));
    let target = Arc::clone(&commands);
    let windows = WindowManager::new(move |command| {
        target.lock().unwrap().push(command);
        true
    });
    windows.publish_open_keys(["floating-2".to_owned()]);

    assert_eq!(
        group
            .detach_dropped_panel_to_floating_window(
                "main",
                "file:///tmp/readme.txt",
                500,
                300,
                &windows,
            )
            .unwrap(),
        None
    );
    assert!(commands.lock().unwrap().is_empty());

    assert_eq!(
        group
            .detach_dropped_panel_to_floating_window(
                "main",
                "ame.dock.panel.assets",
                500,
                300,
                &windows,
            )
            .unwrap(),
        Some(("floating-3".to_owned(), false))
    );
    assert!(matches!(
        commands.lock().unwrap().as_slice(),
        [WindowCommand::OpenAtPhysical { key, x: 500, y: 300 }]
            if key == "floating-3"
    ));
    assert!(
        group
            .layout_state()
            .with(|layouts| layouts["floating-3"].contains_panel("assets"))
    );
}
