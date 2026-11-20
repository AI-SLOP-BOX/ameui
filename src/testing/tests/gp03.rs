#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn harness_press_key_toggles_ame_shortcut_declared_in_source() {
    let source = r#"
app ShortcutToggleApp {
  window { title: "ShortcutToggleApp" size: 400, 300 min_size: 320, 200 }
  state show_palette: Bool = true;
  action toggle_palette { show_palette = !show_palette; }
  shortcut Primary "Y" action toggle_palette;
  view {
Padding(20) { VStack(spacing: 8) { Text("palette") } }
  }
}
"#;
    let runtime = crate::lang::compile("shortcut_toggle.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    let mut modifiers = crate::event::KeyModifiers::default();
    #[cfg(target_os = "macos")]
    {
        modifiers.super_key = true;
    }
    #[cfg(not(target_os = "macos"))]
    {
        modifiers.control = true;
    }
    let handled = harness.press_key("y", modifiers);
    assert!(handled.unwrap_or(false));
    assert_eq!(
        harness.state_json("show_palette"),
        Some(serde_json::json!(false))
    );
    let mut modifiers = crate::event::KeyModifiers::default();
    #[cfg(target_os = "macos")]
    {
        modifiers.super_key = true;
    }
    #[cfg(not(target_os = "macos"))]
    {
        modifiers.control = true;
    }
    let handled = harness.press_key("y", modifiers);
    assert!(handled.unwrap_or(false));
    assert_eq!(
        harness.state_json("show_palette"),
        Some(serde_json::json!(true))
    );
}
