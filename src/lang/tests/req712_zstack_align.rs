use super::*;
use crate::app::Viewport;
use crate::testing::UiTestHarness;

const SOURCE: &str = r#"
app ZStackAlign {
  window { title: "ZStack align" size: 400, 200 min_size: 320, 160 }
  view {
    ZStack {
      Text("top-left").align(start)
      Text("centred").align(center)
    }
  }
}
"#;

fn find_text<'a>(
    node: &'a crate::view::ViewNode,
    needle: &str,
) -> Option<&'a crate::view::ViewNode> {
    if matches!(&node.kind, crate::view::ViewKind::Text(text) if text == needle) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_text(child, needle))
}

fn find_parent<'a>(
    node: &'a crate::view::ViewNode,
    id: crate::view::ViewId,
) -> Option<&'a crate::view::ViewNode> {
    if node.children.iter().any(|child| child.id == id) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_parent(child, id))
}

/// REQ-712: `ZStack` absolute-fills its children, so a ZStack-level alignment
/// parameter would be meaningless — the child's own `.align(...)` has to move
/// it. `.align(center)` therefore also centres the content inside the aligned
/// box, which is a no-op when the box hugs its content.
#[test]
fn zstack_child_alignment_centres_the_content() {
    let runtime = compile("zstack_align.ame", SOURCE).expect("compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness builds");
    harness.painted_nodes().expect("first frame paints");

    let centred = find_text(&harness.tree().root, "centred").expect("centred text lowers");
    let [x, y, w, h] = harness
        .layout_bounds(centred.id)
        .expect("centred text has bounds");
    // The pin is "the text is centred inside the box `.align(center)` produced",
    // not "the text is centred in the viewport": the aligned wrapper is what the
    // modifier owns, and a future inset around the ZStack must not break this.
    let box_node = find_parent(&harness.tree().root, centred.id).expect("centred text has a box");
    let [bx, by, bw, bh] = harness
        .layout_bounds(box_node.id)
        .expect("aligned box has bounds");
    assert!(
        (x + w / 2.0 - (bx + bw / 2.0)).abs() < 1.0,
        "centred text must sit on the box centre: text centre {} vs box centre {}",
        x + w / 2.0,
        bx + bw / 2.0
    );
    assert!(
        (y + h / 2.0 - (by + bh / 2.0)).abs() < 1.0,
        "centred text must sit on the box centre: text centre {} vs box centre {}",
        y + h / 2.0,
        by + bh / 2.0
    );

    let top_left = find_text(&harness.tree().root, "top-left").expect("top-left text lowers");
    let [sx, sy, _, _] = harness
        .layout_bounds(top_left.id)
        .expect("top-left text has bounds");
    assert!(
        sx.abs() < 1.0,
        "start-aligned text must hug the left edge, got x={sx}"
    );
    assert!(
        sy.abs() < 1.0,
        "start-aligned text must hug the top edge, got y={sy}"
    );

    // The first ZStack child sizes the stack and stays in flow; the later ones
    // are absolute-filled. That is why a ZStack-level alignment parameter
    // cannot move them — only the child's own alignment can.
    let start_box =
        find_parent(&harness.tree().root, top_left.id).expect("top-left text has a box");
    let [tx, _, tw, _] = harness
        .layout_bounds(start_box.id)
        .expect("start box has bounds");
    assert!(
        tw < bw,
        "the first ZStack child must size the stack, not fill it: start {tw} vs centre {bw}"
    );
}
