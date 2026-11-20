#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn harness_ime_round_trip_in_rtl_text_preserves_binding() {
    let source = r#"
app ImeRtlApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  bind arabic: String = "";
  view {
Padding(12) { TextField(arabic, "arabic") }
  }
}
"#;
    let runtime = crate::lang::compile("ime_rtl_app.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    let nodes = harness.painted_nodes().expect("painted");
    let field = nodes
        .iter()
        .find(|node| node.label.contains("arabic"))
        .expect("text field paints its placeholder label");
    let [x, y, w, h] = field.bounds;
    let _ = harness.click_at(
        f64::from(x) + f64::from(w) / 2.0,
        f64::from(y) + f64::from(h) / 2.0,
    );
    let preedit = "مرحبا".to_owned();
    let preedit_range = (0, preedit.len());
    assert!(
        harness
            .ime_preedit(preedit, Some(preedit_range))
            .unwrap_or(false),
        "preedit is accepted on an empty RTL field"
    );
    assert_eq!(harness.state_json("arabic"), Some(serde_json::json!("")));
    assert!(harness.ime_commit("مرحبا").unwrap_or(false));
    assert_eq!(
        harness.state_json("arabic"),
        Some(serde_json::json!("مرحبا")),
        "binding must carry the committed Arabic text"
    );
}
