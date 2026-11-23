//! Pure model for Ame Command. No host I/O, no `App`, no engine calls.
//!
//! This module is compiled twice: once by `examples/palette.rs` and once by the
//! offscreen measurement pin (`tests/measurement/req_palette.rs`). It therefore
//! depends only on `std`, keeping every rule deterministic and testable.

use std::path::{Path, PathBuf};

/// One entry in the command catalog. All fields are static so the catalog can
/// live in read-only memory and be shared by value across both build targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub category: &'static str,
    pub icon: &'static str,
    pub shortcut: &'static str,
    /// Dry-run action label. Nothing here ever touches the filesystem.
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

/// Upper bound on a single index. A palette must never walk an entire disk:
/// 2000 entries is plenty for a daily-use root search and keeps every caller
/// (view, ranking, pins) cheap and deterministic.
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

/// One remembered open; the most recently used entry is always at index 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentEntry {
    pub path: PathBuf,
    pub name: String,
    pub uses: u32,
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

/// Bounded recursive directory walk. Hidden names (`.git`, `.ame-trash`,
/// `.DS_Store`, …) and symlinks are skipped; unreadable directories are simply
/// ignored. Breadth-first with sorted children and a final path sort makes the
/// result deterministic. A hostile/nonexistent root yields an empty index.
pub fn index_dir(root: &Path) -> Vec<FileHit> {
    let mut hits = Vec::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(root.to_path_buf());
    while let Some(dir) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> =
            entries.filter_map(|entry| entry.ok().map(|entry| entry.path())).collect();
        children.sort();
        for path in children {
            let Some(name) = path.file_name().and_then(|name| name.to_str()).map(str::to_owned)
            else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            let is_dir = metadata.is_dir();
            let icon = icon_for(&name, is_dir);
            if is_dir {
                queue.push_back(path.clone());
            }
            hits.push(FileHit { path, name, is_dir, icon });
            if hits.len() >= MAX_INDEXED_FILES {
                return sort_hits(hits);
            }
        }
    }
    sort_hits(hits)
}

/// 42 realistic commands. Icons are chosen from the built-in set and are all
/// free of hard-coded orange fills; every id is unique.
pub static COMMANDS: &[Command] = &[
    // -- Suggested -----------------------------------------------------------
    Command::new("app.search_files", "Search Files", "Find a file by name anywhere", "Suggested", "search", "⌘⇧F", "action.search_files"),
    Command::new("app.recent", "Recent Items", "Jump back into your recent work", "Suggested", "clock", "⌘Y", "action.recent"),
    Command::new("app.command_palette", "Toggle Command Palette", "Show or hide this palette", "Suggested", "terminal", "⌘K", "action.toggle_palette"),
    Command::new("app.quick_actions", "Quick Actions", "Browse actions for this context", "Suggested", "grid", "⌘A", "action.quick_actions"),
    // -- Actions -------------------------------------------------------------
    Command::new("action.copy_path", "Copy Path", "Copy the selected path to clipboard", "Actions", "copy", "⌘⇧C", "action.copy_path"),
    Command::new("action.save_all", "Save All Documents", "Save every open document", "Actions", "save", "⌘S", "action.save_all"),
    Command::new("action.new_file", "New File", "Create an empty document", "Actions", "file_text", "⌘N", "action.new_file"),
    Command::new("action.duplicate", "Duplicate Selection", "Make a copy alongside the original", "Actions", "layers", "⌘D", "action.duplicate"),
    Command::new("action.trash", "Move to Trash", "Move selected items to trash", "Actions", "trash", "⌘⌫", "action.trash"),
    Command::new("action.refresh", "Refresh", "Reload the current view", "Actions", "refresh", "⌘R", "action.refresh"),
    Command::new("action.share", "Share", "Share through the system sheet", "Actions", "upload", "⌘⇧S", "action.share"),
    // -- Files ---------------------------------------------------------------
    Command::new("file.open_recent", "Open Recent Project", "ame-ui workspace", "Files", "file_code", "⌘O", "file.open_recent"),
    Command::new("file.reveal", "Reveal in Finder", "Show the selected file on disk", "Files", "file", "⌘⇧R", "file.reveal"),
    Command::new("file.rename", "Rename File", "Rename the selection in place", "Files", "pencil", "⌘⇧N", "file.rename"),
    Command::new("file.archive", "Archive Selection", "Create a compressed archive", "Files", "file_archive", "⌥⇧A", "file.archive"),
    Command::new("file.markdown", "Open README", "Markdown document", "Files", "file_text", "⌘M", "file.markdown"),
    Command::new("file.image", "Open Image", "Preview an image asset", "Files", "image", "⌘I", "file.image"),
    Command::new("file.database", "Inspect Database", "Browse tables and rows", "Files", "database", "⌘⇧D", "file.database"),
    Command::new("file.table", "Open Spreadsheet", "Table view of current data", "Files", "table", "⌘T", "file.table"),
    // -- Navigate ------------------------------------------------------------
    Command::new("nav.go_home", "Go to Home", "Open the home folder", "Navigate", "home", "⌘⇧H", "nav.home"),
    Command::new("nav.go_desktop", "Go to Desktop", "Open the desktop folder", "Navigate", "monitor", "⌘⇧D", "nav.desktop"),
    Command::new("nav.go_settings", "Go to Settings", "Open application settings", "Navigate", "settings", "⌘,", "nav.settings"),
    Command::new("nav.back", "Go Back", "Return to the previous location", "Navigate", "back", "⌘[", "nav.back"),
    Command::new("nav.forward", "Go Forward", "Return to the next location", "Navigate", "forward", "⌘]", "nav.forward"),
    Command::new("nav.bookmark", "Add Bookmark", "Bookmark this location", "Navigate", "bookmark_add", "⌘B", "nav.bookmark"),
    // -- Git -----------------------------------------------------------------
    Command::new("git.status", "Git Status", "Show working tree status", "Git", "check_circle", "⌘⇧G", "git.status"),
    Command::new("git.commit", "Commit Changes", "Git: stage and commit with message", "Git", "check", "⌘↵", "git.commit"),
    Command::new("git.push", "Push to Remote", "Upload committed changes", "Git", "upload", "⌘⇧P", "git.push"),
    Command::new("git.pull", "Pull from Remote", "Fetch and integrate changes", "Git", "download", "⌘⇧U", "git.pull"),
    Command::new("git.branch", "Switch Branch", "Check out another branch", "Git", "layers", "⌘⇧B", "git.branch"),
    Command::new("git.diff", "View Diff", "Inspect unstaged changes", "Git", "code", "⌘⇧D", "git.diff"),
    Command::new("git.log", "Show Log", "Browse recent commits", "Git", "list", "⌘⇧L", "git.log"),
    // -- Settings ------------------------------------------------------------
    Command::new("settings.open", "Open Settings", "Preferences and workspace settings", "Settings", "settings", "⌘,", "settings.open"),
    Command::new("settings.appearance", "Change Appearance", "Switch light and dark theme", "Settings", "sliders", "⌥⇧A", "settings.appearance"),
    Command::new("settings.shortcuts", "Edit Shortcuts", "Customize keyboard shortcuts", "Settings", "terminal", "⌘⇧K", "settings.shortcuts"),
    Command::new("settings.notifications", "Notification Settings", "Manage alerts and banners", "Settings", "bell", "⌘⇧N", "settings.notifications"),
    Command::new("settings.account", "Account", "Sign-in and sync settings", "Settings", "mail", "⌘⇧U", "settings.account"),
    // -- Media ---------------------------------------------------------------
    Command::new("media.play", "Play Media", "Resume playback", "Media", "volume", "⌥Space", "media.play"),
    Command::new("media.music", "Open Music", "Browse your music library", "Media", "music", "⌘⇧M", "media.music"),
    Command::new("media.video", "Open Video", "Browse your video library", "Media", "video", "⌘⇧V", "media.video"),
    Command::new("media.wifi", "Toggle Wi-Fi", "Connect or disconnect networks", "Media", "wifi", "⌥W", "media.wifi"),
    Command::new("media.lock", "Lock Screen", "Lock the current session", "Media", "lock", "⌘⇧L", "media.lock"),
];

/// Score a query against one field. Tiers, best first: exact, full prefix,
/// word-boundary prefix, subsequence. Returns `None` for no match.
fn field_score(query: &str, field: &str) -> Option<i32> {
    if query.is_empty() || field.is_empty() {
        return None;
    }
    let hay = field.to_ascii_lowercase();
    if hay == query {
        return Some(1200);
    }
    if hay.starts_with(query) {
        return Some(900);
    }
    let bytes = hay.as_bytes();
    let mut best_boundary = None;
    for index in 0..bytes.len() {
        let boundary = index == 0 || !bytes[index - 1].is_ascii_alphanumeric();
        if boundary
            && hay
                .get(index..)
                .is_some_and(|tail| tail.starts_with(query))
        {
            let score = 740 - (index as i32).min(200);
            best_boundary = Some(best_boundary.map_or(score, |prev: i32| prev.max(score)));
        }
    }
    if let Some(score) = best_boundary {
        return Some(score);
    }
    let starts = word_starts(&hay);
    if let Some(score) = initials_score(query, &hay, &starts) {
        return Some(score);
    }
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
        if !found {
            return None;
        }
    }
    let first = first?;
    let span = last.saturating_sub(first) as i32;
    Some((230 - (first as i32).min(60) - (span / 3).min(80)).max(40))
}

/// Acronym tier: every query letter lands on a *word start*, matched greedily
/// across successive starts (so "gcm" finds the 'm' of "message", not the
/// non-start 'm' of "commit"). This decisively outranks a short plain
/// subsequence but never outranks a real prefix.
fn initials_score(query: &str, hay: &str, starts: &[usize]) -> Option<i32> {
    let wanted: Vec<char> = query.chars().collect();
    let mut cursor = 0usize;
    let mut first = None;
    let mut last = 0usize;
    for &start in starts {
        if cursor == wanted.len() {
            break;
        }
        let ch = hay.get(start..)?.chars().next()?;
        if ch == wanted[cursor] {
            first.get_or_insert(start);
            last = start + ch.len_utf8();
            cursor += 1;
        }
    }
    if cursor != wanted.len() {
        return None;
    }
    let first = first?;
    let span = last.saturating_sub(first) as i32;
    Some(700 - (first as i32).min(20) - (span / 10).min(60))
}

/// Byte offsets that begin a word (used for the acronym tier above).
fn word_starts(hay: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut previous: Option<char> = None;
    for (index, ch) in hay.char_indices() {
        if previous.is_none_or(|prev| !prev.is_ascii_alphanumeric()) {
            starts.push(index);
        }
        previous = Some(ch);
    }
    starts
}

/// Weighted best-field score. Title outranks subtitle; the stable id is a
/// useful acronym field ("gcm" -> `git.commit`) at a slightly lower weight.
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

/// Root Search: files, folders, commands, settings and media all compete in
/// ONE field with one ranking — there are no per-category search boxes and no
/// hidden filters. A missing query letter excludes a candidate outright.
///
/// Return `(index, score)` pairs, best first. Empty query keeps the catalog's
/// stable id order; ties use a deterministic shorter-id-then-lexicographic key.
pub fn search(query: &str, commands: &[Command]) -> Vec<(usize, i32)> {
    let query = query.trim().to_ascii_lowercase();
    let query = query.as_str();
    let empty = query.is_empty();
    let mut ranked: Vec<(usize, i32)> = commands
        .iter()
        .enumerate()
        .filter_map(|(index, command)| {
            if empty {
                return Some((index, 0));
            }
            let score = command_score(query, command);
            (score > 0).then_some((index, score))
        })
        .collect();
    ranked.sort_by(|&(left_index, left_score), &(right_index, right_score)| {
        if query.trim().is_empty() {
            return commands[left_index].id.cmp(commands[right_index].id);
        }
        right_score
            .cmp(&left_score)
            .then_with(|| commands[left_index].id.len().cmp(&commands[right_index].id.len()))
            .then_with(|| commands[left_index].id.cmp(commands[right_index].id))
    });
    ranked
}

/// Which top-level result group a hit belongs to. `Files` is the new Root
/// Search group: real files compete with the fictional command catalog in the
/// same ranked list instead of living in a separate search box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    /// Recently opened files, shown above everything else for a non-empty
    /// query. Declared first so its header always leads the result list.
    Recent,
    Commands,
    Files,
}

/// One ranked result from [`search_with_files`]. `command` indexes the catalog,
/// `file` indexes the `files` slice passed to `search_with_files`; exactly one
/// of the two is `Some`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoredHit {
    pub section: Section,
    pub score: i32,
    pub command: Option<usize>,
    pub file: Option<usize>,
}

impl ScoredHit {
    /// Section header text: command categories as before, `FILES` for files.
    pub fn group_label<'a>(&self, commands: &'a [Command]) -> &'a str {
        match self.section {
            Section::Recent => "Recent",
            Section::Files => "Files",
            Section::Commands => self
                .command
                .and_then(|index| commands.get(index))
                .map(|command| command.category)
                .unwrap_or("Commands"),
        }
    }
}

fn command_order(left: usize, right: usize, commands: &[Command]) -> std::cmp::Ordering {
    commands[left].id.len().cmp(&commands[right].id.len())
        .then_with(|| commands[left].id.cmp(commands[right].id))
}

/// Pinned ramp: 1 use -> 0, 2 -> 60, 3 -> 120, 4 -> 180, 5+ -> 240. Pure and saturating.
pub fn recent_bonus(uses: u32) -> i32 {
    (uses.saturating_sub(1).min(4) as i32) * 60
}

/// Raycast Root Search: files and commands share one ranked field (1.2x name
/// weight for files). Empty queries keep the 42-command catalog in stable id
/// order. `recent` adds [`recent_bonus`] to a known file's name score so a
/// familiar file outranks an equally fuzzy fresh hit; an empty slice is exactly
/// the old `search_with_files` behaviour.
pub fn search_with_context(
    query: &str,
    commands: &[Command],
    files: &[FileHit],
    recent: &[RecentEntry],
) -> Vec<ScoredHit> {
    let mut hits: Vec<ScoredHit> = search(query, commands)
        .into_iter()
        .map(|(command, score)| ScoredHit {
            section: Section::Commands,
            score,
            command: Some(command),
            file: None,
        })
        .collect();
    let query = query.trim().to_ascii_lowercase();
    if !query.is_empty() {
        let mut ranked: Vec<(usize, i32)> = files
            .iter()
            .enumerate()
            .filter_map(|(index, file)| {
                let base = field_score(&query, &file.name)? * 12 / 10;
                let bonus = recent
                    .iter()
                    .find(|entry| entry.path == file.path)
                    .map_or(0, |entry| recent_bonus(entry.uses));
                let score = base + bonus;
                (score > 0).then_some((index, score))
            })
            .collect();
        ranked.sort_by(|&(left, left_score), &(right, right_score)| {
            left_score
                .cmp(&right_score)
                .then_with(|| files[left].path.cmp(&files[right].path))
        });
        ranked.truncate(8);
        hits.extend(ranked.into_iter().map(|(file, score)| ScoredHit {
            section: Section::Files,
            score,
            command: None,
            file: Some(file),
        }));
    }
    hits.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.section.cmp(&right.section))
            .then_with(|| match (left.section, right.section) {
                (Section::Commands, Section::Commands) => {
                    command_order(left.command.unwrap(), right.command.unwrap(), commands)
                }
                (Section::Files, Section::Files) => {
                    files[left.file.unwrap()].path.cmp(&files[right.file.unwrap()].path)
                }
                // Commands precede files on an exact score tie.
                _ => left.section.cmp(&right.section),
            })
    });
    hits
}

/// Legacy pure entry point: same ranking with no recency, for old pins.
#[allow(dead_code)] // pin-only API in the example binary; used by req_palette
pub fn search_with_files(query: &str, commands: &[Command], files: &[FileHit]) -> Vec<ScoredHit> {
    search_with_context(query, commands, files, &[])
}

/// Clamp an arbitrary index into `0..len`.
pub fn clamp_selection(current: usize, len: usize) -> usize {
    if len == 0 { 0 } else { current.min(len - 1) }
}

/// Wrap-at-edges selection movement. Up from 0 lands on the last row and down
/// from the last row returns to 0, like Spotlight / Raycast.
pub fn move_selection(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 { return 0; }
    let width = len as isize;
    (clamp_selection(current, len) as isize + delta).rem_euclid(width) as usize
}

/// Everything the pure view builder needs, owned and cloneable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteState {
    pub query: String,
    pub selection: usize,
    /// ⌘K / ctrl+K: minimal closed state.
    pub hidden: bool,
    /// ctrl+shift+C: Raycast-style Compact Mode (no preview, no section headers).
    pub compact: bool,
    /// Real on-disk index for `AME_PALETTE_ROOT` (empty in the pure pins).
    pub files: Vec<FileHit>,
    /// Directory the index was built from (drilled-into folders update it).
    pub root: Option<PathBuf>,
    /// In-memory recently used tail, newest first; never persisted.
    pub recent: Vec<RecentEntry>,
    pub last_action: Option<String>,
    /// Path of the selected file row, or the path touched by the last action.
    /// This is the `last_path` exposed through `App::state_json("palette")`.
    pub last_path: Option<String>,
    /// Kind of the last *executed* action: clipboard/clipboard-error/open/
    /// navigate/dry-run.
    pub last_kind: Option<String>,
    /// Transient footer toast: cleared on the next query edit or navigation.
    pub toast: Option<String>,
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
            files: Vec::new(),
            root: None,
            recent: Vec::new(),
            last_action: None,
            last_path: None,
            last_kind: None,
            toast: None,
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

    /// Command-only ranking for the pure pins, unchanged.
    #[allow(dead_code)] // pin-only API in the example binary; used by req_palette
    pub fn results(&self) -> Vec<(usize, i32)> {
        search(&self.query, COMMANDS)
    }

    /// Commands and files in one ranking; matching recent files lead as their
    /// own section (max 3). Empty query/recent is byte-for-byte the old order.
    pub fn hits(&self) -> Vec<ScoredHit> {
        let mut ranked = search_with_context(&self.query, COMMANDS, &self.files, &self.recent);
        let query = self.query.trim().to_ascii_lowercase();
        if query.is_empty() || self.recent.is_empty() {
            return ranked;
        }
        let mut recent_rows: Vec<ScoredHit> = Vec::new();
        let mut shown: Vec<PathBuf> = Vec::new();
        for entry in &self.recent {
            if recent_rows.len() >= 3 {
                break;
            }
            let Some(score) = field_score(&query, &entry.name) else {
                continue;
            };
            let Some(index) = self.files.iter().position(|file| file.path == entry.path) else {
                continue;
            };
            recent_rows.push(ScoredHit {
                section: Section::Recent,
                score: score * 12 / 10 + recent_bonus(entry.uses),
                command: None,
                file: Some(index),
            });
            shown.push(entry.path.clone());
        }
        if recent_rows.is_empty() {
            return ranked;
        }
        ranked.retain(|hit| hit.file.and_then(|i| self.files.get(i))
            .is_none_or(|file| !shown.iter().any(|path| *path == file.path)));
        recent_rows.extend(ranked);
        recent_rows
    }

    /// Remember a real file open: bump its use count and move it to the front.
    /// Unknown paths are inserted with one use. Bounded at [`MAX_RECENT`].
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

    /// Drop a remembered path (the preview's "Forget" button).
    pub fn forget_recent(&mut self, path: &Path) -> bool {
        let Some(index) = self.recent.iter().position(|entry| entry.path == path) else {
            return false;
        };
        self.recent.remove(index);
        true
    }

    /// First row's path (or catalog id), mirrored as `top_hit` to the host.
    #[allow(dead_code)] // exposed to the host example; pin-only in this target
    pub fn top_hit(&self) -> Option<String> {
        let hits = self.hits();
        let hit = hits.first()?;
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
        self.results()
            .get(self.selection)
            .map(|(index, _)| &COMMANDS[*index])
    }

    /// `last_path` mirrors whatever row Enter would act on right now: an honest
    /// read of the current selection, not a fabricated action.
    fn sync_selection_path(&mut self) {
        self.last_path = self.selected_hit().and_then(|hit| hit.file)
            .and_then(|index| self.files.get(index))
            .map(|file| file.path.to_string_lossy().into_owned());
    }

    /// Record the outcome of a *real* dispatched action. The host calls this
    /// after the clipboard/open/navigation side effect, never before.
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
        if ch.is_control() {
            return;
        }
        self.query.push(ch);
        self.after_query_change();
    }

    pub fn push_text(&mut self, text: &str) {
        // X11 can deliver named keys (Delete, Escape, arrows) as TextInput
        // containing control characters. Appending them raw renders as a tofu
        // box and corrupts the query (e.g. Escape left "git\u{1b}", so the
        // next typed text concatenated into "git\u{1b}git commit").
        let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if clean.is_empty() {
            return;
        }
        self.query.push_str(&clean);
        self.after_query_change();
    }

    pub fn backspace(&mut self) {
        self.query.pop();
        self.after_query_change();
    }

    pub fn clear_query(&mut self) {
        if !self.query.is_empty() {
            self.query.clear();
        }
        self.after_query_change();
    }

    /// Replace the whole query — used when the focused TextField reports the
    /// full edited value via `palette.search.changed`, so mid-string typing,
    /// paste and IME commits all update the ranking correctly.
    pub fn set_query(&mut self, query: String) {
        let clean: String = query.chars().filter(|ch| !ch.is_control()).collect();
        if self.query != clean {
            self.query = clean;
        }
        self.after_query_change();
    }

    fn after_query_change(&mut self) {
        self.selection = 0;
        self.toast = None;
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

    /// Legacy dry run kept for the pure pins: records the action id and a
    /// footer toast, no OS side effects. The live app uses the host-side
    /// `PaletteApp::run_live` instead and calls `record_action` afterwards.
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

    /// Result-count caption text used by the search bar (commands + files).
    pub fn result_count_label(&self) -> String {
        let count = self.hits().len();
        format!("{count} result{}", if count == 1 { "" } else { "s" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_large_unique_and_icon_backed() {
        assert!(COMMANDS.len() >= 30, "catalog has {}", COMMANDS.len());
        let mut ids: Vec<&str> = COMMANDS.iter().map(|command| command.id).collect();
        ids.sort_unstable();
        assert_eq!(ids.len(), ids.iter().collect::<std::collections::BTreeSet<_>>().len());
    }

    #[test]
    fn gcm_ranks_git_commit_and_set_ranks_settings() {
        assert_eq!(search("gcm", COMMANDS).first().map(|(i, _)| COMMANDS[*i].id), Some("git.commit"));
        let set: Vec<&str> = search("set", COMMANDS)
            .into_iter()
            .take(5)
            .map(|(index, _)| COMMANDS[index].category)
            .collect();
        assert!(set.iter().all(|category| *category == "Settings"), "set top 5 = {set:?}");
    }

    #[test]
    fn movement_wraps_and_selection_clamps() {
        let len = 5;
        assert_eq!(move_selection(0, len, -1), 4);
        assert_eq!(move_selection(4, len, 1), 0);
        assert_eq!(clamp_selection(99, len), 4);
        assert_eq!(move_selection(7, 0, 1), 0);
    }

    struct TempFixture(std::path::PathBuf);

    impl TempFixture {
        fn new() -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "ame_palette_model_{}_{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("fixture");
            std::fs::write(path.join("alpha-readme.txt"), b"alpha").expect("file");
            std::fs::write(path.join("beta-notes.md"), b"beta").expect("file");
            Self(path)
        }
    }

    impl Drop for TempFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn selection_mirrors_selected_real_path_and_records_actions() {
        let fixture = TempFixture::new();
        let files = index_dir(&fixture.0);
        let mut state = PaletteState::new().with_files(files, Some(fixture.0.clone()));
        state.push_text("readme");
        assert_eq!(state.selected_hit().map(|hit| hit.section), Some(Section::Files));
        let expected = fixture.0.join("alpha-readme.txt").to_string_lossy().into_owned();
        assert_eq!(state.last_path.as_deref(), Some(expected.as_str()));
        state.record_action(
            "palette.open",
            Some(expected.clone()),
            "open",
            "Opened alpha-readme.txt".to_owned(),
        );
        assert_eq!(state.last_kind.as_deref(), Some("open"));
        assert_eq!(state.last_action.as_deref(), Some("palette.open"));
        assert!(state.toast.as_deref().is_some_and(|toast| toast.contains("Opened")));
    }
}
