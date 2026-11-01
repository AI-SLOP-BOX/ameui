use super::super::*;

#[test]
fn ignored_pointer_subtrees_are_removed_from_accessibility_tree() {
    use crate::view::Button;
    use std::collections::HashMap;

    let hidden = View::Button(Button("Hidden playback controls"))
        .ignore_pointer(true)
        .build()
        .unwrap()
        .tree;
    let mut hidden_nodes = Vec::new();
    crate::widgets::append_accessibility_nodes(
        &hidden.root,
        1.0,
        &HashMap::new(),
        None,
        &mut hidden_nodes,
    );
    assert!(hidden_nodes.is_empty());

    let visible = View::Button(Button("Visible playback controls"))
        .ignore_pointer(false)
        .build()
        .unwrap()
        .tree;
    let mut visible_nodes = Vec::new();
    crate::widgets::append_accessibility_nodes(
        &visible.root,
        1.0,
        &HashMap::new(),
        None,
        &mut visible_nodes,
    );
    assert!(
        visible_nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|label| label == "Visible playback controls")
        }),
        "visible controls keep their accessible label"
    );
}

#[test]
fn tooltip_text_becomes_accessible_description_for_focusable_children() {
    let tree = View::tooltip(
        "Saves the current document",
        300,
        View::accessible(
            View::Button(crate::view::ButtonView::new("Save")),
            crate::view::AccessibilityRole::Button,
            "Save document",
        )
        .with_accessibility_description("Writes changes to disk"),
    )
    .build()
    .expect("tooltip button tree builds")
    .tree;
    let mut nodes = Vec::new();
    crate::widgets::append_accessibility_nodes(&tree.root, 1.0, &HashMap::new(), None, &mut nodes);
    fn find_button(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(node.kind, crate::view::ViewKind::Button { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_button)
    }
    let button = find_button(&tree.root).expect("focusable button remains in the view tree");
    let accessible = nodes
        .iter()
        .find(|(id, _)| *id == crate::widgets::accesskit_id(button.id))
        .map(|(_, node)| node)
        .expect("focusable button has an accesskit node");

    assert_eq!(accessible.label(), Some("Save document"));
    assert_eq!(
        accessible.description(),
        Some("Writes changes to disk. Saves the current document")
    );
}

#[test]
fn status_role_is_a_polite_accessibility_live_region() {
    let tree = View::accessible(
        View::Text("Saved".to_owned()),
        crate::view::AccessibilityRole::Status,
        "Save status",
    )
    .build()
    .expect("status view builds")
    .tree;
    let mut nodes = Vec::new();
    crate::widgets::append_accessibility_nodes(&tree.root, 1.0, &HashMap::new(), None, &mut nodes);
    let status = nodes
        .iter()
        .find(|(id, _)| *id == crate::widgets::accesskit_id(tree.root.id))
        .map(|(_, node)| node)
        .expect("status view is in the accessibility tree");

    assert_eq!(status.role(), accesskit::Role::Status);
    assert_eq!(status.live(), Some(accesskit::Live::Polite));
}

#[test]
fn open_context_menu_is_exposed_and_accessibility_actions_navigate_and_activate() {
    use crate::view::{ContextMenuItem, NodePath};
    use crate::widgets::{ContextMenuBounds, ContextMenuPanelBounds, OpenContextMenu};

    let tree = View::Text("Canvas".to_owned()).build().unwrap().tree;
    let wrapper = crate::view::ViewId(41);
    let identity = NodePath::default();
    let items = vec![ContextMenuItem::submenu(
        "Edit",
        [ContextMenuItem::new("copy", "Copy")],
    )];
    let mut renderer = WidgetRenderer::new();
    renderer.context_menu_bounds.push(ContextMenuBounds {
        id: wrapper,
        identity: identity.clone(),
        items,
        x: 20.0,
        y: 30.0,
        width: 180.0,
        height: 60.0,
        clips: Vec::new(),
    });
    renderer.open_context_menu = Some(OpenContextMenu {
        identity,
        anchor_x: 20.0,
        anchor_y: 30.0,
        x: 20.0,
        y: 30.0,
        width: 180.0,
        height: 60.0,
        selected: 0,
        submenu_path: Vec::new(),
        menu_starts: vec![0],
        panels: vec![ContextMenuPanelBounds {
            path: Vec::new(),
            x: 20.0,
            y: 30.0,
            width: 180.0,
            height: 60.0,
            start_index: 0,
            visible_rows: 1,
        }],
    });

    let update = renderer.accessibility_tree_update(&tree, "Test");
    let edit = update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some("Edit"))
        .map(|(id, _)| *id)
        .expect("submenu is exposed as a menu item");
    let edit_node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == edit)
        .unwrap()
        .1
        .clone();
    assert_eq!(edit_node.role(), accesskit::Role::MenuItem);
    assert!(
        edit_node.bounds().is_some(),
        "visible menu item has screen bounds"
    );

    let target = renderer.context_menu_accessibility_target(edit).unwrap();
    assert_eq!(
        renderer.handle_context_menu_accessibility_action(&target, accesskit::Action::Expand),
        (true, None)
    );
    assert_eq!(
        renderer.open_context_menu.as_ref().unwrap().submenu_path,
        vec![0]
    );
    renderer.open_context_menu.as_mut().unwrap().panels.extend([
        ContextMenuPanelBounds {
            path: Vec::new(),
            x: 20.0,
            y: 30.0,
            width: 180.0,
            height: 60.0,
            start_index: 0,
            visible_rows: 1,
        },
        ContextMenuPanelBounds {
            path: vec![0],
            x: 205.0,
            y: 30.0,
            width: 180.0,
            height: 60.0,
            start_index: 0,
            visible_rows: 1,
        },
    ]);
    let expanded = renderer.accessibility_tree_update(&tree, "Test");
    let copy = expanded
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some("Copy"))
        .map(|(id, _)| *id)
        .expect("expanded submenu child is exposed");
    let target = renderer.context_menu_accessibility_target(copy).unwrap();
    assert_eq!(
        renderer.handle_context_menu_accessibility_action(&target, accesskit::Action::Click),
        (true, Some((wrapper, "copy".to_owned())))
    );
    assert!(
        !renderer.context_menu_open(),
        "activating a leaf dismisses the menu"
    );
}

#[test]
fn status_helper_announces_updated_text_without_changing_its_role() {
    for message in ["Saving…", "Saved"] {
        let tree = View::status(message)
            .build()
            .expect("status view builds")
            .tree;
        let mut nodes = Vec::new();
        crate::widgets::append_accessibility_nodes(
            &tree.root,
            1.0,
            &HashMap::new(),
            None,
            &mut nodes,
        );
        let status = nodes
            .iter()
            .find(|(id, _)| *id == crate::widgets::accesskit_id(tree.root.id))
            .map(|(_, node)| node)
            .expect("status view is in the accessibility tree");

        assert_eq!(status.role(), accesskit::Role::Status);
        assert_eq!(status.label(), Some(message));
        assert_eq!(status.live(), Some(accesskit::Live::Polite));
    }
}

#[test]
fn notification_toast_is_announced_as_a_polite_status() {
    use std::collections::HashMap;

    let tree = View::notification_toast(
        View::Text("Save project".to_owned()),
        "content",
        Some("Project saved".to_owned()),
        4_000,
    )
    .build()
    .expect("notification toast builds")
    .tree;
    let mut nodes = Vec::new();
    crate::widgets::append_accessibility_nodes(&tree.root, 1.0, &HashMap::new(), None, &mut nodes);
    let status = nodes
        .iter()
        .find(|(id, _)| *id == crate::widgets::accesskit_id(tree.root.id))
        .map(|(_, node)| node)
        .expect("toast status is exposed to assistive technology");

    assert_eq!(status.role(), accesskit::Role::Status);
    assert_eq!(status.label(), Some("Project saved"));
    assert_eq!(status.live(), Some(accesskit::Live::Polite));
}

#[test]
fn navigation_items_expose_their_visible_label_as_a_button_name() {
    use std::collections::HashMap;

    let tree = View::navigation_item(
        "Library",
        View::Text("home icon".to_owned()),
        240,
        true,
        "primary",
        "library",
        "open_library",
    )
    .build()
    .expect("navigation item should build")
    .tree;
    assert_eq!(
        tree.root
            .accessibility
            .as_ref()
            .and_then(|properties| properties.name.as_deref()),
        Some("Library"),
        "navigation name should be the visible label rather than its internal key"
    );

    let mut nodes = Vec::new();
    crate::widgets::append_accessibility_nodes(&tree.root, 1.0, &HashMap::new(), None, &mut nodes);
    let navigation = nodes
        .iter()
        .find(|(id, _)| *id == crate::widgets::accesskit_id(tree.root.id))
        .map(|(_, node)| node)
        .expect("navigation item should be present in the accessibility tree");
    assert_eq!(navigation.role(), accesskit::Role::Button);
    assert_eq!(navigation.label(), Some("Library"));

    fn find_label(node: &crate::view::ViewNode) -> Option<(u32, crate::view::TextRole)> {
        if let ViewKind::TextSized { text, size, role } = &node.kind
            && text == "Library"
        {
            return Some((*size, *role));
        }
        node.children.iter().find_map(find_label)
    }
    assert_eq!(
        find_label(&tree.root),
        Some((15, crate::view::TextRole::Body)),
        "selected navigation keeps its label at the regular text role and size"
    );
}

#[test]
fn radio_button_exposes_selected_state_and_radio_role() {
    let tree =
        crate::view::View::radio_button("quality", "high", "High quality", true, "quality.changed")
            .build()
            .expect("radio option builds")
            .tree;
    let mut nodes = Vec::new();
    crate::widgets::append_accessibility_nodes(&tree.root, 1.0, &HashMap::new(), None, &mut nodes);
    let node = nodes
        .iter()
        .find(|(id, _)| *id == crate::widgets::accesskit_id(tree.root.id))
        .map(|(_, node)| node)
        .expect("radio option is represented in AccessKit");
    assert_eq!(node.role(), accesskit::Role::RadioButton);
    assert_eq!(node.label(), Some("High quality"));
    assert_eq!(node.is_selected(), Some(true));
    assert!(node.supports_action(accesskit::Action::Click));
}

#[test]
fn responsive_accessibility_tree_contains_only_the_measured_branch() {
    use crate::view::ViewKind;
    use std::collections::HashMap;

    for (width, expected) in [
        (400.0, "Compact branch"),
        (700.0, "Regular branch"),
        (1000.0, "Wide branch"),
    ] {
        let tree = View::Responsive {
            breakpoint: 600,
            regular_breakpoint: Some(900),
            compact: Some(Box::new(View::Text("Compact branch".to_owned()))),
            regular: Some(Box::new(View::Text("Regular branch".to_owned()))),
            wide: Box::new(View::Text("Wide branch".to_owned())),
        }
        .build()
        .expect("responsive tree builds")
        .tree;
        assert!(matches!(tree.root.kind, ViewKind::Responsive { .. }));
        let root = crate::widgets::InspectorNodeBounds {
            id: tree.root.id,
            identity: tree.root.identity.clone(),
            kind: "Responsive",
            label: String::new(),
            layout: None,
            accessibility: None,
            depth: 0,
            x: 0.0,
            y: 0.0,
            width,
            height: 100.0,
            paint_x: 0.0,
            paint_y: 0.0,
            paint_width: width,
            paint_height: 100.0,
            ink_center: None,
            clip_x: 0.0,
            clip_y: 0.0,
            clip_width: width,
            clip_height: 100.0,
            is_clipped: false,
            is_overflow: false,
            clips: Vec::new(),
        };
        let bounds = HashMap::from([(root.id, &root)]);
        let mut nodes = Vec::new();
        crate::widgets::append_accessibility_nodes(&tree.root, 1.0, &bounds, None, &mut nodes);
        let labels = nodes
            .iter()
            .filter_map(|(_, node)| node.label())
            .collect::<Vec<_>>();
        assert_eq!(labels, [expected]);
    }
}

#[test]
fn inactive_tabs_are_not_exposed_to_accessibility() {
    use crate::view::{TabPage, TabsView};
    use std::collections::HashMap;

    let tree = TabsView::new("general", "settings.tab")
        .page(TabPage::new(
            "general",
            "General",
            View::TextField(crate::view::TextFieldView::new("", "General value")),
        ))
        .page(TabPage::new(
            "advanced",
            "Advanced",
            View::TextField(crate::view::TextFieldView::new("", "Advanced value")),
        ))
        .into_view()
        .expect("tabs build")
        .build()
        .expect("tab tree builds")
        .tree;
    let mut nodes = Vec::new();
    crate::widgets::append_accessibility_nodes(&tree.root, 1.0, &HashMap::new(), None, &mut nodes);
    let labels = nodes
        .iter()
        .filter_map(|(_, node)| node.label())
        .collect::<Vec<_>>();

    assert!(labels.contains(&"General value"));
    assert!(!labels.contains(&"Advanced value"));
}

#[test]
fn accessibility_text_nodes_expose_grapheme_selection_and_accept_updates() {
    let value = "a🙂e\u{301}";
    let tree = View::TextField(TextFieldView::new(value, ""))
        .build()
        .expect("text field tree builds")
        .tree;
    let (mut renderer, id) = focused_editor(value, value.len(), 1);

    let update = renderer.accessibility_tree_update(&tree, "Test");
    let input_id = crate::widgets::accesskit_id(id);
    let input = update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == input_id)
        .map(|(_, node)| node)
        .expect("text input node exists");
    assert_eq!(input.value(), Some(value));
    assert!(input.supports_action(accesskit::Action::SetTextSelection));
    let selection = input
        .text_selection()
        .expect("focused editor selection is exposed");
    assert_eq!(selection.anchor.character_index, 1);
    assert_eq!(selection.focus.character_index, 3);

    let text_run_id = crate::widgets::WidgetRenderer::accessibility_text_run_id(id);
    assert_eq!(input.children(), &[text_run_id]);
    let text_run = update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == text_run_id)
        .map(|(_, node)| node)
        .expect("text run node exists");
    assert_eq!(text_run.role(), accesskit::Role::TextRun);
    assert_eq!(text_run.value(), Some(value));
    assert_eq!(text_run.character_lengths(), &[1, 4, 3]);

    assert!(renderer.set_accessibility_text_selection(id, 1, 3));
    let editor = renderer
        .focused_field()
        .expect("editor remains focused")
        .editor
        .get();
    assert_eq!((editor.anchor, editor.cursor), (1, value.len()));
}

#[test]
fn accessibility_tree_tracks_live_text_and_grapheme_caret_after_edit() {
    let initial = "ab";
    let tree = View::TextField(TextFieldView::new(initial, "Document name"))
        .build()
        .expect("text field tree builds")
        .tree;
    let (mut renderer, id) = focused_editor(initial, initial.len(), initial.len());
    assert_eq!(tree.root.id, id);

    assert_eq!(
        renderer.insert_text("🙂").map(|(_, value)| value),
        Some("ab🙂".to_owned())
    );
    let mut updated_tree = tree.clone();
    let crate::view::ViewKind::TextField { value, .. } = &mut updated_tree.root.kind else {
        panic!("expected a text field view");
    };
    *value = "ab🙂".to_owned();

    let update = renderer.accessibility_tree_update(&updated_tree, "Test");
    let input = update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == crate::widgets::accesskit_id(id))
        .map(|(_, node)| node)
        .expect("updated text input node exists");
    assert_eq!(input.value(), Some("ab🙂"));
    let selection = input
        .text_selection()
        .expect("focused caret is exposed after typing");
    assert_eq!(selection.anchor.character_index, 3);
    assert_eq!(selection.focus.character_index, 3);

    let text_run_id = crate::widgets::WidgetRenderer::accessibility_text_run_id(id);
    let text_run = update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == text_run_id)
        .map(|(_, node)| node)
        .expect("updated text run exists");
    assert_eq!(text_run.value(), Some("ab🙂"));
    assert_eq!(text_run.character_lengths(), &[1, 1, 4]);
}

#[test]
fn password_accessibility_nodes_mask_values_and_use_password_role() {
    let secret = "A🍣か\u{3099}";
    let tree = View::TextField(TextFieldView::new(secret, "Password").password(true))
        .build()
        .expect("password field tree builds")
        .tree;
    let update = WidgetRenderer::new().accessibility_tree_update(&tree, "Password test");
    let input = update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == crate::widgets::accesskit_id(tree.root.id))
        .map(|(_, node)| node)
        .expect("password input node exists");
    assert_eq!(input.role(), accesskit::Role::PasswordInput);
    assert_eq!(input.value(), Some("•••"));

    let text_run_id = WidgetRenderer::accessibility_text_run_id(tree.root.id);
    let text_run = update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == text_run_id)
        .map(|(_, node)| node)
        .expect("password text run exists");
    assert_eq!(text_run.value(), Some("•••"));
}
