#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn accessibility_action_set_value_replaces_a_text_field() {
    use crate::app::Viewport;
    use crate::view::{TextFieldView, View};

    struct TextApp(Rc<RefCell<Vec<String>>>);
    impl crate::app::App for TextApp {
        fn view(&mut self) -> View {
            let events = Rc::clone(&self.0);
            View::TextField(TextFieldView::new("alpha", "hint").on_change(move |text| {
                events.borrow_mut().push(text);
            }))
        }
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let mut harness = UiTestHarness::new(
        TextApp(Rc::clone(&events)),
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness must build");
    fn find_text_field(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::TextField { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_text_field)
    }
    let text = find_text_field(&harness.tree().root).expect("text field must exist");
    let invoked = harness
        .invoke_accessibility_action(text, AccessibilityAction::SetValue("beta".to_owned()))
        .expect("invoke must not fail");
    assert!(invoked);
    assert_eq!(events.borrow().as_slice(), ["beta"]);
}
