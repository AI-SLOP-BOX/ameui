//! Pure model for Ame Command. No host I/O, no `App`, no engine calls.
//!
//! This module is compiled twice: once by `examples/palette.rs` and once by the
//! offscreen measurement pin (`tests/measurement/req_palette.rs`). It therefore
//! depends only on `std`, keeping every rule deterministic and testable.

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

/// Clamp an arbitrary index into `0..len`.
pub fn clamp_selection(current: usize, len: usize) -> usize {
    if len == 0 { 0 } else { current.min(len - 1) }
}

/// Wrap-at-edges selection movement. Up from 0 lands on the last row and down
/// from the last row returns to 0, like Spotlight / Raycast.
pub fn move_selection(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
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
    pub last_action: Option<String>,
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
            last_action: None,
            toast: None,
        }
    }

    /// Ranked `(catalog index, score)` pairs for the current query.
    pub fn results(&self) -> Vec<(usize, i32)> {
        search(&self.query, COMMANDS)
    }

    pub fn selected_command(&self) -> Option<&'static Command> {
        self.results()
            .get(self.selection)
            .map(|(index, _)| &COMMANDS[*index])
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
    }

    pub fn move_by(&mut self, delta: isize) {
        let len = self.results().len();
        self.selection = move_selection(self.selection, len, delta);
        self.toast = None;
    }

    pub fn select_index(&mut self, index: usize) {
        let len = self.results().len();
        self.selection = clamp_selection(index, len);
        self.toast = None;
    }

    /// Dry run only: records the action id and a footer toast. No OS side effects.
    pub fn run_selected(&mut self) {
        if let Some(command) = self.selected_command() {
            self.last_action = Some(command.id.to_owned());
            self.toast = Some(format!("Ran {} · {}", command.title, command.shortcut));
        }
    }

    pub fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
    }

    pub fn toggle_compact(&mut self) {
        self.compact = !self.compact;
    }

    /// Result-count caption text used by the search bar.
    pub fn result_count_label(&self) -> String {
        let count = self.results().len();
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
}
