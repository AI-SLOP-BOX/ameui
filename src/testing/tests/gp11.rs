#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn harness_ime_commit_updates_binding_and_keeps_text() {
    let source = r#"
app ImeCommitApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  bind text: String = "";
  view {
Padding(12) { TextField(text, "placeholder") }
  }
}
"#;
    let runtime = crate::lang::compile("ime_commit_app.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    // The text field binds its value through the implicit binding action;
    // a real host writes the committed text back into the binding after
    // AmeEvent::TextFieldChanged fires.
    let nodes = harness.painted_nodes().expect("painted");
    let field = nodes
        .iter()
        .find(|node| node.label.contains("placeholder"))
        .expect("a text field paints its placeholder label");
    let [x, y, w, h] = field.bounds;
    // Clicking a text field does not activate a control, but the paint
    // path moves keyboard focus to the field bounds.
    let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
    assert!(
        harness
            .ime_preedit("にほ".to_owned(), Some((0, "にほ".len())))
            .unwrap_or(false),
        "preedit is accepted while focused"
    );
    assert_eq!(harness.state_json("text"), Some(serde_json::json!("")));
    assert!(
        harness.ime_commit("日本").unwrap_or(false),
        "commit inserts the committed text"
    );
    assert_eq!(
        harness.state_json("text"),
        Some(serde_json::json!("日本")),
        "the binding must carry the committed text, not an empty string"
    );
}
