#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn painted_nodes_reports_labels_and_rects_for_settled_builds() {
    let viewport = crate::app::Viewport {
        width: 800,
        height: 600,
    };
    let app = ViewPreviewApp {
        make_view: || crate::view::View::Text("HEADLESS_PROBE_TARGET".to_owned()),
    };
    let mut harness = UiTestHarness::new(app, viewport).expect("harness must build");
    let nodes = harness.painted_nodes().expect("painted nodes must report");
    assert!(
        nodes
            .iter()
            .any(|node| node.label.contains("HEADLESS_PROBE_TARGET"))
    );
    assert!(nodes.iter().all(|node| node.bounds[2] > 0.0));
    assert!(nodes.iter().all(|node| node.bounds[3] > 0.0));
}
