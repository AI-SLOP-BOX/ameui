use super::*;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use ame_ui::app::App;
use ame_ui::event::{ActionValue, AmeEvent, SelectionMode};
use ame_ui::view::View;

/// Host-owned selection set for the REQ-464 pin. The renderer emits selection
/// intents; a real host applies them and keeps the authoritative set. This app
/// deliberately mirrors the `SelectionMode` semantics so the pin can observe
/// the complete set rather than only the geometry.
struct MarqueeHostApp {
    selected: Rc<RefCell<BTreeSet<String>>>,
}

impl App for MarqueeHostApp {
    fn view(&mut self) -> View {
        View::VStack(
            ["alpha", "bravo", "charlie", "delta", "echo"]
                .into_iter()
                .map(|key| {
                    View::selection_item(
                        View::Text(key.to_owned()).frame(Some(120), Some(20)),
                        "files",
                        key,
                        "files.select",
                        false,
                    )
                })
                .collect(),
        )
        .frame(Some(200), Some(200))
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::ActionInvoked {
            value: Some(ActionValue::Selection { key, mode, .. }),
            ..
        } = event
        {
            let mut selected = self.selected.borrow_mut();
            match mode {
                SelectionMode::Replace => {
                    selected.clear();
                    selected.insert(key.clone());
                }
                SelectionMode::Toggle => {
                    if !selected.remove(key) {
                        selected.insert(key.clone());
                    }
                }
                SelectionMode::Extend => {
                    selected.insert(key.clone());
                }
                SelectionMode::Clear => {
                    selected.clear();
                }
            }
        }
    }
}

fn row_keys(harness: &UiTestHarness<MarqueeHostApp>) -> Vec<(ame_ui::view::ViewId, String)> {
    fn visit(node: &ViewNode, rows: &mut Vec<(ame_ui::view::ViewId, String)>) {
        if let ViewKind::SelectionItem { key, .. } = &node.kind {
            rows.push((node.id, key.clone()));
        }
        for child in &node.children {
            visit(child, rows);
        }
    }
    let mut rows = Vec::new();
    visit(&harness.tree().root, &mut rows);
    rows
}

fn intent_keys(actions: &[(ame_ui::view::ViewId, ActionValue)]) -> Vec<String> {
    actions
        .iter()
        .map(|(_, value)| match value {
            ActionValue::Selection { key, .. } => key.clone(),
            other => panic!("marquee must emit selection intents, got {other:?}"),
        })
        .collect()
}

/// PIN (REQ-464): a real `UiTestHarness` view with five selectable rows. A
/// rubber-band drag that begins *inside* `bravo`, ends on `echo`'s top edge and
/// spans right past the rows must select exactly `bravo`, `charlie`, `delta`:
/// `alpha` is excluded by the top edge (touch, not overlap) and `echo` by the
/// bottom edge. Dragging the same rectangle from the opposite corner must give
/// the identical set (direction-independent normalization), and a click must
/// select nothing.
#[test]
fn req464_marquee_drag_selects_every_intersecting_item_id() {
    let selected = Rc::new(RefCell::new(BTreeSet::new()));
    let mut harness = UiTestHarness::new(
        MarqueeHostApp {
            selected: Rc::clone(&selected),
        },
        Viewport {
            width: 200,
            height: 200,
        },
    )
    .expect("harness builds");

    let rows = row_keys(&harness);
    assert_eq!(
        rows.iter().map(|(_, key)| key.as_str()).collect::<Vec<_>>(),
        ["alpha", "bravo", "charlie", "delta", "echo"],
        "five selectable rows in tree order"
    );
    // Use the renderer's interaction bounds (post window-chrome inset), which
    // are the exact rectangles the marquee tests against.
    let targets = harness.renderer().marquee_target_bounds();
    assert_eq!(
        targets
            .iter()
            .map(|(_, key, _)| key.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "bravo", "charlie", "delta", "echo"],
        "renderer carries all rows as selectable targets"
    );
    let bounds: Vec<[f32; 4]> = targets.into_iter().map(|(_, _, rect)| rect).collect();
    for row in &bounds {
        assert!(
            row[2] > 0.0 && row[3] > 0.0,
            "rows have finite area: {row:?}"
        );
    }

    // Start halfway inside `bravo`; finish on `echo`'s top edge and past its
    // right edge. Strict edge-touch semantics exclude `alpha` and `echo`.
    let (start_x, start_y) = (
        f64::from(bounds[1][0] + bounds[1][2] * 0.5),
        f64::from(bounds[1][1] + bounds[1][3] * 0.5),
    );
    let (end_x, end_y) = (
        f64::from(bounds[4][0] + bounds[4][2] + 5.0),
        f64::from(bounds[4][1]),
    );

    let actions = harness
        .renderer()
        .marquee_selection_actions(start_x, start_y, end_x, end_y);
    let expected = ["bravo", "charlie", "delta"];
    assert_eq!(intent_keys(&actions), expected, "intersecting ids only");

    // Applying the emitted intents in order leaves exactly that set in the
    // host's selection model (first Replace, then additive Toggle).
    for (id, value) in &actions {
        harness.app_mut().on_event(&AmeEvent::ActionInvoked {
            target: *id,
            action_id: "files.select".to_owned(),
            value: Some(value.clone()),
        });
    }
    assert_eq!(
        selected
            .borrow()
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        expected,
        "selection set contains exactly the intersecting item ids"
    );

    // The opposite diagonal normalizes to the same rectangle, hence the same
    // selection; a click (zero-area drag) selects nothing.
    let reversed = harness
        .renderer()
        .marquee_selection_actions(end_x, end_y, start_x, start_y);
    assert_eq!(
        intent_keys(&reversed),
        expected,
        "drag direction is irrelevant"
    );
    assert!(
        harness
            .renderer()
            .marquee_selection_actions(start_x, start_y, start_x, start_y)
            .is_empty(),
        "click without drag must not select via a degenerate rectangle"
    );
}

/// PIN (REQ-524): a real drag through empty space must clear an existing
/// selection. Without the clear intent the action list stays empty and the
/// host keeps the previously selected row.
#[test]
fn req524_marquee_over_empty_space_clears_selection() {
    let selected = Rc::new(RefCell::new(BTreeSet::new()));
    let mut harness = UiTestHarness::new(
        MarqueeHostApp {
            selected: Rc::clone(&selected),
        },
        Viewport {
            width: 200,
            height: 200,
        },
    )
    .expect("harness builds");

    let targets = harness.renderer().marquee_target_bounds();
    let bounds: Vec<[f32; 4]> = targets.into_iter().map(|(_, _, rect)| rect).collect();
    let first = bounds.first().expect("rows exist");

    // Pre-select one row through the host action path.
    harness.app_mut().on_event(&AmeEvent::ActionInvoked {
        target: ame_ui::view::ViewId(0),
        action_id: "files.select".to_owned(),
        value: Some(ActionValue::Selection {
            group: "files".to_owned(),
            key: "alpha".to_owned(),
            mode: SelectionMode::Replace,
            anchor_key: None,
        }),
    });
    assert_eq!(selected.borrow().len(), 1);

    // Rows are 120 px wide inside a 200 px viewport; x beyond their right
    // edge is empty space. A non-degenerate drag there must clear.
    let empty_x = f64::from(first[0] + first[2]) + 20.0;
    let last = bounds.last().expect("rows exist");
    let actions = harness.renderer().marquee_selection_actions(
        empty_x,
        f64::from(first[1]),
        empty_x + 10.0,
        f64::from(last[1] + last[3]),
    );
    assert_eq!(
        actions.len(),
        1,
        "empty drag emits exactly one clear intent"
    );
    match &actions[0].1 {
        ActionValue::Selection { key, mode, .. } => {
            assert!(key.is_empty(), "clear intent carries an empty key");
            assert_eq!(*mode, SelectionMode::Clear);
        }
        other => panic!("expected a selection intent, got {other:?}"),
    }

    for (id, value) in &actions {
        harness.app_mut().on_event(&AmeEvent::ActionInvoked {
            target: *id,
            action_id: "files.select".to_owned(),
            value: Some(value.clone()),
        });
    }
    assert!(selected.borrow().is_empty(), "host selection cleared");
}
