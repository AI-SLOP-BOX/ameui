use super::*;
use crate::view::{ButtonView, View};

struct ReclickApp {
    step: u32,
    second_clicks: u32,
}

impl App for ReclickApp {
    fn view(&mut self) -> View {
        let mut items = vec![View::Button(ButtonView::new("First").action_id("first"))];
        if self.step >= 1 {
            items.push(View::Text(format!("Step {}", self.step)));
        }
        items.push(View::Button(ButtonView::new("Second").action_id("second")));
        View::VStack(items)
    }

    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
            match action_id.as_str() {
                "first" => self.step += 1,
                "second" => self.second_clicks += 1,
                _ => {}
            }
        }
    }
}

struct LongScrollApp {
    hits: u32,
}

impl App for LongScrollApp {
    fn view(&mut self) -> View {
        let mut rows = Vec::new();
        for i in 0..25 {
            rows.push(View::Text(format!("Row {i}")));
        }
        rows.push(View::Button(
            ButtonView::new("Bottom Action").action_id("bottom_btn"),
        ));
        View::ScrollView {
            height: 220,
            follow_bottom: false,
            scroll_to: None,
            children: vec![View::VStack(rows)],
        }
    }

    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event
            && action_id == "bottom_btn"
        {
            self.hits += 1;
        }
    }
}

#[test]
fn second_click_after_repainting_press_hits_moved_sibling() {
    let mut harness = UiTestHarness::new(
        ReclickApp {
            step: 0,
            second_clicks: 0,
        },
        Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness");
    let first = harness.find_button_by_action("first").expect("first");
    assert!(harness.click_button(first).expect("click first"));
    let second = harness.find_button_by_action("second").expect("second");
    assert!(harness.click_button(second).expect("click second"));
    assert_eq!(harness.app().second_clicks, 1);
}

#[test]
fn reveal_action_scrolls_offscreen_button_into_view_and_clicks_it() {
    let mut harness = UiTestHarness::new(
        LongScrollApp { hits: 0 },
        Viewport {
            width: 400,
            height: 220,
        },
    )
    .expect("harness");
    assert!(harness.reveal_action("bottom_btn").expect("reveal"));
    let id = harness
        .find_button_by_action("bottom_btn")
        .expect("bottom_btn");
    assert!(harness.click_button(id).expect("click bottom_btn"));
    assert_eq!(harness.app().hits, 1);
}
