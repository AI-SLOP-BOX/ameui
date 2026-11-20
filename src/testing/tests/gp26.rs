#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn harness_ime_round_trip_in_mixed_latin_and_rtl_text_preserves_binding() {
    let source = r#"
app ImeMixedApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  bind display: String = "";
  view {
Padding(12) { TextField(display, "display") }
  }
}
"#;
    let runtime = crate::lang::compile("ime_mixed_app.ame", source).expect("compiles");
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
        .find(|node| node.label.contains("display"))
        .expect("text field paints its placeholder label");
    let [x, y, w, h] = field.bounds;
    let _ = harness.click_at(
        f64::from(x) + f64::from(w) / 2.0,
        f64::from(y) + f64::from(h) / 2.0,
    );
    let preedit = "Name: مريم".to_owned();
    assert!(
        harness
            .ime_preedit(preedit, Some((0, "Name: مريم".len())))
            .unwrap_or(false),
        "preedit accepted for mixed-language string"
    );
    assert_eq!(harness.state_json("display"), Some(serde_json::json!("")));
    assert!(harness.ime_commit("Name: مريم").unwrap_or(false));
    assert_eq!(
        harness.state_json("display"),
        Some(serde_json::json!("Name: مريم")),
        "binding preserves the mixed-language committed string verbatim"
    );
}
