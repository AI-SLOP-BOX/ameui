use super::*;

fn find_node<'a>(
    node: &'a crate::view::ViewNode,
    predicate: &impl Fn(&crate::view::ViewNode) -> bool,
) -> Option<&'a crate::view::ViewNode> {
    if predicate(node) {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_node(child, predicate))
}

#[test]
fn surface_on_tap_and_per_corner_radius_and_textfield_borderless_and_image_fill_compile() {
    let source = r##"
app RemainingFeaturesProbe {
  window { title: "Remaining" size: 400, 300 min_size: 300, 200 }
  bind email: String = "";
  action tapped;
  action changed;
  view {
    VStack(spacing: 8) {
      Surface(radius_top_left: 16, radius_bottom_right: 8, border: false, on_tap: tapped) {
        Text("Tap me")
      }
      TextField(email, "Search", action: changed, border: false, autofocus: true)
      Image("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAFgwJ/lpQ5SAAAAABJRU5ErkJggg==", fit: cover, radius: 12)
    }
  }
}
"##;
    let runtime = compile("remaining_features.ame", source).expect("features compile");
    let tree = runtime.view_tree().expect("view tree builds");
    let hit = find_node(&tree.root, &|node| {
        matches!(
            node.kind,
            crate::view::ViewKind::AccessibleHitArea {
                action_id: Some(ref action),
                ..
            } if action == "tapped"
        )
    })
    .expect("Surface on_tap wraps the card in a tap target");
    assert!(matches!(
        find_node(hit, &|node| matches!(
            node.kind,
            crate::view::ViewKind::CardStyled {
                corner_radii: Some([16.0, 0.0, 8.0, 0.0]),
                border: Some(false),
                ..
            }
        )),
        Some(_)
    ));
    assert!(find_node(&tree.root, &|node| matches!(
        node.kind,
        crate::view::ViewKind::TextField {
            borderless: true,
            autofocus: true,
            ..
        }
    ))
    .is_some());
    assert!(find_node(&tree.root, &|node| matches!(
        node.kind,
        crate::view::ViewKind::Image {
            width: 0,
            height: 0,
            fit: crate::view::ImageFit::Cover,
            corner_radius: Some(12.0),
            ..
        }
    ))
    .is_some());
}

#[test]
fn deck_switcher_parses_config_and_actions() {
    let source = r#"
app DeckSwitcherProbe {
  window { title: "Deck" size: 400, 700 min_size: 320, 480 }
  action close_tab;
  action page_changed;
  view {
    DeckSwitcher(card_width: 280, card_height: 360, spacing: 32, header: true, dismiss_action: close_tab, change_action: page_changed) {
      Card { Text("Home") }
      Card { Text("Docs") }
    }
  }
}
"#;
    let runtime = compile("deck_switcher.ame", source).expect("DeckSwitcher compiles");
    let tree = runtime.view_tree().expect("view tree builds");
    let deck = find_node(&tree.root, &|node| {
        matches!(node.kind, crate::view::ViewKind::DeckSwitcher { .. })
    })
    .expect("DeckSwitcher lowers");
    assert!(matches!(
        &deck.kind,
        crate::view::ViewKind::DeckSwitcher {
            config,
            header: true,
            dismiss_action: Some(close),
            change_action: Some(change),
        } if config.card_width == 280.0
            && config.card_height == 360.0
            && config.stack_offset == 32.0
            && close == "close_tab"
            && change == "page_changed"
    ));
    assert_eq!(deck.children.len(), 2);
}
