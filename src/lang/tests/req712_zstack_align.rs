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
    assert!(
        (x + w / 2.0 - 200.0).abs() < 1.0,
        "centred text must sit on the horizontal centre, got x={x} w={w}"
    );
    assert!(
        (y + h / 2.0 - 100.0).abs() < 1.0,
        "centred text must sit on the vertical centre, got y={y} h={h}"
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
}
