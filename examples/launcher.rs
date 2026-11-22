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
//! * `launcher_clipboard`  — `clipboard:` paste history; the fourth entry is a
//!   one-shot real OS capture with a mock fallback at startup.
//! * `launcher_input`      — keyboard navigation state machine.
//! * `launcher_theme`      — `raycast_dark()` tokens mapped onto paint colors.
//! * `launcher_recents`    — `FileRecentStore` persistence at a temp path.
//! * `launcher_preview`    — right-side Quick Look pane for the selected row.
//! * `launcher_actions`    — validated, shell-free command execution.
//! * `launcher_app_icons`  — stable asset keys + optional rasterized app icons;
//!   the glyph tile remains the fallback while rasterization is unavailable.
//! * `launcher_pill_anim`  — spring-glide selection pill via a paint-only
//!   `View::offset` driven by the host's `Instant` clock.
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
//! RESIDUALS: process spawning is gated as above. The OS clipboard is sampled
//! once at startup (no watcher/polling daemon), and may fall back to the mock
//! backend on headless hosts. Real app icons are rasterized by
//! `launcher_app_icons` on macOS and published to the renderer through the
//! `App::asset_store()` override; on other platforms rasterization is a stub,
//! so every row keeps its glyph fallback. Demo/clipboard commands have no app
//! path and always use the glyph tile. The filesystem scan is a one-shot
//! startup snapshot. All are host concerns by design.

#[path = "launcher/ui.rs"]
mod ui;
#[path = "launcher/sources.rs"]
mod sources;

use std::{collections::HashMap, time::Instant};

use ame_ui::{
    app::{App, Viewport, WindowConfig, WindowPlacement},
    asset::{AssetKey, AssetStore},
    event::{ActionValue, AmeEvent, KeyModifiers},
    launcher_actions::{DesktopActionBackend, MockActionBackend},
    launcher_calculator::quick_answer,
    launcher_frecency::boost_model,
    launcher_input::{LauncherInput, NavEffect, NavKey},
    launcher_model::{Command, LauncherModel, RankedCommand},
    launcher_pill_anim::PillAnimator,
    launcher_preview::{preview_for_command, PreviewContent},
    launcher_recents::{FileRecentStore, RecentStore},
    theme::Theme,
    view::{StackAxis, TextFieldView, TextContrast, TextWeight, View},
};
use sources::{build_model, frecency_path_for, load_frecency, now_ms, save_frecency};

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
    /// Kept alive as the host-side mock fallback used by `seed_clipboard`.
    #[allow(dead_code)]
    clipboard_backend: ame_ui::launcher_clipboard::MockClipboardBackend,
    /// `"os"` when the startup OS capture appended an entry, else `"mock"`.
    clipboard_backend_name: &'static str,
    /// Host-side asset store for rasterized app icons (empty on this host).
    assets: AssetStore,
    /// Scanned command id -> stable icon asset id, for every real app.
    icon_keys: HashMap<String, String>,
    /// Count reported by `fill_asset_store` at startup.
    icon_count: usize,
    /// Presentation-only highlight spring over 44px rows.
    pill: PillAnimator,
    /// Host clock feeding `pill.advance_ms` on each `view()` call.
    pill_clock: Instant,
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
    /// files degrade to empty histories. The clipboard snapshot and icon asset
    /// collection are one-shot host concerns performed here as well.
    fn with_recents_path(path: std::path::PathBuf) -> Self {
        let seed = sources::startup_clipboard();
        let mut model = build_model(&seed.history, MAX_RESULTS);
        let real_app_count = model.commands().filter(|command| sources::is_real_app(command)).count();

        // Derive icon keys from the already-scanned real-app commands; no
        // second filesystem walk is needed.
        let real_apps: Vec<Command> = model
            .commands()
            .filter(|command| sources::is_real_app(command))
            .cloned()
            .collect();
        let (icon_keys, icon_paths) = sources::icon_index(&real_apps);
        let mut assets = AssetStore::default();
        let icon_count = sources::load_app_icons(&icon_paths, &mut assets);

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
            clipboard_backend_name: seed.backend_name,
            assets,
            icon_keys,
            icon_count,
            pill: PillAnimator::new(ui::ROW_HEIGHT as f64),
            pill_clock: Instant::now(),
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
        self.pill.set_target_index(index);
    }

    fn selected_preview(&self) -> PreviewContent {
        let index = self.input.selected();
        self.results()
            .get(index)
            .map(|ranked| preview_for_command(&ranked.command))
            .unwrap_or_else(PreviewContent::empty)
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

        let action = sources::action_for(command);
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
                self.pill.set_target_index(index);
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
            placement: WindowPlacement::Center,
            // Real CSD: no native titlebar, rounded corners + shadow drawn by
            // AmeUI/AppKit, and blank-area drag. This is what makes the palette
            // look like a first-class macOS surface rather than a plain window.
            titlebar_hidden: true,
            csd: true,
            csd_corner_radius: 14.0,
            csd_shadow: true,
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

    /// Publish the host-filled icon store to the window renderer.
    ///
    /// This is the bridge that makes `View::AssetImage` paint real pixels: the
    /// renderer resolves each asset id/revision against the store returned
    /// here (see `core/window/event_dispatch.rs`). Without this override the
    /// trait default returns an empty store, every icon resolves to the
    /// placeholder fill, and only black squares are visible. `AssetStore` is
    /// cheaply cloneable (its entries are an `Arc`), so returning a snapshot of
    /// the startup-loaded icons is sufficient — they never change at runtime.
    fn asset_store(&self) -> AssetStore {
        self.assets.clone()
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
        self.pill.set_target_index(self.input.selected());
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
        let clipboard_backend = self.clipboard_backend_name;
        let real_app_count = self.real_app_count;
        let icon_count = self.icon_count;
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
            "clipboard_backend": clipboard_backend,
            "command_count": command_count,
            "real_app_count": real_app_count,
            "icon_count": icon_count,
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
            "clipboard_backend" | "launcher.clipboard_backend" =>
                Some(serde_json::json!(clipboard_backend)),
            "command_count" | "launcher.command_count" =>
                Some(serde_json::json!(command_count)),
            "real_app_count" | "launcher.real_app_count" =>
                Some(serde_json::json!(real_app_count)),
            "icon_count" | "launcher.icon_count" => Some(serde_json::json!(icon_count)),
            "frecency_top" | "launcher.frecency_top" => Some(frecency_top),
            _ => None,
        }
    }

    fn view(&mut self) -> View {
        self.refresh();

        // Host clock: advance the paint-only pill spring once per view pass.
        // `set_target_index` is idempotent for an unchanged selection and
        // retargeting mid-glide preserves the spring's momentum.
        let now = Instant::now();
        let dt_ms = now.duration_since(self.pill_clock).as_secs_f64() * 1000.0;
        self.pill_clock = now;
        self.pill.set_target_index(self.input.selected());
        self.pill.advance_ms(dt_ms);
        let pill_offset = self.pill.current_y()
            .clamp(-(ui::ROW_HEIGHT as f64), ui::ROW_HEIGHT as f64);

        let tokens = ui::theme_tokens();
        let scale = ui::type_scale();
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
            View::Caption("RESULTS".to_owned())
                .font_size(scale.header)
                .weight(TextWeight::Semibold),
            View::Spacer,
            View::Caption(format!("{} / {}", results.len(), self.model.len()))
                .font_size(scale.caption)
                .weight(TextWeight::Medium)
                .contrast(TextContrast::Medium),
        ])
        .frame(Some(ui::RESULT_COLUMN_WIDTH), Some(18));

        let mut rows: Vec<View> = results
            .iter()
            .enumerate()
            .map(|(index, ranked)| {
                // Real apps look up their stable icon key in the host store;
                // a missing/failed asset keeps the original glyph tile.
                let icon = self.icon_keys.get(&ranked.command.id).and_then(|key| {
                    let asset_key = AssetKey::new(key.clone(), 1).ok()?;
                    match self.assets.get(&asset_key) {
                        Some(Ok(_)) => Some((key.clone(), 1_u64)),
                        _ => None,
                    }
                });
                ui::result_row(
                    &ranked.command,
                    index == selected,
                    &tokens,
                    &scale,
                    icon.as_ref().map(|(key, revision)| (key.as_str(), *revision)),
                    pill_offset,
                )
            })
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

        // Keycaps: visible glyph chip + muted label inside a pill. The full
        // "↑↓ navigate" strings stay in the tree as accessible names so the
        // existing E2E label assertions continue to match verbatim.
        let footer = View::HStack(vec![
            ui::keycap("↑↓", "navigate", "↑↓ navigate", &tokens, &scale),
            View::Spacer,
            ui::keycap("↵", "open", "↵ open", &tokens, &scale),
            View::Spacer,
            ui::keycap("esc", "hide", "esc hide", &tokens, &scale),
        ])
        .frame(Some(ui::RESULT_COLUMN_WIDTH), Some(22));

        let list = View::Stack {
            axis: StackAxis::Vertical,
            spacing: 6,
            children: vec![search, header, results_view, footer],
        };

        let content = View::HStack(vec![
            list,
            ui::preview_pane(&preview, &tokens, &scale),
        ]);

        // The engine captures the scene behind this marker, blurs it at 14px,
        // and composites it under the opaque two-tone card fill. The surrounding
        // Center keeps the 792x580 panel in the same 820x640 window slot.
        View::Center(vec![ui::glass_panel(content, &tokens)])
    }
}

#[cfg(test)]
mod visual_tests {
    use super::*;
    use ame_ui::view::{ViewKind, ViewNode};
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    /// Isolated persistence files so parallel visual tests cannot pollute each
    /// other (or a previous launcher run's frecency history).
    fn test_app() -> LauncherApp {
        let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ameui-launcher-visual-{}-{id}.json", std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(sources::frecency_path_for(&path));
        LauncherApp::with_recents_path(path)
    }

    fn walk<'a>(node: &'a ViewNode, out: &mut Vec<&'a ViewNode>) {
        out.push(node);
        for child in &node.children {
            walk(child, out);
        }
    }

    /// REGRESSION GUARD: the launcher must NOT wrap its panel in
    /// `backdrop_blur`. On this host that capture pass blanks the entire view
    /// tree (a two-pass offscreen composite never restores the child scene).
    /// The glass look is produced by two-tone opaque layers + a 1px bezel
    /// instead, so the content stays visible.
    #[test]
    fn view_tree_avoids_backdrop_blur_that_blanks_content() {
        let mut app = test_app();
        let built = app.view().build().expect("view builds");
        let mut nodes = Vec::new();
        walk(&built.tree.root, &mut nodes);
        let blur = nodes
            .iter()
            .filter(|node| matches!(&node.kind, ViewKind::BackdropBlur { .. }))
            .collect::<Vec<_>>();
        assert!(blur.is_empty(), "backdrop_blur blanks the launcher; found {}", blur.len());
    }

    /// Footer keycaps are pill-shaped cards, and the exact full label strings
    /// remain in the tree (as accessible names) for the launcher E2E asserts.
    #[test]
    fn footer_keycaps_keep_labels_and_pill_geometry() {
        let mut app = test_app();
        let built = app.view().build().expect("view builds");
        let mut nodes = Vec::new();
        walk(&built.tree.root, &mut nodes);
        let mut keycaps = Vec::new();
        for node in &nodes {
            let Some(name) = node.accessibility.as_ref().and_then(|a| a.name.as_deref()) else {
                continue;
            };
            if let ViewKind::CardStyled { radius: Some(radius), .. } = &node.kind {
                keycaps.push((name, *radius));
            }
        }
        for full in ["↑↓ navigate", "↵ open", "esc hide"] {
            assert!(
                keycaps.contains(&(full, 5.0)),
                "missing 5px-radius keycap pill for {full}: {keycaps:?}"
            );
        }
        let serialized = serde_json::to_string(&built.tree).expect("tree serializes");
        for label in ["↑↓ navigate", "↵ open", "esc hide", "RESULTS"] {
            assert!(serialized.contains(label), "missing visible label: {label}");
        }
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run(LauncherApp::new())
}
