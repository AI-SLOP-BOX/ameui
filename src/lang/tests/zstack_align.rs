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

/// `Text("...", size: N)` lowers to `TextSized`, not `Text`; both are text runs.
fn find_runs<'a>(
    node: &'a crate::view::ViewNode,
    needle: &str,
) -> Option<&'a crate::view::ViewNode> {
    let is_run = matches!(&node.kind, crate::view::ViewKind::Text(text) if text == needle)
        || matches!(&node.kind, crate::view::ViewKind::TextSized { text, .. } if text == needle);
    if is_run {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_runs(child, needle))
}

fn find_parent(
    node: &crate::view::ViewNode,
    id: crate::view::ViewId,
) -> Option<&crate::view::ViewNode> {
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
    let [_tx, _, tw, _] = harness
        .layout_bounds(start_box.id)
        .expect("start box has bounds");
    assert!(
        tw < bw,
        "the first ZStack child must size the stack, not fill it: start {tw} vs centre {bw}"
    );
}

/// REQ-712 residual: `align_items: baseline` is handed to taffy, but a mixed
/// Japanese + Latin row had no pin at all. This keeps the row contract: both
/// runs stay side by side, their boxes overlap vertically, and the size
/// difference is really applied — i.e. baseline alignment does not turn into a
/// stack or silently drop the CJK run.
#[test]
fn baseline_alignment_keeps_a_mixed_japanese_latin_row() {
    const BASELINE_SOURCE: &str = r#"
app BaselineMix {
  window { title: "Baseline mix" size: 480, 160 min_size: 320, 120 }
  view {
    HStack(spacing: 12, align_items: baseline) {
      Text("日本語", size: 28)
      Text("Latin", size: 17)
    }
  }
}
"#;
    let runtime = compile("baseline_mix.ame", BASELINE_SOURCE).expect("compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 480,
            height: 160,
        },
    )
    .expect("harness builds");
    harness.painted_nodes().expect("first frame paints");

    let japanese = find_runs(&harness.tree().root, "日本語").expect("Japanese text lowers");
    let latin = find_runs(&harness.tree().root, "Latin").expect("Latin text lowers");
    let [jx, jy, jw, jh] = harness
        .layout_bounds(japanese.id)
        .expect("Japanese text has bounds");
    let [lx, ly, lw, lh] = harness
        .layout_bounds(latin.id)
        .expect("Latin text has bounds");
    assert!(jw > 0.0 && jh > 0.0 && lw > 0.0 && lh > 0.0);
    assert!(
        jh > lh,
        "the 28px CJK run must be taller than the 17px Latin run: {jh} vs {lh}"
    );
    assert!(
        jx + jw <= lx,
        "baseline alignment must keep one row, not stack the runs: Japanese {}..{} Latin {}",
        jx,
        jx + jw,
        lx
    );
    assert!(
        (jy - ly).abs() < jh + lh,
        "the two runs must overlap vertically on a shared baseline: {jy}/{jh} vs {ly}/{lh}"
    );
    let report = harness.measurement_report().expect("measurement report");
    let baselines: Vec<f32> = report
        .nodes
        .iter()
        .filter_map(|node| node.text_baseline)
        .collect();
    assert_eq!(baselines.len(), 2, "both text runs must expose a baseline");
    assert!(
        (baselines[0] - baselines[1]).abs() <= 0.01,
        "mixed CJK/Latin runs must share one automatic glyph baseline: {baselines:?}"
    );
}
