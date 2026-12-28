//! Pure, deterministic decision model for a first-class AmeUI file manager.
//!
//! This module is the *brain* of the filer: classification, display labels,
//! sorting, breadcrumbs, selection, query matching and navigation history.
//! It performs **no OS I/O** — no `read_dir`, no metadata, no clock, no
//! threads, no persistence. Every input is supplied by the caller, so the
//! whole decision layer is testable with plain values (and, in the pin file,
//! with temp directories used only to manufacture realistic fixtures).
//!
//! A host adapter is expected to walk the filesystem, fill [`FileEntry`]
//! values and feed them to [`sort_entries`] / [`filter_and_sort`]. Keeping that
//! boundary here means the ranking, ordering and selection semantics are
//! identical on macOS, Linux, Windows and in headless tests.
//!
//! # HONEST SCOPE / RESIDUAL
//!
//! * [`FileKind::from_path`] is extension-based only: it cannot tell a
//!   directory from an extensionless file. The adapter sets
//!   [`FileKind::Directory`] explicitly (via [`FileEntry::with_kind`]).
//! * [`FileEntry::display_size`] returns an em dash for directories; the
//!   numeric table itself is the free function [`format_size`].
//! * Fuzzy matching is a plain case-insensitive subsequence test over the
//!   entry name. There is no scoring, tokenizing, wildcard syntax or
//!   path-component matching — an empty (or whitespace) query matches all.
//! * [`FilerHistory`] stores paths only; it does not validate that a path
//!   exists and does not canonicalize or resolve symlinks.
//! * Glyphs are single-`char` fallbacks for iconless surfaces; real icon
//!   extraction and the actual filesystem walk live in the host adapter.

use std::cmp::Ordering;
use std::path::{Component, Path, PathBuf};

/// Coarse, extension-driven classification of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    Directory,
    Image,
    Video,
    Audio,
    Document,
    Archive,
    Code,
    Executable,
    Other,
}

impl FileKind {
    /// Classify by the final extension, case-insensitively.
    ///
    /// Extensionless and unknown extensions are [`FileKind::Other`]. This is a
    /// pure string operation; directory detection belongs to the host adapter.
    pub fn from_path(path: &Path) -> Self {
        let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
            return Self::Other;
        };
        match ext.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "tif" | "tiff"
            | "heic" | "avif" | "psd" => Self::Image,
            "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv" | "flv" | "mpeg" | "mpg" => {
                Self::Video
            }
            "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "aiff" => Self::Audio,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
            | "rtf" | "txt" | "md" | "pages" | "numbers" | "key" => Self::Document,
            "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" | "iso" | "dmg" => {
                Self::Archive
            }
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "hpp" | "cc" | "go"
            | "java" | "kt" | "swift" | "rb" | "php" | "sh" | "bash" | "zsh" | "fish" | "html"
            | "htm" | "css" | "scss" | "json" | "toml" | "yaml" | "yml" | "xml" | "sql" | "lua"
            | "ame" | "vue" | "svelte" | "dart" | "scala" | "pl" => Self::Code,
            "exe" | "msi" | "app" | "bin" | "apk" | "deb" | "rpm" | "pkg" => Self::Executable,
            _ => Self::Other,
        }
    }

    /// Single-character icon fallback for iconless lists and quick look.
    pub fn glyph(self) -> char {
        match self {
            Self::Directory => '\u{1F4C1}', // 📁
            Self::Image => '\u{1F5BC}',     // 🖼
            Self::Video => '\u{1F3AC}',     // 🎬
            Self::Audio => '\u{1F3B5}',     // 🎵
            Self::Document => '\u{1F4C4}',  // 📄
            Self::Archive => '\u{1F4E6}',   // 📦
            Self::Code => '\u{1F4BB}',      // 💻
            Self::Executable => '\u{2699}', // ⚙
            Self::Other => '\u{1F4CE}',     // 📎
        }
    }

    /// Stable lowercase label, also used as the [`SortColumn::Kind`] key.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Document => "document",
            Self::Archive => "archive",
            Self::Code => "code",
            Self::Executable => "executable",
            Self::Other => "other",
        }
    }

    /// Enum declaration order, used for a deterministic kind grouping.
    pub fn rank(self) -> u8 {
        match self {
            Self::Directory => 0,
            Self::Image => 1,
            Self::Video => 2,
            Self::Audio => 3,
            Self::Document => 4,
            Self::Archive => 5,
            Self::Code => 6,
            Self::Executable => 7,
            Self::Other => 8,
        }
    }
}

/// Format a byte count the Kaze way: raw bytes below 1 KiB, then one decimal
/// in KiB/GiB steps (labels use the conventional KB/MB/GB/TB spelling).
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let value = bytes as f64;
    if value >= TB {
        format!("{:.1} TB", value / TB)
    } else if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

/// One row of a directory listing. All fields are data; none are computed
/// from the live filesystem by this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub kind: FileKind,
    pub size_bytes: u64,
    /// Unix epoch milliseconds; may be negative for pre-1970 timestamps.
    pub modified_ms: i64,
    pub is_hidden: bool,
    pub selected: bool,
}

impl FileEntry {
    /// Build an entry whose kind is inferred from `path`'s extension.
    /// Callers must use [`FileEntry::with_kind`] for directories.
    pub fn new(name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let kind = FileKind::from_path(&path);
        Self {
            name: name.into(),
            path,
            kind,
            size_bytes: 0,
            modified_ms: 0,
            is_hidden: false,
            selected: false,
        }
    }

    pub fn with_kind(mut self, kind: FileKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn with_size(mut self, size_bytes: u64) -> Self {
        self.size_bytes = size_bytes;
        self
    }

    pub fn with_modified(mut self, modified_ms: i64) -> Self {
        self.modified_ms = modified_ms;
        self
    }

    /// Human-readable size; directories have no meaningful size.
    pub fn display_size(&self) -> String {
        if self.is_dir() {
            "—".to_owned()
        } else {
            format_size(self.size_bytes)
        }
    }

    /// Uppercase extension badge, or a localized-neutral fallback label.
    pub fn extension_label(&self) -> String {
        if self.is_dir() {
            return "Folder".to_owned();
        }
        match self.path.extension().and_then(|ext| ext.to_str()) {
            Some(ext) if !ext.is_empty() => ext.to_uppercase(),
            _ => "File".to_owned(),
        }
    }

    pub fn is_dir(&self) -> bool {
        self.kind == FileKind::Directory
    }
}

/// Column used by [`sort_entries`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Size,
    Modified,
    Kind,
}

/// Complete sort request. `directories_first` is applied before (and is never
/// reversed by) `ascending`, matching Finder-like behaviour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortMode {
    pub column: SortColumn,
    pub ascending: bool,
    pub directories_first: bool,
}

impl SortMode {
    pub fn new(column: SortColumn, ascending: bool, directories_first: bool) -> Self {
        Self {
            column,
            ascending,
            directories_first,
        }
    }
}

impl Default for SortMode {
    fn default() -> Self {
        Self::new(SortColumn::Name, true, true)
    }
}

/// Single comparison used by both in-place and borrowed sorting so the two
/// paths can never drift. Ties are broken by path, then remain stable.
/// Finder-style natural comparison: digit runs compare by numeric value
/// (`file2` < `file10`) and letters case-insensitively. No allocation per
/// comparison — important with tens of thousands of files.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (Some(ac), Some(bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                while ai.peek() == Some(&'0') {
                    ai.next();
                }
                while bi.peek() == Some(&'0') {
                    bi.next();
                }
                let mut first_diff = Ordering::Equal;
                loop {
                    let ad = ai.peek().copied().filter(|c| c.is_ascii_digit());
                    let bd = bi.peek().copied().filter(|c| c.is_ascii_digit());
                    match (ad, bd) {
                        (Some(ac), Some(bc)) => {
                            if first_diff == Ordering::Equal && ac != bc {
                                first_diff = ac.cmp(&bc);
                            }
                            ai.next();
                            bi.next();
                        }
                        (Some(_), None) => return Ordering::Greater,
                        (None, Some(_)) => return Ordering::Less,
                        (None, None) => break,
                    }
                }
                if first_diff != Ordering::Equal {
                    return first_diff;
                }
            }
            (Some(ac), Some(bc)) => {
                let ord = ac.to_ascii_lowercase().cmp(&bc.to_ascii_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                ai.next();
                bi.next();
            }
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => return Ordering::Equal,
        }
    }
}

fn compare_entries(a: &FileEntry, b: &FileEntry, mode: SortMode) -> Ordering {
    if mode.directories_first {
        let dirs = b.is_dir().cmp(&a.is_dir());
        if dirs != Ordering::Equal {
            return dirs;
        }
    }
    let primary = match mode.column {
        SortColumn::Name => natural_cmp(&a.name, &b.name),
        SortColumn::Size => a.size_bytes.cmp(&b.size_bytes),
        SortColumn::Modified => a.modified_ms.cmp(&b.modified_ms),
        SortColumn::Kind => a.kind.rank().cmp(&b.kind.rank()),
    };
    let primary = if mode.ascending {
        primary
    } else {
        primary.reverse()
    };
    primary.then_with(|| a.path.cmp(&b.path))
}

/// Stable in-place sort. Reversed modes reverse only the selected column.
pub fn sort_entries(entries: &mut [FileEntry], mode: SortMode) {
    entries.sort_by(|a, b| compare_entries(a, b, mode));
}

/// Filter then sort, returning borrowed rows in display order.
pub fn filter_and_sort<'a>(
    entries: &'a [FileEntry],
    query: &FilerQuery,
    mode: SortMode,
) -> Vec<&'a FileEntry> {
    let mut matched: Vec<&FileEntry> = entries
        .iter()
        .filter(|entry| query.matches(entry))
        .collect();
    matched.sort_by(|a, b| compare_entries(a, b, mode));
    matched
}

/// A path split into a root label and human-facing segments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breadcrumb {
    pub segments: Vec<String>,
    pub root_label: String,
}

impl Breadcrumb {
    /// Split a path into root + normal components. No filesystem access:
    /// symlinks, `..` and non-UTF-8 names are handled purely lexically.
    pub fn from_path(path: &Path) -> Self {
        let mut segments = Vec::new();
        let mut root_label = String::new();
        for component in path.components() {
            match component {
                Component::Prefix(prefix) => {
                    root_label.push_str(&prefix.as_os_str().to_string_lossy());
                }
                Component::RootDir => {
                    root_label.push(std::path::MAIN_SEPARATOR);
                }
                Component::CurDir => {}
                Component::ParentDir => segments.push("..".to_owned()),
                Component::Normal(part) => segments.push(part.to_string_lossy().into_owned()),
            }
        }
        if root_label.is_empty() {
            root_label.push('.'); // relative path: "current directory"
        }
        Self {
            segments,
            root_label,
        }
    }

    /// `root › a › b`, or just the root for a root-only path.
    pub fn display(&self) -> String {
        if self.segments.is_empty() {
            return self.root_label.clone();
        }
        let mut text = self.root_label.clone();
        for segment in &self.segments {
            text.push_str(" \u{203A} ");
            text.push_str(segment);
        }
        text
    }

    /// Keep the first `index` segments (`0` leaves only the root).
    pub fn pop_to(&mut self, index: usize) {
        self.segments.truncate(index.min(self.segments.len()));
    }

    /// Keep at most `max_segments` leading segments.
    pub fn truncate(&mut self, max_segments: usize) {
        self.segments
            .truncate(max_segments.min(self.segments.len()));
    }
}

/// Selection state, keyed by path so it survives re-sorting.
///
/// Delegates to the shared generic `SelectionSet<PathBuf>` so the filer and
/// `.ame` collection rows follow the same single/toggle/range semantics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilerSelection {
    inner: crate::selection::SelectionSet<PathBuf>,
}

impl std::ops::Deref for FilerSelection {
    type Target = crate::selection::SelectionSet<PathBuf>;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl std::ops::DerefMut for FilerSelection {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl FilerSelection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn select(&mut self, path: impl Into<PathBuf>) {
        self.inner.replace(path.into());
    }

    pub fn toggle(&mut self, path: impl Into<PathBuf>) {
        self.inner.toggle(path.into());
    }

    /// Shift click: the stored anchor stays fixed across repeated range clicks.
    pub fn select_range(&mut self, sorted: &[FileEntry], to_index: usize) {
        if sorted.is_empty() {
            return;
        }
        let target = to_index.min(sorted.len() - 1);
        let ordered: Vec<PathBuf> = sorted.iter().map(|entry| entry.path.clone()).collect();
        let Some(anchor) = self.inner.anchor().cloned() else {
            self.inner.replace(ordered[target].clone());
            return;
        };
        self.inner
            .apply_shift_range(&ordered, &anchor, &ordered[target]);
    }

    pub fn clear(&mut self) {
        self.inner.clear();
        self.inner.anchor = None;
    }

    pub fn selected_count(&self) -> usize {
        self.inner.len()
    }

    pub fn is_selected(&self, path: &Path) -> bool {
        self.inner
            .selected
            .iter()
            .any(|candidate| candidate.as_path() == path)
    }
}

/// Search/filter request. Gates are applied before the fuzzy name test.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilerQuery {
    pub text: String,
    pub show_hidden: bool,
    pub kind_filter: Option<FileKind>,
}

impl FilerQuery {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            show_hidden: false,
            kind_filter: None,
        }
    }

    /// Case-insensitive subsequence match on the entry name. Blank text is a
    /// match-all, subject to the hidden and kind gates.
    pub fn matches(&self, entry: &FileEntry) -> bool {
        if entry.is_hidden && !self.show_hidden {
            return false;
        }
        if self.kind_filter.is_some_and(|kind| kind != entry.kind) {
            return false;
        }
        let needle = self.text.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        let lowered = entry.name.to_lowercase();
        let mut chars = lowered.chars();
        needle.chars().all(|want| chars.any(|have| have == want))
    }
}

/// Default maximum number of visited paths retained by [`FilerHistory`].
pub const HISTORY_CAP: usize = 64;

/// Linear back/forward navigation history. Storing paths (not indices) keeps
/// `back()` and `forward()` correct when directories are renamed or deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilerHistory {
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    current: PathBuf,
    cap: usize,
}

impl FilerHistory {
    pub fn new(current: impl Into<PathBuf>) -> Self {
        Self::with_cap(current, HISTORY_CAP)
    }

    pub fn with_cap(current: impl Into<PathBuf>, cap: usize) -> Self {
        Self {
            back: Vec::new(),
            forward: Vec::new(),
            current: current.into(),
            cap,
        }
    }

    pub fn current(&self) -> &Path {
        &self.current
    }

    pub fn cap(&self) -> usize {
        self.cap
    }

    pub fn back_len(&self) -> usize {
        self.back.len()
    }

    pub fn forward_len(&self) -> usize {
        self.forward.len()
    }

    pub fn back_stack(&self) -> &[PathBuf] {
        &self.back
    }

    pub fn forward_stack(&self) -> &[PathBuf] {
        &self.forward
    }

    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Visit a new path: push the old current to `back`, drop the forward
    /// branch, and evict the oldest back entry when at capacity.
    pub fn visit(&mut self, path: impl Into<PathBuf>) {
        let path = path.into();
        if path == self.current {
            return;
        }
        let previous = std::mem::replace(&mut self.current, path);
        self.push_back(previous);
        self.forward.clear();
    }

    /// Move one step back. Returns `false` when already at the oldest entry.
    pub fn back(&mut self) -> bool {
        let Some(previous) = self.back.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.current, previous);
        self.push_forward(current);
        true
    }

    /// Move one step forward. Returns `false` when already at the newest entry.
    pub fn forward(&mut self) -> bool {
        let Some(next) = self.forward.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.current, next);
        self.push_back(current);
        true
    }

    fn push_back(&mut self, path: PathBuf) {
        if self.cap == 0 {
            return;
        }
        if self.back.len() >= self.cap {
            self.back.drain(0..=self.back.len() - self.cap);
        }
        self.back.push(path);
    }

    fn push_forward(&mut self, path: PathBuf) {
        if self.cap == 0 {
            return;
        }
        if self.forward.len() >= self.cap {
            self.forward.drain(0..=self.forward.len() - self.cap);
        }
        self.forward.push(path);
    }
}

#[cfg(test)]
mod natural_sort_tests {
    use super::*;

    #[test]
    fn numbers_compare_numerically_not_lexicographically() {
        assert_eq!(natural_cmp("file2.png", "file10.png"), Ordering::Less);
        assert_eq!(natural_cmp("file10.png", "file2.png"), Ordering::Greater);
        assert_eq!(natural_cmp("IMG_2", "IMG_10"), Ordering::Less);
        assert_eq!(natural_cmp("file01", "file1"), Ordering::Equal);
    }

    #[test]
    fn case_is_ignored_and_ties_are_stable() {
        assert_eq!(natural_cmp("Alpha", "alpha"), Ordering::Equal);
        assert_eq!(natural_cmp("a2", "a10"), Ordering::Less);
        assert_eq!(natural_cmp("a", "a1"), Ordering::Less);
    }

    #[test]
    fn leading_zeros_remain_equal_with_trailing_suffixes() {
        assert_eq!(natural_cmp("file01a", "file1a"), Ordering::Equal);
        assert_eq!(natural_cmp("file1a", "file01a"), Ordering::Equal);
        assert_eq!(natural_cmp("a0002b", "a2b"), Ordering::Equal);
        assert_eq!(natural_cmp("a002b", "a10b"), Ordering::Less);
        assert_eq!(natural_cmp("a000", "a0"), Ordering::Equal);
        assert_eq!(natural_cmp("a000x", "a0x"), Ordering::Equal);
    }
}

#[cfg(test)]
mod shift_anchor_tests {
    use super::*;

    #[test]
    fn first_shift_range_establishes_anchor() {
        let rows: Vec<_> = ["a", "b", "c", "d"]
            .iter()
            .map(|s| FileEntry::new(*s, *s))
            .collect();
        let mut sel = FilerSelection::new();
        sel.select_range(&rows, 1);
        sel.select_range(&rows, 3);
        assert_eq!(sel.selected_count(), 3);
        assert!(sel.is_selected(std::path::Path::new("b")));
    }
}
