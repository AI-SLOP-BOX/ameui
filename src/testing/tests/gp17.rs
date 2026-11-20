#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn named_custom_cursor_inner_region_wins_over_outer() {
    let source = r#"
app CursorApp {
  window { title: "Cursor" size: 320, 240 min_size: 240, 160 }
  view {
VStack(spacing: 8) {
  Padding(16) {
    Text("outer").cursor("outer")
    Padding(16) {
      Text("inner").cursor("inner")
    }
  }
}
  }
}
"#;
    let runtime = crate::lang::compile("cursor_inner_outer.ame", source).expect("compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 320,
            height: 240,
        },
    )
    .expect("harness builds");
    let nodes = harness.painted_nodes().expect("nodes must paint");
    let outer_text = nodes
        .iter()
        .find(|node| node.label == "outer")
        .expect("outer text must be present");
    let inner_text = nodes
        .iter()
        .find(|node| node.label == "inner")
        .expect("inner text must be present");
    let outer_bounds = outer_text.bounds;
    let inner_bounds = inner_text.bounds;
    let center = |b: [f32; 4]| {
        (
            f64::from(b[0]) + f64::from(b[2]) * 0.5,
            f64::from(b[1]) + f64::from(b[3]) * 0.5,
        )
    };
    let (ox, oy) = center(outer_bounds);
    let (ix, iy) = center(inner_bounds);
    assert_eq!(harness.cursor_icon_at(ix, iy), "custom:inner");
    assert_eq!(harness.cursor_icon_at(ox, oy), "custom:outer")
}
