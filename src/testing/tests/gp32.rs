#![allow(unused_imports)]
use super::*;

fn table_harness() -> UiTestHarness<crate::lang::AmeRuntime> {
    let runtime = crate::lang::compile_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/table_selection.ame"
    ))
    .expect("table selection example compiles");
    UiTestHarness::new(
        runtime,
        crate::app::Viewport { width: 720, height: 460 },
    )
    .expect("harness builds")
}

fn row_id(harness: &UiTestHarness<crate::lang::AmeRuntime>, key: &str) -> ViewId {
    fn find(node: &crate::view::ViewNode, key: &str) -> Option<ViewId> {
        if let crate::view::ViewKind::SelectionItem { key: value, .. } = &node.kind
            && value == key
        {
            return Some(node.id);
        }
        node.children.iter().find_map(|child| find(child, key))
    }
    find(&harness.tree().root, key).expect("table row is a SelectionItem")
}

fn primary() -> crate::event::KeyModifiers {
    let mut modifiers = crate::event::KeyModifiers::default();
    if cfg!(target_os = "macos") {
        modifiers.super_key = true;
    } else {
        modifiers.control = true;
    }
    modifiers
}

fn mode_of(emitted: Option<(ViewId, crate::event::ActionValue)>) -> crate::event::SelectionMode {
    match emitted {
        Some((_, crate::event::ActionValue::Selection { mode, .. })) => mode,
        other => panic!("expected a Selection payload, got {other:?}"),
    }
}

#[test]
fn plain_shift_and_primary_clicks_emit_the_right_selection_mode() {
    let mut harness = table_harness();
    // Paint once so the renderer records the table's SelectionItem hit boxes.
    harness.capture_snapshot().expect("table paints");
    let row = row_id(&harness, "2");
    let (x, y) = harness
        .renderer
        .interactive_center(row)
        .expect("row has an interaction center");

    let plain = harness
        .click_with_modifiers(x, y, crate::event::KeyModifiers::default())
        .expect("plain click dispatch");
    assert_eq!(mode_of(plain), crate::event::SelectionMode::Replace);

    let shifted = harness
        .click_with_modifiers(x, y, crate::event::KeyModifiers::shift())
        .expect("shift click dispatch");
    assert_eq!(mode_of(shifted), crate::event::SelectionMode::Extend);

    let toggled = harness
        .click_with_modifiers(x, y, primary())
        .expect("primary click dispatch");
    assert_eq!(mode_of(toggled), crate::event::SelectionMode::Toggle);
}

#[test]
fn shift_click_carries_the_previous_row_as_anchor() {
    let mut harness = table_harness();
    harness.capture_snapshot().expect("table paints");
    let first = row_id(&harness, "1");
    let last = row_id(&harness, "4");
    let (x1, y1) = harness.renderer.interactive_center(first).unwrap();
    let (x4, y4) = harness.renderer.interactive_center(last).unwrap();
    harness
        .click_with_modifiers(x1, y1, crate::event::KeyModifiers::default())
        .expect("anchor click");
    let emitted = harness
        .click_with_modifiers(x4, y4, crate::event::KeyModifiers::shift())
        .expect("range click");
    match emitted {
        Some((
            _,
            crate::event::ActionValue::Selection {
                mode, anchor_key, ..
            },
        )) => {
            assert_eq!(mode, crate::event::SelectionMode::Extend);
            assert_eq!(anchor_key.as_deref(), Some("1"));
        }
        other => panic!("expected anchored Selection payload, got {other:?}"),
    }
}

/// A `.ame` app whose `selection:` binding is the only selection state.
fn binding_only_harness() -> UiTestHarness<crate::lang::AmeRuntime> {
    let runtime = crate::lang::compile_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/table_selection_binding.ame"
    ))
    .expect("two-way table selection compiles");
    UiTestHarness::new(
        runtime,
        crate::app::Viewport { width: 640, height: 360 },
    )
    .expect("harness builds")
}

fn selected_keys(harness: &UiTestHarness<crate::lang::AmeRuntime>) -> Vec<String> {
    match harness.app().state("selected") {
        Some(crate::lang::Value::List(items)) => items
            .iter()
            .filter_map(|item| {
                let crate::lang::Value::Record(fields) = item else { return None };
                match fields.get("id")? {
                    crate::lang::Value::String(key) => Some(key.clone()),
                    crate::lang::Value::Int(id) => Some(id.to_string()),
                    _ => None,
                }
            })
            .collect(),
        other => panic!("selected binding must be a List<Record>, got {other:?}"),
    }
}

#[test]
fn table_selection_binding_updates_without_host_code() {
    let mut harness = binding_only_harness();
    harness.capture_snapshot().expect("table paints");
    fn row_by_key(node: &crate::view::ViewNode, key: &str) -> Option<ViewId> {
        if let crate::view::ViewKind::SelectionItem { key: value, .. } = &node.kind
            && value == key
        {
            return Some(node.id);
        }
        node.children.iter().find_map(|child| row_by_key(child, key))
    }
    let row = row_by_key(&harness.tree().root, "b").expect("Emitter row exists");
    let (x, y) = harness.renderer.interactive_center(row).unwrap();
    let emitted = harness
        .click_with_modifiers(x, y, crate::event::KeyModifiers::default())
        .expect("plain click");
    eprintln!("DEBUG emitted={emitted:?} node={:?} state={:?}", harness.tree().node(row).map(|n| &n.kind), harness.app().state("selected"));
    assert_eq!(selected_keys(&harness), vec!["b".to_owned()]);

    harness
        .click_with_modifiers(x, y, primary())
        .expect("primary click toggles off");
    assert!(selected_keys(&harness).is_empty());
}
