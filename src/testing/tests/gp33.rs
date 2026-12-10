#![allow(unused_imports)]
use super::*;

/// Host-owned selection loop: a real `ActionValue::Selection` is applied to a
/// `SelectionModel`, which writes the `.ame` `selection:` binding back. The
/// example then re-lowers its rows with the new `selected` flags — the full
/// round trip a daily-usable host needs, with no OS pointer or window.
struct SelectionHostApp {
    inner: crate::lang::AmeRuntime,
    model: crate::selection::SelectionModel,
}

fn record_key(record: &crate::lang::Value) -> Option<String> {
    let crate::lang::Value::Record(fields) = record else {
        return None;
    };
    match fields.get("id")? {
        crate::lang::Value::Int(id) => Some(id.to_string()),
        crate::lang::Value::String(id) => Some(id.clone()),
        _ => None,
    }
}

impl App for SelectionHostApp {
    fn view(&mut self) -> View {
        App::view(&mut self.inner)
    }
    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        if let crate::event::AmeEvent::ActionInvoked {
            value: Some(value @ crate::event::ActionValue::Selection { .. }),
            ..
        } = event
        {
            let rows: Vec<crate::lang::Value> = match self.inner.state("layers") {
                Some(crate::lang::Value::List(rows)) => rows.clone(),
                _ => Vec::new(),
            };
            let ordered: Vec<String> = rows.iter().filter_map(record_key).collect();
            let refs: Vec<&str> = ordered.iter().map(String::as_str).collect();
            if self.model.apply_action(&refs, value) {
                let selected: Vec<crate::lang::Value> = rows
                    .into_iter()
                    .filter(|row| record_key(row).is_some_and(|key| self.model.contains(&key)))
                    .collect();
                let _ = self
                    .inner
                    .set_binding("selected_ids", crate::lang::Value::List(selected));
            }
        }
        self.inner.on_event(event);
    }
    fn theme(&self) -> crate::theme::Theme {
        self.inner.theme()
    }
    fn asset_store(&self) -> crate::asset::AssetStore {
        self.inner.asset_store()
    }
    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        self.inner.state_json(name)
    }
    fn try_shared_view_tree_arc(
        &mut self,
    ) -> Result<Option<std::sync::Arc<crate::view::ViewTree>>, String> {
        self.inner.try_shared_view_tree_arc()
    }
}

fn harness() -> UiTestHarness<SelectionHostApp> {
    let runtime = crate::lang::compile_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/table_selection.ame"
    ))
    .expect("table selection example compiles");
    UiTestHarness::new(
        SelectionHostApp {
            inner: runtime,
            model: crate::selection::SelectionModel::new(),
        },
        crate::app::Viewport {
            width: 720,
            height: 460,
        },
    )
    .expect("harness builds")
}

fn selected_flags(harness: &UiTestHarness<SelectionHostApp>) -> Vec<(String, bool)> {
    fn walk(node: &crate::view::ViewNode, out: &mut Vec<(String, bool)>) {
        if let crate::view::ViewKind::SelectionItem { key, selected, .. } = &node.kind {
            out.push((key.clone(), *selected));
        }
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(&harness.tree().root, &mut out);
    out
}

fn row_center(harness: &mut UiTestHarness<SelectionHostApp>, key: &str) -> (f64, f64) {
    fn find(node: &crate::view::ViewNode, key: &str) -> Option<ViewId> {
        if let crate::view::ViewKind::SelectionItem { key: value, .. } = &node.kind
            && value == key
        {
            return Some(node.id);
        }
        node.children.iter().find_map(|child| find(child, key))
    }
    let id = find(&harness.tree().root, key).expect("row exists");
    harness.renderer.interactive_center(id).expect("row center")
}

#[test]
fn real_click_updates_ame_selection_binding_and_painted_rows() {
    let mut harness = harness();
    harness.capture_snapshot().expect("table paints");
    let (x, y) = row_center(&mut harness, "3");
    let emitted = harness
        .click_with_modifiers(x, y, crate::event::KeyModifiers::default())
        .expect("plain click");
    assert!(matches!(
        emitted,
        Some((_, crate::event::ActionValue::Selection { .. }))
    ));

    let flags = selected_flags(&harness);
    assert_eq!(
        flags,
        vec![
            ("1".to_owned(), false),
            ("2".to_owned(), false),
            ("3".to_owned(), true),
            ("4".to_owned(), false),
        ]
    );
    let binding = harness.state_json("selected_ids").expect("binding exists");
    assert_eq!(
        binding,
        serde_json::json!([{ "id": 3, "name": "Force Field", "kind": "Physics" }])
    );
}

#[test]
fn shift_click_extends_the_ame_selection_to_the_whole_range() {
    let mut harness = harness();
    harness.capture_snapshot().expect("table paints");
    let (x1, y1) = row_center(&mut harness, "1");
    harness
        .click_with_modifiers(x1, y1, crate::event::KeyModifiers::default())
        .expect("anchor click");
    let (x4, y4) = row_center(&mut harness, "4");
    harness
        .click_with_modifiers(x4, y4, crate::event::KeyModifiers::shift())
        .expect("range click");

    let flags = selected_flags(&harness);
    assert!(
        flags.iter().all(|(_, selected)| *selected),
        "all four rows must be selected after Shift range, got {flags:?}"
    );
    let binding = harness.state_json("selected_ids").expect("binding exists");
    assert_eq!(binding.as_array().map(Vec::len), Some(4));
}
