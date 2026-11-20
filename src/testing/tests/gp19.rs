#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn accessibility_action_click_activates_the_accessible_hit_area() {
    use crate::app::Viewport;
    use crate::testing::AccessibilityAction;
    use crate::view::{AccessibilityRole, View};

    struct HitAreaApp(Rc<RefCell<Vec<String>>>);
    impl crate::app::App for HitAreaApp {
        fn view(&mut self) -> View {
            View::accessible_hit_area(
                View::Text("Open".to_owned()).frame(Some(160), Some(48)),
                AccessibilityRole::Button,
                "Open",
                "open_item",
            )
        }

        fn on_event(&mut self, event: &crate::event::AmeEvent) {
            if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
                self.0.borrow_mut().push(action_id.clone());
            }
        }
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let mut harness = UiTestHarness::new(
        HitAreaApp(Rc::clone(&events)),
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness must build");
    fn find_hit_area(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        match &node.kind {
            crate::view::ViewKind::AccessibleHitArea { .. } => Some(node.id),
            _ => node.children.iter().find_map(find_hit_area),
        }
    }
    let hit_area = find_hit_area(&harness.tree().root).expect("hit area must exist");
    let invoked = harness
        .invoke_accessibility_action(hit_area, AccessibilityAction::Click)
        .expect("invoke must not fail");
    assert!(invoked, "invoke must report success");
    assert_eq!(events.borrow().as_slice(), ["open_item"]);
}
