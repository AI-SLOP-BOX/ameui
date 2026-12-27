use crate::app::Viewport;
use crate::testing::UiTestHarness;
use crate::view::{StackAxis, ViewKind, ViewTree};

fn stack_axis(tree: &ViewTree) -> StackAxis {
    fn find(node: &crate::view::ViewNode) -> Option<StackAxis> {
        if let ViewKind::Stack { axis, .. } = node.kind {
            return Some(axis);
        }
        node.children.iter().find_map(find)
    }
    find(&tree.root).expect("expected a stack in the active If branch")
}

#[test]
fn viewport_expressions_follow_headless_resize_in_logical_pixels() {
    let source = r#"
app ViewportProbe {
    window { title: "Viewport" size: 640, 480 min_size: 280, 200 }
    view {
        If(ViewportWidth < 480 || 300 > ViewportHeight) {
            VStack(spacing: 0) { Text("compact") }
        } else {
            HStack(spacing: 0) { Text("wide") }
        }
    }
}
"#;
    let app = crate::lang::compile("viewport.ame", source).unwrap();
    assert_eq!(stack_axis(&app.view_tree().unwrap()), StackAxis::Horizontal);
    let mut ui = UiTestHarness::new_with_scale_factor(
        app,
        Viewport {
            width: 390,
            height: 550,
        },
        2.0,
    )
    .unwrap();
    assert_eq!(stack_axis(ui.tree()), StackAxis::Vertical);
    ui.resize(Viewport {
        width: 480,
        height: 550,
    })
    .unwrap();
    assert_eq!(stack_axis(ui.tree()), StackAxis::Horizontal);
    ui.resize(Viewport {
        width: 700,
        height: 299,
    })
    .unwrap();
    assert_eq!(stack_axis(ui.tree()), StackAxis::Vertical);
}
