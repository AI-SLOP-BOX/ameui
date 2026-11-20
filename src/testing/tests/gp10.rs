#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn retry_pill_activates_via_keyboard_focus_and_enter() {
    let source = r#"
app RetryKeyboard {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  bind counter: Int = 9223372036854775807;
  action boom { counter = counter + 1; }
  action refresh { counter = 0; }
  view {
Button("Save", action: boom, tone: primary).toast(on_failure: "Save failed", priority: high, retry: refresh)
  }
}
"#;
    let runtime = crate::lang::compile("retry_keyboard.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    // Fire the failing action — the .toast(retry: refresh) proposal must
    // become an Error toast with a Retry pill in the inbox.
    let _ = harness.click_at(60.0, 60.0);
    let pill_x = 400.0 - 12.0 - 48.0;
    let pill_y = 12.0 + 10.0;
    let _ = harness.click_at(pill_x, pill_y);
    assert!(harness.notification_center_open());
    assert_eq!(harness.notification_panel_focus_item(), None);
    // Walk the panel focus order with Down and find the Retry pill.
    let mut retry_found = false;
    for _ in 0..16 {
        assert!(
            harness
                .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        if harness.notification_panel_focus_item()
            == Some(crate::widgets::toast_overlay::NotificationFocusItem::Retry(
                0,
            ))
        {
            retry_found = true;
            break;
        }
    }
    assert!(retry_found, "keyboard navigation reaches the Retry pill");
    // Pressing Enter re-dispatches the named retry action (refresh).
    assert!(
        harness
            .press_key("Named(Enter)", crate::event::KeyModifiers::default())
            .unwrap_or(false)
    );
    assert_eq!(
        harness.state_json("counter"),
        Some(serde_json::json!(0)),
        "the Retry pill re-invokes the named action"
    );
}
