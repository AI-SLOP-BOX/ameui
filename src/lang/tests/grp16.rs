use super::*;

/// REQ-479 pin: `Chip(...)` must compile and lower to an accessible pill whose
/// label button carries the selection state and selection action, and whose
/// optional close button dispatches `on_close` with the chip label.
#[test]
fn chip_lowers_to_accessible_pill_with_selection_and_close_action() {
    let source = r#"
app ChipPins {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  action pick {}
  action dismiss {}
  view {
    Chip("Beta", selected: true, closable: true, action: pick, on_close: dismiss)
  }
}
"#;
    let runtime = compile("chip_pin.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");

    fn walk<'a>(node: &'a crate::view::ViewNode, out: &mut Vec<&'a crate::view::ViewNode>) {
        out.push(node);
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut nodes = Vec::new();
    walk(&tree.root, &mut nodes);

    let chip = nodes
        .iter()
        .find(|node| node.accessibility.as_ref().and_then(|a| a.name.as_deref()) == Some("Chip"))
        .expect("accessible Chip group exists");

    let buttons: Vec<&crate::view::ViewNode> = {
        let mut found = Vec::new();
        fn collect<'a>(node: &'a crate::view::ViewNode, out: &mut Vec<&'a crate::view::ViewNode>) {
            if matches!(node.kind, ViewKind::Button { .. }) {
                out.push(node);
            }
            for child in &node.children {
                collect(child, out);
            }
        }
        collect(chip, &mut found);
        found
    };
    let select = buttons
        .iter()
        .find(|node| match &node.kind {
            ViewKind::Button { label, .. } => label == "Beta",
            _ => false,
        })
        .expect("chip label button exists");
    match &select.kind {
        ViewKind::Button {
            selected,
            action_id,
            action_value,
            ..
        } => {
            assert!(*selected, "selected chip button has selected = true");
            assert_eq!(action_id.as_deref(), Some("pick"));
            assert_eq!(action_value.as_deref(), Some("Beta"));
        }
        other => panic!("expected chip label button, got {other:?}"),
    }

    let close = buttons
        .iter()
        .find(|node| match &node.kind {
            ViewKind::Button { action_id, .. } => action_id.as_deref() == Some("dismiss"),
            _ => false,
        })
        .expect("closable chip renders a close button");
    match &close.kind {
        ViewKind::Button {
            label,
            action_value,
            ..
        } => {
            assert_eq!(label, "\u{00d7}");
            assert_eq!(action_value.as_deref(), Some("Beta"));
        }
        other => panic!("expected chip close button, got {other:?}"),
    }
}

/// REQ-479 pin: an unselected chip without `closable:` has no close button.
#[test]
fn chip_defaults_to_unselected_without_close_button() {
    let source = r#"
app ChipDefault {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  action pick {}
  view {
    Chip("Alpha", action: pick)
  }
}
"#;
    let runtime = compile("chip_default_pin.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");

    fn walk<'a>(node: &'a crate::view::ViewNode, out: &mut Vec<&'a crate::view::ViewNode>) {
        out.push(node);
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut nodes = Vec::new();
    walk(&tree.root, &mut nodes);

    let buttons: Vec<&crate::view::ViewNode> = nodes
        .iter()
        .copied()
        .filter(|node| matches!(node.kind, ViewKind::Button { .. }))
        .collect();
    assert_eq!(buttons.len(), 1, "only the select button is rendered");
    match &buttons[0].kind {
        ViewKind::Button {
            label,
            selected,
            action_id,
            ..
        } => {
            assert_eq!(label, "Alpha");
            assert!(!*selected, "default chip is unselected");
            assert_eq!(action_id.as_deref(), Some("pick"));
        }
        other => panic!("expected chip button, got {other:?}"),
    }
}

/// REQ-479 pin: `Avatar("KS")` lowers to an accessible avatar whose visible
/// leaf is the centered initials.
#[test]
fn avatar_lowers_to_accessible_circle_with_initials() {
    let source = r#"
app AvatarPins {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  view {
    Avatar("KS")
  }
}
"#;
    let runtime = compile("avatar_pin.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");

    fn walk<'a>(node: &'a crate::view::ViewNode, out: &mut Vec<&'a crate::view::ViewNode>) {
        out.push(node);
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut nodes = Vec::new();
    walk(&tree.root, &mut nodes);

    let avatar = nodes
        .iter()
        .find(|node| node.accessibility.as_ref().and_then(|a| a.name.as_deref()) == Some("Avatar"))
        .expect("accessible Avatar group exists");
    let texts: Vec<&str> = nodes
        .iter()
        .filter_map(|node| match &node.kind {
            ViewKind::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"KS"), "initials render as centered text");
    assert_eq!(avatar.children.len(), 1, "centered single leaf");
}

/// REQ-479 pin: `Avatar("KS", image: ..., size: ...)` renders an image leaf
/// with the declared source and square dimensions.
#[test]
fn avatar_with_image_lowers_to_image_leaf() {
    let source = r#"
app AvatarImagePin {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  view {
    Avatar("KS", image: "data:image/png;base64,AAAA", size: 40)
  }
}
"#;
    let runtime = compile("avatar_image_pin.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");

    fn walk<'a>(node: &'a crate::view::ViewNode, out: &mut Vec<&'a crate::view::ViewNode>) {
        out.push(node);
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut nodes = Vec::new();
    walk(&tree.root, &mut nodes);

    let image = nodes
        .iter()
        .find_map(|node| match &node.kind {
            ViewKind::Image {
                source,
                width,
                height,
                ..
            } => Some((source, width, height)),
            _ => None,
        })
        .expect("avatar renders an image leaf");
    assert_eq!(image.0, "data:image/png;base64,AAAA");
    assert_eq!(*image.1, 40);
    assert_eq!(*image.2, 40);
}

/// REQ-480 pin: the already-exposed `Breadcrumb` DSL keeps working: earlier
/// items are navigable buttons carrying the shared action and their target.
#[test]
fn breadcrumb_dsl_exposure_pin() {
    let source = r#"
app BreadcrumbPin {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  action navigate {}
  view {
    Breadcrumb(action: navigate) {
      Item("Home", target: "home")
      Item("Settings", target: "settings")
      Item("Profile")
    }
  }
}
"#;
    let runtime = compile("breadcrumb_pin.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");

    fn walk<'a>(node: &'a crate::view::ViewNode, out: &mut Vec<&'a crate::view::ViewNode>) {
        out.push(node);
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut nodes = Vec::new();
    walk(&tree.root, &mut nodes);

    let values: Vec<&str> = nodes
        .iter()
        .filter_map(|node| match &node.kind {
            ViewKind::Button {
                action_id,
                action_value,
                ..
            } if action_id.as_deref() == Some("navigate") => action_value.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(values, vec!["home", "settings"]);
}
