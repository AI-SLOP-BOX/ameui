//! Inert-by-default native keyboard and IME trace hooks (`AME_DEBUG_KEYS`, `AME_DEBUG_IME`).

use super::*;

/// Inert-by-default trace hook for native keyboard delivery. Set
/// `AME_DEBUG_KEYS=1` to print every key / text event that reaches the engine
/// to stderr. This proves whether a synthetic key press (e.g. from
/// `osascript`) actually made it into `App::on_event`, which an `osascript`
/// exit code alone cannot prove.
pub(crate) fn trace_key_event(event: &AmeEvent) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("AME_DEBUG_KEYS").is_some()) {
        return;
    }
    let line = match event {
        AmeEvent::Key {
            key,
            pressed,
            repeat,
            modifiers,
        } => format!(
            "Key key={key:?} pressed={pressed} repeat={repeat} modifiers={modifiers:?}"
        ),
        AmeEvent::TextInput(text) => format!("TextInput text={text:?}"),
        AmeEvent::ImeCommit(text) => format!("ImeCommit text={text:?}"),
        _ => return,
    };
    write_trace_line("AME_DEBUG_KEYS", &line);
}

fn ime_trace_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("AME_DEBUG_IME").is_some())
}

fn write_trace_line(prefix: &str, payload: &str) {
    use std::io::Write;
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{prefix}: {payload}");
    let _ = stderr.flush();
}

pub(crate) fn format_ime_allowed_json(allowed: bool, source: &str) -> String {
    serde_json::json!({
        "kind": "ime_allowed",
        "allowed": allowed,
        "source": source,
    })
    .to_string()
}

pub(crate) fn format_ime_cursor_area_json(x: f64, y: f64, width: f64, height: f64) -> String {
    serde_json::json!({
        "kind": "ime_cursor_area",
        "x": x,
        "y": y,
        "width": width,
        "height": height,
    })
    .to_string()
}

pub(crate) fn format_ime_event_json(ime: &winit::event::Ime) -> String {
    match ime {
        winit::event::Ime::Enabled => serde_json::json!({
            "kind": "ime_event",
            "phase": "enabled",
        })
        .to_string(),
        winit::event::Ime::Disabled => serde_json::json!({
            "kind": "ime_event",
            "phase": "disabled",
        })
        .to_string(),
        winit::event::Ime::Preedit(text, cursor_range) => serde_json::json!({
            "kind": "ime_event",
            "phase": "preedit",
            "text": text,
            "cursor_range": cursor_range.map(|(start, end)| [start, end]),
        })
        .to_string(),
        winit::event::Ime::Commit(text) => serde_json::json!({
            "kind": "ime_event",
            "phase": "commit",
            "text": text,
        })
        .to_string(),
    }
}

pub(crate) fn trace_ime_allowed(allowed: bool, source: &str) {
    if !ime_trace_enabled() {
        return;
    }
    write_trace_line("AME_DEBUG_IME", &format_ime_allowed_json(allowed, source));
}

pub(crate) fn trace_ime_cursor_area(x: f64, y: f64, width: f64, height: f64) {
    if !ime_trace_enabled() {
        return;
    }
    write_trace_line(
        "AME_DEBUG_IME",
        &format_ime_cursor_area_json(x, y, width, height),
    );
}

pub(crate) fn trace_ime_event(ime: &winit::event::Ime) {
    if !ime_trace_enabled() {
        return;
    }
    write_trace_line("AME_DEBUG_IME", &format_ime_event_json(ime));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ime_trace_formats_allowed_cursor_area_and_ime_events_as_json() {
        let allowed = format_ime_allowed_json(true, "text");
        let allowed_val: serde_json::Value = serde_json::from_str(&allowed).expect("valid json");
        assert_eq!(allowed_val["kind"], "ime_allowed");
        assert_eq!(allowed_val["allowed"], true);
        assert_eq!(allowed_val["source"], "text");

        let area = format_ime_cursor_area_json(120.5, 64.0, 2.0, 24.0);
        let area_val: serde_json::Value = serde_json::from_str(&area).expect("valid json");
        assert_eq!(area_val["kind"], "ime_cursor_area");
        assert_eq!(area_val["x"], 120.5);
        assert_eq!(area_val["y"], 64.0);
        assert_eq!(area_val["width"], 2.0);
        assert_eq!(area_val["height"], 24.0);

        let preedit =
            format_ime_event_json(&winit::event::Ime::Preedit("にほん".into(), Some((0, 9))));
        let preedit_val: serde_json::Value = serde_json::from_str(&preedit).expect("valid json");
        assert_eq!(preedit_val["kind"], "ime_event");
        assert_eq!(preedit_val["phase"], "preedit");
        assert_eq!(preedit_val["text"], "にほん");
        assert_eq!(preedit_val["cursor_range"], serde_json::json!([0, 9]));

        let commit = format_ime_event_json(&winit::event::Ime::Commit("日本".into()));
        let commit_val: serde_json::Value = serde_json::from_str(&commit).expect("valid json");
        assert_eq!(commit_val["phase"], "commit");
        assert_eq!(commit_val["text"], "日本");
    }
}
