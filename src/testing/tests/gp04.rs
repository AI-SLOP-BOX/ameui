#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn harness_open_editor_button_flips_conditional_branch() {
    let source = include_str!("../../../examples/click_latency_repro.ame");
    let runtime = crate::lang::compile("click_latency_repro.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 960,
            height: 640,
        },
    )
    .expect("harness builds");
    // Initial page renders the Home branch with the Open Editor button.
    let home_nodes = harness.painted_nodes().expect("painted");
    let open_editor = home_nodes
        .iter()
        .find(|node| node.label == "Open Editor")
        .expect("open editor button painted");
    let [x, y, w, h] = open_editor.bounds;
    let clicked = harness
        .click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0)
        .unwrap_or(false);
    assert!(clicked, "click reaches the Open Editor button");
    assert_eq!(
        harness.state_json("editor_page"),
        Some(serde_json::json!(true)),
        "action flips the editor_page binding",
    );
    // The rebuilt tree renders the Editor branch instead of Home.
    let editor_nodes = harness.painted_nodes().expect("painted");
    assert!(
        editor_nodes.iter().any(|node| node.label == "Back Home"),
        "Editor branch mounts after the click",
    );
    assert!(
        !editor_nodes.iter().any(|node| node.label == "Open Editor"),
        "Home branch is no longer painted",
    );
}
