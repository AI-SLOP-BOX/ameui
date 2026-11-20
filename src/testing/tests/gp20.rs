#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn accessibility_action_rejects_mismatched_node_kinds() {
    use crate::app::Viewport;
    use crate::view::{ButtonView, View};

    struct KindApp;
    impl crate::app::App for KindApp {
        fn view(&mut self) -> View {
            View::Button(ButtonView::new("Press me"))
        }
    }

    let mut harness = UiTestHarness::new(
        KindApp,
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness must build");
    let button = harness.find_button("Press me").expect("button must exist");
    let invoked = harness
        .invoke_accessibility_action(button, AccessibilityAction::SetValue("nope".to_owned()))
        .expect("invoke must not fail");
    assert!(!invoked);
}
