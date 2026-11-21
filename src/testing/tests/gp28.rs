#![allow(unused_imports)]
use super::*;

#[test]
fn shared_element_modifier_lowers_into_headless_tree() {
    // REQ-363: `.shared_element("key")` is a parse-time marker whose lowering
    // must not abort app construction; it lowers transparently to its child.
    let source = r##"
app SharedProbe {
  window { title: "Shared" size: 400, 300 min_size: 240, 160 }
  view {
    Card { Text("Hero Card") }.shared_element("hero_banner")
  }
}
"##;
    let runtime = crate::lang::compile("shared_probe.ame", source).expect("compiles");
    let harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("shared_element app builds a headless tree");
    fn has_text(node: &crate::view::ViewNode, text: &str) -> bool {
        matches!(&node.kind, crate::view::ViewKind::Text(value) if value == text)
            || node.children.iter().any(|c| has_text(c, text))
    }
    assert!(has_text(&harness.tree().root, "Hero Card"));
}
