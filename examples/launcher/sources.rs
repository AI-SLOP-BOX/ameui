//! Command-source and persistence wiring split out of `launcher.rs` so the
//! example stays under its 800-line cap. No view code and no engine code here:
//! this module only adapts the pure launcher modules into app startup state.
//!
//! Clock reads live in this (host) layer on purpose — the pure modules take
//! caller-supplied millisecond timestamps. The startup clipboard capture and
//! app-icon asset collection are host concerns too, so they are wired here.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use ame_ui::{
    asset::AssetStore,
    launcher_actions::LauncherAction,
    launcher_app_icons::{fill_asset_store, icon_key},
    launcher_clipboard::{capture_into, CaptureResult, ClipboardHistory, MockClipboardBackend},
    launcher_clipboard_host::capture_now,
    launcher_filesystem::{merge_into, scan_applications},
    launcher_frecency::FrecencyStore,
    launcher_model::{ActionKind, Command, LauncherModel, RankedCommand},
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

/// Startup model: the twelve demo commands are registered first (they keep
/// their ids and stay searchable), then real installed applications (macOS
/// `.app` bundles / Linux `.desktop` entries) are merged by stable id, then
/// clipboard paste commands under their own `Clipboard` category. Registration
/// order is only a fallback now — the empty-query ranking below leads with
/// real apps, so demos no longer crowd out installed applications.
pub(crate) fn build_model(clipboard: &ClipboardHistory, max_results: usize) -> LauncherModel {
    let mut model = LauncherModel::with_max_results(commands(), max_results);
    merge_into(&mut model, scan_applications());
    merge_into(&mut model, clipboard.as_commands(max_results));
    model
}

/// A command came from the real filesystem scan. `launcher_filesystem` tags
/// those with the `Applications` category and `LaunchApp` action; the twelve
/// demos use `App`, so the two groups never collide.
pub(crate) fn is_real_app(command: &Command) -> bool {
    command.category == "Applications" && command.action == ActionKind::LaunchApp
}

/// Results for one query.
///
/// Non-empty queries keep the model's fuzzy scorer (query-time frecency was
/// already folded into its recency list by the host's `boost_model`). Empty
/// queries instead lead with real applications ordered by persisted frecency
/// score descending, ties broken by registration/scan order; demos and
/// clipboard commands follow in recency order, then registration order.
pub(crate) fn rank_commands(
    model: &LauncherModel,
    frecency: &FrecencyStore,
    now: i64,
    text: &str,
) -> Vec<RankedCommand> {
    if !text.trim().is_empty() {
        return model.search(text);
    }
    let max = model.max_results();
    let allows = |command: &Command| {
        model
            .category_filter()
            .map_or(true, |filter| command.category.eq_ignore_ascii_case(filter))
    };
    let mut results: Vec<RankedCommand> = Vec::with_capacity(max);
    let mut seen: Vec<&str> = Vec::new();

    let mut apps: Vec<(usize, i64, &Command)> = model
        .commands()
        .enumerate()
        .filter(|(_, command)| allows(command) && is_real_app(command))
        .map(|(index, command)| (index, frecency.score(&command.id, now), command))
        .collect();
    apps.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
    for (_, score, command) in apps {
        if results.len() >= max {
            break;
        }
        seen.push(command.id.as_str());
        results.push(RankedCommand { command: command.clone(), score: score as i32 });
    }

    // Recently used non-app commands keep their recency order, then the rest
    // fall back to registration order so a first launch is never blank.
    let mut ids: Vec<&str> = model.recent_ids().iter().map(String::as_str).collect();
    ids.extend(model.commands().map(|command| command.id.as_str()));
    for id in ids {
        if results.len() >= max {
            break;
        }
        if seen.contains(&id) {
            continue;
        }
        let Some(command) = model.commands().find(|command| command.id == id) else {
            continue;
        };
        if !allows(command) || is_real_app(command) {
            continue;
        }
        seen.push(id);
        results.push(RankedCommand { command: command.clone(), score: 0 });
    }
    results
}

/// Map a command to a validated, shell-free request. App commands use a real
/// `open -a`; everything else is a harmless `echo` stand-in. Moved here from
/// `launcher.rs` so the app module has room for host wiring.
pub(crate) fn action_for(command: &Command) -> LauncherAction {
    match command.action {
        ActionKind::LaunchApp => LauncherAction::LaunchApp {
            program: "open".to_owned(),
            args: vec!["-a".to_owned(), command.title.clone()],
        },
        _ => LauncherAction::Custom {
            program: "echo".to_owned(),
            args: vec![format!("{} :: {}", command.action.as_str(), command.title)],
        },
    }
}

// ---------------------------------------------------------------------------
// Startup clipboard: real OS capture first, mock seed as the fallback.
// ---------------------------------------------------------------------------

/// The history plus the in-memory backend kept alive as the fallback seam.
/// `backend_name` is `"os"` only when a real snapshot was actually appended;
/// otherwise it is `"mock"`.
pub(crate) struct ClipboardSeed {
    pub history: ClipboardHistory,
    pub backend: MockClipboardBackend,
    pub backend_name: &'static str,
}

/// The mock backend instance reused by every fallback path.
pub(crate) fn mock_backend() -> MockClipboardBackend {
    MockClipboardBackend::with_current("copied from the mock clipboard")
}

/// Three representative demo entries, pinned at id 1. No backend capture yet:
/// the fourth entry is added by `startup_clipboard` from whichever backend won.
pub(crate) fn seed_history() -> ClipboardHistory {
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
    history
}

/// Pure backend-selection rule, pinned by tests: an OS capture counts only
/// when it appended a *new* entry. `Empty` and a dedupe (same id reused) both
/// mean the host must fall back to the mock backend.
pub(crate) fn choose_clipboard_backend(
    before: usize,
    after: usize,
    result: CaptureResult,
) -> &'static str {
    if after > before && matches!(result, CaptureResult::Stored { .. }) {
        "os"
    } else {
        "mock"
    }
}

/// Try the real OS clipboard once at startup. On success the fourth paste
/// command comes from the OS; on any failure (unavailable, empty, deduped) the
/// original mock seed is used instead, so the demo table always has four
/// entries and `state_json` keys stay stable.
pub(crate) fn startup_clipboard() -> ClipboardSeed {
    let now = now_ms().max(0) as u64;
    let mut history = seed_history();
    let before = history.len();
    let result = capture_now(&mut history, now);
    if choose_clipboard_backend(before, history.len(), result) == "os" {
        return ClipboardSeed {
            history,
            backend: mock_backend(),
            backend_name: "os",
        };
    }
    seed_clipboard()
}

/// The original pure-mock seed (three samples + one captured snapshot). Kept
/// as the explicit fallback and as a deterministic fixture for tests.
pub(crate) fn seed_clipboard() -> ClipboardSeed {
    let mut history = seed_history();
    let backend = mock_backend();
    let _captured = capture_into(&mut history, &backend, now_ms().max(0) as u64);
    ClipboardSeed { history, backend, backend_name: "mock" }
}

// ---------------------------------------------------------------------------
// App icons: stable asset keys plus the optional rasterization bridge.
// ---------------------------------------------------------------------------

/// Stable asset id for one scanned app command.
///
/// On macOS/Windows `launcher_filesystem` puts the `.app`/`.lnk` path in the
/// subtitle, so `launcher_app_icons::icon_key` derives the `appicon-` key from
/// it. Linux `.desktop` subtitles hold `"Icon · Exec"` (no path recoverable),
/// so the command's own `stable_command_id` is used verbatim and rasterization
/// is skipped for that entry. On macOS `fill_asset_store` rasterizes the real
/// icon and stores a PNG under this key; on other hosts it is a stub and the
/// glyph tile remains the visible fallback.
pub(crate) fn icon_key_for_command(command: &Command) -> String {
    let subtitle = command.subtitle.trim();
    let path_like = (subtitle.contains('/') || subtitle.contains('\\'))
        && (subtitle.starts_with('/')
            || subtitle.starts_with('\\')
            || subtitle.ends_with(".app")
            || subtitle.ends_with(".desktop")
            || subtitle.ends_with(".lnk"));
    if path_like { icon_key(subtitle) } else { command.id.clone() }
}

/// Build `command id -> asset id` plus the recoverable paths worth rasterizing.
pub(crate) fn icon_index(apps: &[Command]) -> (HashMap<String, String>, Vec<String>) {
    let mut keys = HashMap::new();
    let mut paths = Vec::new();
    for command in apps {
        let key = icon_key_for_command(command);
        if key.starts_with("appicon-") {
            paths.push(command.subtitle.trim().to_owned());
        }
        keys.insert(command.id.clone(), key);
    }
    (keys, paths)
}

/// Insert every loadable icon and return the count persisted by
/// `launcher_app_icons::fill_asset_store`. On macOS this is the count of real
/// app icons rasterized at startup; elsewhere the loader is a stub and it is 0.
pub(crate) fn load_app_icons(paths: &[String], store: &mut AssetStore) -> usize {
    fill_asset_store(paths, store, 64)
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

#[cfg(test)]
mod launcher_tests {
    use super::*;
    use ame_ui::{
        app::App,
        event::{ActionValue, AmeEvent, KeyModifiers},
        launcher_calculator::quick_answer,
        view::ViewId,
    };
    use crate::{LauncherApp, MAX_RESULTS};
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    /// Isolated recents + frecency files so parallel tests cannot pollute each
    /// other (or a previous process's persisted history).
    fn test_app() -> LauncherApp {
        let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ameui-launcher-example-{}-{id}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(frecency_path_for(&path));
        LauncherApp::with_recents_path(path)
    }

    fn key(app: &mut LauncherApp, name: &str) {
        app.on_event(&AmeEvent::Key {
            key: format!("Named({name})"),
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
        });
    }

    /// Raw printable key as `event.rs` emits it: `Key::Character(text) => text`.
    fn raw_key(app: &mut LauncherApp, key: &str) {
        app.on_event(&AmeEvent::Key {
            key: key.to_owned(),
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
        });
    }

    #[test]
    fn search_filters_and_selection_is_clamped() {
        let mut app = test_app();
        assert_eq!(app.results().len(), MAX_RESULTS);
        let total = app.state_json("command_count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        app.on_event(&AmeEvent::TextFieldChanged(ViewId(1), "file".to_owned()));
        let count = app.results().len();
        // Real installed apps add fuzzy matches on some hosts, so assert the
        // filtering property (fewer than the full command set) rather than a
        // fixed result count tied to the 12-command demo table.
        assert!(count > 0 && count < total, "file query count={count} total={total}");
        assert_eq!(
            app.state_json("selected_index"),
            Some(serde_json::json!(0))
        );
        key(&mut app, "ArrowUp");
        assert_eq!(app.input.selected(), count - 1);
        key(&mut app, "ArrowDown");
        assert_eq!(app.input.selected(), 0);
    }

    #[test]
    fn enter_and_actions_open_the_selected_command() {
        let mut app = test_app();
        // Empty query leads with real apps; Enter must open whatever is selected.
        let selected = app.results().first().expect("results").command.id.clone();
        key(&mut app, "Enter");
        assert_eq!(app.last_action, selected);
        // Filter to the demo Action category so the calculator is in range.
        app.set_query("action:".to_owned());
        app.on_event(&AmeEvent::ActionInvoked {
            target: ViewId(2),
            action_id: "launcher.open".to_owned(),
            value: Some(ActionValue::Text("action.calculate".to_owned())),
        });
        assert_eq!(app.last_action, "action.calculate");
        app.set_query(String::new());
        assert_eq!(
            app.state_json("query"),
            Some(serde_json::json!(String::new()))
        );
    }

    #[test]
    fn view_tree_builds_and_exposes_expected_labels() {
        let mut app = test_app();
        let default = serde_json::to_string(&app.view().build().expect("view builds").tree)
            .expect("tree serializes");
        for label in [
            "Search apps, files, actions…",
            "↑↓ navigate",
            "↵ open",
            "esc hide",
            "launcher.open",
            "QUICK LOOK",
        ] {
            assert!(default.contains(label), "missing visible label: {label}");
        }
        // The first category caption is "Applications" on hosts with scanned
        // apps, otherwise one of the demo categories.
        let has_apps = app.state_json("real_app_count").and_then(|v| v.as_u64()).unwrap_or(0) > 0;
        assert!(default.contains(if has_apps { "Applications" } else { "File" }));
        app.set_query("file:".to_owned());
        let files = serde_json::to_string(&app.view().build().expect("files view builds").tree)
            .expect("tree serializes");
        assert!(files.contains("File"), "File caption must survive filtering");
        app.set_query("action:".to_owned());
        let actions = serde_json::to_string(&app.view().build().expect("actions view builds").tree)
            .expect("tree serializes");
        assert!(actions.contains("Action"), "Action caption must survive filtering");
    }

    #[test]
    fn escape_requests_exit_and_state_is_observable() {
        let mut app = test_app();
        assert!(!app.exit_requested());
        key(&mut app, "Escape");
        assert!(app.exit_requested());
        let state = app.state_json("launcher").unwrap();
        assert_eq!(state["result_count"], serde_json::json!(MAX_RESULTS));
        assert_eq!(state["hidden"], serde_json::json!(true));
    }

    #[test]
    fn live_gating_defaults_to_dry_run_and_preview_title_is_exposed() {
        let mut app = test_app();
        // Narrow to the demo App category so Terminal is the selected row even
        // when real applications lead the unfiltered empty query.
        app.set_query("app:".to_owned());
        let expected = if std::env::var("AME_LAUNCHER_LIVE").as_deref() == Ok("1") {
            "live"
        } else {
            "dry-run"
        };
        assert_eq!(app.state_json("backend"), Some(serde_json::json!(expected)));

        let title = app.state_json("preview_title").unwrap();
        assert_eq!(title.as_str().unwrap(), commands()[0].title);

        key(&mut app, "Enter");
        assert_eq!(app.last_action, commands()[0].id);
        let state = app.state_json("launcher").unwrap();
        assert_eq!(state["backend"], serde_json::json!(expected));
        assert!(state["preview_title"].as_str().unwrap().ends_with("Terminal"));
        assert!(!state["frecency_top"].as_array().unwrap().is_empty());
        if expected == "dry-run" {
            assert_eq!(app.mock_backend.execution_count(), 1);
            let executions = app.mock_backend.executions();
            assert_eq!(executions[0].program, "open");
            assert!(executions[0].args.iter().any(|arg| arg == "Terminal"));
        }
    }

    #[test]
    fn printable_keys_update_query_without_textfield_focus() {
        let mut app = test_app();
        raw_key(&mut app, "s");
        raw_key(&mut app, "e");
        assert_eq!(app.state_json("query"), Some(serde_json::json!("se")));
        assert_eq!(app.state_json("selected_index"), Some(serde_json::json!(0)));
        let results = app.results();
        // With real apps merged in, "se" may score differently per host; assert
        // the invariant (filtered, non-empty, bounded) not a fixed demo row.
        let total = app.state_json("command_count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        assert!(!results.is_empty() && results.len() <= MAX_RESULTS && results.len() < total);
        assert_eq!(
            app.state_json("result_count"),
            Some(serde_json::json!(results.len()))
        );
    }

    #[test]
    fn real_applications_merge_into_the_model() {
        let app = test_app();
        let count = app.state_json("command_count").unwrap().as_u64().unwrap();
        let scanned = ame_ui::launcher_filesystem::scan_applications().len();
        if scanned > 0 {
            assert!(count > 12, "expected real apps to be merged, got {count} commands");
            // The empty query must open on a real app, never a demo row.
            let demos = commands();
            let demo_ids: Vec<&str> = demos.iter().map(|command| command.id.as_str()).collect();
            let first = app.results().first().expect("results").command.clone();
            assert!(
                !demo_ids.contains(&first.id.as_str()),
                "empty query led with a demo command: {}", first.id
            );
        } else {
            assert!(count >= 12, "demo commands must always be present");
        }
        // Three seeded samples + one startup capture (real OS or mock fallback).
        assert_eq!(app.state_json("clipboard_count"), Some(serde_json::json!(4)));
        assert!(app.clipboard_backend.current_value().is_some());
    }

    #[test]
    fn frecency_orders_real_apps_on_empty_query() {
        let mut app = test_app();
        let apps = ame_ui::launcher_filesystem::scan_applications();
        if apps.len() < 2 {
            return; // nothing to order on a host without scanned apps
        }
        let target = apps.last().unwrap().id.clone(); // last in scan/title order
        app.frecency.record(target.as_str(), now_ms());
        let first = app.results().first().expect("results").command.id.clone();
        assert_eq!(first, target, "highest-frecency app must lead the empty query");
    }

    #[test]
    fn state_json_reports_scanned_real_app_count() {
        let app = test_app();
        let scanned = ame_ui::launcher_filesystem::scan_applications().len();
        let reported = app.state_json("real_app_count").and_then(|v| v.as_u64()).unwrap_or(0);
        assert_eq!(reported as usize, scanned, "real_app_count must match the scan");
        if scanned > 0 {
            assert!(reported > 0, "real_app_count must be positive when apps were scanned");
        }
        let snapshot = app.state_json("launcher").unwrap();
        assert_eq!(snapshot["real_app_count"], serde_json::json!(reported));
    }

    #[test]
    fn clipboard_prefix_lists_paste_commands() {
        let mut app = test_app();
        app.set_query("clipboard:".to_owned());
        let results = app.results();
        assert_eq!(results.len(), 4);
        assert!(results.iter().all(|ranked| ranked.command.category == "Clipboard"));
    }

    #[test]
    fn quick_answer_surfaces_in_calc_answer() {
        assert_eq!(quick_answer("2+2").as_deref(), Some("4"));
        let mut app = test_app();
        app.set_query("2+2".to_owned());
        assert_eq!(app.state_json("calc_answer"), Some(serde_json::json!("4")));
        let tree = serde_json::to_string(&app.view().build().expect("calc view builds").tree)
            .expect("tree serializes");
        assert!(tree.contains("= 4"), "calculator answer must lead the results");
    }

    #[test]
    fn global_hotkey_resets_the_palette() {
        let mut app = test_app();
        app.set_query("safari".to_owned());
        key(&mut app, "Escape");
        App::on_global_hotkey(&mut app, 7);
        assert_eq!(app.state_json("query"), Some(serde_json::json!(String::new())));
        assert_eq!(app.state_json("hidden"), Some(serde_json::json!(false)));
        assert_eq!(app.state_json("selected_index"), Some(serde_json::json!(0)));
    }

    // ---- new wiring pins -------------------------------------------------

    #[test]
    fn window_config_centers_the_launcher() {
        let app = test_app();
        let config = app.window_config();
        assert_eq!(config.placement, ame_ui::app::WindowPlacement::Center);
        assert_eq!(config.width, 820.0);
        assert_eq!(config.height, 640.0);
    }

    #[test]
    fn clipboard_backend_selection_prefers_os_and_falls_back_to_mock() {
        let app = test_app();
        let name = app.state_json("clipboard_backend")
            .and_then(|value| value.as_str().map(str::to_owned))
            .expect("clipboard_backend key is present");
        assert!(name == "os" || name == "mock", "unexpected backend: {name}");
        assert_eq!(app.state_json("clipboard_count"), Some(serde_json::json!(4)));
        assert!(app.clipboard_backend.current_value().is_some());
        let snapshot = app.state_json("launcher").unwrap();
        assert_eq!(snapshot["clipboard_backend"], serde_json::json!(name));

        // Pure rule: only a newly appended stored entry means "os".
        assert_eq!(
            choose_clipboard_backend(3, 4, CaptureResult::Stored { id: 4, redacted: false }),
            "os"
        );
        assert_eq!(choose_clipboard_backend(3, 3, CaptureResult::Empty), "mock");
        // A deduped capture reuses an id and must not report a real backend.
        assert_eq!(
            choose_clipboard_backend(3, 3, CaptureResult::Stored { id: 1, redacted: false }),
            "mock"
        );
    }

    #[test]
    fn real_apps_have_stable_icon_keys_and_views_request_them() {
        let mut app = test_app();
        let real: Vec<Command> = app.model.commands().filter(|command| is_real_app(command)).cloned().collect();
        let reported = app.state_json("real_app_count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        assert_eq!(real.len(), reported);
        for command in &real {
            let key = app.icon_keys.get(&command.id).expect("every real app has an icon key");
            assert!(!key.is_empty());
            assert!(key.starts_with("appicon-") || key == &command.id, "unexpected key: {key}");
        }
        assert_eq!(app.state_json("icon_count"), Some(serde_json::json!(app.icon_count)));

        // Rasterization currently yields no pixels on this host, so inject a
        // stand-in asset to prove the row requests the key when one exists.
        if let Some(command) = real.first() {
            let key = app.icon_keys[&command.id].clone();
            let asset_key = ame_ui::asset::AssetKey::new(key.clone(), 1).unwrap();
            let data = ame_ui::asset::AssetData::new(
                ame_ui::asset::AssetMime::Png, vec![1_u8, 2, 3, 4]).unwrap();
            app.assets.insert(asset_key, Ok(data));
            let built = app.view().build().expect("icon view builds");
            assert!(
                built.tree.asset_keys().iter().any(|candidate| candidate.id == key),
                "view must request the injected icon asset"
            );
        }
    }

    #[test]
    fn icon_index_and_load_app_icons_agree_on_the_exact_asset_key() {
        // A real-app command's subtitle carries the `.app` path; `icon_index`
        // and `fill_asset_store` must derive the very same `appicon-` key at
        // revision 1, otherwise the renderer's `AssetKey` lookup misses and
        // the tile falls back to the placeholder (a black square).
        let path = "/Applications/Safari.app";
        let command = Command::new("app.safari.pin", "Safari")
            .subtitle(path)
            .category("Applications")
            .action(ActionKind::LaunchApp);
        let (keys, paths) = icon_index(&[command.clone()]);
        let key = keys.get(&command.id).expect("icon key for real app").clone();
        assert_eq!(key, icon_key(path), "icon_index must use icon_key normalization");
        assert_eq!(paths, vec![path.to_owned()]);

        let mut store = AssetStore::default();
        let count = load_app_icons(&paths, &mut store);
        let asset_key = ame_ui::asset::AssetKey::new(key.clone(), 1).unwrap();
        if count > 0 {
            assert!(
                store.get(&asset_key).is_some(),
                "the row's key must match the stored icon key at revision 1"
            );
        }
        #[cfg(target_os = "macos")]
        assert!(count > 0, "a real macOS app must yield at least one icon asset");
    }

    #[test]
    fn app_asset_store_publishes_icons_to_the_renderer() {
        // Regression pin for the original bug: the window runtime resolves
        // `View::AssetImage` against `App::asset_store()`, not against a private
        // field. Without the override the trait default returns an empty store
        // and every icon tile paints as a black placeholder.
        let mut app = test_app();
        let real: Vec<Command> = app
            .model
            .commands()
            .filter(|command| is_real_app(command))
            .cloned()
            .collect();
        let Some(command) = real.first() else { return; };
        let key = app.icon_keys[&command.id].clone();
        let asset_key = ame_ui::asset::AssetKey::new(key, 1).unwrap();
        let data = ame_ui::asset::AssetData::new(
            ame_ui::asset::AssetMime::Png,
            vec![0x89, b'P', b'N', b'G'],
        )
        .unwrap();
        app.assets.insert(asset_key.clone(), Ok(data));
        let store = App::asset_store(&app);
        assert!(
            store.get(&asset_key).is_some(),
            "App::asset_store() must expose the filled store to the renderer"
        );
    }

    #[test]
    fn selection_pill_offset_is_clamped_to_one_row() {
        let mut anim = ame_ui::launcher_pill_anim::PillAnimator::new(crate::ui::ROW_HEIGHT as f64);
        anim.set_target_index(3);
        let raw = anim.current_y();
        assert_eq!(raw, -(3.0 * crate::ui::ROW_HEIGHT as f64));
        let clamped = raw.clamp(-(crate::ui::ROW_HEIGHT as f64), crate::ui::ROW_HEIGHT as f64);
        assert_eq!(clamped, -(crate::ui::ROW_HEIGHT as f64));
        anim.advance_ms(16.0);
        assert!(anim.current_y() > raw, "the offset must glide toward zero");
    }
}
