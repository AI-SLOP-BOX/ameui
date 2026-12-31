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

/// Compare `during_preedit` vs `after_cancel` inside `rect` (logical pixels)
/// and return `(changed_pixel_count, min_y, max_y)` for the preedit underline
/// (accent-colored diff pixels if present, otherwise all changed pixels).
fn preedit_diff_y_band(
    during: &image::RgbaImage,
    after_cancel: &image::RgbaImage,
    rect: [f64; 4],
    scale: f64,
) -> Option<(usize, f64, f64)> {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let x0 = ((rect[0] * scale).floor() as i32).max(0) as u32;
    let y0 = ((rect[1] * scale).floor() as i32).max(0) as u32;
    let x1 = (((rect[0] + rect[2]) * scale).ceil() as u32)
        .min(during.width())
        .min(after_cancel.width());
    let y1 = (((rect[1] + rect[3]) * scale).ceil() as u32)
        .min(during.height())
        .min(after_cancel.height());
    let mut count = 0usize;
    let mut min_y = u32::MAX;
    let mut max_y = 0u32;
    let mut accent_count = 0usize;
    let mut accent_min_y = u32::MAX;
    let mut accent_max_y = 0u32;
    for py in y0..y1 {
        for px in x0..x1 {
            let a = during.get_pixel(px, py).0;
            let b = after_cancel.get_pixel(px, py).0;
            let diff = (i32::from(a[0]) - i32::from(b[0])).abs()
                + (i32::from(a[1]) - i32::from(b[1])).abs()
                + (i32::from(a[2]) - i32::from(b[2])).abs();
            if diff > 18 {
                count += 1;
                min_y = min_y.min(py);
                max_y = max_y.max(py);
                if i32::from(a[2]) > i32::from(a[0]) + 30 && i32::from(a[2]) > i32::from(a[1]) + 20
                {
                    accent_count += 1;
                    accent_min_y = accent_min_y.min(py);
                    accent_max_y = accent_max_y.max(py);
                }
            }
        }
    }
    if accent_count > 0 {
        Some((
            accent_count,
            f64::from(accent_min_y) / scale,
            f64::from(accent_max_y) / scale,
        ))
    } else {
        (count > 0).then_some((count, f64::from(min_y) / scale, f64::from(max_y) / scale))
    }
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

pub(crate) fn is_ime_editable_text_node(
    tree: &ame_ui::view::ViewTree,
    id: ame_ui::view::ViewId,
) -> bool {
    let Some(node) = tree.node(id) else {
        return false;
    };
    match &node.kind {
        ame_ui::view::ViewKind::TextField {
            read_only,
            disabled,
            scrub,
            password,
            ..
        } => !read_only && !disabled && scrub.is_none() && !password,
        ame_ui::view::ViewKind::TextArea { read_only, .. } => !read_only,
        _ => false,
    }
}

/// REQ-718 & REQ-719: focus a text field, verify IME cursor area stays within
/// the field bounds and aligns with rendered preedit pixels, and run a
/// Commit -> Backspace -> Commit -> ArrowLeft -> Delete round-trip (plus
/// scrolled TextArea preedit alignment when a TextArea is present).
fn ime_node_label(node: &ame_ui::view::ViewNode) -> Option<&str> {
    if let Some(name) = node.accessibility.as_ref().and_then(|a| a.name.as_deref())
        && !name.is_empty()
    {
        return Some(name);
    }
    match &node.kind {
        ame_ui::view::ViewKind::TextField { placeholder, .. } if !placeholder.is_empty() => {
            Some(placeholder.as_str())
        }
        ame_ui::view::ViewKind::TextArea { placeholder, .. } if !placeholder.is_empty() => {
            Some(placeholder.as_str())
        }
        _ => None,
    }
}

pub(super) fn matches_ime_field(node: &ame_ui::view::ViewNode, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return false;
    }
    if node.accessibility.as_ref().and_then(|a| a.name.as_deref()) == Some(q) {
        return true;
    }
    match &node.kind {
        ame_ui::view::ViewKind::TextField {
            placeholder, value, ..
        } => placeholder == q || value == q,
        ame_ui::view::ViewKind::TextArea {
            placeholder, value, ..
        } => placeholder == q || value == q,
        _ => false,
    }
}

pub(super) fn matches_ime_field_contains(node: &ame_ui::view::ViewNode, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return false;
    }
    if node
        .accessibility
        .as_ref()
        .and_then(|a| a.name.as_deref())
        .is_some_and(|name| name.contains(q))
    {
        return true;
    }
    match &node.kind {
        ame_ui::view::ViewKind::TextField { placeholder, .. } => placeholder.contains(q),
        ame_ui::view::ViewKind::TextArea { placeholder, .. } => placeholder.contains(q),
        _ => false,
    }
}

const IMPLICIT_BINDING_ACTION_PREFIX: &str = "__ame_binding_update_";

fn is_host_action_bound_node(node: &ame_ui::view::ViewNode) -> bool {
    match &node.kind {
        ame_ui::view::ViewKind::TextField {
            change_action_id, ..
        }
        | ame_ui::view::ViewKind::TextArea {
            change_action_id, ..
        } => change_action_id
            .as_deref()
            .is_some_and(|action| !action.starts_with(IMPLICIT_BINDING_ACTION_PREFIX)),
        _ => false,
    }
}

fn textarea_attempt_result(focused: bool, grew: bool) -> (bool, Option<&'static str>) {
    if !focused {
        (false, Some("offscreen_or_unfocusable"))
    } else if !grew {
        (false, Some("content_did_not_grow"))
    } else {
        (true, None)
    }
}

fn round_trip_verdict(
    host_action_bound: bool,
    host_emitted_commit: bool,
    emoji_ink_ok: bool,
    backspace_ok: bool,
    recommit_ok: bool,
    delete_ok: bool,
    emoji_grapheme_ok: bool,
    mid_insert_ok: bool,
    post_commit_esc_bs_ok: bool,
) -> bool {
    if host_action_bound {
        host_emitted_commit && emoji_ink_ok
    } else {
        backspace_ok
            && recommit_ok
            && delete_ok
            && emoji_ink_ok
            && emoji_grapheme_ok
            && mid_insert_ok
            && post_commit_esc_bs_ok
    }
}

fn ime_probe_passed(
    preedit_ok: bool,
    within_field: bool,
    preedit_visual_align_ok: bool,
    preedit_cursor_moved: bool,
    cancel_ok: bool,
    commit_ok: bool,
    retina_coord_ok: bool,
    round_trip_ok: bool,
    textarea_scroll_ime_ok: bool,
) -> bool {
    preedit_ok
        && within_field
        && preedit_visual_align_ok
        && preedit_cursor_moved
        && cancel_ok
        && commit_ok
        && retina_coord_ok
        && round_trip_ok
        && textarea_scroll_ime_ok
}

pub(super) fn probe_ime_round_trip(
    harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>,
    report: &ame_ui::testing::HeadlessMeasurementReport,
    target_field: Option<&str>,
) -> serde_json::Value {
    let fallback_password = report.nodes.iter().find(|n| {
        n.kind == "text_field"
            && n.geometry.is_some()
            && matches!(
                harness.tree().node(n.id).map(|vn| &vn.kind),
                Some(ame_ui::view::ViewKind::TextField {
                    read_only: false,
                    disabled: false,
                    scrub: None,
                    password: true,
                    ..
                })
            )
    });
    let candidates: Vec<_> = report
        .nodes
        .iter()
        .filter(|n| {
            matches!(n.kind.as_str(), "text_field" | "text_area")
                && n.geometry.is_some()
                && is_ime_editable_text_node(harness.tree(), n.id)
        })
        .collect();
    let (selected, selected_by) = if let Some(query) = target_field {
        let exact = candidates.iter().copied().find(|n| {
            harness
                .tree()
                .node(n.id)
                .is_some_and(|vn| matches_ime_field(vn, query))
        });
        let partial = exact.or_else(|| {
            candidates.iter().copied().find(|n| {
                harness
                    .tree()
                    .node(n.id)
                    .is_some_and(|vn| matches_ime_field_contains(vn, query))
            })
        });
        let Some(matched) = partial else {
            return json!({
                "kind": "ime_probe",
                "requested_field": query,
                "error": format!("no editable text_field or text_area matched --ime-field `{query}`"),
                "passed": false,
            });
        };
        (Some(matched), "explicit")
    } else {
        let preferred = candidates.iter().copied().find(|n| {
            let b = n.geometry.expect("checked above").bounds;
            let x = f64::from(b[0]) + f64::from(b[2]) * 0.5;
            let y = f64::from(b[1]) + f64::from(b[3]) * 0.5;
            if !harness.focus_at(x, y) {
                return false;
            }
            let before = harness.focused_text_value().unwrap_or_default();
            let committed = harness.ime_commit("a").unwrap_or(false);
            let after = harness.focused_text_value().unwrap_or_default();
            let bound_updated = committed && after != before;
            if bound_updated {
                let _ =
                    harness.press_key("Named(Backspace)", ame_ui::event::KeyModifiers::default());
            }
            bound_updated
        });
        let picked = preferred
            .or_else(|| candidates.first().copied())
            .or(fallback_password);
        let reason = if preferred.is_some() {
            "auto_bound_writeback"
        } else {
            "fallback_first"
        };
        (picked, reason)
    };
    let Some(field) = selected else {
        return json!({
            "kind": "ime_probe",
            "error": "no editable text_field or text_area found in view tree",
            "passed": false,
        });
    };
    let field_label = harness
        .tree()
        .node(field.id)
        .and_then(ime_node_label)
        .map(str::to_owned);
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
    let area_before = harness.ime_cursor_area();
    let value_before = harness.focused_text_value().unwrap_or_default();
    let preedit_ok = harness
        .ime_preedit("にほん".to_owned(), Some((0, "にほん".len())))
        .unwrap_or(false);
    let ime_area = harness.ime_cursor_area();
    let snap_during_preedit_res = harness.capture_snapshot();
    let within_field = ime_area.is_some_and(|area| {
        area[2] >= 1.0 && area[3] >= 10.0 && harness.ime_cursor_area_within(field_rect)
    });
    let preedit_cursor_moved = matches!((area_before, ime_area), (Some(before), Some(during)) if during[0] > before[0] + 1.0);
    let cancel_ok = harness.ime_commit("").unwrap_or(false)
        && harness.focused_text_value().unwrap_or_default() == value_before
        && matches!((area_before, harness.ime_cursor_area()), (Some(before), Some(after)) if (after[0] - before[0]).abs() < 1.0);
    let snap_after_cancel_res = harness.capture_snapshot();
    let preedit_snapshot_available =
        snap_during_preedit_res.is_ok() && snap_after_cancel_res.is_ok();
    let preedit_visual_align_skipped = !preedit_snapshot_available;
    let preedit_snapshot_error = snap_during_preedit_res
        .as_ref()
        .err()
        .or_else(|| snap_after_cancel_res.as_ref().err())
        .map(ToString::to_string);
    let preedit_y_band = match (
        snap_during_preedit_res.as_ref().ok(),
        snap_after_cancel_res.as_ref().ok(),
    ) {
        (Some(during), Some(after)) => {
            preedit_diff_y_band(during, after, field_rect, f64::from(report.scale_factor))
        }
        _ => None,
    };
    let preedit_visual_align_ok = match (ime_area, preedit_y_band) {
        (Some(area), Some((pixels, min_y, max_y))) => {
            pixels > 0 && min_y >= area[1] - 4.0 && max_y <= area[1] + area[3] + 6.0
        }
        _ => false,
    };

    while harness.app_mut().take_pending_event().is_some() {}
    let commit_1 = harness.ime_commit("日本").unwrap_or(false);
    let after_commit_1 = harness.focused_text_value().unwrap_or_default();
    let mut host_emitted_commit = false;
    while let Some(ev) = harness.app_mut().take_pending_event() {
        if matches!(
            ev.value,
            Some(ame_ui::event::ActionValue::Text(ref t)) if t.ends_with("日本")
        ) {
            host_emitted_commit = true;
        }
    }
    let commit_ok = commit_1 && (after_commit_1.ends_with("日本") || host_emitted_commit);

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

    let emoji_bs_commit = harness.ime_commit("👍🏽").unwrap_or(false);
    let emoji_ink_ok = harness.measurement_report().is_ok_and(|rep| {
        rep.text_rasters
            .iter()
            .find(|r| r.node == field.id)
            .is_some_and(|r| r.ink_pixels > 0 && r.missing_glyphs == 0)
    });
    let emoji_bs = harness
        .press_key("Named(Backspace)", ame_ui::event::KeyModifiers::default())
        .unwrap_or(false);
    let after_emoji_bs = harness.focused_text_value().unwrap_or_default();
    let emoji_del_commit = harness
        .ime_commit("👨\u{200d}👩\u{200d}👧\u{200d}👦")
        .unwrap_or(false);
    let emoji_left = harness
        .press_key("Named(ArrowLeft)", ame_ui::event::KeyModifiers::default())
        .unwrap_or(false);
    let emoji_del = harness
        .press_key("Named(Delete)", ame_ui::event::KeyModifiers::default())
        .unwrap_or(false);
    let after_emoji_del = harness.focused_text_value().unwrap_or_default();
    let emoji_grapheme_ok = emoji_bs_commit
        && emoji_bs
        && after_emoji_bs == after_del
        && emoji_del_commit
        && emoji_left
        && emoji_del
        && after_emoji_del == after_del;

    // REQ-746: Retina logical <-> physical coordinate parity for IME cursor area.
    let scale = f64::from(report.scale_factor);
    let retina_coord_ok = match (
        harness.ime_cursor_area(),
        harness.ime_cursor_area_physical(),
    ) {
        (Some(log), Some(phys)) => {
            (phys[0] - log[0] * scale).abs() < 0.01
                && (phys[1] - log[1] * scale).abs() < 0.01
                && (phys[2] - (log[2] * scale).max(1.0)).abs() < 0.01
                && (phys[3] - (log[3] * scale).max(1.0)).abs() < 0.01
        }
        _ => false,
    };

    // REQ-746: Mid-text cursor insertion via ArrowLeft + preedit + commit.
    let mid_base_commit = harness.ime_commit("AB").unwrap_or(false);
    let mid_left = harness
        .press_key("Named(ArrowLeft)", ame_ui::event::KeyModifiers::default())
        .unwrap_or(false);
    let mid_preedit = harness
        .ime_preedit("い".to_owned(), Some((0, "い".len())))
        .unwrap_or(false);
    let mid_commit = harness.ime_commit("い").unwrap_or(false);
    let after_mid = harness.focused_text_value().unwrap_or_default();
    let mid_insert_ok =
        mid_base_commit && mid_left && mid_preedit && mid_commit && after_mid.ends_with("AいB");
    let _ = harness.press_key("Named(ArrowRight)", ame_ui::event::KeyModifiers::default());

    // REQ-746: Post-commit Escape must not drop text; immediate Backspace removes only last cluster.
    let esc_base = harness.focused_text_value().unwrap_or_default();
    let esc_commit = harness.ime_commit("終").unwrap_or(false);
    let after_esc_commit = harness.focused_text_value().unwrap_or_default();
    let _ = harness.press_key("Named(Escape)", ame_ui::event::KeyModifiers::default());
    let after_esc = harness.focused_text_value().unwrap_or_default();
    let post_esc_bs = harness
        .press_key("Named(Backspace)", ame_ui::event::KeyModifiers::default())
        .unwrap_or(false);
    let after_esc_bs = harness.focused_text_value().unwrap_or_default();
    let post_commit_esc_bs_ok = esc_commit
        && after_esc_commit.ends_with('終')
        && after_esc == after_esc_commit
        && post_esc_bs
        && after_esc_bs == esc_base;

    let host_action_bound = harness
        .tree()
        .node(field.id)
        .is_some_and(is_host_action_bound_node);

    // If a TextArea exists, verify IME preedit alignment on a scrolled multi-line TextArea.
    let (
        textarea_tested,
        textarea_scroll_ime_ok,
        textarea_snapshot_available,
        textarea_skip_reason,
    ) = if let Some(ta) = report.nodes.iter().find(|n| {
        n.kind == "text_area"
            && n.geometry.is_some()
            && is_ime_editable_text_node(harness.tree(), n.id)
    }) {
        let ta_b = ta.geometry.expect("checked above").bounds;
        let ta_rect = [
            f64::from(ta_b[0]),
            f64::from(ta_b[1]),
            f64::from(ta_b[2]),
            f64::from(ta_b[3]),
        ];
        let ta_cx = ta_rect[0] + ta_rect[2] * 0.5;
        let ta_cy = ta_rect[1] + ta_rect[3] * 0.5;
        let focused = harness.focus_at(ta_cx, ta_cy);
        let before_len = if focused {
            harness.focused_text_value().unwrap_or_default().len()
        } else {
            0
        };
        let grew = if focused {
            let _ = harness.ime_commit("\n01\n02\n03\n04\n05\n06\n07\n08\n09\n10\n11\n12");
            harness.focused_text_value().unwrap_or_default().len() > before_len
        } else {
            false
        };
        let (can_continue, skip_reason) = textarea_attempt_result(focused, grew);
        if can_continue {
            let ta_preedit = harness
                .ime_preedit("あ".to_owned(), Some((0, 3)))
                .unwrap_or(false);
            let ta_area = harness.ime_cursor_area();
            let snap_during_ta = harness.capture_snapshot().ok();
            let ta_within = ta_area.is_some_and(|a| {
                a[2] >= 1.0 && a[3] >= 10.0 && harness.ime_cursor_area_within(ta_rect)
            });
            let _ = harness.ime_commit("");
            let snap_after_ta = harness.capture_snapshot().ok();
            let ta_snapshot_available = snap_during_ta.is_some() && snap_after_ta.is_some();
            let ta_band = match (snap_during_ta.as_ref(), snap_after_ta.as_ref()) {
                (Some(d), Some(a)) => {
                    preedit_diff_y_band(d, a, ta_rect, f64::from(report.scale_factor))
                }
                _ => None,
            };
            let ta_aligned = match (ta_area, ta_band) {
                (Some(a), Some((px, min_y, max_y))) => {
                    px > 0 && min_y >= a[1] - 4.0 && max_y <= a[1] + a[3] + 6.0
                }
                _ => false,
            };
            (
                true,
                ta_preedit && ta_within && ta_aligned,
                ta_snapshot_available,
                None,
            )
        } else {
            (true, false, false, skip_reason)
        }
    } else {
        (false, true, false, Some("no_editable_textarea"))
    };

    let round_trip_verified = !host_action_bound;
    let verified_bool = |ok: bool| {
        if host_action_bound {
            serde_json::Value::Null
        } else {
            json!(ok)
        }
    };
    let round_trip_ok = round_trip_verdict(
        host_action_bound,
        host_emitted_commit,
        emoji_ink_ok,
        backspace_ok,
        recommit_ok,
        delete_ok,
        emoji_grapheme_ok,
        mid_insert_ok,
        post_commit_esc_bs_ok,
    );
    let passed = ime_probe_passed(
        preedit_ok,
        within_field,
        preedit_visual_align_ok,
        preedit_cursor_moved,
        cancel_ok,
        commit_ok,
        retina_coord_ok,
        round_trip_ok,
        textarea_scroll_ime_ok,
    );
    json!({
        "kind": "ime_probe",
        "host_action_bound": host_action_bound,
        "host_writeback_missing": host_action_bound,
        "selected_by": selected_by,
        "field_label": field_label,
        "round_trip_verified": round_trip_verified,
        "field_bounds": field_rect,
        "ime_cursor_area": ime_area,
        "preedit_ok": preedit_ok,
        "within_field": within_field,
        "preedit_snapshot_available": preedit_snapshot_available,
        "preedit_visual_align_skipped": preedit_visual_align_skipped,
        "preedit_snapshot_error": preedit_snapshot_error,
        "preedit_visual_align_ok": preedit_visual_align_ok,
        "preedit_cursor_moved": preedit_cursor_moved,
        "cancel_ok": cancel_ok,
        "commit_ok": commit_ok,
        "backspace_ok": verified_bool(backspace_ok),
        "recommit_ok": verified_bool(recommit_ok),
        "delete_ok": verified_bool(delete_ok),
        "emoji_ink_ok": emoji_ink_ok,
        "emoji_grapheme_ok": verified_bool(emoji_grapheme_ok),
        "retina_coord_ok": retina_coord_ok,
        "mid_insert_ok": verified_bool(mid_insert_ok),
        "post_commit_esc_bs_ok": verified_bool(post_commit_esc_bs_ok),
        "textarea_tested": textarea_tested,
        "textarea_snapshot_available": textarea_snapshot_available,
        "textarea_scroll_ime_ok": textarea_scroll_ime_ok,
        "textarea_skip_reason": textarea_skip_reason,
        "after_commit_1": after_commit_1,
        "after_commit_2": after_commit_2,
        "after_del": after_del,
        "after_emoji_bs": after_emoji_bs,
        "host_emitted_commit": host_emitted_commit,
        "final_value": after_emoji_del,
        "passed": passed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::view::{DragValueScrub, NodePath, ViewId, ViewKind, ViewNode, ViewTree};

    fn make_node(id: u64, kind: ViewKind, children: Vec<ViewNode>) -> ViewNode {
        ViewNode {
            id: ViewId(id),
            identity: NodePath {
                segments: Vec::new(),
            },
            dependencies: Vec::new(),
            kind,
            accessibility: None,
            modifiers: None,
            children,
        }
    }

    fn text_field_kind(
        read_only: bool,
        disabled: bool,
        password: bool,
        scrub: Option<DragValueScrub>,
    ) -> ViewKind {
        ViewKind::TextField {
            value: String::new(),
            placeholder: String::new(),
            invalid: false,
            disabled,
            password,
            allow_reveal: false,
            change_action_id: None,
            submit_action_id: None,
            debounce_ms: None,
            read_only,
            select_stem: false,
            select_all_on_focus: false,
            scrub,
            leading_icon: None,
            autofocus: false,
            borderless: false,
        }
    }

    #[test]
    fn find_canvas_matches_exact_wildcard_and_nested_nodes() {
        let root = make_node(
            1,
            ViewKind::Canvas {
                canvas_id: "bg".to_owned(),
            },
            vec![make_node(
                2,
                ViewKind::Canvas {
                    canvas_id: "editor".to_owned(),
                },
                Vec::new(),
            )],
        );
        assert_eq!(find_canvas(&root, "bg"), Some(ViewId(1)));
        assert_eq!(find_canvas(&root, "editor"), Some(ViewId(2)));
        assert_eq!(find_canvas(&root, "*"), Some(ViewId(1)));
        assert_eq!(find_canvas(&root, "missing"), None);
    }

    #[test]
    fn is_ime_editable_text_node_filters_readonly_disabled_password_and_scrub() {
        let editable_field = make_node(1, text_field_kind(false, false, false, None), Vec::new());
        let ro_field = make_node(2, text_field_kind(true, false, false, None), Vec::new());
        let disabled_field = make_node(3, text_field_kind(false, true, false, None), Vec::new());
        let password_field = make_node(4, text_field_kind(false, false, true, None), Vec::new());
        let scrub_field = make_node(
            5,
            text_field_kind(
                false,
                false,
                false,
                Some(DragValueScrub::new(0.0, 100.0, 1.0)),
            ),
            Vec::new(),
        );
        let editable_area = make_node(
            6,
            ViewKind::TextArea {
                value: String::new(),
                placeholder: String::new(),
                height: 80,
                change_action_id: None,
                submit_action_id: None,
                read_only: false,
            },
            Vec::new(),
        );
        let ro_area = make_node(
            7,
            ViewKind::TextArea {
                value: String::new(),
                placeholder: String::new(),
                height: 80,
                change_action_id: None,
                submit_action_id: None,
                read_only: true,
            },
            Vec::new(),
        );
        let tree = ViewTree {
            version: 1,
            root: make_node(
                0,
                ViewKind::Canvas {
                    canvas_id: "root".to_owned(),
                },
                vec![
                    editable_field,
                    ro_field,
                    disabled_field,
                    password_field,
                    scrub_field,
                    editable_area,
                    ro_area,
                ],
            ),
        };
        assert!(is_ime_editable_text_node(&tree, ViewId(1)));
        assert!(!is_ime_editable_text_node(&tree, ViewId(2)));
        assert!(!is_ime_editable_text_node(&tree, ViewId(3)));
        assert!(!is_ime_editable_text_node(&tree, ViewId(4)));
        assert!(!is_ime_editable_text_node(&tree, ViewId(5)));
        assert!(is_ime_editable_text_node(&tree, ViewId(6)));
        assert!(!is_ime_editable_text_node(&tree, ViewId(7)));
        assert!(!is_ime_editable_text_node(&tree, ViewId(0)));
        assert!(!is_ime_editable_text_node(&tree, ViewId(999)));
    }

    #[test]
    fn preedit_diff_y_band_detects_accent_band_and_falls_back_on_invalid_scale() {
        let base = image::RgbaImage::from_pixel(20, 20, image::Rgba([240, 240, 240, 255]));
        assert_eq!(
            preedit_diff_y_band(&base, &base, [0.0, 0.0, 20.0, 20.0], 1.0),
            None
        );

        // Plain grayscale diff on row 4, plus accent blue underline on rows 10..=11.
        let mut during = base.clone();
        during.put_pixel(5, 4, image::Rgba([100, 100, 100, 255]));
        during.put_pixel(5, 10, image::Rgba([20, 80, 220, 255]));
        during.put_pixel(6, 11, image::Rgba([20, 80, 220, 255]));
        assert_eq!(
            preedit_diff_y_band(&during, &base, [0.0, 0.0, 10.0, 10.0], 2.0),
            Some((2, 5.0, 5.5))
        );
        // Invalid scale falls back to 1.0; out-of-bounds rect clamps cleanly.
        assert_eq!(
            preedit_diff_y_band(&during, &base, [-5.0, -5.0, 100.0, 100.0], 0.0),
            Some((2, 10.0, 11.0))
        );

        // Without accent pixels, falls back to all changed pixels.
        let mut gray_only = base.clone();
        gray_only.put_pixel(2, 6, image::Rgba([50, 50, 50, 255]));
        gray_only.put_pixel(3, 8, image::Rgba([50, 50, 50, 255]));
        assert_eq!(
            preedit_diff_y_band(&gray_only, &base, [0.0, 0.0, 20.0, 20.0], f64::NAN),
            Some((2, 6.0, 8.0))
        );
    }

    #[test]
    fn ime_field_matchers_support_exact_and_contains_on_placeholder_and_a11y_name() {
        let mut node = make_node(
            1,
            ViewKind::TextField {
                value: "20%".to_owned(),
                placeholder: "設定を検索...".to_owned(),
                invalid: false,
                disabled: false,
                password: false,
                allow_reveal: false,
                change_action_id: Some("settings_search_changed".to_owned()),
                submit_action_id: None,
                debounce_ms: None,
                read_only: false,
                select_stem: false,
                select_all_on_focus: false,
                scrub: None,
                leading_icon: None,
                autofocus: false,
                borderless: false,
            },
            Vec::new(),
        );
        assert!(matches_ime_field(&node, "設定を検索..."));
        assert!(matches_ime_field(&node, "20%"));
        assert!(!matches_ime_field(&node, "検索"));
        assert!(matches_ime_field_contains(&node, "検索"));
        assert_eq!(ime_node_label(&node), Some("設定を検索..."));

        node.accessibility = Some(ame_ui::view::AccessibilityProperties {
            name: Some("Search settings".to_owned()),
            ..Default::default()
        });
        assert!(matches_ime_field(&node, "Search settings"));
        assert!(matches_ime_field_contains(&node, "Search"));
        assert_eq!(ime_node_label(&node), Some("Search settings"));
    }
    #[test]
    fn host_action_bound_is_derived_from_view_tree_bindings() {
        let host = make_node(
            1,
            ViewKind::TextField {
                value: String::new(),
                placeholder: String::new(),
                invalid: false,
                disabled: false,
                password: false,
                allow_reveal: false,
                change_action_id: Some("query_changed".to_owned()),
                submit_action_id: None,
                debounce_ms: None,
                read_only: false,
                select_stem: false,
                select_all_on_focus: false,
                scrub: None,
                leading_icon: None,
                autofocus: false,
                borderless: false,
            },
            Vec::new(),
        );
        assert!(is_host_action_bound_node(&host));

        let mut bound = host.clone();
        if let ViewKind::TextField {
            change_action_id, ..
        } = &mut bound.kind
        {
            *change_action_id = Some("__ame_binding_update_query".to_owned());
        }
        assert!(!is_host_action_bound_node(&bound));

        if let ViewKind::TextField {
            change_action_id, ..
        } = &mut bound.kind
        {
            *change_action_id = None;
        }
        assert!(!is_host_action_bound_node(&bound));
    }

    #[test]
    fn broken_writeback_fails_round_trip_when_not_host_action_bound() {
        assert!(!round_trip_verdict(
            false, true, true, false, false, false, false, false, false
        ));
        assert!(!round_trip_verdict(
            true, false, true, false, false, false, false, false, false
        ));
        assert!(round_trip_verdict(
            false, true, true, true, true, true, true, true, true
        ));
        assert!(round_trip_verdict(
            true, true, true, false, false, false, false, false, false
        ));
    }

    #[test]
    fn non_growing_or_unfocusable_textarea_fails_scroll_ime_check() {
        assert_eq!(
            textarea_attempt_result(false, false),
            (false, Some("offscreen_or_unfocusable"))
        );
        assert_eq!(
            textarea_attempt_result(true, false),
            (false, Some("content_did_not_grow"))
        );
        assert_eq!(textarea_attempt_result(true, true), (true, None));

        assert!(!ime_probe_passed(
            true, true, true, true, true, true, true, true, false
        ));
        assert!(!ime_probe_passed(
            true, true, false, true, true, true, true, true, true
        ));
        assert!(ime_probe_passed(
            true, true, true, true, true, true, true, true, true
        ));
    }
}
