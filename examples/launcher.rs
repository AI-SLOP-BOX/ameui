//! A daily-usable, Raycast-style launcher built only from Ame UI's public
//! Rust application and view APIs.
//!
//! Run with: `cargo run --example launcher`
//!
//! This example wires all six rich launcher modules together:
//! * `launcher_model`    — fuzzy ranking, recents boost, category filter.
//! * `launcher_input`    — keyboard navigation state machine (`NavKey`/`NavEffect`).
//! * `launcher_theme`    — `raycast_dark()` tokens mapped onto `Theme` and paint colors.
//! * `launcher_recents`  — `FileRecentStore` persistence at a temp path.
//! * `launcher_preview`  — right-side Quick Look pane for the selected row.
//! * `launcher_actions`  — validated, shell-free command execution.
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
//! The demo command table is intentionally local and its non-app actions are
//! placeholder requests (`echo`), so even a live run has no surprising effects.

use ame_ui::{
    app::{App, Viewport, WindowConfig},
    event::{ActionValue, AmeEvent, KeyModifiers},
    launcher_actions::{DesktopActionBackend, LauncherAction, MockActionBackend},
    launcher_input::{LauncherInput, NavEffect, NavKey},
    launcher_model::{ActionKind, Command, LauncherModel, RankedCommand},
    launcher_preview::{preview_for_command, PreviewContent},
    launcher_recents::{FileRecentStore, RecentStore},
    launcher_theme::{LauncherTheme, ResolvedTheme, Rgba},
    theme::Theme,
    view::{ButtonView, EdgeInsets, StackAxis, TextFieldView, View},
};

/// Result cap. Ten 44px rows fill the results column without scrolling.
const MAX_RESULTS: usize = 10;

/// Row geometry. Subtitles get their own line inside ~44px, so they never
/// overlap the next row (the old 30px rows caused the screenshot bug).
const ROW_HEIGHT: u32 = 44;
const RESULT_COLUMN_WIDTH: u32 = 470;
const PREVIEW_COLUMN_WIDTH: u32 = 280;

/// Window is 820x640: the 792x580 panel leaves a calm outer margin.
const WINDOW_WIDTH: f64 = 820.0;
const WINDOW_HEIGHT: f64 = 640.0;

/// Build the local command table with searchable keywords, icon glyphs and
/// action tags. `"file"`/`"action"`/`"app"` are keywords as well as category
/// labels, so the pure model's matcher (which does not score `category`) can
/// still answer those queries.
fn commands() -> Vec<Command> {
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

/// Resolve the shipped Raycast preset once per call. All panel, border and
/// selection paints below use these same tokens, so the declared theme and
/// the actual pixels agree.
fn theme_tokens() -> ResolvedTheme {
    LauncherTheme::raycast_dark().resolve()
}

/// `#RRGGBB` paint string from a resolved token. `CardStyled` paints an opaque
/// fill, so the token's alpha is intentionally ignored here.
fn hex(color: Rgba) -> String {
    let c = color.sanitized();
    format!("#{:02X}{:02X}{:02X}", (c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8,
             (c.b * 255.0).round() as u8)
}

fn default_recents_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("ameui-launcher-recents-{}.json", std::process::id()))
}

/// Ranked results for `text`. The model's empty-query path returns only
/// recents; we top it up with the remaining commands so a first launch is
/// never blank. The category filter already on `model` still applies.
fn rank_for(model: &LauncherModel, text: &str) -> Vec<RankedCommand> {
    let mut results = model.search(text);
    if text.trim().is_empty() {
        let max = model.max_results();
        let filter = model.category_filter().map(|value| value.to_owned());
        for command in model.commands() {
            if results.len() >= max {
                break;
            }
            if let Some(filter) = filter.as_deref() {
                if !command.category.eq_ignore_ascii_case(filter) {
                    continue;
                }
            }
            if results.iter().any(|ranked| ranked.id() == command.id.as_str()) {
                continue;
            }
            results.push(RankedCommand { command: command.clone(), score: 0 });
        }
    }
    results
}

struct LauncherApp {
    model: LauncherModel,
    input: LauncherInput,
    recents: FileRecentStore,
    recent_store: RecentStore,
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

    /// Startup loads persisted recents (missing/corrupt files degrade to an
    /// empty history) and replays them into the ranking model in
    /// most-recent-first order.
    fn with_recents_path(path: std::path::PathBuf) -> Self {
        let mut model = LauncherModel::with_max_results(commands(), MAX_RESULTS);
        let recents = FileRecentStore::new(path);
        let recent_store = recents.load();
        for id in recent_store.ids().iter().rev() {
            model.boost_recent(id);
        }
        let live = std::env::var("AME_LAUNCHER_LIVE").as_deref() == Ok("1");
        let mut app = Self {
            model,
            input: LauncherInput::new(MAX_RESULTS),
            recents,
            recent_store,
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

    /// Strip an optional `file:` / `action:` / `app:` category prefix. The pure
    /// model's category filter is applied in `refresh`.
    fn search_text(&self) -> &str {
        let query = self.input.query();
        if let Some((prefix, rest)) = query.split_once(':') {
            if matches!(
                prefix.trim().to_ascii_lowercase().as_str(),
                "file" | "action" | "app"
            ) {
                return rest.trim_start();
            }
        }
        query
    }

    /// Ranked results. The model's empty-query path returns only recents; we
    /// top it up with the remaining commands so a first launch is never blank.
    fn results(&self) -> Vec<RankedCommand> {
        rank_for(&self.model, self.search_text())
    }

    /// Re-apply the category prefix and feed the true result count back into
    /// `LauncherInput`, which owns selection for the whole app.
    fn refresh(&mut self) {
        let query = self.input.query().to_owned();
        let (category, text) = match query.split_once(':') {
            Some((prefix, rest)) => match prefix.trim().to_ascii_lowercase().as_str() {
                "file" => (Some("File"), rest.trim_start().to_owned()),
                "action" => (Some("Action"), rest.trim_start().to_owned()),
                "app" => (Some("App"), rest.trim_start().to_owned()),
                _ => (None, query.clone()),
            },
            None => (None, query.clone()),
        };
        match category {
            Some(value) => self.model.set_category_filter(value), None => self.model.clear_category_filter(),
        }
        let count = rank_for(&self.model, &text).len();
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

    /// Map a demo command to a validated, shell-free request. App commands use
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
        self.recent_store.touch(&id);
        // Persistence is best-effort: a locked temp dir must never break the UI.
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
        theme_tokens().to_ame_theme()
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
        let snapshot = serde_json::json!({
            "query": self.input.query(),
            "selected_index": self.input.selected(),
            "result_count": result_count,
            "last_action": self.last_action,
            "hidden": self.hidden,
            "preview_title": preview_title,
            "backend": self.backend_name(),
            "last_outcome": self.last_outcome,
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
            _ => None,
        }
    }

    fn view(&mut self) -> View {
        self.refresh();
        let tokens = theme_tokens();
        let results = self.results();
        let selected = self.input.selected();
        let preview = self.selected_preview();

        let search = View::TextField(
            TextFieldView::new(self.input.query().to_owned(), "Search apps, files, actions…")
                .change_action_id("launcher.query.changed")
                .submit_action_id("launcher.open.selected"),
        )
        .frame(Some(RESULT_COLUMN_WIDTH), Some(38));

        let header = View::HStack(vec![
            View::Caption("RESULTS".to_owned()),
            View::Spacer,
            View::Caption(format!("{} / {}", results.len(), self.model.len())),
        ])
        .frame(Some(RESULT_COLUMN_WIDTH), Some(18));

        let rows: Vec<View> = results
            .iter()
            .enumerate()
            .map(|(index, ranked)| result_row(&ranked.command, index == selected, &tokens))
            .collect();
        let results_view = if rows.is_empty() {
            View::Center(vec![View::Caption("No matching results".to_owned())])
        } else {
            View::Stack {
                axis: StackAxis::Vertical,
                spacing: 2,
                children: rows,
            }
        }
        .frame(Some(RESULT_COLUMN_WIDTH), Some(458));

        let footer = View::HStack(vec![
            View::Caption("↑↓ navigate".to_owned()),
            View::Spacer,
            View::Caption("↵ open".to_owned()),
            View::Spacer,
            View::Caption("esc hide".to_owned()),
        ])
        .frame(Some(RESULT_COLUMN_WIDTH), Some(22));

        let list = View::Stack {
            axis: StackAxis::Vertical,
            spacing: 6,
            children: vec![search, header, results_view, footer],
        };

        let panel = quiet_surface(
            vec![View::Padding {
                insets: EdgeInsets {
                    top: 12,
                    right: 14,
                    bottom: 12,
                    left: 14,
                },
                child: Box::new(View::HStack(vec![list, preview_pane(&preview, &tokens)])),
            }],
            &hex(tokens.panel),
            &hex(tokens.border),
            tokens.panel_radius,
        )
        .frame(Some(792), Some(580));

        View::Center(vec![panel])
    }
}

/// A single 44px result row: accent glyph tile, title + subtitle on separate
/// lines, and a full (never truncated) category caption on the right.
fn result_row(command: &Command, selected: bool, tokens: &ResolvedTheme) -> View {
    let icon = quiet_surface(
        vec![View::Center(vec![View::Text(command.icon.to_string()).font_size(17)])],
        &hex(tokens.accent), &hex(tokens.accent), tokens.pill_radius,
    ).frame(Some(30), Some(30));

    let labels = View::Stack {
        axis: StackAxis::Vertical,
        spacing: 3,
        children: vec![
            View::Text(command.title.clone()).font_size(14),
            View::Caption(command.subtitle.clone()),
        ],
    };

    // Plain Caption instead of Badge: the full "File" / "Action" / "App"
    // label is always visible, no ellipsis.
    let category = View::Caption(command.category.clone());
    let content = View::HStack(vec![icon, labels, View::Spacer, category]);

    let button: View = ButtonView::new(format!("Open {}", command.title))
        .ghost()
        .small()
        .action_id("launcher.open")
        .action_value(command.id.clone())
        .content(content)
        .into();

    let (background, border) = if selected {
        (hex(tokens.selection), hex(tokens.accent))
    } else {
        (hex(tokens.panel), hex(tokens.border))
    };
    quiet_surface(
        vec![button.frame(None, Some(ROW_HEIGHT - 2))],
        &background,
        &border,
        tokens.pill_radius,
    )
    .frame(None, Some(ROW_HEIGHT))
}

/// Right-hand Quick Look pane, built from `launcher_preview`'s bounded model.
fn preview_pane(preview: &PreviewContent, tokens: &ResolvedTheme) -> View {
    let mut children: Vec<View> = vec![View::Caption("QUICK LOOK".to_owned())];
    let glyph = preview.icon_hint.map(|g| format!("{g}  ")).unwrap_or_default();
    children.push(View::Text(format!("{glyph}{}", preview.title)).font_size(16));
    children.push(View::Caption(preview.subtitle.clone()));

    for line in wrap_text(&preview.body, 44).into_iter().take(6) {
        children.push(View::Caption(line));
    }
    for line in preview.lines.iter().take(5) {
        for part in wrap_text(line, 44).into_iter().take(2) {
            children.push(View::Caption(part));
        }
    }
    if !preview.tags.is_empty() {
        children.push(View::Caption(format!("tags: {}", preview.tags.join(" · "))));
    }

    quiet_surface(
        vec![View::Padding {
            insets: EdgeInsets {
                top: 12,
                right: 12,
                bottom: 12,
                left: 12,
            },
            child: Box::new(View::Stack {
                axis: StackAxis::Vertical,
                spacing: 8,
                children,
            }),
        }],
        &hex(tokens.panel),
        &hex(tokens.border),
        tokens.pill_radius,
    )
    .frame(Some(PREVIEW_COLUMN_WIDTH), Some(556))
}

/// Greedy character wrap so long preview prose stays inside the pane instead
/// of overflowing into the results column.
fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let chars: Vec<char> = raw.chars().collect();
        if chars.is_empty() { out.push(String::new()); }
        for chunk in chars.chunks(width) { out.push(chunk.iter().collect()); }
    }
    out
}

/// A non-hovering container with an explicit background, border, and radius.
/// `padding: Some(0)` keeps row heights predictable (the theme's card padding
/// would otherwise dominate these compact rows).
fn quiet_surface(children: Vec<View>, background: &str, border: &str, radius: f32) -> View {
    View::CardStyled {
        children,
        padding: Some(0),
        spacing: Some(0),
        hover_color: None, hover_border_color: None, hover_duration_ms: None, hover_easing: None,
        hover_elevation: Some(0.0), hover_strength: Some(0.0), hover_scale: None,
        background_color: Some(background.to_owned()),
        border_color: Some(border.to_owned()),
        radius: Some(radius),
        border: Some(true),
        corner_smoothing: None,
        shadows: None,
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run(LauncherApp::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    /// Isolated recents file so parallel tests cannot pollute each other.
    fn test_app() -> LauncherApp {
        let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ameui-launcher-example-{}-{id}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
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
        app.on_event(&AmeEvent::TextFieldChanged(ViewId(1), "file".to_owned()));
        assert_eq!(app.results().len(), 3);
        assert!(app
            .results()
            .iter()
            .all(|ranked| ranked.command.category == "File"));
        assert_eq!(
            app.state_json("selected_index"),
            Some(serde_json::json!(0))
        );
        key(&mut app, "ArrowUp");
        assert_eq!(app.input.selected(), 2);
        key(&mut app, "ArrowDown");
        assert_eq!(app.input.selected(), 0);
    }

    #[test]
    fn enter_and_actions_open_the_selected_command() {
        let mut app = test_app();
        key(&mut app, "Enter");
        assert_eq!(app.last_action, commands()[0].id);
        app.on_event(&AmeEvent::ActionInvoked {
            target: ViewId(2),
            action_id: "launcher.open".to_owned(),
            value: Some(ActionValue::Text("action.calculate".to_owned())),
        });
        assert_eq!(app.last_action, "action.calculate");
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
            "File",
            "Action",
        ] {
            assert!(default.contains(label), "missing visible label: {label}");
        }
        app.set_query("file".to_owned());
        let filtered = app.view().build().expect("filtered view builds");
        assert!(!filtered.tree.root.children.is_empty());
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
        assert!(!results.is_empty() && results.len() < commands().len());
        assert!(results.iter().any(|ranked| ranked.title() == "Take Screenshot"));
        assert_eq!(
            app.state_json("result_count"),
            Some(serde_json::json!(results.len()))
        );
    }
}
