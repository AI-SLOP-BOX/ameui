//! A daily-usable, Raycast-style launcher built only from Ame UI's public
//! Rust application and view APIs.
//!
//! Run with: `cargo run --example launcher`
//!
//! This example wires the launcher slices together:
//! * `launcher_model`      — fuzzy ranking, recents boost, category filter.
//! * `launcher_filesystem` — real installed apps merged into the command table.
//! * `launcher_frecency`   — persisted frequency + recency ranking.
//! * `launcher_calculator` — inline answers for arithmetic and conversions.
//! * `launcher_clipboard`  — `clipboard:` paste history (mock backend in demo).
//! * `launcher_input`      — keyboard navigation state machine.
//! * `launcher_theme`      — `raycast_dark()` tokens mapped onto paint colors.
//! * `launcher_recents`    — `FileRecentStore` persistence at a temp path.
//! * `launcher_preview`    — right-side Quick Look pane for the selected row.
//! * `launcher_actions`    — validated, shell-free command execution.
//!
//! The engine installs the Option+Space global hotkey on macOS; pressing it
//! calls `LauncherApp::on_global_hotkey`, which resets the palette to a clean
//! state and records the previously highlighted command as a soft use.
//!
//! LIVE ACTION GATING (important for automated runs):
//! Enter / row click executes the selected command through
//! `launcher_actions::DesktopActionBackend` ONLY when the environment variable
//! `AME_LAUNCHER_LIVE=1` is set at process start. By default — and in every
//! headless/E2E run — a `MockActionBackend` is used instead. It validates and
//! records the exact request but never spawns a process, so automation can
//! never launch an app. `state_json("backend")` reports `"live"` or
//! `"dry-run"`; `state_json("last_action")` records the command id.
//!
//! RESIDUALS: process spawning is gated as above; the OS clipboard is a mock;
//! real bundle icons are single glyph fallbacks; the filesystem scan is a
//! one-shot startup snapshot. All four are host concerns by design.

#[path = "launcher/ui.rs"]
mod ui;
#[path = "launcher/sources.rs"]
mod sources;

use ame_ui::{
    app::{App, Viewport, WindowConfig},
    event::{ActionValue, AmeEvent, KeyModifiers},
    launcher_actions::{DesktopActionBackend, LauncherAction, MockActionBackend},
    launcher_calculator::quick_answer,
    launcher_frecency::boost_model,
    launcher_input::{LauncherInput, NavEffect, NavKey},
    launcher_model::{ActionKind, Command, LauncherModel, RankedCommand},
    launcher_preview::{preview_for_command, PreviewContent},
    launcher_recents::{FileRecentStore, RecentStore},
    theme::Theme,
    view::{EdgeInsets, StackAxis, TextFieldView, View},
};
use sources::{
    build_model, frecency_path_for, load_frecency, now_ms, save_frecency, seed_clipboard,
};
#[cfg(test)]
use sources::commands;

/// Result cap. Ten 44px rows fill the results column without scrolling.
const MAX_RESULTS: usize = 10;

/// Window is 820x640: the 792x580 panel leaves a calm outer margin.
const WINDOW_WIDTH: f64 = 820.0;
const WINDOW_HEIGHT: f64 = 640.0;

fn default_recents_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("ameui-launcher-recents-{}.json", std::process::id()))
}

struct LauncherApp {
    model: LauncherModel,
    input: LauncherInput,
    recents: FileRecentStore,
    recent_store: RecentStore,
    /// Number of real apps contributed by `launcher_filesystem` at startup.
    real_app_count: usize,
    frecency: ame_ui::launcher_frecency::FrecencyStore,
    frecency_path: std::path::PathBuf,
    clipboard: ame_ui::launcher_clipboard::ClipboardHistory,
    /// Kept alive as the host-side backend used by `seed_clipboard`; tests
    /// assert the capture landed, production wiring is the real OS residual.
    #[allow(dead_code)]
    clipboard_backend: ame_ui::launcher_clipboard::MockClipboardBackend,
    hidden: bool,
    last_action: String,
    last_outcome: String,
    live: bool,
    live_backend: DesktopActionBackend,
    mock_backend: MockActionBackend,
}

impl LauncherApp {
    fn new() -> Self {
        Self::with_recents_path(default_recents_path())
    }

    /// Startup builds the real command table, loads persisted recents and
    /// frecency, then replays both into the ranking model. Missing/corrupt
    /// files degrade to empty histories.
    fn with_recents_path(path: std::path::PathBuf) -> Self {
        let seed = seed_clipboard();
        let mut model = build_model(&seed.history, MAX_RESULTS);
        let real_app_count = model.commands().filter(|command| sources::is_real_app(command)).count();

        let recents = FileRecentStore::new(path.clone());
        let recent_store = recents.load();
        for id in recent_store.ids().iter().rev() {
            model.boost_recent(id);
        }

        let frecency_path = frecency_path_for(&path);
        let frecency = load_frecency(&frecency_path);
        boost_model(&frecency, &mut model, now_ms());

        let live = std::env::var("AME_LAUNCHER_LIVE").as_deref() == Ok("1");
        let mut app = Self {
            model,
            input: LauncherInput::new(MAX_RESULTS),
            recents,
            recent_store,
            real_app_count,
            frecency,
            frecency_path,
            clipboard: seed.history,
            clipboard_backend: seed.backend,
            hidden: false,
            last_action: String::new(),
            last_outcome: String::new(),
            live,
            live_backend: DesktopActionBackend::new(),
            mock_backend: MockActionBackend::new(),
        };
        app.refresh();
        app
    }

    fn backend_name(&self) -> &'static str {
        if self.live { "live" } else { "dry-run" }
    }

    /// Strip an optional `file:` / `action:` / `app:` / `clipboard:` category
    /// prefix. The pure model's category filter is applied in `refresh`.
    fn search_text(&self) -> &str {
        let query = self.input.query();
        if let Some((prefix, rest)) = query.split_once(':') {
            if matches!(
                prefix.trim().to_ascii_lowercase().as_str(),
                "file" | "action" | "app" | "clipboard"
            ) {
                return rest.trim_start();
            }
        }
        query
    }

    /// Inline answer for math-like queries; `None` keeps ordinary search.
    fn calc_answer(&self) -> Option<String> {
        let query = self.input.query().trim();
        if query.is_empty() {
            return None;
        }
        quick_answer(query)
    }

    /// Ranked results. Empty queries lead with real apps by frecency (see
    /// `sources::rank_commands`); non-empty queries use the model's scorer.
    fn results(&self) -> Vec<RankedCommand> {
        sources::rank_commands(&self.model, &self.frecency, now_ms(), self.search_text())
    }

    /// Re-apply the category prefix, fold persisted frecency into the model,
    /// and feed the true result count back into `LauncherInput`, which owns
    /// selection for the whole app.
    fn refresh(&mut self) {
        let query = self.input.query().to_owned();
        let (category, text) = match query.split_once(':') {
            Some((prefix, rest)) => match prefix.trim().to_ascii_lowercase().as_str() {
                "file" => (Some("File"), rest.trim_start().to_owned()),
                "action" => (Some("Action"), rest.trim_start().to_owned()),
                "app" => (Some("App"), rest.trim_start().to_owned()),
                "clipboard" => (Some("Clipboard"), rest.trim_start().to_owned()),
                _ => (None, query.clone()),
            },
            None => (None, query.clone()),
        };
        match category {
            Some(value) => self.model.set_category_filter(value), None => self.model.clear_category_filter(),
        }
        // Query-time frecency: higher scores end up at the front of the model's
        // recency list, which drives match boosts (empty-query real apps are
        // ordered directly by score in `sources::rank_commands`).
        boost_model(&self.frecency, &mut self.model, now_ms());
        let count = sources::rank_commands(&self.model, &self.frecency, now_ms(), &text).len();
        self.input.set_result_count(count);
    }

    fn set_query(&mut self, value: String) {
        self.input.set_query(value);
        self.refresh();
    }

    fn append_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut next = self.input.query().to_owned();
        next.push_str(text);
        self.set_query(next);
    }

    /// `LauncherInput` has no public absolute setter; Home + N×Down is the
    /// model-native way to jump to a row while keeping it the selection owner.
    fn select_index(&mut self, index: usize) {
        self.input.handle(NavKey::Home);
        for _ in 0..index {
            self.input.handle(NavKey::Down);
        }
    }

    fn selected_preview(&self) -> PreviewContent {
        let index = self.input.selected();
        self.results()
            .get(index)
            .map(|ranked| preview_for_command(&ranked.command))
            .unwrap_or_else(PreviewContent::empty)
    }

    /// Map a command to a validated, shell-free request. App commands use
    /// a real `open -a`; everything else is a harmless `echo` stand-in.
    fn action_for(command: &Command) -> LauncherAction {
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

    fn execute_command(&mut self, command: &Command) {
        let id = command.id.clone();
        self.last_action = id.clone();
        self.model.boost_recent(&id);

        // Frecency uses the host clock; persistence is best-effort like recents.
        self.frecency.record(id.clone(), now_ms());
        save_frecency(&self.frecency, &self.frecency_path);

        self.recent_store.touch(&id);
        let _ = self.recents.save(&self.recent_store);

        let action = Self::action_for(command);
        let outcome = if self.live {
            action.execute(&self.live_backend)
        } else {
            action.execute(&self.mock_backend)
        };
        self.last_outcome = match outcome {
            Ok(result) => format!("ok:{}", result.succeeded), Err(error) => format!("error:{error}"),
        };
        self.refresh();
    }

    fn open_selected(&mut self) {
        self.refresh();
        let index = self.input.selected();
        let Some(ranked) = self.results().get(index).cloned() else {
            return;
        };
        self.execute_command(&ranked.command);
    }

    fn open_command(&mut self, id: &str) {
        self.refresh();
        let Some(index) = self.results().iter().position(|ranked| ranked.id() == id) else {
            return;
        };
        self.select_index(index);
        self.open_selected();
    }

    /// Decode one raw key through `launcher_input` and apply its `NavEffect`.
    fn handle_key(&mut self, key: &str, modifiers: KeyModifiers) {
        // The host reports the space bar as a named key with >1 characters,
        // which the pure decoder cannot turn into a `Char`.
        let name = key
            .strip_prefix("Named(")
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or(key);
        if name == "Space" && modifiers.is_empty() {
            self.append_text(" ");
            return;
        }
        let Some(nav_key) = NavKey::from_key(key, modifiers) else {
            return;
        };
        match self.input.handle(nav_key) {
            NavEffect::Select(index) => {
                debug_assert_eq!(index, self.input.selected());
                self.refresh();
            }
            NavEffect::Open(_) => self.open_selected(),
            NavEffect::Hide => self.hidden = true,
            NavEffect::ClearQuery => self.refresh(),
            NavEffect::None => {}
        }
    }
}

impl App for LauncherApp {
    fn window_config(&self) -> WindowConfig {
        let viewport = Viewport {
            width: WINDOW_WIDTH as u32,
            height: WINDOW_HEIGHT as u32,
        };
        WindowConfig {
            title: "Launcher".to_owned(),
            width: viewport.width as f64,
            height: viewport.height as f64,
            min_width: 720.0,
            min_height: 560.0,
            ..WindowConfig::default()
        }
    }

    fn window_title(&self) -> Option<String> {
        Some("Launcher".to_owned())
    }

    fn full_bleed_layout(&self) -> bool {
        true
    }

    fn content_max_width(&self) -> Option<f32> {
        None
    }

    fn theme(&self) -> Theme {
        ui::theme_tokens().to_ame_theme()
    }

    /// macOS installs Option+Space through the engine's native hotkey monitor
    /// (`DEFAULT_HOTKEY_CHORD_ID`); `chord_id` is the stable chord the engine
    /// derived, so any registered chord reuses this same reset path.
    fn on_global_hotkey(&mut self, _chord_id: u32) {
        // "On open": the highlighted result gets one soft use before reset.
        if let Some(ranked) = self.results().first() {
            let id = ranked.id().to_owned();
            self.frecency.record(id, now_ms());
            save_frecency(&self.frecency, &self.frecency_path);
        }
        self.input.show(); // clears query + selection to index 0
        self.hidden = false;
        self.refresh(); // existing redraw pattern
    }

    fn on_event(&mut self, event: &AmeEvent) {
        match event {
            AmeEvent::TextInput(text) | AmeEvent::ImeCommit(text) => {
                self.append_text(text);
            }
            AmeEvent::TextFieldChanged(_, value) => {
                self.set_query(value.clone());
            }
            AmeEvent::ActionInvoked {
                action_id, value, ..
            } => match action_id.as_str() {
                "launcher.query.changed" => {
                    if let Some(ActionValue::Text(text)) = value {
                        self.set_query(text.clone());
                    }
                }
                "launcher.open" => {
                    if let Some(ActionValue::Text(id)) = value {
                        self.open_command(id);
                    }
                }
                "launcher.open.selected" => self.open_selected(),
                _ => {}
            },
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } => {
                // FOCUS-FREE FALLBACK: the widget renderer consumes TextInput
                // when no TextField has focus (there is no startup autofocus
                // API), so printable keys must be read straight from Key.
                let single = key.chars().count() == 1 && !key.starts_with("Named(");
                if single && !modifiers.control && !modifiers.super_key && !modifiers.alt {
                    if let Some(ch) = key.chars().next().filter(|ch| !ch.is_control()) {
                        self.append_text(&ch.to_string());
                    }
                } else {
                    // Named(Space), Backspace, Enter and chorded keys stay on
                    // the existing launcher_input decode path.
                    self.handle_key(key, *modifiers);
                }
            }
            _ => {}
        }
        self.refresh();
    }

    fn exit_requested(&self) -> bool {
        self.hidden
    }

    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        let result_count = self.results().len();
        let preview_title = self.selected_preview().title;
        let calc = serde_json::json!(self.calc_answer());
        let frecency_top = serde_json::json!(
            self.frecency.ranking_at(now_ms()).into_iter().take(5).collect::<Vec<_>>()
        );
        let command_count = self.model.len();
        let clipboard_count = self.clipboard.len();
        let real_app_count = self.real_app_count;
        let snapshot = serde_json::json!({
            "query": self.input.query(),
            "selected_index": self.input.selected(),
            "result_count": result_count,
            "last_action": self.last_action,
            "hidden": self.hidden,
            "preview_title": preview_title,
            "backend": self.backend_name(),
            "last_outcome": self.last_outcome,
            "calc_answer": calc.clone(),
            "clipboard_count": clipboard_count,
            "command_count": command_count,
            "real_app_count": real_app_count,
            "frecency_top": frecency_top.clone(),
        });
        match name {
            "launcher" | "launcher.state" | "state" => Some(snapshot),
            "query" | "launcher.query" => Some(serde_json::json!(self.input.query())),
            "selected_index" | "selected" | "launcher.selected_index" =>
                Some(serde_json::json!(self.input.selected())),
            "result_count" | "count" | "launcher.result_count" =>
                Some(serde_json::json!(result_count)),
            "last_action" | "launcher.last_action" => Some(serde_json::json!(self.last_action)),
            "hidden" | "launcher.hidden" => Some(serde_json::json!(self.hidden)),
            "preview_title" | "launcher.preview_title" => Some(serde_json::json!(preview_title)),
            "backend" | "launcher.backend" => Some(serde_json::json!(self.backend_name())),
            "last_outcome" | "launcher.last_outcome" => Some(serde_json::json!(self.last_outcome)),
            "calc_answer" | "launcher.calc_answer" => Some(calc),
            "clipboard_count" | "launcher.clipboard_count" =>
                Some(serde_json::json!(clipboard_count)),
            "command_count" | "launcher.command_count" =>
                Some(serde_json::json!(command_count)),
            "real_app_count" | "launcher.real_app_count" =>
                Some(serde_json::json!(real_app_count)),
            "frecency_top" | "launcher.frecency_top" => Some(frecency_top),
            _ => None,
        }
    }

    fn view(&mut self) -> View {
        self.refresh();
        let tokens = ui::theme_tokens();
        let results = self.results();
        let selected = self.input.selected();
        let preview = self.selected_preview();
        let calc = self.calc_answer();

        let search = View::TextField(
            TextFieldView::new(self.input.query().to_owned(), "Search apps, files, actions…")
                .change_action_id("launcher.query.changed")
                .submit_action_id("launcher.open.selected"),
        )
        .frame(Some(ui::RESULT_COLUMN_WIDTH), Some(38));

        let header = View::HStack(vec![
            View::Caption("RESULTS".to_owned()),
            View::Spacer,
            View::Caption(format!("{} / {}", results.len(), self.model.len())),
        ])
        .frame(Some(ui::RESULT_COLUMN_WIDTH), Some(18));

        let mut rows: Vec<View> = results
            .iter()
            .enumerate()
            .map(|(index, ranked)| ui::result_row(&ranked.command, index == selected, &tokens))
            .collect();
        // Keep the fixed 458px results frame: the answer line replaces the
        // last row rather than pushing the footer out of the panel.
        if calc.is_some() && rows.len() >= MAX_RESULTS {
            rows.pop();
        }
        if let Some(answer) = calc.as_deref() {
            rows.insert(0, ui::calc_line(answer, &tokens));
        }
        let results_view = if rows.is_empty() {
            View::Center(vec![View::Caption("No matching results".to_owned())])
        } else {
            View::Stack {
                axis: StackAxis::Vertical,
                spacing: 2,
                children: rows,
            }
        }
        .frame(Some(ui::RESULT_COLUMN_WIDTH), Some(458));

        let footer = View::HStack(vec![
            View::Caption("↑↓ navigate".to_owned()),
            View::Spacer,
            View::Caption("↵ open".to_owned()),
            View::Spacer,
            View::Caption("esc hide".to_owned()),
        ])
        .frame(Some(ui::RESULT_COLUMN_WIDTH), Some(22));

        let list = View::Stack {
            axis: StackAxis::Vertical,
            spacing: 6,
            children: vec![search, header, results_view, footer],
        };

        let panel = ui::quiet_surface(
            vec![View::Padding {
                insets: EdgeInsets {
                    top: 12,
                    right: 14,
                    bottom: 12,
                    left: 14,
                },
                child: Box::new(View::HStack(vec![list, ui::preview_pane(&preview, &tokens)])),
            }],
            &ui::hex(tokens.panel),
            &ui::hex(tokens.border),
            tokens.panel_radius,
        )
        .frame(Some(792), Some(580));

        View::Center(vec![panel])
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run(LauncherApp::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::view::ViewId;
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
        // Three seeded samples + one MockClipboardBackend capture.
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
}
