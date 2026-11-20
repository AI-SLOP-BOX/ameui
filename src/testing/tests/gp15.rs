#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn debounce_ms_lowering_on_textfield_reaches_the_wire_tree() {
    use crate::app::Viewport;
    use crate::view::{TextFieldView, View};

    struct ProbeApp;
    impl crate::app::App for ProbeApp {
        fn view(&mut self) -> View {
            View::VStack(vec![View::TextField(
                TextFieldView::new("", "Search")
                    .change_action_id("q")
                    .with_debounce_ms(1500),
            )])
        }
    }

    let mut harness = UiTestHarness::new(
        ProbeApp,
        Viewport {
            width: 320,
            height: 120,
        },
    )
    .expect("harness builds");
    let id = harness.find_text_field("Search").expect("field must exist");
    let tree = harness.tree();
    let node = tree.node(id).expect("field node lookup");
    let crate::view::ViewKind::TextField { debounce_ms, .. } = &node.kind else {
        panic!("node must be a text_field");
    };
    assert_eq!(*debounce_ms, Some(1500));
    // harness debug accesses: the invalidation path persists the wire payload
    let json = serde_json::to_value(tree).unwrap();
    assert_eq!(
        json["root"]["children"][0]["kind"]["value"]["debounce_ms"],
        1500
    );
    // Advance and flush to exercise take path once more
    harness.flush_debounced_text_changes();
}
