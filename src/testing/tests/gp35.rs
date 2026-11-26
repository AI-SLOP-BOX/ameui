#![allow(unused_imports)]
use super::*;

fn harness() -> UiTestHarness<crate::lang::AmeRuntime> {
    let runtime = crate::lang::compile_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/canvas_modifiers_repro.ame"
    ))
    .expect("canvas modifier example compiles");
    UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 360,
        },
    )
    .expect("harness builds")
}

fn cursor_names(tree: &crate::view::ViewTree) -> Vec<String> {
    fn walk(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Cursor { name } = &node.kind {
            out.push(name.clone());
        }
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(&tree.root, &mut out);
    out
}

#[test]
fn declarative_canvas_modifiers_lower_to_named_cursor_markers() {
    let harness = harness();
    let names = cursor_names(&harness.tree());
    assert!(
        names.iter().any(|name| name == "orbit"),
        "canvas_cursor must become a named cursor region: {names:?}"
    );
    assert!(
        names
            .iter()
            .any(|name| name == crate::app::CANVAS_POINTER_LOCK_MARKER),
        "pointer_lock must become the reserved marker: {names:?}"
    );
}

#[test]
fn pointer_lock_marker_is_hit_testable_after_paint() {
    let mut harness = harness();
    harness.capture_snapshot().expect("canvas paints");
    let canvas = harness
        .tree()
        .root
        .children
        .iter()
        .find_map(|node| {
            matches!(&node.kind, crate::view::ViewKind::Canvas { .. }).then_some(node.id)
        })
        .or_else(|| {
            fn find(node: &crate::view::ViewNode) -> Option<ViewId> {
                if matches!(&node.kind, crate::view::ViewKind::Canvas { .. }) {
                    return Some(node.id);
                }
                node.children.iter().find_map(find)
            }
            find(&harness.tree().root)
        })
        .expect("canvas node exists");
    let [x, y, width, height] = harness.layout_bounds(canvas).expect("canvas bounds");
    assert!(harness.renderer.pointer_lock_marker_at(
        f64::from(x) + f64::from(width) * 0.5,
        f64::from(y) + f64::from(height) * 0.5
    ));
    assert!(!harness.renderer.pointer_lock_marker_at(-10.0, -10.0));
}
