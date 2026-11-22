//! Real filesystem command source for the daily-usable launcher.
//!
//! This is the *concrete* counterpart to the pure [`crate::launcher_model`]
//! slice: it walks the host's actual application directories and caller-supplied
//! file roots and turns what it finds into [`Command`] records. Nothing here
//! launches a process or opens a document — every produced command is a tag
//! ([`ActionKind::LaunchApp`] / [`ActionKind::OpenFile`]) that a host executes.
//!
//! # Platforms
//!
//! * macOS: `/Applications` and `~/Applications` are scanned for `.app`
//!   bundles; the display name is the bundle folder's stem.
//! * Linux/BSD: `$XDG_DATA_DIRS/applications` (default
//!   `/usr/local/share/applications:/usr/share/applications`) and
//!   `~/.local/share/applications` are scanned for `.desktop` files. A small
//!   tolerant parser reads `Name=`, `Exec=` and `Icon=` from the
//!   `[Desktop Entry]` group; the first program token of `Exec` becomes a
//!   keyword and marks the command as launchable.
//! * Windows: the per-user and all-users Start Menu `Programs` folders are
//!   scanned for `.lnk` shortcuts on a best-effort basis (the binary shortcut
//!   target is not decoded — only the link name and path are exposed).
//!
//! # HONEST SCOPE / RESIDUAL
//!
//! * Only `std::fs` / `std::path` are used; no new dependencies, no plist or
//!   `.lnk` binary parsing, no `mime` / `xdg` helper processes.
//! * Every filesystem error is swallowed: missing, unreadable or malformed
//!   directories and files simply contribute no commands. There is no error
//!   channel and no logging.
//! * Recent-file walking is non-recursive plus exactly one extra level (two
//!   levels total), skips dot-hidden entries and never follows symlinks, so it
//!   is finite even on cyclic directory trees. Results are capped at `max`.
//! * Ids are deterministic FNV-1a hashes of the absolute-ish path string. They
//!   are stable across runs and Rust versions, but a renamed/moved item gets a
//!   new id (recency attached to the old id will no longer apply).
//! * Glyphs are single `char` fallbacks ('🚀' / '⌘' / '📄' / '🔗'); real icon
//!   extraction from bundles or `.desktop` `Icon=` themes is a host concern.
//! * No clock, threads, timers, persistence, OS/UI wiring or caching. A fresh
//!   scan re-reads the filesystem every call.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::launcher_model::{ActionKind, Command, LauncherModel};

/// Id prefix for application-derived commands.
const APP_ID: &str = "app";
/// Id prefix for file-derived commands.
const FILE_ID: &str = "file";
/// Id prefix for commands that arrive with no id of their own.
const CMD_ID: &str = "cmd";

/// A deterministic, dependency-free 64-bit FNV-1a hash formatted as 16 hex
/// digits. Unlike `std::collections::hash_map::DefaultHasher` its output is
/// guaranteed stable across Rust releases, so a path maps to the same id in
/// every build of the launcher.
fn fnv1a64(key: &str) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Build a stable command id from a namespace prefix and a key (usually a
/// path). Hosts can reuse this when they synthesize their own commands and
/// need them to survive a `merge_into` dedupe pass.
pub fn stable_command_id(kind: &str, key: &str) -> String {
    format!("{kind}-{:016x}", fnv1a64(key))
}

/// Lossy but predictable path string used as the hash key. Non-UTF-8 bytes are
/// replaced rather than rejected, so every path still yields an id.
fn path_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Append-only collector that enforces id uniqueness at insertion time.
#[derive(Default)]
struct Collector {
    commands: Vec<Command>,
    ids: HashSet<String>,
}

impl Collector {
    fn new() -> Self {
        Self::default()
    }

    /// Insert `command`, returning `false` (and dropping it) when its id was
    /// already registered.
    fn push(&mut self, command: Command) -> bool {
        if self.ids.insert(command.id.clone()) {
            self.commands.push(command);
            true
        } else {
            false
        }
    }
}

/// Scan the host's real application directories and return launchable commands.
///
/// Missing or unreadable directories simply contribute nothing, so the result
/// is always an (possibly empty) owned vector. The final list is sorted by
/// title then id for deterministic output.
pub fn scan_applications() -> Vec<Command> {
    let mut collector = Collector::new();

    #[cfg(target_os = "macos")]
    {
        scan_app_bundle_dir(Path::new("/Applications"), &mut collector);
        if let Some(home) = std::env::var_os("HOME") {
            scan_app_bundle_dir(&PathBuf::from(home).join("Applications"), &mut collector);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd"))]
    {
        // XDG: colon-separated absolute directories; fall back to the two
        // conventional system locations when unset or empty.
        let mut roots: Vec<PathBuf> = std::env::var_os("XDG_DATA_DIRS")
            .map(|value| {
                std::env::split_paths(&value)
                    .filter(|path| path.is_absolute())
                    .map(|path| path.join("applications"))
                    .collect()
            })
            .unwrap_or_default();
        if roots.is_empty() {
            roots.push(PathBuf::from("/usr/local/share/applications"));
            roots.push(PathBuf::from("/usr/share/applications"));
        }
        for root in &roots {
            scan_desktop_dir(root, &mut collector);
        }
        if let Some(home) = std::env::var_os("HOME") {
            scan_desktop_dir(&PathBuf::from(home).join(".local/share/applications"), &mut collector);
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            scan_lnk_dir(
                &PathBuf::from(appdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
                &mut collector,
            );
        }
        if let Some(programdata) = std::env::var_os("ProgramData") {
            scan_lnk_dir(
                &PathBuf::from(programdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
                &mut collector,
            );
        }
    }

    collector
        .commands
        .sort_by(|left, right| left.title.cmp(&right.title).then(left.id.cmp(&right.id)));
    collector.commands
}

/// Whether a bundle name denotes a built-in macOS application (used only to
/// pick between the two fallback glyphs).
fn is_system_app(name: &str) -> bool {
    const SYSTEM: &[&str] = &[
        "safari", "finder", "mail", "messages", "notes", "calendar", "photos", "music", "tv",
        "terminal", "system settings", "activity monitor", "preview",
    ];
    SYSTEM.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// Scan one directory for `.app` bundles. Compiled on every target so tests can
/// exercise it with a temp directory containing fake bundles.
#[allow(dead_code)]
fn scan_app_bundle_dir(dir: &Path, collector: &mut Collector) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("app") {
            continue;
        }
        // `path.is_dir()` follows symlinks deliberately: on macOS many system
        // apps (e.g. Safari.app) are symlinks into /System/Cryptexes.
        if !path.is_dir() {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if stem.starts_with('.') || stem.is_empty() {
            continue;
        }
        let glyph = if is_system_app(stem) { '⌘' } else { '🚀' };
        collector.push(
            Command::new(stable_command_id(APP_ID, &path_key(&path)), stem.to_owned())
                .subtitle(path_key(&path))
                .category("Applications")
                .keyword(stem.to_ascii_lowercase())
                .icon(glyph)
                .action(ActionKind::LaunchApp),
        );
    }
}

/// Parsed subset of a freedesktop `.desktop` entry. All four fields are plain
/// owned strings; `program` is derived from `exec` and may be empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DesktopEntry {
    pub name: String,
    pub exec: String,
    pub icon: String,
    /// First program token of `exec` with quotes and field codes removed.
    pub program: String,
}

/// Split off the first whitespace-delimited token, honouring one pair of
/// surrounding double quotes so `"My App" %f` yields `My App`.
fn split_first_token(text: &str) -> Option<(String, &str)> {
    let text = text.trim_start();
    if text.is_empty() {
        return None;
    }
    if let Some(rest) = text.strip_prefix('"') {
        if let Some(close) = rest.find('"') {
            let token = format!("\"{}\"", &rest[..close]);
            return Some((token, &rest[close + 1..]));
        }
    }
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    Some((text[..end].to_owned(), &text[end..]))
}

/// Whether a token is a leading environment assignment (`LANG=C`, etc.).
fn is_env_assignment(token: &str) -> bool {
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// Remove desktop field codes (`%f`, `%U`, …) and collapse `%%` to `%`.
fn strip_field_codes(text: &str) -> String {
    const CODES: &str = "fFuUdDnNickvm";
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '%' {
            match chars.peek().copied() {
                Some('%') => {
                    chars.next();
                    out.push('%');
                }
                Some(code) if CODES.contains(code) => {
                    chars.next();
                }
                _ => out.push('%'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Extract the launchable program from an `Exec=` value.
///
/// Leading `VAR=value` assignments and an `env` wrapper (including its
/// `-u NAME` / `--unset=NAME` options) are skipped so the actual program is
/// returned, not the wrapper.
fn exec_program(exec: &str) -> String {
    let mut rest = exec.trim();
    let mut saw_env = false;
    let mut skip_next = false;
    loop {
        let Some((token, tail)) = split_first_token(rest) else {
            return String::new();
        };
        rest = tail;
        let bare = token.trim_matches('"');
        if skip_next {
            skip_next = false;
            continue;
        }
        if is_env_assignment(bare) {
            continue;
        }
        if bare == "env" || bare.ends_with("/env") {
            saw_env = true;
            continue;
        }
        if saw_env {
            if bare == "-u" || bare == "--unset" {
                skip_next = true;
                continue;
            }
            if bare.starts_with("--unset=") || bare == "--" {
                continue;
            }
        }
        return strip_field_codes(bare).to_owned();
    }
}

/// Tolerant parser for the `[Desktop Entry]` group of a `.desktop` file.
///
/// Comments, blank lines and other groups are ignored. Unlocalised keys win;
/// a locale-suffixed key such as `Name[ja]` is accepted as a fallback when the
/// base key is absent. Returns `None` when no `Name` could be found.
pub fn parse_desktop_entry(text: &str) -> Option<DesktopEntry> {
    let mut name = String::new();
    let mut exec = String::new();
    let mut icon = String::new();
    // Start inside the main group so minimal/group-less fixtures still parse;
    // any explicit group header switches the parser to that group.
    let mut in_main = true;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_main = line.eq_ignore_ascii_case("[Desktop Entry]");
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        // Keep quotes on `Exec` so `split_first_token` can find a quoted
        // program name; other values are unquoted eagerly.
        let value = if key == "Exec" {
            value.trim().to_owned()
        } else {
            value.trim().trim_matches('"').to_owned()
        };
        if key == "Name" && name.is_empty() {
            name = value;
        } else if key.starts_with("Name[") && name.is_empty() {
            name = value;
        } else if key == "Exec" && exec.is_empty() {
            exec = value;
        } else if key == "Icon" && icon.is_empty() {
            icon = value;
        }
    }
    if name.is_empty() {
        return None;
    }
    let program = exec_program(&exec);
    Some(DesktopEntry {
        name,
        exec,
        icon,
        program,
    })
}

/// Scan one directory for `.desktop` files. Compiled on every target so tests
/// can exercise the parser end-to-end with a temp directory.
#[allow(dead_code)]
fn scan_desktop_dir(dir: &Path, collector: &mut Collector) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if is_hidden(&path) || path.extension().and_then(|ext| ext.to_str()) != Some("desktop") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Some(desktop) = parse_desktop_entry(&text) else {
            continue;
        };
        // An entry without an executable program cannot produce a LaunchApp
        // command, so it is not a useful launcher item.
        if desktop.program.is_empty() {
            continue;
        }
        let subtitle = if desktop.icon.is_empty() {
            desktop.exec.clone()
        } else {
            format!("{} · {}", desktop.icon, desktop.exec)
        };
        collector.push(
            Command::new(stable_command_id(APP_ID, &path_key(&path)), desktop.name.clone())
                .subtitle(subtitle)
                .category("Applications")
                .keyword(desktop.program.to_ascii_lowercase())
                .keyword(desktop.icon.to_ascii_lowercase())
                .icon('🚀')
                .action(ActionKind::LaunchApp),
        );
    }
}

/// Scan one Start Menu folder for `.lnk` shortcuts (Windows best-effort).
#[allow(dead_code)]
fn scan_lnk_dir(dir: &Path, collector: &mut Collector) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("lnk") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if stem.starts_with('.') || stem.is_empty() {
            continue;
        }
        collector.push(
            Command::new(stable_command_id(APP_ID, &path_key(&path)), stem.to_owned())
                .subtitle(path_key(&path))
                .category("Applications")
                .keyword(stem.to_ascii_lowercase())
                .icon('🔗')
                .action(ActionKind::LaunchApp),
        );
    }
}

/// Whether an entry's file name marks it as hidden (dot-prefixed).
fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

/// Register a regular file as an `OpenFile` command. `seen` guards against the
/// same file being reached through two roots.
fn push_file_command(path: &Path, collector: &mut Collector) {
    let id = stable_command_id(FILE_ID, &path_key(path));
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    if name.is_empty() {
        return;
    }
    let keyword = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    collector.push(
        Command::new(id, name.to_owned())
            .subtitle(path_key(path))
            .category("Recent Files")
            .keyword(keyword.to_ascii_lowercase())
            .icon('📄')
            .action(ActionKind::OpenFile),
    );
}

/// Walk caller-supplied roots (each root plus one child directory level) for
/// regular files and return capped `OpenFile` commands.
///
/// Hidden entries are skipped, symlinks are not followed, results are capped
/// at `max`, and the traversal is depth-bounded so it always terminates. Roots
/// may be missing files, nonexistent paths or directories — all are tolerated.
pub fn scan_recent_files(roots: &[PathBuf], max: usize) -> Vec<Command> {
    if max == 0 {
        return Vec::new();
    }
    let mut collector = Collector::new();
    'roots: for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if collector.commands.len() >= max {
                break 'roots;
            }
            let path = entry.path();
            if is_hidden(&path) {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_file() {
                push_file_command(&path, &mut collector);
            } else if file_type.is_dir() {
                let Ok(children) = fs::read_dir(&path) else {
                    continue;
                };
                let mut children: Vec<_> = children.flatten().collect();
                children.sort_by_key(|child| child.file_name());
                for child in children {
                    if collector.commands.len() >= max {
                        break 'roots;
                    }
                    let child_path = child.path();
                    if is_hidden(&child_path) {
                        continue;
                    }
                    if child.file_type().is_ok_and(|kind| kind.is_file()) {
                        push_file_command(&child_path, &mut collector);
                    }
                }
            }
        }
    }
    collector.commands.truncate(max);
    collector.commands
}

/// Merge scanned commands into `model`, deduplicating by id and assigning a
/// stable `category + title` id to any command that arrives without one.
///
/// Existing model commands keep their position and recency; only genuinely new
/// ids are appended. The input vector is consumed.
pub fn merge_into(model: &mut LauncherModel, commands: Vec<Command>) {
    let mut ids: HashSet<String> = model.commands().map(|command| command.id.clone()).collect();
    for mut command in commands {
        if command.id.is_empty() {
            command.id = stable_command_id(
                CMD_ID,
                &format!("{}\u{0}{}", command.category, command.title),
            );
        }
        if ids.insert(command.id.clone()) {
            model.add_command(command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIR_ID: AtomicU64 = AtomicU64::new(1);

    /// Minimal self-cleaning temp directory with a unique name per test.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let id = TEST_DIR_ID.fetch_add(1, Ordering::Relaxed);
            let directory = std::env::temp_dir().join(format!(
                "ame-launcher-fs-{}-{id}-{name}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&directory);
            fs::create_dir_all(&directory).expect("create temp dir");
            Self(directory)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn collect_in_dir(dir: &Path, scanner: fn(&Path, &mut Collector)) -> Vec<Command> {
        let mut collector = Collector::new();
        scanner(dir, &mut collector);
        collector.commands
    }

    #[test]
    fn stable_id_is_deterministic_namespaced_and_distinct() {
        let a = stable_command_id(APP_ID, "/Applications/Safari.app");
        let b = stable_command_id(APP_ID, "/Applications/Safari.app");
        assert_eq!(a, b);
        assert!(a.starts_with("app-"));
        assert_eq!(a.len(), "app-".len() + 16);
        assert_ne!(a, stable_command_id(APP_ID, "/Applications/Chrome.app"));
        assert_ne!(a, stable_command_id(FILE_ID, "/Applications/Safari.app"));
        assert_eq!(
            a,
            format!("app-{:016x}", fnv1a64("/Applications/Safari.app"))
        );
    }

    #[test]
    fn desktop_parser_extracts_name_exec_icon_and_program() {
        let text = "\
[Desktop Entry]
Type=Application
# a comment
Name=Firefox Web Browser
Name[ja]=ファイアーフォックス
Exec=env MOZ_DISABLE=1 /usr/bin/firefox --new-window %U
Icon=firefox
Terminal=false

[Desktop Action new]
Name=New Window
Exec=firefox --new-window
";
        let entry = parse_desktop_entry(text).expect("parse desktop entry");
        assert_eq!(entry.name, "Firefox Web Browser");
        assert_eq!(entry.icon, "firefox");
        assert_eq!(entry.program, "/usr/bin/firefox");
        assert_eq!(entry.exec, "env MOZ_DISABLE=1 /usr/bin/firefox --new-window %U");
        assert!(parse_desktop_entry("[Desktop Entry]\nExec=foo\n").is_none());
        let quoted = parse_desktop_entry("Name=My App\nExec=\"/opt/My App/bin/app\" %f\n")
            .expect("quoted program");
        assert_eq!(quoted.program, "/opt/My App/bin/app");
    }

    #[test]
    fn desktop_dir_scan_reads_entries_and_skips_hidden_and_invalid() {
        let dir = TempDir::new("desktop");
        fs::write(
            dir.path().join("firefox.desktop"),
            "[Desktop Entry]\nName=Firefox\nExec=/usr/bin/firefox %u\nIcon=firefox\n",
        )
        .expect("plant firefox.desktop");
        fs::write(
            dir.path().join(".hidden.desktop"),
            "[Desktop Entry]\nName=Hidden\nExec=/bin/hidden\n",
        )
        .expect("plant hidden desktop");
        fs::write(
            dir.path().join("broken.desktop"),
            "[Desktop Entry]\nExec=/bin/no-name\n",
        )
        .expect("plant broken desktop");
        fs::write(dir.path().join("notes.txt"), "not a desktop file").expect("plant notes");

        let commands = collect_in_dir(dir.path(), scan_desktop_dir);
        assert_eq!(commands.len(), 1, "only the valid, visible entry counts");
        assert_eq!(commands[0].title, "Firefox");
        assert_eq!(commands[0].action, ActionKind::LaunchApp);
        assert_eq!(commands[0].category, "Applications");
        assert!(commands[0].subtitle.contains("firefox"));
        assert!(commands[0].keywords.iter().any(|word| word == "/usr/bin/firefox"));
    }

    #[test]
    fn app_bundle_scan_uses_stem_and_skips_hidden_and_non_dirs() {
        let dir = TempDir::new("bundles");
        fs::create_dir(dir.path().join("Safari.app")).expect("Safari bundle");
        fs::create_dir(dir.path().join("Personal.app")).expect("Personal bundle");
        fs::create_dir(dir.path().join(".Hidden.app")).expect("hidden bundle");
        fs::write(dir.path().join("Loose.app"), "not a bundle").expect("non-dir .app");

        let commands = collect_in_dir(dir.path(), scan_app_bundle_dir);
        let titles: Vec<_> = commands.iter().map(|command| command.title.as_str()).collect();
        assert_eq!(titles, ["Personal", "Safari"]);
        assert!(commands.iter().all(|command| command.action == ActionKind::LaunchApp));
        let safari = commands.iter().find(|command| command.title == "Safari").unwrap();
        assert_eq!(safari.icon, '⌘');
        assert!(safari.subtitle.ends_with("Safari.app"));
        let personal = commands.iter().find(|command| command.title == "Personal").unwrap();
        assert_eq!(personal.icon, '🚀');
    }

    #[test]
    fn recent_files_skip_hidden_respect_cap_and_use_open_file() {
        let dir = TempDir::new("recent");
        fs::write(dir.path().join("a.txt"), "a").expect("a");
        fs::write(dir.path().join("b.md"), "b").expect("b");
        fs::write(dir.path().join(".secret.txt"), "s").expect("hidden");
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).expect("sub");
        fs::write(sub.join("c.rs"), "c").expect("c");
        fs::write(sub.join(".private"), "p").expect("hidden child");

        let all = scan_recent_files(std::slice::from_ref(&dir.0), 10);
        assert_eq!(all.len(), 3, "three visible regular files across two levels");
        assert!(all.iter().all(|command| command.action == ActionKind::OpenFile));
        assert!(all.iter().all(|command| command.subtitle.contains(dir.path().to_str().unwrap())));
        assert!(all.iter().all(|command| !command.title.starts_with('.')));

        let capped = scan_recent_files(std::slice::from_ref(&dir.0), 2);
        assert_eq!(capped.len(), 2);
        assert!(scan_recent_files(std::slice::from_ref(&dir.0), 0).is_empty());

        let deduped = scan_recent_files(&[dir.0.clone(), dir.0.clone()], 10);
        assert_eq!(deduped.len(), 3, "same root twice must not duplicate ids");
    }

    #[test]
    fn bogus_paths_and_missing_dirs_do_not_panic() {
        let dir = TempDir::new("bogus");
        let a_file = dir.path().join("plain.txt");
        fs::write(&a_file, "x").expect("plain file");
        let nonexistent = dir.path().join("does-not-exist");

        assert!(scan_recent_files(&[nonexistent.clone(), a_file.clone()], 5).is_empty());
        let mut collector = Collector::new();
        scan_desktop_dir(&nonexistent, &mut collector);
        scan_app_bundle_dir(&a_file, &mut collector);
        scan_lnk_dir(&nonexistent, &mut collector);
        assert!(collector.commands.is_empty());
        // The real OS scan must also tolerate whatever this machine has.
        let _ = scan_applications();
    }

    #[test]
    fn scan_applications_finds_a_known_app_or_degrades_gracefully() {
        let apps = scan_applications();
        // On macOS this machine has Safari.app in /Applications, so assert the
        // real scan sees it; elsewhere an empty result is a valid outcome.
        #[cfg(target_os = "macos")]
        if Path::new("/Applications/Safari.app").is_dir() {
            assert!(
                apps.iter().any(|command| command.title == "Safari"),
                "Safari.app exists but was not scanned"
            );
        }
        assert!(apps.iter().all(|command| command.action == ActionKind::LaunchApp));
        let mut ids: Vec<_> = apps.iter().map(|command| command.id.as_str()).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before, "scan output must be id-unique");
    }

    #[test]
    fn merge_into_dedupes_by_id_and_fills_missing_ids() {
        let mut model = LauncherModel::new(Vec::new());
        let first = Command::new("fixed", "First").category("Tools").action(ActionKind::Custom);
        let duplicate = Command::new("fixed", "Duplicate").category("Tools");
        let unnamed = Command::new("", "Untitled").category("Tools");
        let unnamed_twin = Command::new("", "Untitled").category("Tools");
        merge_into(&mut model, vec![first, duplicate, unnamed, unnamed_twin]);
        assert_eq!(model.len(), 2, "duplicate id and duplicate empty id both collapse");
        let ids: Vec<_> = model.commands().map(|command| command.id.clone()).collect();
        assert_eq!(ids[0], "fixed");
        assert!(ids[1].starts_with("cmd-"));
        assert_eq!(ids[1], stable_command_id(CMD_ID, "Tools\u{0}Untitled"));

        // Merging again with the same and a fresh command only appends the new.
        merge_into(&mut model, vec![Command::new("fixed", "Again"), Command::new("new", "New")]);
        assert_eq!(model.len(), 3);
        assert_eq!(model.commands().last().unwrap().title, "New");
    }
}
