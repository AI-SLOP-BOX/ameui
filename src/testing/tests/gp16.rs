#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn named_custom_cursor_under_region_is_reported_by_harness() {
    let source = r#"
app CursorApp {
  window { title: "Cursor" size: 320, 240 min_size: 240, 160 }
  bind query: String = "";
  action noop {}
  view {
VStack(spacing: 8) { Padding(16) { TextField(query, "Search", action: noop).cursor("pencil") } }
  }
}
"#;
    let runtime = crate::lang::compile("cursor_probe.ame", source).expect("compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 320,
            height: 240,
        },
    )
    .expect("harness builds");
    let field = harness.find_text_field("Search").expect("field must exist");
    let bounds = harness
        .text_field_bounds(field)
        .expect("field bounds must exist");
    let [x, y, w, h] = bounds;
    let inside = harness.cursor_icon_at(x + w / 2.0, y + h / 2.0);
    assert_eq!(inside, "custom:pencil");
    let outside = harness.cursor_icon_at(0.0, 0.0);
    assert_ne!(outside, "custom:pencil");
}
