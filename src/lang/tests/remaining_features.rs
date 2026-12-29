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
