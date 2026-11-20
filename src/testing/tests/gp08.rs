#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn notification_chips_toggle_via_keyboard_arrows_and_enter() {
    let source = r#"
app ToastHarness {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state count: Int = 0;
  action increment { count = count + 1; }
  view {
Button("Bump", action: increment).toast(on_success: "Bumped")
  }
}
"#;
    let runtime = crate::lang::compile("toast_keyboard.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    // Push a failure toast so the inbox is non-empty, then open the panel.
    let _ = harness.click_at(60.0, 60.0);
    let pill_x = 400.0 - 12.0 - 48.0;
    let pill_y = 12.0 + 10.0;
    let _ = harness.click_at(pill_x, pill_y);
    assert!(harness.notification_center_open());
    assert_eq!(harness.notification_tone_filter_mask(), 0b1111);
    assert_eq!(harness.notification_chip_focus(), None);
    // Focus order follows paint order: Clear all, Read all, All, Info, ...
    // Press Right to walk past the header into the chips row.
    for _ in 0..3 {
        assert!(
            harness
                .press_key("Named(ArrowRight)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
    }
    assert_eq!(
        harness.notification_panel_focus_item(),
        Some(crate::widgets::toast_overlay::NotificationFocusItem::Chip(
            0
        )),
        "focus lands on the All chip after navigating the header"
    );
    assert!(
        harness
            .press_key("Named(Enter)", crate::event::KeyModifiers::default())
            .unwrap_or(false)
    );
    assert_eq!(harness.notification_tone_filter_mask(), 0b1111);
    // Cycle to the Info chip (index 1) and toggle it off.
    assert!(
        harness
            .press_key("Named(ArrowRight)", crate::event::KeyModifiers::default())
            .unwrap_or(false)
    );
    assert_eq!(harness.notification_chip_focus(), Some(1));
    assert!(
        harness
            .press_key("Named(Enter)", crate::event::KeyModifiers::default())
            .unwrap_or(false)
    );
    assert_eq!(harness.notification_tone_filter_mask(), 0b1110);
    // Enter toggles the same chip back on.
    assert!(
        harness
            .press_key("Named(Enter)", crate::event::KeyModifiers::default())
            .unwrap_or(false)
    );
    assert_eq!(harness.notification_tone_filter_mask(), 0b1111);
    // Escape closes the panel and clears chip focus.
    assert!(
        harness
            .press_key("Named(Escape)", crate::event::KeyModifiers::default())
            .unwrap_or(false)
    );
    assert!(!harness.notification_center_open());
    assert!(harness.notification_chip_focus().is_none());
}
