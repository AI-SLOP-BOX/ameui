#![allow(clippy::items_after_test_module)]

//! Ame Command — a Raycast-grade command palette built only with AmeUI.
//!
//! `model.rs` owns ranking and state transitions, `ui.rs` is a pure view
//! builder. This file is the host boundary: window, theme, key dispatch, the
//! one-time real file index, and real side effects on Enter / copy-path.
//!
//! Honesty contract: catalog commands now go through `exec.rs`. Read-only git,
//! folder opens, reveal, re-index, theme, playback and Wi-Fi really run (or
//! report an honest "unavailable"); destructive/irreversible commands report
//! "no safe automatic execution — open a terminal" instead of pretending.
//! Real files found under `AME_PALETTE_ROOT` are still real — Enter opens a
//! file, enters a folder (re-indexing), and Copy Path writes the OS clipboard.
//! Every dispatch is
//! recorded in `state_json("palette")` as `last_action` / `last_path` /
//! `last_kind`, and mirrored once to stderr as `AME_PALETTE_STATE:` so the
//! Python E2E can read the same state without any app-side test hook.

#[path = "palette/calc.rs"]
mod calc;
#[path = "palette/exec.rs"]
mod exec;
#[path = "palette/model.rs"]
mod model;
#[path = "palette/ui.rs"]
mod ui;

use std::path::PathBuf;
use std::sync::OnceLock;

use ame_ui::{
    app::{
        PRIMARY_WINDOW_KEY, run_with, App, State, StateContext, WindowConfig, WindowPlacement,
        WindowManager,
    },
    event::AmeEvent,
    theme::Theme,
    view::View,
};

/// Inert unless `AME_DEBUG_KEYS` is set. One line per key actually handled,
/// written *after* the state transition so the line proves dispatch happened.
fn debug_key(detail: &str) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("AME_DEBUG_KEYS").is_some()) {
        return;
    }
    eprintln!("AME_DEBUG_KEYS: palette handled {detail}");
}

/// Honest "open attempted" marker. `open_live` only proves a spawn happened;
/// on a host without `xdg-open` nothing visually opens, so the E2E asserts this
/// line plus `last_kind=open` and never claims a visual open.
fn debug_open(path: &std::path::Path, spawned: bool) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("AME_DEBUG_KEYS").is_some()) {
        return;
    }
    eprintln!(
        "AME_PALETTE_OPEN: attempted={} spawned={spawned}",
        path.to_string_lossy()
    );
}

/// One line per command execution, written immediately after `exec::execute`
/// with the *same summary* fed into `last_action`'s toast. A driver can prove
/// the command really ran without any synthetic app-side test hook.
fn debug_exec(id: &str, summary: &str) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("AME_DEBUG_KEYS").is_some()) {
        return;
    }
    let one_line = summary.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" | ");
    eprintln!("AME_PALETTE_EXEC: {id} -> {one_line}");
}

/// Serialized subset of `App::state_json("palette")`, emitted after real
/// dispatch. A Python/xdotool driver has no in-process route to `state_json`,
/// so stderr is the honest transport: the values come from the *same* state
/// handle that powers `state_json`, not from a separate test-only counter.
fn debug_state(
    state: &model::PaletteState,
    persisted: bool,
    dir_index: usize,
    dir_depth: usize,
) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("AME_DEBUG_KEYS").is_some()) {
        return;
    }
    eprintln!(
        "AME_PALETTE_STATE: last_action={} last_kind={} last_path={} top_hit={} recent_count={} persisted={} calc_value={} view_mode={:?} hidden={} dir_index={} dir_depth={} bookmark_count={}",
        state.last_action.as_deref().unwrap_or("-"),
        state.last_kind.as_deref().unwrap_or("-"),
        state.last_path.as_deref().unwrap_or("-"),
        state.top_hit().as_deref().unwrap_or("-"),
        state.recent.len(),
        if persisted { 1 } else { 0 },
        state.calc.as_ref().map(|calc| calc.value.as_str()).unwrap_or("-"),
        state.view_mode,
        if state.hidden { 1 } else { 0 },
        dir_index,
        dir_depth,
        state.bookmarks.len(),
    );
}

pub struct PaletteApp {
    ctl: State<model::PaletteState>,
    theme: Theme,
    /// Kept alive for the whole process: on X11 the clipboard owner is tied to
    /// the `arboard::Clipboard` instance. Dropping it right after `write_text`
    /// (as a temporary would) releases the selection, so a later read from
    /// another process sees "clipboard has no text". Holding it here makes the
    /// real Copy Path action survive for the E2E cross-process readback.
    clipboard: Option<ame_ui::Clipboard>,
    /// Resolved once from `AME_PALETTE_STATE_DIR` / XDG / HOME; every real open
    /// writes `recents.json` here so a restart remembers the user's work.
    state_dir: PathBuf,
    /// Honest mirror of the last load/save: 1 means recents exist on disk.
    recents_persisted: bool,
    /// True once a real Focused(true) has arrived. A launcher must not hide on
    /// a blur that precedes ever being focused (winit delivers Focused(false)
    /// during initial window mapping on X11) — that turned the whole E2E frame
    /// sequence into the closed view. Glamorous auto-hide only after focus.
    ever_focused: bool,
    /// Last frame's visibility, so a summon (hidden → visible) can request a
    /// native recenter. `view()` runs on the event-loop thread.
    last_hidden: bool,
    /// Directory stack for real Back / Forward. Index 0 is the startup root;
    /// drilling into a folder truncates the forward tail and pushes the new
    /// root. Bounded so a long session cannot grow without limit.
    dir_history: Vec<PathBuf>,
    dir_index: usize,
}

/// Upper bound on remembered directory hops (mirrors `MAX_RECENT`'s spirit).
const MAX_DIR_HISTORY: usize = 64;

fn create_app(context: &StateContext) -> PaletteApp {
    // The light/dark flag lives in exec.rs so the settings.appearance command
    // can flip it and the host can apply the SAME value to the live Theme.
    let theme = PaletteApp::make_theme(exec::is_light());
    // One bounded index at startup. Hidden dirs and symlinks are skipped in
    // the model; AME_PALETTE_ROOT selects what to index (default: cwd).
    let root = std::env::var_os("AME_PALETTE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let files = model::index_dir(&root);
    // Recents survive restarts. A missing/corrupt file simply yields an empty
    // list — never a panic — and the first real open recreates it atomically.
    let state_dir = model::state_dir();
    let recent = model::load_recents(&state_dir);
    let recents_persisted = !recent.is_empty();
    // Bookmarks survive restarts through the same state dir (bookmarks.json).
    let bookmarks = model::load_bookmarks(&state_dir);
    let state = model::PaletteState::new();
    let mut state = state.with_files(files, Some(root.clone()));
    state.recent = recent;
    state.bookmarks = bookmarks;
    PaletteApp {
        ctl: context.state(state),
        theme,
        clipboard: ame_ui::Clipboard::new().ok(),
        state_dir,
        recents_persisted,
        ever_focused: false,
        last_hidden: false,
        dir_history: vec![root.clone()],
        dir_index: 0,
    }
}

impl PaletteApp {
    /// Raycast: the search field is the centre of the UI. TextFieldView paints
    /// at `body_font_size`, so lift it to ~20px without touching row captions.
    fn make_theme(light: bool) -> Theme {
        let mut theme = if light { Theme::light() } else { Theme::dark() };
        theme.body_font_size = 20.0;
        theme.panel_radius = 16.0;
        theme
    }

    /// Apply the theme flag that `exec::execute("settings.appearance")` just
    /// flipped. This is a real, immediately visible repaint, not a toast.
    fn apply_theme(&mut self, light: bool) {
        self.theme = Self::make_theme(light);
        debug_key(&format!("theme -> {}", if light { "light" } else { "dark" }));
    }

    fn mutate(&self, change: impl FnOnce(&mut model::PaletteState)) {
        let mut state = self.ctl.get();
        change(&mut state);
        self.ctl.set(state);
    }

    /// Best-effort native open, returns `true` only if a process was spawned.
    /// A missing `xdg-open` is reported (never claimed as a visual open).
    fn open_live(path: &std::path::Path) -> bool {
        let spawned = if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg(path).spawn()
        } else if cfg!(target_os = "windows") {
            std::process::Command::new("explorer.exe").arg(path).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(path).spawn()
        };
        match spawned {
            Ok(_) => true,
            Err(error) => {
                eprintln!("ame palette: could not open {}: {error}", path.display());
                false
            }
        }
    }

    /// Re-index a directory and install it as the live root. Clearing the query
    /// makes the new folder's contents lead the result list immediately.
    fn install_root(&mut self, root: PathBuf) {
        let files = model::index_dir(&root);
        self.mutate(|state| {
            state.set_files(files, Some(root));
            state.clear_query();
        });
    }

    /// Pop the directory stack. An empty past is an honest failure, never a
    /// silent no-op dressed up as a success.
    fn go_back(&mut self) -> exec::Outcome {
        if self.dir_index == 0 {
            return exec::Outcome { ok: false, summary: "Go Back: no earlier location".to_owned() };
        }
        self.dir_index -= 1;
        let root = self.dir_history[self.dir_index].clone();
        self.install_root(root.clone());
        exec::Outcome { ok: true, summary: format!("Went back to {}", root.display()) }
    }

    /// Push into the directory stack. An empty future is an honest failure.
    fn go_forward(&mut self) -> exec::Outcome {
        if self.dir_index + 1 >= self.dir_history.len() {
            return exec::Outcome { ok: false, summary: "Go Forward: no later location".to_owned() };
        }
        self.dir_index += 1;
        let root = self.dir_history[self.dir_index].clone();
        self.install_root(root.clone());
        exec::Outcome { ok: true, summary: format!("Went forward to {}", root.display()) }
    }

    /// Write the current recent tail atomically. I/O failure is logged, never
    /// fatal: the in-memory list still works for this session.
    fn persist_recents(&mut self) {
        let recent = self.ctl.get().recent.clone();
        match model::save_recents(&self.state_dir, &recent) {
            Ok(()) => {
                self.recents_persisted = true;
                debug_key(&format!("persisted {} recents", recent.len()));
            }
            Err(error) => {
                self.recents_persisted = false;
                eprintln!("ame palette: could not persist recents: {error}");
            }
        }
    }

    /// Real clipboard write. Errors become a toast; nothing is unwrapped.
    fn copy_text(&mut self, text: String, action: &str) {
        let (kind, toast) = match self.clipboard.as_mut() {
            Some(clipboard) => match clipboard.write_text(text.clone()) {
                Ok(()) => ("clipboard", format!("Copied {text}")),
                Err(error) => ("clipboard-error", format!("Copy failed: {error}")),
            },
            None => (
                "clipboard-error",
                "Copy failed: no clipboard service".to_owned(),
            ),
        };
        self.mutate(|state| state.record_action(action, Some(text), kind, toast));
    }

    /// Copy the selected row's path: a file yields its full path, a command
    /// yields its title. Also reachable via ⌘C (action `palette.copy_path`).
    fn copy_path_live(&mut self) {
        let (text, action) = {
            let state = self.ctl.get();
            match state.selected_hit() {
                Some(hit) if hit.file.is_some() => hit
                    .file
                    .and_then(|index| state.files.get(index))
                    .map(|file| (file.path.to_string_lossy().into_owned(), "palette.copy_path"))
                    .unwrap_or_else(|| ("Copy Path".to_owned(), "palette.copy_path")),
                Some(hit) => hit
                    .command
                    .and_then(|index| model::COMMANDS.get(index))
                    .map(|command| (command.title.to_owned(), command.id))
                    .unwrap_or_else(|| ("Copy Path".to_owned(), "palette.copy_path")),
                None => ("Copy Path".to_owned(), "palette.copy_path"),
            }
        };
        self.copy_text(text, action);
    }

    /// Resolve the selected Root Search hit and perform a REAL action:
    /// directories drill in and re-index, files are opened, Copy Path writes
    /// the clipboard, and every catalog command goes through `exec::execute`.
    fn run_live(&mut self) {
        let Some(hit) = self.ctl.get().selected_hit() else {
            return;
        };
        match hit.section {
            // A RECENT row is the same real file as its FILES row: Enter opens
            // it (and re-records the use), it is not a separate fake command.
            model::Section::Files | model::Section::Recent => {
                let Some(index) = hit.file else { return };
                let Some(file) = self.ctl.get().files.get(index).cloned() else {
                    return;
                };
                let path = file.path.to_string_lossy().into_owned();
                if file.is_dir {
                    let root = file.path.clone();
                    // Truncate the forward tail, then push the folder we really
                    // entered, so Back/Forward mirror actual navigation.
                    self.dir_history.truncate(self.dir_index + 1);
                    self.dir_history.push(root.clone());
                    if self.dir_history.len() > MAX_DIR_HISTORY {
                        self.dir_history.remove(0);
                    }
                    self.dir_index = self.dir_history.len() - 1;
                    self.install_root(root);
                    self.mutate(|state| {
                        state.record_action(
                            "palette.navigate",
                            Some(path.clone()),
                            "navigate",
                            format!("Entered {}", file.name),
                        );
                    });
                } else {
                    let opened = Self::open_live(&file.path);
                    debug_open(&file.path, opened);
                    let toast = if opened {
                        format!("Opened {}", file.name)
                    } else {
                        format!("Open requested · no handler for {}", file.name)
                    };
                    self.mutate(|state| {
                        // Only a REAL open teaches recency. Dry runs,
                        // navigation and copy-path never touch this list.
                        state.note_use(&file.path);
                        state.record_action(
                            "palette.open",
                            Some(path.clone()),
                            "open",
                            toast.clone(),
                        );
                    });
                    // note_use just changed the tail: write it back now so the
                    // next launch (or a crash) still knows this file.
                    self.persist_recents();
                }
            }
            // A BOOKMARK row is the saved folder itself: Enter drills into it
            // and re-indexes, with the same real history semantics as a file
            // row. A stale bookmark reports an honest miss, never a fake open.
            model::Section::Bookmarks => {
                let Some(index) = hit.bookmark else { return };
                let Some(path) = self.ctl.get().bookmarks.get(index).cloned() else {
                    return;
                };
                if !path.is_dir() {
                    self.mutate(|state| state.record_action(
                        "palette.bookmark_open",
                        Some(path.to_string_lossy().into_owned()),
                        "unavailable",
                        format!("Bookmark target is gone: {}", path.display()),
                    ));
                    return;
                }
                self.dir_history.truncate(self.dir_index + 1);
                self.dir_history.push(path.clone());
                if self.dir_history.len() > MAX_DIR_HISTORY {
                    self.dir_history.remove(0);
                }
                self.dir_index = self.dir_history.len() - 1;
                self.install_root(path.clone());
                let display = path.to_string_lossy().into_owned();
                self.mutate(|state| state.record_action(
                    "palette.bookmark_open", Some(display), "navigate",
                    format!("Entered bookmark {}", path.display()),
                ));
            }
            // Inline answer: Enter copies the value through the SAME real
            // clipboard path as Copy Path, so cross-process readback proves it.
            model::Section::Calc => {
                let value = self.ctl.get().calc.as_ref().map(|calc| calc.value.clone());
                if let Some(value) = value {
                    self.copy_text(value, "palette.calc_copy");
                }
            }
            model::Section::Commands => {
                let Some(index) = hit.command else { return };
                let command = model::COMMANDS[index];
                // One honest entry point for every command. The pure
                // classification decides what may happen; execute adds only
                // real, safe effects and honest "unavailable" errors.
                let root = self.ctl.get().root.clone();
                let mut outcome = exec::execute_in(command.id, root.as_deref());
                // Palette-internal effects need the live state handle, so the
                // host applies them here and may refine the summary (Back /
                // Forward know whether a history entry actually existed).
                let mut host_handled = false;
                match command.id {
                    "app.search_files" => self.mutate(|state| {
                        state.set_query(String::new());
                        state.hidden = false;
                        state.set_view_mode(model::ViewMode::All);
                    }),
                    "app.recent" => self.mutate(|state| {
                        state.set_query(String::new());
                        state.set_view_mode(model::ViewMode::Recent);
                    }),
                    "app.quick_actions" => self.mutate(|state| {
                        state.set_query(String::new());
                        state.set_view_mode(model::ViewMode::Actions);
                    }),
                    "app.command_palette" => self.mutate(|state| state.toggle_hidden()),
                    "nav.bookmark" => {
                        // exec already wrote bookmarks.json; mirror the saved
                        // root in live state and show the browsable view.
                        host_handled = true;
                        if outcome.ok {
                            let path = root.clone().unwrap_or_else(|| PathBuf::from("."));
                            let summary = outcome.summary.clone();
                            self.mutate(|state| {
                                state.note_bookmark(&path);
                                // Clear the search that selected this command
                                // ("add bookmark" would filter out the new row).
                                state.set_query(String::new());
                                state.set_view_mode(model::ViewMode::Bookmarks);
                                state.record_action(
                                    "nav.bookmark",
                                    Some(path.to_string_lossy().into_owned()),
                                    "bookmark",
                                    summary,
                                );
                            });
                        } else {
                            let summary = outcome.summary.clone();
                            self.mutate(|state| state.record_action(
                                "nav.bookmark", None, "unavailable", summary,
                            ));
                        }
                    }
                    "action.save_all" => {
                        // No document model exists: flush the in-memory state
                        // the app actually owns, right now, to all three files.
                        host_handled = true;
                        let state = self.ctl.get();
                        let recent = state.recent.clone();
                        let bookmarks = state.bookmarks.clone();
                        let mode = format!("{:?}", state.view_mode);
                        outcome = exec::save_all_state(
                            &self.state_dir, &recent, &bookmarks, &mode,
                        );
                        if outcome.ok {
                            self.recents_persisted = true;
                        }
                        let kind = if outcome.ok { "save" } else { "unavailable" };
                        let summary = outcome.summary.clone();
                        self.mutate(|state| state.record_action(command.id, None, kind, summary));
                    }
                    "nav.back" => outcome = self.go_back(),
                    "nav.forward" => outcome = self.go_forward(),
                    _ => {}
                }
                debug_exec(command.id, &outcome.summary);
                if command.id == "app.copy_path" || command.id == "action.copy_path" {
                    // The OS clipboard owner must outlive this action, so this
                    // effect stays in the host and keeps its "clipboard" kind.
                    self.copy_text(command.title.to_owned(), command.id);
                } else if !host_handled {
                    let kind = if outcome.ok { "exec" } else { "unavailable" };
                    let summary = outcome.summary;
                    if outcome.ok && command.id == "settings.appearance" {
                        // exec.rs flipped the shared flag; the host applies it
                        // to the live Theme so the change is actually visible.
                        self.apply_theme(exec::is_light());
                    }
                    if outcome.ok && command.id == "action.refresh" {
                        // exec already re-indexed the cwd; install the same
                        // bounded index into the state the view reads.
                        let root =
                            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                        let files = model::index_dir(&root);
                        self.mutate(|state| {
                            state.set_files(files, Some(root));
                            state.record_action(command.id, None, kind, summary);
                        });
                    } else {
                        self.mutate(|state| {
                            state.record_action(command.id, None, kind, summary);
                        });
                    }
                }
            }
        }
    }

    /// "Forget" from the file preview: drop the selected path from the recent
    /// list and report honestly whether it was actually remembered before.
    fn forget_recent_live(&mut self) {
        let (path, name) = {
            let state = self.ctl.get();
            let Some(hit) = state.selected_hit() else { return };
            let Some(index) = hit.file else { return };
            let Some(file) = state.files.get(index) else { return };
            (file.path.clone(), file.name.clone())
        };
        let display = path.to_string_lossy().into_owned();
        self.mutate(|state| {
            let removed = state.forget_recent(&path);
            state.record_action(
                "palette.forget_recent",
                Some(display.clone()),
                if removed { "forget" } else { "forget-miss" },
                if removed {
                    format!("Forgot {name}")
                } else {
                    format!("{name} was not in recent")
                },
            );
        });
        // A successful forget must survive a restart too.
        self.persist_recents();
    }
}

impl App for PaletteApp {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame Command".to_owned(),
            width: 720.0,
            height: 560.0,
            min_width: 560.0,
            min_height: 440.0,
            titlebar_hidden: true,
            csd: true,
            csd_corner_radius: 16.0,
            csd_shadow: true,
            placement: WindowPlacement::Center,
            ..WindowConfig::default()
        }
    }

    fn full_bleed_layout(&self) -> bool {
        true
    }

    fn theme(&self) -> Theme {
        self.theme
    }

    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        if name != "palette" {
            return None;
        }
        let state = self.ctl.get();
        Some(serde_json::json!({
            "root": state.root.as_ref().map(|root| root.to_string_lossy()),
            "file_count": state.files.len(),
            "query": state.query,
            "selection": state.selection,
            "last_action": state.last_action,
            "last_path": state.last_path,
            "last_kind": state.last_kind,
            "toast": state.toast,
            "top_hit": state.top_hit(),
            "recent_count": state.recent.len(),
            "bookmark_count": state.bookmarks.len(),
            "persisted": self.recents_persisted,
            "calc_value": state.calc.as_ref().map(|calc| calc.value.as_str()),
            "view_mode": format!("{:?}", state.view_mode),
            "hidden": state.hidden,
            "dir_index": self.dir_index,
            "dir_depth": self.dir_history.len(),
        }))
    }

    fn on_event(&mut self, event: &AmeEvent) {
        match event {
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let lower = key.to_ascii_lowercase();
                // Real side effects are dispatched here, outside the pure
                // `mutate` closure so they cannot re-borrow the state handle.
                // Plain ⌘C is swallowed by the engine's focused-text-field
                // clipboard handler (it copies the search selection instead).
                // ⌥⌘C reaches the app on every platform and runs the same
                // `palette.copy_path` action as the clickable action-bar chip.
                let live_copy = lower == "c"
                    && key.chars().count() == 1
                    && !modifiers.shift
                    && ((modifiers.alt && (modifiers.control || modifiers.super_key))
                        || (modifiers.control && !modifiers.super_key && !modifiers.alt));
                let live_run = key == "Named(Enter)";
                if live_copy {
                    self.copy_path_live();
                } else if live_run {
                    self.run_live();
                } else {
                    self.mutate(|state| match key.as_str() {
                        "Named(ArrowDown)" => state.move_by(1),
                        "Named(ArrowUp)" => state.move_by(-1),
                        "Named(Escape)" => state.clear_query(),
                        "Named(Backspace)" => state.backspace(),
                        // Space arrives as a named Key (not TextInput) when the
                        // text field has focus. Without this, multi-word queries
                        // like "git commit" collapse to "gitcommit".
                        "Named(Space)" => state.push_char(' '),
                        chord if lower == "k"
                            && (modifiers.control || modifiers.super_key)
                            && !modifiers.alt =>
                        {
                            let _ = chord;
                            state.toggle_hidden();
                        }
                        chord if lower == "c" && modifiers.control && modifiers.shift => {
                            let _ = chord;
                            state.toggle_compact();
                        }
                        other if other.chars().count() == 1
                            && !modifiers.control
                            && !modifiers.super_key
                            && !modifiers.alt =>
                        {
                            if let Some(ch) = other.chars().next().filter(|ch| !ch.is_control()) {
                                state.push_char(ch);
                            }
                        }
                        _ => {}
                    });
                }
                debug_key(&format!(
                    "key={key:?} ctrl={} super={} alt={} shift={}",
                    modifiers.control, modifiers.super_key, modifiers.alt, modifiers.shift
                ));
            }
            AmeEvent::TextInput(text) | AmeEvent::ImeCommit(text) => {
                // X11 delivers some named keys as TextInput control characters
                // when the TextField has focus — Escape arrives as \u{1b}
                // (never as Key "Named(Escape)" pressed=true), and Delete as
                // \u{7f}. Interpret them here so Escape actually clears the
                // query and Delete backspaces; raw control chars would render
                // as a tofu box and corrupt the search (e.g. "git⏎git commit").
                let is_escape = text.chars().any(|ch| ch == '\u{1b}');
                let deletes: usize = text
                    .chars()
                    .filter(|ch| *ch == '\u{7f}' || *ch == '\u{8}')
                    .count();
                self.mutate(|state| {
                    if is_escape {
                        state.clear_query();
                    } else if deletes > 0 {
                        for _ in 0..deletes {
                            state.backspace();
                        }
                    } else {
                        state.push_text(text);
                    }
                });
                debug_key(&format!("text={text:?}"));
            }
            AmeEvent::ActionInvoked { action_id, value, .. }
                if action_id == "palette.search.changed" =>
            {
                // The focused TextField consumes printable keys and reports
                // the whole edited value here. Without this, only the first
                // focus-free character reaches the engine and the rest of a
                // typed query is silently dropped (e.g. "git" -> "g").
                if let Some(ame_ui::event::ActionValue::Text(text)) = value {
                    self.mutate(|state| state.set_query(text.clone()));
                }
            }
            // A real focus gain arms the launcher-like auto-hide. X11 delivers
            // Focused(false) during initial window mapping BEFORE any focus
            // gain; hiding then made every first frame the closed view.
            AmeEvent::Focused(true) => {
                self.ever_focused = true;
            }
            // Spotlight/Raycast: after the window has actually been focused,
            // losing focus hides the palette; the global hotkey (or ⌘K) summons
            // it back. Only `hidden` changes — the App API has no native hide.
            AmeEvent::Focused(false) if self.ever_focused => {
                if !self.ctl.get().hidden {
                    // Auto-hide is a window concern, not a user command. Do NOT
                    // call record_action here: a blur caused by opening a real
                    // file would overwrite the meaningful `last_kind` (open /
                    // exec / clipboard) and make real actions look like a blur.
                    self.mutate(|state| state.hidden = true);
                    debug_key("focus-lost → hidden");
                }
            }
            AmeEvent::ActionInvoked { action_id, .. } => {
                match action_id.as_str() {
                    "palette.submit" | "palette.run" => self.run_live(),
                    "palette.copy_path" => self.copy_path_live(),
                    "palette.forget_recent" => self.forget_recent_live(),
                    "palette.clear" => self.mutate(|state| state.clear_query()),
                    "palette.toggle_hidden" => self.mutate(|state| state.toggle_hidden()),
                    "palette.toggle_compact" => self.mutate(|state| state.toggle_compact()),
                    "palette.bookmarks" => self.mutate(|state| {
                        let enter = state.view_mode != model::ViewMode::Bookmarks;
                        state.set_query(String::new());
                        state.set_view_mode(if enter {
                            model::ViewMode::Bookmarks
                        } else {
                            model::ViewMode::All
                        });
                        state.record_action(
                            "palette.bookmarks", None, "navigate",
                            if enter {
                                format!("Bookmarks · {} saved", state.bookmarks.len())
                            } else {
                                "Back to all results".to_owned()
                            },
                        );
                    }),
                    other => {
                        if let Some(rank) = other
                            .strip_prefix("palette.row.")
                            .and_then(|tail| tail.parse::<usize>().ok())
                        {
                            self.mutate(|state| state.select_index(rank));
                        }
                    }
                }
                debug_key(&format!("action={action_id}"));
            }
            _ => {}
        }
        // Same state that `state_json` serializes, mirrored after dispatch.
        debug_state(&self.ctl.get(), self.recents_persisted, self.dir_index, self.dir_history.len());
    }

    fn on_global_hotkey(&mut self, chord_id: u32) {
        use ame_ui::core::window::native_hotkey::{
            DEFAULT_HOTKEY_CHORD_ID, LINUX_HOTKEY_CHORD_ID,
        };
        if chord_id == LINUX_HOTKEY_CHORD_ID || chord_id == DEFAULT_HOTKEY_CHORD_ID {
            // Ctrl+Space (Linux) / Option+Space (macOS) summons the palette
            // from any application. Focus loss already hid it in the common
            // case, so a summon clears the stale query for a fresh search.
            // Pressing again while visible toggles it closed (E2E's ⌘K path
            // stays a separate in-app toggle). The window layer shows+focuses
            // the native window right after this callback; re-centering the
            // already-created window is NOT exposed by the App API.
            self.mutate(|state| {
                let was_hidden = state.hidden;
                state.hidden = !was_hidden;
                if was_hidden {
                    state.clear_query();
                }
                state.record_action(
                    "palette.global_hotkey",
                    None,
                    "hotkey",
                    if state.hidden {
                        "Palette hidden · hotkey to summon".to_owned()
                    } else {
                        "Palette summoned · search cleared".to_owned()
                    },
                );
            });
            eprintln!("AME_PALETTE_HOTKEY: chord={chord_id}");
        }
    }

    /// Focus the search field on summon so the OS IME (XIM/ibus) engages.
    fn autofocus_first_field(&self) -> bool { true }
    fn view(&mut self) -> View {
        let state = self.ctl.get();
        // Raycast/Spotlight style: every summon re-centers the native window,
        // even after the user has moved it. This runs on the event-loop thread,
        // so Ame's registered primary window can be moved with one command.
        if self.last_hidden && !state.hidden {
            WindowManager::global().center(PRIMARY_WINDOW_KEY);
        }
        self.last_hidden = state.hidden;
        ui::view(&state, &self.theme, &state.files)
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    run_with(create_app)
}
