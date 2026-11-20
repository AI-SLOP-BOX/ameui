#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn accessibility_action_click_activates_the_button_like_the_native_runtime() {
    use crate::app::Viewport;
    use crate::view::{ButtonView, View};

    struct ClickApp(Rc<RefCell<Vec<String>>>);
    impl crate::app::App for ClickApp {
        fn view(&mut self) -> View {
            View::Button(ButtonView::new("Press me").action_id("press"))
        }

        fn on_event(&mut self, event: &crate::event::AmeEvent) {
            if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
                self.0.borrow_mut().push(action_id.clone());
            }
        }
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let mut harness = UiTestHarness::new(
        ClickApp(Rc::clone(&events)),
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness must build");
    let button = harness.find_button("Press me").expect("button must exist");
    let invoked = harness
        .invoke_accessibility_action(button, AccessibilityAction::Click)
        .expect("invoke must not fail");
    assert!(invoked);
    assert_eq!(events.borrow().as_slice(), ["press"]);
}
