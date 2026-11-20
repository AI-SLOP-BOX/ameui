#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn cancel_pill_activates_via_keyboard_focus_and_enter() {
    let source = r#"
app CancelKeyboard {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  bind counter: Int = 9223372036854775807;
  action boom { counter = counter + 1; }
  action abort { counter = -1; }
  action refresh { counter = 0; }
  view {
Button("Save", action: boom, tone: primary).toast(on_failure: "Save failed", priority: high, retry: refresh, cancel: abort)
  }
}
"#;
    let runtime = crate::lang::compile("cancel_keyboard.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    let _ = harness.click_at(60.0, 60.0);
    let pill_x = 400.0 - 12.0 - 48.0;
    let pill_y = 12.0 + 10.0;
    let _ = harness.click_at(pill_x, pill_y);
    assert!(harness.notification_center_open());
    // Walk until focus lands on the Cancel pill.
    let mut cancel_found = false;
    for _ in 0..16 {
        assert!(
            harness
                .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        if harness.notification_panel_focus_item()
            == Some(crate::widgets::toast_overlay::NotificationFocusItem::Cancel(0))
        {
            cancel_found = true;
            break;
        }
    }
    assert!(cancel_found, "keyboard navigation reaches the Cancel pill");
    assert!(
        harness
            .press_key("Named(Enter)", crate::event::KeyModifiers::default())
            .unwrap_or(false)
    );
    assert_eq!(
        harness.state_json("counter"),
        Some(serde_json::json!(-1)),
        "the Cancel pill re-dispatches the abort action"
    );
}
