use super::*;
use crate::view::View;

#[test]
fn custom_content_and_icon_buttons_derive_accessible_labels() {
    let tree = View::VStack(vec![
        View::Button(
            crate::view::ButtonView::new("").content(View::Text("Open file".to_owned())),
        ),
        View::Button(
            crate::view::ButtonView::new("")
                .icon("trash")
                .tooltip("Delete item"),
        ),
        View::Button(crate::view::ButtonView::new("").icon("settings")),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Test", &HashMap::new());
    let labels: Vec<Option<String>> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::Button)
        .map(|(_, n)| n.label().map(str::to_owned))
        .collect();
    assert_eq!(
        labels,
        vec![
            Some("Open file".to_owned()),
            Some("Delete item".to_owned()),
            Some("settings".to_owned()),
        ]
    );
}

#[test]
fn hit_area_a11y_label_overrides_interactive_button_name_without_wrapper_label() {
    let direct = View::accessible_hit_area(
        View::Text("⌂".to_owned()),
        crate::view::AccessibilityRole::Button,
        "ホーム",
        "go_home",
    )
    .with_accessibility_name("Home")
    .build()
    .expect("direct tree builds")
    .tree;

    let chained = View::accessible_hit_area(
        View::Text("⌂".to_owned()),
        crate::view::AccessibilityRole::Button,
        "ホーム",
        "go_home",
    )
    .with_accessibility_description("Go home")
    .with_accessibility_name("Home")
    .build()
    .expect("chained tree builds")
    .tree;

    for tree in [&direct, &chained] {
        let mut renderer = WidgetRenderer::new();
        let update = renderer.accessibility_tree_update(tree, "Probe", &HashMap::new());
        let buttons: Vec<Option<String>> = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == accesskit::Role::Button)
            .map(|(_, n)| n.label().map(str::to_owned))
            .collect();
        assert_eq!(buttons, vec![Some("Home".to_owned())]);

        let containers_named_home = update
            .nodes
            .iter()
            .filter(|(_, n)| {
                n.role() == accesskit::Role::GenericContainer && n.label() == Some("Home")
            })
            .count();
        assert_eq!(
            containers_named_home, 0,
            ".a11y_label must not attach Home to a non-interactive wrapper"
        );
    }
}
