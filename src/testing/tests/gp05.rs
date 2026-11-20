#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn harness_per_node_presence_retains_ghost_when_app_gate_off() {
    let source = r#"
app PerNodePresenceApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state show: Bool = true;
  action toggle { show = !show; }
  view {
If(show) { AnimatedVisibility { Button("Ghost", action: toggle) } }
  }
}
"#;
    let runtime = crate::lang::compile("per_node_presence.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness builds");
    assert_eq!(harness.presence_record_count(), 0);
    let nodes = harness.painted_nodes().expect("painted");
    let ghost = nodes
        .iter()
        .find(|node| node.label == "Ghost")
        .expect("animated-visibility button paints");
    let [x, y, w, h] = ghost.bounds;
    let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
    assert_eq!(
        harness.presence_record_count(),
        1,
        "the AnimatedVisibility branch is retained as a ghost"
    );
}
