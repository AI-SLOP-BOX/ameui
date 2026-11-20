#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn harness_exit_retention_retains_vanishing_branch_ghost() {
    let source = r#"
app ExitRetentionApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state show: Bool = true;
  action toggle { show = !show; }
  accessibility { exit_retention: true }
  view {
If(show) { Button("Ghost", action: toggle) }
  }
}
"#;
    let runtime = crate::lang::compile("exit_retention.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness builds");
    assert_eq!(harness.presence_record_count(), 0);
    // Find the ghost button and click it: the If branch vanishes and the
    // renderer must retain it as an exit-presence ghost.
    let nodes = harness.painted_nodes().expect("painted");
    let ghost = nodes
        .iter()
        .find(|node| node.label.contains("Ghost"))
        .expect("ghost button paints");
    let [x, y, w, h] = ghost.bounds;
    let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
    assert_eq!(
        harness.presence_record_count(),
        1,
        "the vanishing If branch is retained as a ghost"
    );
}
