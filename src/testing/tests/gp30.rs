#![allow(unused_imports)]
use super::*;

fn compact_app() -> UiTestHarness<crate::lang::AmeRuntime> {
    let runtime = crate::lang::compile(
        "req542.ame",
        r##"
app Req542Compact {
  window { title: "REQ-542" size: 480, 320 min_size: 240, 160 }
  bind amount: Float = 1.0;
  action changed {}
  view {
    VStack(spacing: 8) {
      DragValue(amount, min: -10.0, max: 10.0, action: changed,
        compact: true, step: 0.5, fine_step: 0.05, default: 0.0, precision: 1)
    }
  }
}
"##,
    )
    .expect("REQ-542 repro compiles");
    UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 480,
            height: 320,
        },
    )
    .expect("harness builds")
}

fn scrub_field(harness: &UiTestHarness<crate::lang::AmeRuntime>) -> ViewId {
    fn find(node: &crate::view::ViewNode) -> Option<ViewId> {
        if let crate::view::ViewKind::TextField { scrub: Some(_), .. } = &node.kind {
            return Some(node.id);
        }
        node.children.iter().find_map(find)
    }
    find(&harness.tree().root).expect("compact scrub box exists")
}

#[test]
fn compact_drag_value_lowers_to_one_scrub_field_without_slider() {
    let harness = compact_app();
    let mut fields = 0;
    let mut sliders = 0;
    fn count(node: &crate::view::ViewNode, fields: &mut usize, sliders: &mut usize) {
        match &node.kind {
            crate::view::ViewKind::TextField { scrub: Some(_), .. } => *fields += 1,
            crate::view::ViewKind::Slider { .. } => *sliders += 1,
            _ => {}
        }
        for child in &node.children {
            count(child, fields, sliders);
        }
    }
    count(&harness.tree().root, &mut fields, &mut sliders);
    assert_eq!(fields, 1);
    assert_eq!(sliders, 0);
}

#[test]
fn horizontal_scrub_uses_coarse_step_and_shift_uses_fine_step() {
    // Two coarse ticks of 8 px each -> +1.0.
    let mut harness = compact_app();
    let id = scrub_field(&harness);
    let value = harness
        .scrub_drag_value(id, 16.0, false, false)
        .expect("scrub dispatch");
    assert_eq!(value, Some(2.0));
    // Two fine ticks -> +0.1. A fresh harness keeps the source value pinned at
    // the declared initial 1.0 so the assertion isolates the modifier.
    let mut harness = compact_app();
    let id = scrub_field(&harness);
    let fine = harness
        .scrub_drag_value(id, 16.0, true, false)
        .expect("fine scrub dispatch");
    assert!((fine.unwrap() - 1.1).abs() < 1e-4);
}

#[test]
fn alt_click_restores_declared_default() {
    let mut harness = compact_app();
    let id = scrub_field(&harness);
    let away = harness
        .scrub_drag_value(id, 24.0, false, false)
        .expect("scrub away from default");
    assert_ne!(away, Some(0.0));
    let reset = harness
        .scrub_drag_value(id, 0.0, false, true)
        .expect("alt-click reset");
    assert_eq!(reset, Some(0.0));
}

#[test]
fn plain_click_opens_the_inline_numeric_editor() {
    let mut harness = compact_app();
    let id = scrub_field(&harness);
    harness
        .scrub_drag_value(id, 0.0, false, false)
        .expect("plain click dispatch");
    assert!(harness.compact_drag_value_focused(id));
}
