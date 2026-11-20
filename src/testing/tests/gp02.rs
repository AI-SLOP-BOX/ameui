#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn harness_invokes_hit_area_action_like_a_button() {
    let source = r#"
app HitAreaApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state saved: Bool = false;
  action save { saved = true; }
  view {
VStack(spacing: 8) {
  HitArea("Save project", action: save) {
    Caption("Click to save")
  }
}
  }
}
"#;
    let runtime = crate::lang::compile("hit_area_app.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    let nodes = harness.painted_nodes().expect("painted");
    let caption = nodes
        .iter()
        .find(|node| node.label.contains("Click to save"))
        .expect("caption painted");
    let [x, y, w, h] = caption.bounds;
    let clicked = harness
        .click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0)
        .unwrap_or(false);
    assert!(clicked, "hit area registers a click at its center");
    assert_eq!(harness.state_json("saved"), Some(serde_json::json!(true)));
}
