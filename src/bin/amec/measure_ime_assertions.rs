//! REQ-547: headless IME/canvas boundary and Escape delivery assertions.
//!
//! Kept apart from the already large `measure` command so the interaction
//! dispatch loop stays under the 800-line budget.

use ame_ui::app::{App, Viewport};
use ame_ui::testing::UiTestHarness;
use serde_json::json;

fn find_canvas(node: &ame_ui::view::ViewNode, wanted: &str) -> Option<ame_ui::view::ViewId> {
    if let ame_ui::view::ViewKind::Canvas { canvas_id } = &node.kind
        && (wanted == "*" || canvas_id == wanted)
    {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_canvas(child, wanted))
}

/// Assert the focused caret stays inside the viewport and the named canvas.
pub(super) fn ime_within_canvas<A: App>(
    harness: &mut UiTestHarness<A>,
    canvas_id: &str,
    viewport: Viewport,
) -> Result<serde_json::Value, String> {
    let area = harness.ime_cursor_area().ok_or_else(|| {
        "--assert-ime-in-canvas requires a focused editable text field".to_owned()
    })?;
    let canvas = find_canvas(&harness.tree().root, canvas_id)
        .ok_or_else(|| format!("no canvas `{canvas_id}` found for IME boundary assertion"))?;
    let [cx, cy, cw, ch] = harness
        .layout_bounds(canvas)
        .ok_or_else(|| "canvas has no measured bounds".to_owned())?;
    let canvas_rect = [f64::from(cx), f64::from(cy), f64::from(cw), f64::from(ch)];
    let passed = harness.ime_cursor_area_within(canvas_rect);
    Ok(json!({
        "kind": "ime_within_canvas",
        "canvas": canvas_id,
        "area": area,
        "canvas_rect": canvas_rect,
        "viewport": [viewport.width, viewport.height],
        "passed": passed,
    }))
}

/// Assert pressing Escape reaches `App::on_event` even while a field is focused.
pub(super) fn escape_delivery<A: App>(
    harness: &mut UiTestHarness<A>,
) -> Result<serde_json::Value, String> {
    let before = harness.app_key_event_count();
    harness
        .press_key("Named(Escape)", ame_ui::event::KeyModifiers::default())
        .map_err(|error| error.to_string())?;
    let after = harness.app_key_event_count();
    Ok(json!({
        "kind": "escape_delivery",
        "app_key_events_before": before,
        "app_key_events_after": after,
        "passed": after > before,
    }))
}
