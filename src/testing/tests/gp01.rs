#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn search_box_arrows_drive_list_selection_with_search_focus_kept() {
    struct SearchApp;
    impl crate::app::App for SearchApp {
        fn view(&mut self) -> View {
            View::VStack(vec![
                View::TextField(crate::view::TextFieldView::new("", "Search")),
                View::selection_item(
                    View::Text("Alpha".to_owned()),
                    "jobs",
                    "a",
                    "jobs.select",
                    false,
                ),
                View::selection_item(
                    View::Text("Beta".to_owned()),
                    "jobs",
                    "b",
                    "jobs.select",
                    false,
                ),
            ])
        }
    }
    let mut harness = UiTestHarness::new(
        SearchApp,
        crate::app::Viewport {
            width: 360,
            height: 240,
        },
    )
    .unwrap();
    let field = harness
        .find_text_field("Search")
        .expect("search field exists");
    // `text_field_bounds` are physical bounds; click the center to focus.
    let [x, y, w, h] = harness
        .renderer
        .text_field_bounds(field)
        .expect("field bounds exist");
    let center = (
        f64::from(x) + f64::from(w) / 2.0,
        f64::from(y) + f64::from(h) / 2.0,
    );
    assert!(
        harness.focus_at(center.0, center.1),
        "search field takes focus"
    );
    assert_eq!(harness.renderer.focused_text_field_id(), Some(field));

    // ArrowDown from the focused search box moves selection onto the first row.
    assert!(
        harness
            .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
            .unwrap()
    );
    let row_a = harness
        .renderer
        .focused_button_id()
        .expect("selection focus moved onto Alpha");
    assert_eq!(harness.renderer.focused_text_field_id(), Some(field));

    // ArrowDown again moves onto Beta.
    assert!(
        harness
            .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
            .unwrap()
    );
    let row_b = harness
        .renderer
        .focused_button_id()
        .expect("selection focus moved onto Beta");
    assert_ne!(row_a, row_b);
    assert_eq!(harness.renderer.focused_text_field_id(), Some(field));

    // ArrowUp wraps back to Alpha.
    assert!(
        harness
            .press_key("Named(ArrowUp)", crate::event::KeyModifiers::default())
            .unwrap()
    );
    assert_eq!(harness.renderer.focused_button_id(), Some(row_a));
    assert_eq!(harness.renderer.focused_text_field_id(), Some(field));
}
