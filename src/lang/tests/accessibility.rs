use super::*;

#[test]
fn accessible_modifier_names_generic_layout_nodes_without_changing_their_shape() {
    let source = r#"
app NamedInspectorPanel {
  window { title: "Inspector" size: 640, 480 min_size: 400, 300 }
  view {
    Text("Inspector contents")
      .relative_frame(height: 0.5, min_height: 160, max_height: 320)
      .accessible(role: group, name: "Inspector panel", description: "Properties for the selected item.")
  }
}

"#;
    let runtime = compile("accessible_panel.ame", source).unwrap();
    let tree = runtime.view_tree().unwrap();
    assert!(matches!(tree.root.kind, ViewKind::RelativeFrame { .. }));
    let accessibility = tree.root.accessibility.unwrap();
    assert_eq!(accessibility.role, Some(AccessibilityRole::Group));
    assert_eq!(accessibility.name.as_deref(), Some("Inspector panel"));
    assert_eq!(
        accessibility.description.as_deref(),
        Some("Properties for the selected item.")
    );
}

#[test]
fn action_area_language_wrapper_preserves_child_and_declares_action_name() {
    let source = r#"
app ActionAreaDemo {
  window { title: "Actions" size: 640, 480 min_size: 320, 240 }
  action open_library {}
  view { ActionArea(action: open_library, label: "Open library") { HStack(spacing: 8) { Text("Library") } } }
}
"#;
    let runtime = compile("action_area.ame", source).expect("ActionArea compiles");
    let tree = runtime.view_tree().unwrap();
    assert!(matches!(
        &tree.root.kind,
        ViewKind::ActionArea { action_id, label, .. }
            if action_id == "open_library" && label == "Open library"
    ));
}

#[test]
fn accessible_status_role_tracks_the_current_binding_message() {
    fn assert_accesskit_status(tree: &crate::view::ViewTree, expected: &str) {
        let update =
            crate::widgets::WidgetRenderer::new().accessibility_tree_update(tree, "Save status");
        let (_, status) = update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::Status)
            .expect("compiled status is present in the AccessKit update");
        assert_eq!(status.label(), Some(expected));
        assert_eq!(status.live(), Some(accesskit::Live::Polite));
    }

    let source = r#"
app SaveStatus {
  window { title: "Save status" size: 640, 480 min_size: 320, 240 }
  state message: String = "Saving…";
  view {
    Text("{message}")
      .accessible(role: status, name: "{message}", description: "Status for {message}")
  }
  action complete_save { message = "Saved"; }
}
"#;
    let mut runtime = compile("accessible_status.ame", source).unwrap();
    let initial = runtime.view_tree().unwrap();
    assert_eq!(
        initial.root.accessibility.as_ref().and_then(|a| a.role),
        Some(AccessibilityRole::Status)
    );
    assert_eq!(
        initial
            .root
            .accessibility
            .as_ref()
            .and_then(|a| a.name.as_deref()),
        Some("Saving…")
    );
    assert_eq!(
        initial
            .root
            .accessibility
            .as_ref()
            .and_then(|a| a.description.as_deref()),
        Some("Status for Saving…")
    );
    assert_accesskit_status(&initial, "Saving…");

    runtime.invoke_action("complete_save").unwrap();
    let updated = runtime.view_tree().unwrap();
    assert_eq!(
        updated.root.accessibility.as_ref().and_then(|a| a.role),
        Some(AccessibilityRole::Status)
    );
    assert_eq!(
        updated
            .root
            .accessibility
            .as_ref()
            .and_then(|a| a.name.as_deref()),
        Some("Saved")
    );
    assert_eq!(
        updated
            .root
            .accessibility
            .as_ref()
            .and_then(|a| a.description.as_deref()),
        Some("Status for Saved")
    );
    assert_accesskit_status(&updated, "Saved");
}

#[test]
fn ame_table_exposes_header_rows_and_cells_to_accesskit() {
    let runtime = compile(
        "table_accessibility.ame",
        include_str!("../../../examples/table.ame"),
    )
    .unwrap();
    let tree = runtime.view_tree().unwrap();
    let update = crate::widgets::WidgetRenderer::new().accessibility_tree_update(&tree, "Table");
    let roles = update
        .nodes
        .iter()
        .map(|(_, node)| node.role())
        .collect::<Vec<_>>();

    assert!(roles.contains(&accesskit::Role::Table));
    assert!(roles.contains(&accesskit::Role::RowGroup));
    assert!(roles.contains(&accesskit::Role::ColumnHeader));
    assert!(roles.contains(&accesskit::Role::Cell));
    assert!(
        roles
            .iter()
            .filter(|role| **role == accesskit::Role::Row)
            .count()
            >= 2
    );
}

#[test]
fn ame_tree_exposes_hierarchy_expansion_and_selection_to_accesskit() {
    let runtime = compile(
        "layer_tree.ame",
        include_str!("../../../examples/layer_tree.ame"),
    )
    .expect("layer tree example compiles");
    let tree = runtime.view_tree().expect("layer tree builds");
    let update = crate::widgets::WidgetRenderer::new().accessibility_tree_update(&tree, "Tree");
    let tree_node = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::Tree)
        .expect("tree role is published");
    assert_eq!(tree_node.1.label(), Some("Tree"));

    let emitter = update
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == accesskit::Role::TreeItem && node.label() == Some("Emitter")
        })
        .expect("tree row is published as a named tree item");
    assert_eq!(emitter.1.is_selected(), Some(true));
    assert_eq!(emitter.1.is_expanded(), Some(true));
    assert_eq!(emitter.1.level(), Some(2));
    assert!(emitter.1.supports_action(accesskit::Action::Collapse));
    assert!(!emitter.1.supports_action(accesskit::Action::Expand));

    let particles = update
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == accesskit::Role::TreeItem && node.label() == Some("Particles")
        })
        .expect("leaf row is published as a tree item");
    assert_eq!(particles.1.is_selected(), Some(false));
    assert_eq!(particles.1.is_expanded(), None);
    assert_eq!(particles.1.level(), Some(3));

    let composition = update
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == accesskit::Role::TreeItem && node.label() == Some("Composition")
        })
        .expect("root row is published");
    assert_eq!(composition.1.level(), Some(1));
    assert!(composition.1.supports_action(accesskit::Action::Collapse));
}

#[test]
fn accessible_modifier_accepts_structural_table_roles() {
    for (role_name, expected_role) in [
        ("table", AccessibilityRole::Table),
        ("row_group", AccessibilityRole::RowGroup),
        ("row", AccessibilityRole::Row),
        ("column_header", AccessibilityRole::ColumnHeader),
        ("cell", AccessibilityRole::Cell),
        ("tree", AccessibilityRole::Tree),
        ("tree_item", AccessibilityRole::TreeItem),
    ] {
        let source = format!(
            r#"
app TableRole {{
  window {{ title: "Table role" size: 640, 480 min_size: 320, 240 }}
  view {{ Text("Value").accessible(role: {role_name}, name: "Value") }}
}}
"#
        );
        let runtime = compile("table_role.ame", &source).unwrap();
        assert_eq!(
            runtime
                .view_tree()
                .unwrap()
                .root
                .accessibility
                .as_ref()
                .and_then(|properties| properties.role),
            Some(expected_role),
            "role {role_name} should parse and lower"
        );
    }
}
