#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn debounced_search_flushes_after_quiet_window_elapsed() {
    use crate::app::Viewport;
    use crate::view::{TextFieldView, View};

    struct SearchApp(Rc<RefCell<Vec<String>>>);
    impl crate::app::App for SearchApp {
        fn view(&mut self) -> View {
            View::VStack(vec![View::TextField(
                TextFieldView::new("", "Search")
                    .change_action_id("query_changed")
                    .with_debounce_ms(200),
            )])
        }
        fn on_event(&mut self, event: &crate::event::AmeEvent) {
            if let crate::event::AmeEvent::ActionInvoked {
                action_id, value, ..
            } = event
                && action_id == "query_changed"
                && let Some(crate::event::ActionValue::Text(text)) = value
            {
                self.0.borrow_mut().push(text.clone());
            }
        }
    }

    let hits = Rc::new(RefCell::new(Vec::<String>::new()));
    let mut harness = UiTestHarness::new(
        SearchApp(Rc::clone(&hits)),
        Viewport {
            width: 400,
            height: 160,
        },
    )
    .expect("harness builds");
    // Type `ab` in quick succession — both insert_text events coalesce.
    harness
        .type_text_in_field("Search", "ab")
        .expect("focus + type");
    let hits_now = hits.borrow();
    assert_eq!(hits_now.len(), 0, "debounce must not have fired yet");
    drop(hits_now);
    let mut fired = 0;
    // Let the debounce window elapse and flush once.
    for _ in 0..3 {
        fired += harness.flush_earliest_text_change_debounce();
    }
    assert_eq!(fired, 1, "exactly one dispatch fires for the quiet window");
    let hits_now = hits.borrow();
    assert_eq!(hits_now.len(), 1, "exactly one action invoked after quiet");
    assert_eq!(hits_now[0], "ab");
}
