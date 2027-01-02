use super::*;
use crate::view::{AccessibilityLive, AccessibilityProperties, AccessibilityRole, View};

#[test]
fn live_region_tree_updates_dedupe_via_a11y_bridge() {
    let mut renderer = WidgetRenderer::new();
    let make_tree = |status: &str, live: AccessibilityLive| {
        let mut tree = View::Text(status.to_owned()).build().expect("tree").tree;
        tree.root.accessibility = Some(AccessibilityProperties {
            role: Some(AccessibilityRole::Status),
            live: Some(live),
            ..Default::default()
        });
        tree
    };
    let tree1 = make_tree("Saved", AccessibilityLive::Polite);
    let _ = renderer.accessibility_tree_update(&tree1, "App", &HashMap::new());
    let first = renderer.take_a11y_announcements();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].1.node().name, "Saved");

    // Rebuilding with identical text suppresses duplicate announcements.
    let _ = renderer.accessibility_tree_update(&tree1, "App", &HashMap::new());
    assert!(renderer.take_a11y_announcements().is_empty());

    // Changing the live status emits a new announcement.
    let tree2 = make_tree("Synced", AccessibilityLive::Assertive);
    let _ = renderer.accessibility_tree_update(&tree2, "App", &HashMap::new());
    let third = renderer.take_a11y_announcements();
    assert_eq!(third.len(), 1);
    assert!(third[0].1.interrupts());
}

#[test]
fn combobox_exposes_expanded_state_from_open_select() {
    let mut renderer = WidgetRenderer::new();
    let tree = View::Select(crate::view::SelectView::new(
        "light",
        [
            crate::view::SelectOption::new("light", "Light"),
            crate::view::SelectOption::new("dark", "Dark"),
        ],
    ))
    .build()
    .expect("select tree")
    .tree;

    let closed = renderer.accessibility_tree_update(&tree, "App", &HashMap::new());
    let closed_node = closed
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::ComboBox)
        .map(|(_, node)| node)
        .expect("combobox node when closed");
    assert_eq!(closed_node.is_expanded(), Some(false));

    renderer.open_select = Some(tree.root.identity.clone());
    let open = renderer.accessibility_tree_update(&tree, "App", &HashMap::new());
    let open_node = open
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::ComboBox)
        .map(|(_, node)| node)
        .expect("combobox node when open");
    assert_eq!(open_node.is_expanded(), Some(true));
}

#[test]
fn live_region_announcements_stay_bounded_over_thousands_of_updates() {
    let mut renderer = WidgetRenderer::new();
    let canvas_items = std::collections::HashMap::new();
    for frame in 0..5_000 {
        let mut tree = View::Text(format!("status-{frame}"))
            .build()
            .expect("builds")
            .tree;
        tree.root.accessibility = Some(AccessibilityProperties {
            role: Some(AccessibilityRole::Status),
            live: Some(AccessibilityLive::Polite),
            ..Default::default()
        });
        let _ = renderer.accessibility_tree_update(&tree, "stress", &canvas_items);
        assert!(
            renderer.a11y_announcements.len()
                <= crate::a11y_bridge::DEFAULT_ANNOUNCEMENT_QUEUE_CAP
        );
    }
    assert_eq!(
        renderer.a11y_announcements.len(),
        crate::a11y_bridge::DEFAULT_ANNOUNCEMENT_QUEUE_CAP
    );
    renderer.clear_a11y_announcements();
    assert!(renderer.a11y_announcements.is_empty());
    assert!(renderer.a11y_last_announced.is_empty());
}

#[test]
fn modal_overlay_hides_background_nodes_in_a11y_tree() {
    let mut renderer = WidgetRenderer::new();
    let bg = View::Button(crate::view::ButtonView::new("bg").action_id("bg"));
    let fg = View::Button(crate::view::ButtonView::new("fg").action_id("fg"));
    let tree = View::Overlay {
        dismiss_action_id: Some("dismiss".to_owned()),
        base: Box::new(bg),
        foreground: Box::new(fg),
    }
    .build()
    .expect("builds")
    .tree;
    let bg_id = stable_accesskit_id(&tree.root.children[0].identity);
    let fg_id = stable_accesskit_id(&tree.root.children[1].identity);
    renderer.overlay_dismiss_bounds.push(OverlayDismissBounds {
        id: tree.root.id,
        identity: tree.root.children[1].identity.clone(),
        x: 0.0,
        y: 0.0,
        width: 320.0,
        height: 480.0,
        content_x: 20.0,
        content_y: 40.0,
        content_width: 280.0,
        content_height: 400.0,
    });
    let update = renderer.accessibility_tree_update(&tree, "modal", &HashMap::new());
    let bg_node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == bg_id)
        .map(|(_, node)| node)
        .expect("bg node exists");
    let fg_node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == fg_id)
        .map(|(_, node)| node)
        .expect("fg node exists");
    assert!(bg_node.is_hidden());
    assert!(!fg_node.is_hidden());
}

#[test]
fn dialog_alert_tab_menu_tooltip_and_link_roles_map_to_accesskit() {
    let cases = [
        (AccessibilityRole::Dialog, accesskit::Role::Dialog),
        (AccessibilityRole::AlertDialog, accesskit::Role::AlertDialog),
        (AccessibilityRole::Alert, accesskit::Role::Alert),
        (AccessibilityRole::TabList, accesskit::Role::TabList),
        (AccessibilityRole::Tab, accesskit::Role::Tab),
        (AccessibilityRole::TabPanel, accesskit::Role::TabPanel),
        (AccessibilityRole::Menu, accesskit::Role::Menu),
        (AccessibilityRole::MenuItem, accesskit::Role::MenuItem),
        (AccessibilityRole::Tooltip, accesskit::Role::Tooltip),
        (AccessibilityRole::Link, accesskit::Role::Link),
    ];
    let children = cases
        .iter()
        .enumerate()
        .map(|(index, (role, _))| {
            View::accessible(
                View::Text(format!("body-{index}")),
                *role,
                format!("label-{index}"),
            )
        })
        .collect::<Vec<_>>();
    let tree = View::VStack(children).build().expect("tree builds").tree;
    let mut renderer = WidgetRenderer::new();
    renderer.set_accessibility_enabled(true);
    let update = renderer.accessibility_tree_update(&tree, "Roles", &HashMap::new());

    for (index, (_, expected)) in cases.iter().enumerate() {
        let label = format!("label-{index}");
        let node = update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label.as_str()))
            .map(|(_, node)| node)
            .unwrap_or_else(|| panic!("no node labeled {label:?}"));
        assert_eq!(node.role(), *expected, "role for {label}");
        if matches!(
            expected,
            accesskit::Role::Dialog | accesskit::Role::AlertDialog
        ) {
            assert!(node.is_modal(), "{label} is modal");
        }
        if *expected == accesskit::Role::Alert {
            assert_eq!(node.live(), Some(accesskit::Live::Assertive));
        }
    }
}

#[test]
fn alert_live_level_honors_explicit_declaration() {
    let mut renderer = WidgetRenderer::new();
    renderer.set_accessibility_enabled(true);
    let tree = View::VStack(vec![
        View::accessible(
            View::Text("Saved".to_owned()),
            AccessibilityRole::Alert,
            "alert-default",
        ),
        View::accessible(
            View::Text("Queued".to_owned()),
            AccessibilityRole::Alert,
            "alert-polite",
        )
        .with_live(AccessibilityLive::Polite),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let update = renderer.accessibility_tree_update(&tree, "Alerts", &HashMap::new());
    let live_for = |label: &str| {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .and_then(|(_, node)| node.live())
    };
    assert_eq!(live_for("alert-default"), Some(accesskit::Live::Assertive));
    assert_eq!(live_for("alert-polite"), Some(accesskit::Live::Polite));
}

#[test]
fn stable_accesskit_id_survives_reorder_and_avoids_reserved_bit() {
    let a = View::Text("row-a".to_owned()).build().expect("builds").tree;
    let b = View::Text("row-b".to_owned()).build().expect("builds").tree;
    let id_a1 = stable_accesskit_id(&a.root.identity);
    let id_a2 = stable_accesskit_id(&b.root.identity);
    assert_eq!(id_a1, id_a2); // identical root path
    assert_eq!(id_a1.0 & (1_u64 << 63), 0);
    assert!(id_a1.0 >= 1);
}

#[test]
fn read_only_text_inputs_expose_state_without_clobbering_explicit_description() {
    let tree = View::VStack(vec![
        View::TextField(crate::view::TextFieldView::new("fixed", "User ID").read_only(true))
            .with_accessibility_description("Cannot be edited"),
        View::TextArea(crate::view::TextAreaView::new("body", "Notes").read_only(true))
            .with_accessibility_description("Generated copy"),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "ReadOnly", &HashMap::new());
    let fields: Vec<&accesskit::Node> = update
        .nodes
        .iter()
        .map(|(_, node)| node)
        .filter(|node| {
            matches!(
                node.role(),
                accesskit::Role::TextInput | accesskit::Role::MultilineTextInput
            )
        })
        .collect();
    assert_eq!(fields.len(), 2);
    for field in fields {
        assert!(field.is_read_only(), "role {:?}", field.role());
    }
    let descriptions: Vec<_> = update
        .nodes
        .iter()
        .filter_map(|(_, node)| node.description().map(str::to_owned))
        .collect();
    assert!(descriptions.iter().any(|text| text == "Cannot be edited"));
    assert!(descriptions.iter().any(|text| text == "Generated copy"));
    assert!(!descriptions.iter().any(|text| text == "Read-only"));
}

#[test]
fn declared_text_field_role_does_not_downgrade_password_input() {
    let mut tree =
        View::TextField(crate::view::TextFieldView::new("1234", "PIN").password(true))
            .build()
            .expect("tree builds")
            .tree;
    tree.root.accessibility = Some(AccessibilityProperties {
        role: Some(AccessibilityRole::TextField),
        name: Some("PIN".to_owned()),
        ..Default::default()
    });
    let mut renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Password", &HashMap::new());
    let node = update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some("PIN"))
        .map(|(_, node)| node)
        .expect("declared-field node exists");
    assert_eq!(node.role(), accesskit::Role::PasswordInput);
    assert_ne!(node.value(), Some("1234"));
}

#[test]
fn declared_group_role_maps_to_accesskit_group() {
    let tree = View::accessible(
        View::HStack(vec![View::Button(
            crate::view::ButtonView::new("A").action_id("a"),
        )]),
        AccessibilityRole::Group,
        "Toolbar",
    )
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Group", &HashMap::new());
    let group = update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some("Toolbar"))
        .map(|(_, node)| node)
        .expect("group node exists");
    assert_eq!(group.role(), accesskit::Role::Group);
}

#[test]
fn combobox_value_reports_selected_label_not_option_id() {
    let tree = View::Select(crate::view::SelectView::new(
        "jp",
        [
            crate::view::SelectOption::new("jp", "Japan"),
            crate::view::SelectOption::new("us", "United States"),
        ],
    ))
    .with_accessibility_name("Country")
    .build()
    .expect("select tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Select", &HashMap::new());
    let combobox = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::ComboBox)
        .map(|(_, node)| node)
        .expect("combobox node exists");
    assert_eq!(combobox.label(), Some("Country"));
    assert_eq!(combobox.value(), Some("Japan"));
}

#[test]
fn live_text_status_announcement_does_not_repeat_its_label_as_value() {
    let mut tree = View::Text("Saved".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    tree.root.accessibility = Some(AccessibilityProperties {
        role: Some(AccessibilityRole::Status),
        live: Some(AccessibilityLive::Polite),
        ..Default::default()
    });
    let mut renderer = WidgetRenderer::new();
    let _ = renderer.accessibility_tree_update(&tree, "Status", &HashMap::new());
    let announcements = renderer.take_a11y_announcements();
    assert_eq!(announcements.len(), 1);
    assert_eq!(announcements[0].1.node().name, "Saved");
    assert_eq!(announcements[0].1.spoken_text(), "Saved");
}
