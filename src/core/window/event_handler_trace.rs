//! Inert-by-default native keyboard trace hook (see `AME_DEBUG_KEYS`).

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
    use std::io::Write;
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "AME_DEBUG_KEYS: {line}");
    let _ = stderr.flush();
}

