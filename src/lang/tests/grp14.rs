use super::*;

/// REQ-477 pin: `Skeleton(width, height, radius: r)` must compile, lower, and
/// appear in the built view tree as a real `ViewKind::Skeleton` leaf carrying
/// its declared dimensions. This fails if the parser branch is removed
/// (the widget becomes an unresolved component call) or if lowering is stubbed.
#[test]
fn skeleton_widget_lowers_to_a_view_kind_with_dimensions() {
    let source = r#"
app SkeletonApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  view {
    VStack(spacing: 4) {
      Skeleton(240, 16, radius: 4)
    }
  }
}
"#;
    let runtime = compile("skeleton_app.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");

    fn find_skeleton(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(&node.kind, ViewKind::Skeleton { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_skeleton)
    }

    let skeleton = find_skeleton(&tree.root).expect("ViewKind::Skeleton exists");
    match &skeleton.kind {
        ViewKind::Skeleton {
            width,
            height,
            radius,
        } => {
            assert_eq!(*width, 240);
            assert_eq!(*height, 16);
            assert_eq!(*radius, 4);
        }
        other => panic!("expected ViewKind::Skeleton, got {other:?}"),
    }
    assert!(skeleton.children.is_empty(), "skeleton is a single leaf");
}
