//! Pure model for Ame Command: ranking/state, plus the recents file codec.
//! Compiled by both the example and the offscreen pin; only std + serde_json.

use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};
use super::calc::{self, CalcResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub category: &'static str,
    pub icon: &'static str,
    pub shortcut: &'static str,
    /// Ranking label only. Execution is decided by `exec.rs`, never by this field.
    pub action: &'static str,
}

impl Command {
    pub const fn new(
        id: &'static str,
        title: &'static str,
        subtitle: &'static str,
        category: &'static str,
        icon: &'static str,
        shortcut: &'static str,
        action: &'static str,
    ) -> Self {
        Self { id, title, subtitle, category, icon, shortcut, action }
    }
}

/// Index cap: 2000 entries keeps every caller cheap and deterministic.
pub const MAX_INDEXED_FILES: usize = 2000;

/// Upper bound on remembered opens: 50 keeps ranking cheap and deterministic.
pub const MAX_RECENT: usize = 50;

/// A real on-disk entry found by [`index_dir`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileHit {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub icon: &'static str,
}

/// One remembered open; most recently used is always at index 0. Serde derives
/// make this the on-disk DTO too, so no parallel type can drift from the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentEntry {
    pub path: PathBuf,
    pub name: String,
    pub uses: u32,
}

/// Directory for recents: `AME_PALETTE_STATE_DIR`, else XDG state, else HOME.
/// The env override keeps E2E fixture runs out of the developer's real home.
pub fn state_dir() -> PathBuf {
    std::env::var_os("AME_PALETTE_STATE_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_STATE_HOME").map(|d| PathBuf::from(d).join("ame-command")))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/ame-command")))
        .unwrap_or_else(|| PathBuf::from(".local/share/ame-command"))
}

fn recents_path(dir: &Path) -> PathBuf {
    dir.join("recents.json")
}

/// Load recents; missing/corrupt/unreadable files return an empty list, never panic.
pub fn load_recents(dir: &Path) -> Vec<RecentEntry> {
    let Ok(bytes) = std::fs::read(recents_path(dir)) else { return Vec::new(); };
    serde_json::from_slice::<Vec<RecentEntry>>(&bytes)
        .unwrap_or_default().into_iter().take(MAX_RECENT).collect()
}

/// Atomically write recents (temp + rename), capped at [`MAX_RECENT`] in order.
/// I/O errors are returned as text; every caller ignores them gracefully.
pub fn save_recents(dir: &Path, recent: &[RecentEntry]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let bytes = serde_json::to_vec(&recent[..recent.len().min(MAX_RECENT)])
        .map_err(|error| error.to_string())?;
    let final_path = recents_path(dir);
    let temp_path = dir.join(format!("recents-{}.tmp", std::process::id()));
    std::fs::write(&temp_path, bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&temp_path, &final_path).map_err(|error| error.to_string())
}

/// Upper bound on remembered bookmarks, newest first.
pub const MAX_BOOKMARKS: usize = 50;

fn bookmarks_path(dir: &Path) -> PathBuf {
    dir.join("bookmarks.json")
}

/// Load bookmarks; missing/corrupt/unreadable files yield an empty list, never panic.
pub fn load_bookmarks(dir: &Path) -> Vec<PathBuf> {
    let Ok(bytes) = std::fs::read(bookmarks_path(dir)) else { return Vec::new(); };
    serde_json::from_slice::<Vec<PathBuf>>(&bytes)
        .unwrap_or_default().into_iter().take(MAX_BOOKMARKS).collect()
}

/// Atomically write bookmarks (temp + rename), capped at [`MAX_BOOKMARKS`].
pub fn save_bookmarks(dir: &Path, bookmarks: &[PathBuf]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let bytes = serde_json::to_vec(&bookmarks[..bookmarks.len().min(MAX_BOOKMARKS)])
        .map_err(|error| error.to_string())?;
    let final_path = bookmarks_path(dir);
    let temp_path = dir.join(format!("bookmarks-{}.tmp", std::process::id()));
    std::fs::write(&temp_path, bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&temp_path, &final_path).map_err(|error| error.to_string())
}

/// Built-in icon chosen by kind/extension (all names resolve in `ame_ui::icons`).
fn icon_for(name: &str, is_dir: bool) -> &'static str {
    if is_dir { return "folder"; }
    let ext = name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase());
    match ext.as_deref() {
        Some("md" | "txt" | "log" | "rst") => "file_text",
        Some("rs" | "py" | "js" | "ts" | "json" | "toml" | "c" | "h" | "sh") => "file_code",
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "svg") => "image",
        Some("zip" | "tar" | "gz" | "7z") => "file_archive",
        Some("db" | "sqlite" | "sqlite3") => "database",
        Some("csv" | "xls" | "xlsx") => "table",
        _ => "file",
    }
}

fn sort_hits(mut hits: Vec<FileHit>) -> Vec<FileHit> {
    hits.sort_by(|left, right| left.path.cmp(&right.path));
    hits
}

/// Bounded recursive walk: hidden names/symlinks skipped, sorted, deterministic.
pub fn index_dir(root: &Path) -> Vec<FileHit> {
    let mut hits = Vec::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(root.to_path_buf());
    while let Some(dir) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue; };
        let mut children: Vec<PathBuf> =
            entries.filter_map(|entry| entry.ok().map(|entry| entry.path())).collect();
        children.sort();
        for path in children {
            let Some(name) = path.file_name().and_then(|name| name.to_str()).map(str::to_owned)
            else { continue; };
            if name.starts_with('.') { continue; }
            let Ok(metadata) = std::fs::symlink_metadata(&path) else { continue; };
            if metadata.file_type().is_symlink() { continue; }
            let is_dir = metadata.is_dir();
            let icon = icon_for(&name, is_dir);
            if is_dir { queue.push_back(path.clone()); }
            hits.push(FileHit { path, name, is_dir, icon });
            if hits.len() >= MAX_INDEXED_FILES { return sort_hits(hits); }
        }
    }
    sort_hits(hits)
}

/// 42 unique, icon-backed commands (no orange fills). Two per line keeps this
/// pure catalog compact so the model can carry real persistence beside it.
pub static COMMANDS: &[Command] = &[
    Command::new("app.search_files", "Search Files", "Find a file by name anywhere", "Suggested", "search", "⌘⇧F", "action.search_files"), Command::new("app.recent", "Recent Items", "Jump back into your recent work", "Suggested", "clock", "⌘Y", "action.recent"),
    Command::new("app.command_palette", "Toggle Command Palette", "Show or hide this palette", "Suggested", "terminal", "⌘K", "action.toggle_palette"), Command::new("app.quick_actions", "Quick Actions", "Browse actions for this context", "Suggested", "grid", "⌘A", "action.quick_actions"),
    Command::new("action.copy_path", "Copy Path", "Copy the selected path to clipboard", "Actions", "copy", "⌘⇧C", "action.copy_path"), Command::new("action.save_all", "Save All App State", "Write all app state to disk now", "Actions", "save", "⌘S", "action.save_all"),
    Command::new("action.new_file", "New File", "Create an empty document", "Actions", "file_text", "⌘N", "action.new_file"), Command::new("action.duplicate", "Duplicate Selection", "Make a copy alongside the original", "Actions", "layers", "⌘D", "action.duplicate"),
    Command::new("action.trash", "Move to Trash", "Move selected items to trash", "Actions", "trash", "⌘⌫", "action.trash"), Command::new("action.refresh", "Refresh", "Reload the current view", "Actions", "refresh", "⌘R", "action.refresh"),
    Command::new("action.share", "Share", "Share through the system sheet", "Actions", "upload", "⌘⇧S", "action.share"), Command::new("file.open_recent", "Open Recent Project", "ame-ui workspace", "Files", "file_code", "⌘O", "file.open_recent"),
    Command::new("file.reveal", "Reveal in Finder", "Show the selected file on disk", "Files", "file", "⌘⇧R", "file.reveal"), Command::new("file.rename", "Rename File", "Rename the selection in place", "Files", "pencil", "⌘⇧N", "file.rename"),
    Command::new("file.archive", "Archive Selection", "Create a compressed archive", "Files", "file_archive", "⌥⇧A", "file.archive"), Command::new("file.markdown", "Open README", "Markdown document", "Files", "file_text", "⌘M", "file.markdown"),
    Command::new("file.image", "Open Image", "Preview an image asset", "Files", "image", "⌘I", "file.image"), Command::new("file.database", "Inspect Database", "Browse tables and rows", "Files", "database", "⌘⇧D", "file.database"),
    Command::new("file.table", "Open Spreadsheet", "Table view of current data", "Files", "table", "⌘T", "file.table"), Command::new("nav.go_home", "Go to Home", "Open the home folder", "Navigate", "home", "⌘⇧H", "nav.home"),
    Command::new("nav.go_desktop", "Go to Desktop", "Open the desktop folder", "Navigate", "monitor", "⌘⇧D", "nav.desktop"), Command::new("nav.go_settings", "Go to Settings", "Open application settings", "Navigate", "settings", "⌘,", "nav.settings"),
    Command::new("nav.back", "Go Back", "Return to the previous location", "Navigate", "back", "⌘[", "nav.back"), Command::new("nav.forward", "Go Forward", "Return to the next location", "Navigate", "forward", "⌘]", "nav.forward"),
    Command::new("nav.bookmark", "Add Bookmark", "Bookmark this location", "Navigate", "bookmark_add", "⌘B", "nav.bookmark"), Command::new("git.status", "Git Status", "Show working tree status", "Git", "check_circle", "⌘⇧G", "git.status"),
    Command::new("git.commit", "Commit Changes", "Git: stage and commit with message", "Git", "check", "⌘↵", "git.commit"), Command::new("git.push", "Push to Remote", "Upload committed changes", "Git", "upload", "⌘⇧P", "git.push"),
    Command::new("git.pull", "Pull from Remote", "Fetch and integrate changes", "Git", "download", "⌘⇧U", "git.pull"), Command::new("git.branch", "Switch Branch", "Check out another branch", "Git", "layers", "⌘⇧B", "git.branch"),
    Command::new("git.diff", "View Diff", "Inspect unstaged changes", "Git", "code", "⌘⇧D", "git.diff"), Command::new("git.log", "Show Log", "Browse recent commits", "Git", "list", "⌘⇧L", "git.log"),
    Command::new("settings.open", "Open Settings", "Preferences and workspace settings", "Settings", "settings", "⌘,", "settings.open"), Command::new("settings.appearance", "Change Appearance", "Switch light and dark theme", "Settings", "sliders", "⌥⇧A", "settings.appearance"),
    Command::new("settings.shortcuts", "Edit Shortcuts", "Customize keyboard shortcuts", "Settings", "terminal", "⌘⇧K", "settings.shortcuts"), Command::new("settings.notifications", "Notification Settings", "Manage alerts and banners", "Settings", "bell", "⌘⇧N", "settings.notifications"),
    Command::new("settings.account", "Account", "Sign-in and sync settings", "Settings", "mail", "⌘⇧U", "settings.account"), Command::new("media.play", "Play Media", "Resume playback", "Media", "volume", "⌥Space", "media.play"),
    Command::new("media.music", "Open Music", "Open your music app / library", "Media", "music", "⌘⇧M", "media.music"), Command::new("media.video", "Open Video", "Open your video app / library", "Media", "video", "⌘⇧V", "media.video"),
    Command::new("media.wifi", "Toggle Wi-Fi", "Connect or disconnect networks", "Media", "wifi", "⌥W", "media.wifi"), Command::new("media.lock", "Lock Screen", "Lock the current session", "Media", "lock", "⌘⇧L", "media.lock"),
];

/// Honest, dependency-free status label for a catalog command. The pure view
/// builder and the measurement pins both include this file, so the label never
/// depends on a live OS and never promises an effect `exec.rs` won't perform.
pub fn command_status(id: &str) -> &'static str {
    match id {
        "git.status" => "Runs git status (read-only)",
        "git.log" => "Runs git log (read-only)",
        "git.diff" => "Runs git diff --stat (read-only)",
        "git.commit" | "git.push" | "git.pull" | "git.branch"
        | "action.trash" | "file.rename" | "file.archive"
        | "action.new_file" | "action.duplicate" | "media.lock" =>
            "No safe automatic execution",
        "nav.go_home" | "nav.go_desktop" => "Opens a real folder",
        "file.reveal" | "file.open_recent" => "Opens the recent file / folder",
        "action.copy_path" | "app.copy_path" => "Copies to the clipboard",
        "action.refresh" => "Re-indexes this folder",
        "settings.appearance" => "Switches light / dark theme",
        "media.play" => "Toggles playback",
        "media.wifi" => "Toggles Wi-Fi",
        "app.search_files" => "Searches files",
        "app.recent" => "Opens recent items",
        "app.command_palette" => "Toggles the palette",
        "app.quick_actions" => "Opens Actions",
        "nav.back" => "Returns to the previous folder",
        "nav.forward" => "Returns to the next folder",
        "nav.bookmark" => "Bookmarks this folder and saves it",
        "action.save_all" => "Saves all app state to disk",
        "media.music" => "Opens the default music app",
        "media.video" => "Opens the default video app",
        "file.markdown" => "Opens a README",
        "file.image" => "Opens an image",
        "file.database" => "Opens a database",
        "file.table" => "Opens a spreadsheet",
        "nav.go_settings" | "settings.open" | "settings.shortcuts"
        | "settings.notifications" | "settings.account" => "Opens system settings",
        // Sharing is the ONE genuinely interactive command: the OS share sheet
        // needs a person to pick a destination. A CLI cannot honestly complete
        // it on Linux (there is no stable CLI share sheet), so it stays honest.
        "action.share" => "Interactive · opens the system share sheet",
        _ => "Interactive · use the app UI",
    }
}

/// Field score tiers (best first): exact, prefix, word boundary, subsequence.
fn field_score(query: &str, field: &str) -> Option<i32> {
    if query.is_empty() || field.is_empty() { return None; }
    let hay = field.to_ascii_lowercase();
    if hay == query { return Some(1200); }
    if hay.starts_with(query) { return Some(900); }
    let bytes = hay.as_bytes();
    let mut best_boundary = None;
    for index in 0..bytes.len() {
        let boundary = index == 0 || !bytes[index - 1].is_ascii_alphanumeric();
        if boundary && hay.get(index..).is_some_and(|tail| tail.starts_with(query)) {
            let score = 740 - (index as i32).min(200);
            best_boundary = Some(best_boundary.map_or(score, |prev: i32| prev.max(score)));
        }
    }
    if let Some(score) = best_boundary { return Some(score); }
    let starts = word_starts(&hay);
    if let Some(score) = initials_score(query, &hay, &starts) { return Some(score); }
    let mut cursor = hay.char_indices();
    let mut first = None;
    let mut last = 0usize;
    for wanted in query.chars() {
        let mut found = false;
        while let Some((index, ch)) = cursor.next() {
            if ch == wanted {
                first.get_or_insert(index);
                last = index + ch.len_utf8();
                found = true;
                break;
            }
        }
        if !found { return None; }
    }
    let first = first?;
    let span = last.saturating_sub(first) as i32;
    Some((230 - (first as i32).min(60) - (span / 3).min(80)).max(40))
}

/// Acronym tier: word-start initials outrank subsequences, never prefixes.
fn initials_score(query: &str, hay: &str, starts: &[usize]) -> Option<i32> {
    let wanted: Vec<char> = query.chars().collect();
    let mut cursor = 0usize;
    let mut first = None;
    let mut last = 0usize;
    for &start in starts {
        if cursor == wanted.len() { break; }
        let ch = hay.get(start..)?.chars().next()?;
        if ch == wanted[cursor] {
            first.get_or_insert(start);
            last = start + ch.len_utf8();
            cursor += 1;
        }
    }
    if cursor != wanted.len() { return None; }
    let first = first?;
    let span = last.saturating_sub(first) as i32;
    Some(700 - (first as i32).min(20) - (span / 10).min(60))
}

fn word_starts(hay: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut previous: Option<char> = None;
    for (index, ch) in hay.char_indices() {
        if previous.is_none_or(|prev| !prev.is_ascii_alphanumeric()) { starts.push(index); }
        previous = Some(ch);
    }
    starts
}

/// Weighted best-field score: title > id > subtitle > action > category.
fn command_score(query: &str, command: &Command) -> i32 {
    let weighted = |field: &str, numerator: i32| {
        field_score(query, field).map(|score| score * numerator / 10).unwrap_or(0)
    };
    weighted(command.title, 10)
        .max(weighted(command.id, 9))
        .max(weighted(command.subtitle, 6))
        .max(weighted(command.action, 5))
        .max(weighted(command.category, 5))
}

/// Root Search: a missing query letter excludes; empty keeps stable id order.
pub fn search(query: &str, commands: &[Command]) -> Vec<(usize, i32)> {
    let query = query.trim().to_ascii_lowercase();
    let query = query.as_str();
    let empty = query.is_empty();
    let mut ranked: Vec<(usize, i32)> = commands.iter().enumerate()
        .filter_map(|(index, command)| {
            if empty { return Some((index, 0)); }
            let score = command_score(query, command);
            (score > 0).then_some((index, score))
        })
        .collect();
    ranked.sort_by(|&(left_index, left_score), &(right_index, right_score)| {
        if query.trim().is_empty() { return commands[left_index].id.cmp(&commands[right_index].id); }
        right_score.cmp(&left_score)
            .then_with(|| commands[left_index].id.len().cmp(&commands[right_index].id.len()))
            .then_with(|| commands[left_index].id.cmp(&commands[right_index].id))
    });
    ranked
}

/// Result group: real files compete with commands in one ranked list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    /// Inline calculation answer; always the very first row for a math query.
    Calc,
    /// Recently opened files, first so their header leads a non-empty query.
    Recent,
    /// A persisted bookmark: Enter navigates to the saved folder.
    Bookmarks,
    Commands,
    Files,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoredHit {
    pub section: Section,
    pub score: i32,
    pub command: Option<usize>,
    pub file: Option<usize>,
    /// Index into `PaletteState::bookmarks` for a `Section::Bookmarks` row.
    pub bookmark: Option<usize>,
}

impl ScoredHit {
    /// Section header text: command categories as before, `FILES` for files.
    pub fn group_label<'a>(&self, commands: &'a [Command]) -> &'a str {
        match self.section {
            Section::Calc => "Calc",
            Section::Recent => "Recent",
            Section::Bookmarks => "Bookmarks",
            Section::Files => "Files",
            Section::Commands => self.command.and_then(|i| commands.get(i))
                .map(|command| command.category).unwrap_or("Commands"),
        }
    }
}

fn command_order(left: usize, right: usize, commands: &[Command]) -> std::cmp::Ordering {
    commands[left].id.len().cmp(&commands[right].id.len())
        .then_with(|| commands[left].id.cmp(&commands[right].id))
}

/// Pinned ramp: 1 use -> 0, 2 -> 60, 3 -> 120, 4 -> 180, 5+ -> 240. Pure and saturating.
pub fn recent_bonus(uses: u32) -> i32 {
    (uses.saturating_sub(1).min(4) as i32) * 60
}

/// Files + commands share one field; `recent` adds [`recent_bonus`].
pub fn search_with_context(
    query: &str,
    commands: &[Command],
    files: &[FileHit],
    recent: &[RecentEntry],
) -> Vec<ScoredHit> {
    let mut hits: Vec<ScoredHit> = search(query, commands)
        .into_iter()
        .map(|(command, score)| ScoredHit {
            section: Section::Commands, score, command: Some(command), file: None, bookmark: None,
        })
        .collect();
    let query = query.trim().to_ascii_lowercase();
    if !query.is_empty() {
        let mut ranked: Vec<(usize, i32)> = files
            .iter().enumerate()
            .filter_map(|(index, file)| {
                let base = field_score(&query, &file.name)? * 12 / 10;
                let bonus = recent.iter()
                    .find(|entry| entry.path == file.path)
                    .map_or(0, |entry| recent_bonus(entry.uses));
                let score = base + bonus;
                (score > 0).then_some((index, score))
            })
            .collect();
        ranked.sort_by(|&(left, left_score), &(right, right_score)| {
            left_score.cmp(&right_score)
                .then_with(|| files[left].path.cmp(&files[right].path))
        });
        ranked.truncate(8);
        hits.extend(ranked.into_iter().map(|(file, score)| ScoredHit {
            section: Section::Files, score, command: None, file: Some(file), bookmark: None,
        }));
    }
    hits.sort_by(|left, right| {
        right.score.cmp(&left.score).then_with(|| left.section.cmp(&right.section))
            .then_with(|| match (left.section, right.section) {
                (Section::Commands, Section::Commands) =>
                    command_order(left.command.unwrap(), right.command.unwrap(), commands),
                (Section::Files, Section::Files) =>
                    files[left.file.unwrap()].path.cmp(&files[right.file.unwrap()].path),
                _ => left.section.cmp(&right.section), // commands before files on a tie
            })
    });
    hits
}

#[allow(dead_code)] // pin-only API in the example binary; used by req_palette
pub fn search_with_files(query: &str, commands: &[Command], files: &[FileHit]) -> Vec<ScoredHit> {
    search_with_context(query, commands, files, &[])
}

/// Clamp an arbitrary index into `0..len`.
pub fn clamp_selection(current: usize, len: usize) -> usize {
    if len == 0 { 0 } else { current.min(len - 1) }
}

pub fn move_selection(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 { return 0; }
    let width = len as isize;
    (clamp_selection(current, len) as isize + delta).rem_euclid(width) as usize
}

/// Which subset the palette shows. `All` is the default, so every pin keeps its
/// original behaviour. Pure state: no OS access and no filesystem reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    All,
    Recent,
    Actions,
    /// Persisted bookmarks, newest first; reachable after `nav.bookmark` and
    /// from the clickable "bookmarks" chip in the search bar.
    Bookmarks,
}

impl ViewMode {
    /// Search-bar badge label (empty in the default view).
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "",
            Self::Recent => "recent",
            Self::Actions => "actions",
            Self::Bookmarks => "bookmarks",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteState {
    pub query: String,
    pub selection: usize,
    /// ⌘K / ctrl+K: minimal closed state.
    pub hidden: bool,
    /// ctrl+shift+C: Raycast-style Compact Mode (no preview, no section headers).
    pub compact: bool,
    /// Which subset the result list currently shows (default: `All`).
    pub view_mode: ViewMode,
    /// Real on-disk index for `AME_PALETTE_ROOT` (empty in the pure pins).
    pub files: Vec<FileHit>,
    /// Directory the index was built from (drilled-into folders update it).
    pub root: Option<PathBuf>,
    /// Recently used tail, newest first; loaded from and saved to disk by the host.
    pub recent: Vec<RecentEntry>,
    /// Persisted bookmark paths, newest first; `bookmarks.json` codec above.
    pub bookmarks: Vec<PathBuf>,
    pub last_action: Option<String>,
    /// Selected/touched path, exposed as `last_path` in `state_json`.
    pub last_path: Option<String>,
    /// Kind of the last action: clipboard/open/navigate/exec/unavailable
    /// (plus `dry-run` from the legacy pure pin path).
    pub last_kind: Option<String>,
    /// Transient footer toast: cleared on the next query edit or navigation.
    pub toast: Option<String>,
    /// Inline calc/conversion answer, refreshed on every query change.
    pub calc: Option<CalcResult>,
}

impl Default for PaletteState {
    fn default() -> Self {
        Self::new()
    }
}

impl PaletteState {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            selection: 0,
            hidden: false,
            compact: false,
            view_mode: ViewMode::All,
            files: Vec::new(),
            root: None,
            recent: Vec::new(),
            bookmarks: Vec::new(),
            last_action: None,
            last_path: None,
            last_kind: None,
            toast: None,
            calc: None,
        }
    }

    /// Install the one-time index built by the host from `AME_PALETTE_ROOT`.
    pub fn with_files(mut self, files: Vec<FileHit>, root: Option<PathBuf>) -> Self {
        self.set_files(files, root);
        self
    }

    pub fn set_files(&mut self, files: Vec<FileHit>, root: Option<PathBuf>) {
        self.files = files;
        self.root = root;
        self.selection = 0;
        self.sync_selection_path();
    }

    /// Switch subsets, resetting selection so Enter acts on the first row.
    pub fn set_view_mode(&mut self, mode: ViewMode) {
        self.view_mode = mode;
        self.selection = 0;
        self.toast = None;
        self.sync_selection_path();
    }

    #[allow(dead_code)] // pin-only API in the example binary; used by req_palette
    pub fn results(&self) -> Vec<(usize, i32)> {
        search(&self.query, COMMANDS)
    }

    /// Apply the view filter and the optional calc row (default view only).
    fn finish(&self, mut hits: Vec<ScoredHit>) -> Vec<ScoredHit> {
        match self.view_mode {
            ViewMode::All => {}
            ViewMode::Recent => hits.retain(|hit| matches!(hit.section,
                Section::Recent | Section::Bookmarks)),
            ViewMode::Actions => hits.retain(|hit| hit.section == Section::Commands
                && hit.command.is_some_and(|i| COMMANDS[i].category == "Actions")),
            ViewMode::Bookmarks => hits.retain(|hit| hit.section == Section::Bookmarks),
        }
        if self.calc.is_some() && self.view_mode == ViewMode::All {
            hits.insert(0, ScoredHit {
                section: Section::Calc, score: i32::MAX, command: None, file: None, bookmark: None,
            });
        }
        hits
    }

    /// Bookmark rows, newest first. Typing `bookmark`/`bookmarks` (or being in
    /// the Bookmarks/Recent view) surfaces them; an empty default query never
    /// does, so the original catalog ordering pins stay untouched.
    fn bookmark_hits(&self, query: &str) -> Vec<ScoredHit> {
        let broad = query.is_empty() || query == "bookmark" || query == "bookmarks";
        self.bookmarks.iter().enumerate().filter_map(|(index, path)| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("bookmark");
            let score = if broad { 1500 } else { field_score(query, name)? * 12 / 10 + 900 };
            Some(ScoredHit {
                section: Section::Bookmarks, score, command: None, file: None,
                bookmark: Some(index),
            })
        }).collect()
    }

    /// Commands + files ranked; calc leads, then up to 3 matching recents.
    /// `Recent` shows the whole tail even when empty; `Actions` filters to one category.
    pub fn hits(&self) -> Vec<ScoredHit> {
        let mut ranked = search_with_context(&self.query, COMMANDS, &self.files, &self.recent);
        let query = self.query.trim().to_ascii_lowercase();
        let recent_view = self.view_mode == ViewMode::Recent;
        let bookmark_view = self.view_mode == ViewMode::Bookmarks;
        let bookmark_query = query == "bookmark" || query == "bookmarks";
        let bookmark_rows = if bookmark_view || recent_view || bookmark_query {
            self.bookmark_hits(&query)
        } else {
            Vec::new()
        };
        if bookmark_view || (bookmark_query && !bookmark_rows.is_empty()) {
            return self.finish(bookmark_rows);
        }
        if self.recent.is_empty() || (query.is_empty() && !recent_view) {
            ranked.extend(bookmark_rows);
            return self.finish(ranked);
        }
        let cap = if recent_view { self.recent.len() } else { 3 };
        let mut recent_rows: Vec<ScoredHit> = Vec::new();
        let mut shown: Vec<PathBuf> = Vec::new();
        for entry in &self.recent {
            if recent_rows.len() >= cap { break; }
            let score = if query.is_empty() {
                1000
            } else {
                let Some(score) = field_score(&query, &entry.name) else { continue; };
                score * 12 / 10 + recent_bonus(entry.uses)
            };
            let Some(index) = self.files.iter().position(|file| file.path == entry.path)
            else { continue; };
            recent_rows.push(ScoredHit {
                section: Section::Recent, score, command: None, file: Some(index), bookmark: None,
            });
            shown.push(entry.path.clone());
        }
        if recent_rows.is_empty() {
            ranked.extend(bookmark_rows);
            return self.finish(ranked);
        }
        ranked.retain(|hit| hit.file.and_then(|i| self.files.get(i))
            .is_none_or(|file| !shown.iter().any(|path| *path == file.path)));
        recent_rows.extend(ranked);
        recent_rows.extend(bookmark_rows);
        self.finish(recent_rows)
    }

    /// Remember a real open: bump uses and move to front, bounded at [`MAX_RECENT`].
    pub fn note_use(&mut self, path: &Path) {
        if let Some(index) = self.recent.iter().position(|entry| entry.path == path) {
            let uses = self.recent[index].uses.saturating_add(1);
            self.recent[index].uses = uses;
            let entry = self.recent.remove(index);
            self.recent.insert(0, entry);
        } else {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("item").to_owned();
            self.recent.insert(0, RecentEntry { path: path.to_path_buf(), name, uses: 1 });
        }
        self.recent.truncate(MAX_RECENT);
    }

    /// Remember a bookmark, newest first, without duplicates. Returns false if
    /// it was already saved. Persistence is the host's job (exec.rs + palette.rs).
    pub fn note_bookmark(&mut self, path: &Path) -> bool {
        if self.bookmarks.iter().any(|saved| saved == path) { return false; }
        self.bookmarks.insert(0, path.to_path_buf());
        self.bookmarks.truncate(MAX_BOOKMARKS);
        true
    }

    /// Drop a remembered path (the preview's "Forget" button).
    pub fn forget_recent(&mut self, path: &Path) -> bool {
        let Some(index) = self.recent.iter().position(|entry| entry.path == path) else {
            return false;
        };
        self.recent.remove(index);
        true
    }

    /// First row's path, catalog id, or calc answer, mirrored as `top_hit`.
    #[allow(dead_code)] // exposed to the host example; pin-only in this target
    pub fn top_hit(&self) -> Option<String> {
        let hits = self.hits();
        let hit = hits.first()?;
        if hit.section == Section::Calc {
            return self.calc.as_ref().map(|calc| calc.value.clone());
        }
        if let Some(index) = hit.bookmark {
            return self.bookmarks.get(index).map(|path| path.to_string_lossy().into_owned());
        }
        if let Some(index) = hit.file {
            self.files.get(index).map(|file| file.path.to_string_lossy().into_owned())
        } else {
            hit.command.and_then(|i| COMMANDS.get(i)).map(|command| command.id.to_owned())
        }
    }

    pub fn selected_hit(&self) -> Option<ScoredHit> {
        self.hits().get(self.selection).cloned()
    }

    #[allow(dead_code)] // pin-only API in the example binary; used by req_palette
    pub fn selected_command(&self) -> Option<&'static Command> {
        self.results().get(self.selection).map(|(index, _)| &COMMANDS[*index])
    }

    /// `last_path` mirrors the row Enter would act on now, honestly.
    fn sync_selection_path(&mut self) {
        self.last_path = self.selected_hit().and_then(|hit| {
            if let Some(index) = hit.bookmark {
                self.bookmarks.get(index).map(|path| path.to_string_lossy().into_owned())
            } else {
                hit.file.and_then(|index| self.files.get(index))
                    .map(|file| file.path.to_string_lossy().into_owned())
            }
        });
    }

    /// Record a *real* dispatched action, after its side effect.
    pub fn record_action(
        &mut self,
        action: &str,
        path: Option<String>,
        kind: &str,
        toast: String,
    ) {
        self.last_action = Some(action.to_owned());
        self.last_path = path;
        self.last_kind = Some(kind.to_owned());
        self.toast = Some(toast);
    }

    pub fn push_char(&mut self, ch: char) {
        if ch.is_control() { return; }
        self.query.push(ch);
        self.after_query_change();
    }

    pub fn push_text(&mut self, text: &str) {
        // X11 named keys can arrive as TextInput control chars; filter them.
        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if clean.is_empty() { return; }
        self.query.push_str(&clean);
        self.after_query_change();
    }

    pub fn backspace(&mut self) {
        self.query.pop();
        self.after_query_change();
    }

    pub fn clear_query(&mut self) {
        if !self.query.is_empty() { self.query.clear(); }
        self.after_query_change();
    }

    /// Replace the whole query from the focused TextField (typing/paste/IME).
    pub fn set_query(&mut self, query: String) {
        let clean: String = query.chars().filter(|ch| !ch.is_control()).collect();
        if self.query != clean { self.query = clean; }
        self.after_query_change();
    }

    fn after_query_change(&mut self) {
        self.selection = 0;
        self.toast = None;
        self.calc = calc::evaluate(&self.query);
        self.sync_selection_path();
    }

    pub fn move_by(&mut self, delta: isize) {
        let len = self.hits().len();
        self.selection = move_selection(self.selection, len, delta);
        self.toast = None;
        self.sync_selection_path();
    }

    pub fn select_index(&mut self, index: usize) {
        let len = self.hits().len();
        self.selection = clamp_selection(index, len);
        self.toast = None;
        self.sync_selection_path();
    }

    /// Legacy dry run for pure pins; the live app uses `PaletteApp::run_live`.
    #[allow(dead_code)] // pin-only API in the example binary; used by req_palette
    pub fn run_selected(&mut self) {
        if let Some(command) = self.selected_command() {
            self.last_action = Some(command.id.to_owned());
            self.last_kind = Some("dry-run".to_owned());
            self.toast = Some(format!("Ran {} · {}", command.title, command.shortcut));
        }
    }

    pub fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
    }

    pub fn toggle_compact(&mut self) {
        self.compact = !self.compact;
    }

    pub fn result_count_label(&self) -> String {
        let count = self.hits().len();
        format!("{count} result{}", if count == 1 { "" } else { "s" })
    }
}
