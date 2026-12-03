//! REQ-547: headless IME/canvas boundary and Escape delivery assertions.
//!
//! Kept apart from the already large `measure` command so the interaction
//! dispatch loop stays under the 800-line budget.

use ame_ui::app::{App, Viewport};
use ame_ui::testing::UiTestHarness;
use serde_json::json;

fn find_canvas(
    node: &ame_ui::view::ViewNode,
    wanted: &str,
) -> Option<ame_ui::view::ViewId> {
    if let ame_ui::view::ViewKind::Canvas { canvas_id } = &node.kind
        && (wanted == "*" || canvas_id == wanted)
    {
        return Some(node.id);
    }
    node.children.iter().find_map(|child| find_canvas(child, wanted))
}

/// Assert the focused caret stays inside the viewport and the named canvas.
pub(super) fn ime_within_canvas<A: App>(
    harness: &mut UiTestHarness<A>,
    canvas_id: &str,
    viewport: Viewport,
) -> Result<serde_json::Value, String> {
    let area = harness
        .ime_cursor_area()
        .ok_or_else(|| "--assert-ime-in-canvas requires a focused editable text field".to_owned())?;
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

/// REQ-718 & REQ-719: focus a text field, verify IME cursor area stays within
/// the field bounds during preedit, and run a Commit -> Backspace -> Commit ->
/// ArrowLeft -> Delete round-trip.
pub(super) fn probe_ime_round_trip(
    harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>,
    report: &ame_ui::testing::HeadlessMeasurementReport,
) -> serde_json::Value {
    let Some(field) = report
        .nodes
        .iter()
        .find(|n| matches!(n.kind.as_str(), "text_field" | "text_area") && n.geometry.is_some())
    else {
        return json!({
            "kind": "ime_probe",
            "error": "no editable text_field or text_area found in view tree",
            "passed": false,
        });
    };
    let bounds = field.geometry.expect("checked above").bounds;
    let field_rect = [
        f64::from(bounds[0]),
        f64::from(bounds[1]),
        f64::from(bounds[2]),
        f64::from(bounds[3]),
    ];
    let cx = field_rect[0] + field_rect[2] * 0.5;
    let cy = field_rect[1] + field_rect[3] * 0.5;
    if !harness.focus_at(cx, cy) {
        return json!({
            "kind": "ime_probe",
            "field_bounds": field_rect,
            "error": "failed to focus text field",
            "passed": false,
        });
    }
    let preedit_ok = harness
        .ime_preedit("にほん".to_owned(), Some((0, "にほん".len())))
        .unwrap_or(false);
    let ime_area = harness.ime_cursor_area();
    let within_field = ime_area.is_some_and(|area| {
        area[2] >= 1.0 && area[3] >= 10.0 && harness.ime_cursor_area_within(field_rect)
    });

    let commit_1 = harness.ime_commit("日本").unwrap_or(false);
    let after_commit_1 = harness.focused_text_value().unwrap_or_default();
    let commit_ok = commit_1 && after_commit_1.ends_with("日本");

    let bs = harness
        .press_key("Named(Backspace)", ame_ui::event::KeyModifiers::default())
        .unwrap_or(false);
    let after_bs = harness.focused_text_value().unwrap_or_default();
    let backspace_ok = bs && after_bs.ends_with('日') && !after_bs.ends_with("日本");

    let commit_2 = harness.ime_commit("本語").unwrap_or(false);
    let after_commit_2 = harness.focused_text_value().unwrap_or_default();
    let recommit_ok = commit_2 && after_commit_2.ends_with("日本語");

    let left = harness
        .press_key("Named(ArrowLeft)", ame_ui::event::KeyModifiers::default())
        .unwrap_or(false);
    let del = harness
        .press_key("Named(Delete)", ame_ui::event::KeyModifiers::default())
        .unwrap_or(false);
    let after_del = harness.focused_text_value().unwrap_or_default();
    let delete_ok = left && del && after_del.ends_with("日本");

    let passed = preedit_ok && within_field && commit_ok && backspace_ok && recommit_ok && delete_ok;
    json!({
        "kind": "ime_probe",
        "field_bounds": field_rect,
        "ime_cursor_area": ime_area,
        "preedit_ok": preedit_ok,
        "within_field": within_field,
        "commit_ok": commit_ok,
        "backspace_ok": backspace_ok,
        "recommit_ok": recommit_ok,
        "delete_ok": delete_ok,
        "final_value": after_del,
        "passed": passed,
    })
}
