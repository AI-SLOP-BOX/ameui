//! Pins for the pure file-manager decision model (`src/filer_model.rs`).
//! Fixture-first: every assertion comes from an explicit table of values. The
//! core does no OS I/O; the last test only uses a temp dir to manufacture
//! realistic `FileEntry` inputs, then removes them on drop.

use ame_ui::filer_model::{
    Breadcrumb, FileEntry, FileKind, FilerHistory, FilerQuery, FilerSelection, HISTORY_CAP,
    SortColumn, SortMode, filter_and_sort, sort_entries,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

fn row(name: &str, kind: FileKind, size: u64, ms: i64, path: &str) -> FileEntry {
    FileEntry {
        name: name.into(),
        path: path.into(),
        kind,
        size_bytes: size,
        modified_ms: ms,
        is_hidden: false,
        selected: false,
    }
}
fn hidden(entry: FileEntry) -> FileEntry {
    FileEntry {
        is_hidden: true,
        ..entry
    }
}
fn labels<'a>(rows: &[&'a FileEntry]) -> Vec<&'a str> {
    rows.iter().map(|e| e.name.as_str()).collect()
}
fn sorted(mut rows: Vec<FileEntry>, column: SortColumn, asc: bool, dirs: bool) -> Vec<String> {
    sort_entries(&mut rows, SortMode::new(column, asc, dirs));
    rows.into_iter().map(|e| e.name).collect()
}
fn filtered<'a>(
    rows: &'a [FileEntry],
    query: &FilerQuery,
    column: SortColumn,
    asc: bool,
    dirs: bool,
) -> Vec<&'a str> {
    labels(&filter_and_sort(
        rows,
        query,
        SortMode::new(column, asc, dirs),
    ))
}

// pins 1-3: size table, classification, glyphs

#[test]
fn display_size_formatting_table() {
    for (bytes, expected) in [
        (0, "0 B"),
        (512, "512 B"),
        (1023, "1023 B"),
        (1024, "1.0 KB"),
        (1536, "1.5 KB"),
        (1024 * 1024, "1.0 MB"),
        (3 * 1024 * 1024, "3.0 MB"),
        (1024_u64.pow(3), "1.0 GB"),
        (1024_u64.pow(4), "1.0 TB"),
    ] {
        assert_eq!(
            row("file", FileKind::Other, bytes, 0, "/d/file").display_size(),
            expected,
            "{bytes} bytes"
        );
    }
    let folder = row("Pictures", FileKind::Directory, 4096, 0, "/d/Pictures");
    assert_eq!(folder.display_size(), "—");
    assert_eq!(folder.extension_label(), "Folder");
    assert_eq!(
        row("x", FileKind::Other, 0, 0, "/d/x").extension_label(),
        "File"
    );
    assert_eq!(
        row("x", FileKind::Image, 0, 0, "/d/x.PNG").extension_label(),
        "PNG"
    );
}

#[test]
fn file_kind_classification_is_extension_based_and_case_insensitive() {
    for (name, expected) in [
        ("photo.PNG", FileKind::Image),
        ("clip.mov", FileKind::Video),
        ("song.MP3", FileKind::Audio),
        ("notes.md", FileKind::Document),
        ("backup.ZIP", FileKind::Archive),
        ("main.RS", FileKind::Code),
        ("setup.EXE", FileKind::Executable),
        ("mystery.xyz", FileKind::Other),
        ("README", FileKind::Other),
        ("archive.tar.gz", FileKind::Archive),
        ("App.app", FileKind::Executable),
    ] {
        assert_eq!(
            FileKind::from_path(Path::new(name)),
            expected,
            "classify {name}"
        );
    }
    let inferred = FileEntry::new("main.RS", "/src/main.RS");
    assert_eq!(inferred.kind, FileKind::Code);
    assert_eq!(
        inferred.with_kind(FileKind::Directory).kind,
        FileKind::Directory
    );
}

#[test]
fn glyphs_are_distinct_single_chars() {
    let kinds = [
        FileKind::Directory,
        FileKind::Image,
        FileKind::Video,
        FileKind::Audio,
        FileKind::Document,
        FileKind::Archive,
        FileKind::Code,
        FileKind::Executable,
        FileKind::Other,
    ];
    let glyphs: HashSet<char> = kinds.iter().map(|k| k.glyph()).collect();
    assert_eq!(glyphs.len(), kinds.len());
    assert_eq!(FileKind::Directory.glyph(), '\u{1F4C1}');
    assert_eq!(FileKind::Code.glyph(), '\u{1F4BB}');
    assert_eq!(FileKind::Other.glyph(), '\u{1F4CE}');
}

// pins 4-9: sorting

fn sort_fixture() -> Vec<FileEntry> {
    vec![
        row("zeta.txt", FileKind::Document, 300, 30, "/d/zeta.txt"),
        row("Alpha.md", FileKind::Document, 100, 10, "/d/Alpha.md"),
        row("beta.png", FileKind::Image, 200, 20, "/d/beta.png"),
    ]
}

#[test]
fn sort_by_name_is_case_insensitive_and_reversible() {
    assert_eq!(
        sorted(sort_fixture(), SortColumn::Name, true, false),
        ["Alpha.md", "beta.png", "zeta.txt"]
    );
    assert_eq!(
        sorted(sort_fixture(), SortColumn::Name, false, false),
        ["zeta.txt", "beta.png", "Alpha.md"]
    );
}

#[test]
fn sort_by_size_and_modified_compare_numerically() {
    for column in [SortColumn::Size, SortColumn::Modified] {
        assert_eq!(
            sorted(sort_fixture(), column, true, false),
            ["Alpha.md", "beta.png", "zeta.txt"]
        );
        assert_eq!(
            sorted(sort_fixture(), column, false, false),
            ["zeta.txt", "beta.png", "Alpha.md"]
        );
    }
}

#[test]
fn sort_by_kind_groups_by_rank_and_ties_break_by_path() {
    assert_eq!(
        sorted(sort_fixture(), SortColumn::Kind, true, false),
        ["beta.png", "Alpha.md", "zeta.txt"]
    );
    assert_eq!(
        sorted(sort_fixture(), SortColumn::Kind, false, false),
        ["Alpha.md", "zeta.txt", "beta.png"]
    );
}

#[test]
fn directories_first_is_independent_of_sort_direction() {
    let mut entries = sort_fixture();
    entries.push(row("folder", FileKind::Directory, 0, 0, "/d/folder"));
    entries.push(row("another", FileKind::Directory, 0, 0, "/d/another"));
    assert_eq!(
        sorted(entries.clone(), SortColumn::Name, true, true),
        ["another", "folder", "Alpha.md", "beta.png", "zeta.txt"]
    );
    assert_eq!(
        sorted(entries.clone(), SortColumn::Name, false, true),
        ["folder", "another", "zeta.txt", "beta.png", "Alpha.md"]
    );
    sort_entries(&mut entries, SortMode::default());
    assert_eq!(
        SortMode::default(),
        SortMode::new(SortColumn::Name, true, true)
    );
    assert_eq!(
        entries.into_iter().map(|e| e.name).collect::<Vec<_>>(),
        ["another", "folder", "Alpha.md", "beta.png", "zeta.txt"]
    );
}

#[test]
fn sort_is_stable_when_all_compared_keys_are_equal() {
    let entries = vec![
        row("Readme", FileKind::Document, 10, 1, "/d/readme"),
        row("README", FileKind::Document, 20, 2, "/d/readme"),
        row("other.txt", FileKind::Document, 30, 3, "/d/other.txt"),
    ];
    assert_eq!(
        sorted(entries.clone(), SortColumn::Name, true, false),
        ["other.txt", "Readme", "README"]
    );
    assert_eq!(
        sorted(entries, SortColumn::Name, false, false),
        ["Readme", "README", "other.txt"]
    );
}

// pins 10-11: breadcrumbs

#[test]
fn breadcrumb_root_nested_unicode_and_relative() {
    let root = Breadcrumb::from_path(Path::new("/"));
    assert_eq!(root.segments, Vec::<String>::new());
    assert_eq!(root.display(), "/");
    let nested = Breadcrumb::from_path(Path::new("/Users/dev/写真/notes.md"));
    assert_eq!(nested.segments, ["Users", "dev", "写真", "notes.md"]);
    assert_eq!(nested.display(), "/ › Users › dev › 写真 › notes.md");
    let relative = Breadcrumb::from_path(Path::new("docs/相片"));
    assert_eq!(relative.root_label, ".");
    assert_eq!(relative.display(), ". › docs › 相片");
}

#[test]
fn breadcrumb_pop_to_and_truncate() {
    let mut crumb = Breadcrumb::from_path(Path::new("/a/b/c/d"));
    crumb.pop_to(2);
    assert_eq!(crumb.display(), "/ › a › b");
    crumb.pop_to(99);
    assert_eq!(crumb.segments, ["a", "b"]);
    crumb.pop_to(0);
    assert_eq!(crumb.display(), "/");
    let mut crumb = Breadcrumb::from_path(Path::new("/一/二/三/四"));
    crumb.truncate(2);
    assert_eq!(crumb.display(), "/ › 一 › 二");
    crumb.truncate(0);
    assert_eq!(crumb.segments, Vec::<String>::new());
    let mut wide = Breadcrumb::from_path(Path::new("/一/二/三/四"));
    wide.truncate(100);
    assert_eq!(wide.segments, ["一", "二", "三", "四"]);
}

// pins 12-13: selection

fn selection_fixture() -> Vec<FileEntry> {
    (0..5)
        .map(|i| {
            row(
                &format!("file{i}"),
                FileKind::Other,
                i,
                i as i64,
                &format!("/d/{i}"),
            )
        })
        .collect()
}

#[test]
fn range_selection_follows_anchor_in_both_directions() {
    let files = selection_fixture();
    let mut selection = FilerSelection::new();
    selection.select("/d/1");
    assert_eq!(selection.selected_count(), 1);
    assert_eq!(selection.anchor, Some(PathBuf::from("/d/1")));
    selection.select_range(&files, 4);
    assert_eq!(selection.selected_count(), 4);
    for i in 1..=4 {
        assert!(selection.is_selected(Path::new(&format!("/d/{i}"))));
    }
    assert!(!selection.is_selected(Path::new("/d/0")));
    selection.select_range(&files, 0);
    // The anchor stays at /d/1: the range shrinks/expands from the same origin.
    assert_eq!(selection.selected_count(), 2);
    assert!(selection.is_selected(Path::new("/d/0")));
    let mut reverse = FilerSelection::new();
    reverse.select("/d/3");
    reverse.select_range(&files, 1);
    assert_eq!(reverse.selected_count(), 3);
    for i in 1..=3 {
        assert!(reverse.is_selected(Path::new(&format!("/d/{i}"))));
    }
    reverse.select_range(&files, 99);
    assert_eq!(reverse.anchor, Some(PathBuf::from("/d/3")));
}

#[test]
fn selection_toggle_missing_anchor_and_clear() {
    let files = selection_fixture();
    let mut selection = FilerSelection::new();
    selection.toggle("/d/0");
    selection.toggle("/d/1");
    assert_eq!(selection.selected_count(), 2);
    selection.toggle("/d/0");
    assert_eq!(selection.selected_count(), 1);
    assert!(selection.is_selected(Path::new("/d/1")));
    assert_eq!(selection.anchor, Some(PathBuf::from("/d/0")));
    selection.anchor = Some(PathBuf::from("/outside"));
    selection.select_range(&files, 3);
    assert_eq!(selection.selected_count(), 1);
    assert!(selection.is_selected(Path::new("/d/3")));
    selection.clear();
    assert_eq!(selection.selected_count(), 0);
    assert_eq!(selection.anchor, None);
    let mut empty = FilerSelection::new();
    empty.select_range(&[], 0);
    assert_eq!(empty.selected_count(), 0);
}

// pins 14-16: query and combined pipeline

fn query_fixture() -> Vec<FileEntry> {
    vec![
        row(
            "Photo Album.png",
            FileKind::Image,
            10,
            1,
            "/q/Photo Album.png",
        ),
        row("main.rs", FileKind::Code, 20, 2, "/q/main.rs"),
        row("notes.md", FileKind::Document, 30, 3, "/q/notes.md"),
        hidden(row(".env", FileKind::Other, 40, 4, "/q/.env")),
    ]
}

#[test]
fn fuzzy_match_is_case_insensitive_subsequence_on_name() {
    let files = query_fixture();
    for query in ["pa", "PA", "ptn", "   "] {
        assert!(FilerQuery::new(query).matches(&files[0]), "{query}");
    }
    for query in ["az", "xyz", "main.rs/path"] {
        assert!(
            !FilerQuery::new(query).matches(&files[if query == "main.rs/path" { 1 } else { 0 }])
        );
    }
}

#[test]
fn hidden_and_kind_gates_apply_before_fuzzy_match() {
    let files = query_fixture();
    assert!(FilerQuery::new("").matches(&files[0]));
    assert!(!FilerQuery::new("").matches(&files[3]));
    let shown = FilerQuery {
        text: String::new(),
        show_hidden: true,
        kind_filter: None,
    };
    assert!(shown.matches(&files[3]));
    let only_code = FilerQuery {
        text: String::new(),
        show_hidden: true,
        kind_filter: Some(FileKind::Code),
    };
    assert!(only_code.matches(&files[1]));
    assert!(!only_code.matches(&files[0]));
    assert!(!only_code.matches(&files[3]));
    let text = FilerQuery {
        text: ".e".into(),
        show_hidden: true,
        kind_filter: None,
    };
    assert!(text.matches(&files[3]));
}

#[test]
fn filter_and_sort_combines_gates_and_sort_mode() {
    let mut entries = vec![
        row("alpha.txt", FileKind::Document, 10, 1, "/f/alpha.txt"),
        row("Beta.png", FileKind::Image, 20, 2, "/f/Beta.png"),
        row("Gamma.rs", FileKind::Code, 40, 4, "/f/Gamma.rs"),
        row("folder", FileKind::Directory, 0, 0, "/f/folder"),
        hidden(row(".archive", FileKind::Archive, 30, 3, "/f/.archive")),
    ];
    assert_eq!(
        filtered(
            &entries,
            &FilerQuery::new("a"),
            SortColumn::Name,
            true,
            false
        ),
        ["alpha.txt", "Beta.png", "Gamma.rs"]
    );
    let all = FilerQuery {
        text: String::new(),
        show_hidden: true,
        kind_filter: None,
    };
    assert_eq!(
        filtered(&entries, &all, SortColumn::Name, true, false),
        [".archive", "alpha.txt", "Beta.png", "folder", "Gamma.rs"]
    );
    assert_eq!(
        filtered(&entries, &all, SortColumn::Size, false, true),
        ["folder", "Gamma.rs", ".archive", "Beta.png", "alpha.txt"]
    );
    let images = FilerQuery {
        text: String::new(),
        show_hidden: true,
        kind_filter: Some(FileKind::Image),
    };
    assert_eq!(
        filtered(&entries, &images, SortColumn::Name, true, false),
        ["Beta.png"]
    );
    entries.clear();
    assert!(filtered(&entries, &all, SortColumn::Name, true, false).is_empty());
}

// pins 17-18: navigation history

#[test]
fn history_back_forward_and_branch_truncation() {
    let mut history = FilerHistory::new("/a");
    assert_eq!(history.current(), Path::new("/a"));
    assert_eq!(history.cap(), HISTORY_CAP);
    assert!(!history.can_back() && !history.can_forward());
    assert!(!history.back() && !history.forward());
    history.visit("/b");
    history.visit("/c");
    assert_eq!(history.back_len(), 2);
    assert!(history.back());
    assert_eq!(history.current(), Path::new("/b"));
    assert_eq!(history.forward_len(), 1);
    assert!(history.back());
    assert_eq!(history.current(), Path::new("/a"));
    assert_eq!(history.forward_len(), 2);
    assert!(history.forward());
    assert_eq!(history.current(), Path::new("/b"));
    history.visit("/d");
    assert_eq!(
        history.back_stack(),
        &[PathBuf::from("/a"), PathBuf::from("/b")]
    );
    assert_eq!(history.forward_len(), 0);
    history.visit("/d");
    assert_eq!(history.back_len(), 2);
    assert!(history.back());
    assert_eq!(history.current(), Path::new("/b"));
}

#[test]
fn history_is_bounded_and_small_caps_are_honoured() {
    let mut history = FilerHistory::new("/start");
    for i in 0..70 {
        history.visit(format!("/p{i}"));
    }
    assert_eq!(history.back_len(), HISTORY_CAP);
    assert_eq!(history.back_stack().first().unwrap(), Path::new("/p5"));
    assert_eq!(history.back_stack().last().unwrap(), Path::new("/p68"));
    for _ in 0..100 {
        history.back();
    }
    assert_eq!(history.current(), Path::new("/p5"));
    assert!(!history.can_back());
    for _ in 0..100 {
        history.forward();
    }
    assert_eq!(history.current(), Path::new("/p69"));
    let mut small = FilerHistory::with_cap("/root", 2);
    for name in ["a", "b", "c"] {
        small.visit(format!("/{name}"));
    }
    assert_eq!(small.cap(), 2);
    assert_eq!(
        small.back_stack(),
        &[PathBuf::from("/a"), PathBuf::from("/b")]
    );
    small.back();
    small.back();
    assert_eq!(
        small.forward_stack(),
        &[PathBuf::from("/c"), PathBuf::from("/b")]
    );
    let mut zero = FilerHistory::with_cap("/root", 0);
    zero.visit("/next");
    assert_eq!(zero.back_len(), 0);
}

// pin 19: temp-dir fixture at the adapter boundary

struct TempFixture(PathBuf);
impl Drop for TempFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn temp_directory_fixture_feeds_the_pure_model() {
    use std::time::UNIX_EPOCH;
    let dir = TempFixture(std::env::temp_dir().join(format!(
        "ame-filer-model-{}-{}",
        std::process::id(),
        4242
    )));
    let _ = fs::remove_dir_all(&dir.0);
    fs::create_dir_all(dir.0.join("Pictures")).unwrap();
    fs::create_dir_all(dir.0.join("src")).unwrap();
    fs::write(dir.0.join("holiday.JPG"), vec![7u8; 5 * 1024]).unwrap();
    fs::write(dir.0.join("main.rs"), b"fn main() {}").unwrap();
    fs::write(dir.0.join(".secret.txt"), b"hidden").unwrap();
    let mut entries = Vec::new();
    for item in fs::read_dir(&dir.0).unwrap().flatten() {
        let path = item.path();
        let meta = item.metadata().unwrap();
        let name = item.file_name().to_string_lossy().into_owned();
        let is_dir = meta.is_dir();
        entries.push(FileEntry {
            kind: if is_dir {
                FileKind::Directory
            } else {
                FileKind::from_path(&path)
            },
            is_hidden: name.starts_with('.'),
            size_bytes: if is_dir { 0 } else { meta.len() },
            modified_ms: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
            name,
            path,
            selected: false,
        });
    }
    assert_eq!(entries.len(), 5);
    let picture = entries.iter().find(|e| e.name == "holiday.JPG").unwrap();
    assert_eq!(picture.kind, FileKind::Image);
    assert_eq!(picture.display_size(), "5.0 KB");
    let shown = FilerQuery {
        text: String::new(),
        show_hidden: true,
        kind_filter: None,
    };
    assert_eq!(
        filtered(&entries, &shown, SortColumn::Name, true, true),
        ["Pictures", "src", ".secret.txt", "holiday.JPG", "main.rs"]
    );
    assert_eq!(
        filtered(&entries, &FilerQuery::new(""), SortColumn::Name, true, true),
        ["Pictures", "src", "holiday.JPG", "main.rs"]
    );
    let images = FilerQuery {
        text: String::new(),
        show_hidden: true,
        kind_filter: Some(FileKind::Image),
    };
    assert_eq!(
        filtered(&entries, &images, SortColumn::Name, true, true),
        ["holiday.JPG"]
    );
}
