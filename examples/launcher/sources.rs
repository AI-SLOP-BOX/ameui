//! Command-source and persistence wiring split out of `launcher.rs` so the
//! example stays under its 800-line cap. No view code and no engine code here:
//! this module only adapts the pure launcher modules into app startup state.
//!
//! Clock reads live in this (host) layer on purpose — the pure modules take
//! caller-supplied millisecond timestamps.

use std::{path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

use ame_ui::{
    launcher_clipboard::{capture_into, ClipboardHistory, MockClipboardBackend},
    launcher_filesystem::{merge_into, scan_applications},
    launcher_frecency::FrecencyStore,
    launcher_model::{ActionKind, Command, LauncherModel},
};

/// Wall clock in milliseconds since the Unix epoch. Only this host example
/// reads the clock; every pure module receives the value as an argument.
pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Build the local command table with searchable keywords, icon glyphs and
/// action tags. `"file"`/`"action"`/`"app"` are keywords as well as category
/// labels, so the pure model's matcher (which does not score `category`) can
/// still answer those queries.
pub(crate) fn commands() -> Vec<Command> {
    vec![
        Command::new("open.terminal", "Terminal").subtitle("Open a new shell in ~/Projects")
            .category("App").keywords(["app", "shell", "console"])
            .icon('⌘').action(ActionKind::LaunchApp).weight(4),
        Command::new("open.browser", "Browser").subtitle("Search the web")
            .category("App").keywords(["app", "web", "internet"])
            .icon('🌐').action(ActionKind::LaunchApp),
        Command::new("open.editor", "Code Editor").subtitle("Open the AmeUI workspace")
            .category("App").keywords(["app", "code", "ide"])
            .icon('⌨').action(ActionKind::LaunchApp),
        Command::new("open.mail", "Mail").subtitle("Check your inbox")
            .category("App").keywords(["app", "email", "inbox"])
            .icon('✉').action(ActionKind::LaunchApp),
        Command::new("file.readme", "README.md").subtitle("Documents / AmeUI / README.md")
            .category("File").keywords(["file", "doc", "readme"])
            .icon('📄').action(ActionKind::OpenFile),
        Command::new("file.requests", "リクエスト.md").subtitle("Documents / AmeUI / リクエスト.md")
            .category("File").keywords(["file", "doc", "request"])
            .icon('📝').action(ActionKind::OpenFile),
        Command::new("file.cargo", "Cargo.toml").subtitle("Documents / AmeUI / Cargo.toml")
            .category("File").keywords(["file", "manifest", "rust"])
            .icon('⚙').action(ActionKind::OpenFile),
        Command::new("action.calculate", "Calculator").subtitle("Type an expression, then press ↵")
            .category("Action").keywords(["action", "math", "calc"])
            .icon('∑').action(ActionKind::RunScript),
        Command::new("action.screenshot", "Take Screenshot").subtitle("Capture the focused window")
            .category("Action").keywords(["action", "capture", "screen"])
            .icon('📷').action(ActionKind::Custom),
        Command::new("action.clipboard", "Clear Clipboard")
            .subtitle("Discard the current clipboard contents")
            .category("Action").keywords(["action", "paste", "clip"])
            .icon('✂').action(ActionKind::Custom),
        Command::new("action.lock", "Lock Screen").subtitle("Return to the login window")
            .category("Action").keywords(["action", "security", "login"])
            .icon('🔒').action(ActionKind::SystemSetting),
        Command::new("action.settings", "System Settings")
            .subtitle("Open appearance and keyboard settings")
            .category("Action").keywords(["action", "preferences", "config"])
            .icon('⚙').action(ActionKind::SystemSetting),
    ]
}

/// Startup model: the twelve demo commands are registered first so the empty
/// query keeps its familiar, stable order, then real installed applications
/// (macOS `.app` bundles / Linux `.desktop` entries) are merged by stable id.
/// Clipboard paste commands come last, under their own `Clipboard` category.
pub(crate) fn build_model(clipboard: &ClipboardHistory, max_results: usize) -> LauncherModel {
    let mut model = LauncherModel::with_max_results(commands(), max_results);
    merge_into(&mut model, scan_applications());
    merge_into(&mut model, clipboard.as_commands(max_results));
    model
}

/// The history and the in-memory backend used to seed it. The real OS clipboard
/// is intentionally left as a residual — this demo uses `MockClipboardBackend`.
pub(crate) struct ClipboardSeed {
    pub history: ClipboardHistory,
    pub backend: MockClipboardBackend,
}

/// Seed a few representative entries, then capture one snapshot through the
/// mock backend so `capture_into` is exercised in the live app too.
pub(crate) fn seed_clipboard() -> ClipboardSeed {
    let now = now_ms().max(0) as u64;
    let mut history = ClipboardHistory::new();
    for (index, text) in [
        "meeting notes: ship the launcher",
        "https://example.com/docs/ameui",
        "cargo test --example launcher",
    ]
    .into_iter()
    .enumerate()
    {
        history.push(text, now.saturating_sub(index as u64 * 60_000));
    }
    history.pin(1);

    let backend = MockClipboardBackend::with_current("copied from the mock clipboard");
    let _captured = capture_into(&mut history, &backend, now);
    ClipboardSeed { history, backend }
}

/// Derive the frecency sidecar path from the recents file path, so tests that
/// use an isolated recents file also get an isolated frecency file.
pub(crate) fn frecency_path_for(path: &Path) -> PathBuf {
    let mut sidecar = path.to_owned();
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("ameui-launcher");
    sidecar.set_file_name(format!("{name}.frecency.json"));
    sidecar
}

/// Missing or corrupt files degrade to an empty store; persistence is always
/// best-effort and never allowed to break the UI.
pub(crate) fn load_frecency(path: &Path) -> FrecencyStore {
    match std::fs::read_to_string(path) {
        Ok(json) => FrecencyStore::from_json_or_empty(&json),
        Err(_) => FrecencyStore::default(),
    }
}

pub(crate) fn save_frecency(store: &FrecencyStore, path: &Path) {
    let _ = std::fs::write(path, store.to_json());
}
