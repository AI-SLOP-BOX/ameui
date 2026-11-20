#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn harness_opens_notification_center_via_pill_click() {
    let source = r#"
app ToastHarness {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  state count: Int = 0;
  action increment { count = count + 1; }
  view {
Button("Bump", action: increment).toast(on_success: "Bumped")
  }
}
"#;
    let runtime = crate::lang::compile("toast_harness.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    // Click the bump button to fire the toast.
    let _ = harness.click_at(60.0, 60.0);
    // The harness paints through the drain path; open the inbox via the
    // INBOX pill at the top-right corner of the viewport.
    let pill_x = 400.0 - 12.0 - 48.0;
    let pill_y = 12.0 + 10.0;
    let _ = harness.click_at(pill_x, pill_y);
    assert!(
        harness.notification_center_open(),
        "clicking the INBOX pill opens the panel"
    );
    assert!(harness.notification_history_len() >= 1);
}

use super::*;
