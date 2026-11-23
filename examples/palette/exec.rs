//! Honest command execution for Ame Command.
//!
//! The pure classification lives in [`command_outcome`]: it touches no OS and
//! is safe for the measurement pins to call. [`execute_in`] adds only real, safe
//! effects (read-only git, folder/file/settings opens, index refresh, theme,
//! playback, Wi-Fi) and returns an explicit, honest failure when the host tool
//! is absent or the action is deliberately not automated (destructive git, etc.).
//! Palette-internal commands report their real effect here; the host applies
//! the state change (view mode, hidden flag, directory history) afterwards.
//!
//! No shell strings, no panics, bounded output and a short timeout for every
//! child process. Clipboard writing stays in the host because the OS clipboard
//! owner must outlive the action (see `PaletteApp::copy_text`).

use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::model;

/// What actually happened. `ok` is true only for a real effect or a real OS
/// request — never for a pretend "dry run".
pub struct Outcome {
    pub ok: bool,
    pub summary: String,
}

const MANUAL: &str = "no safe automatic execution — open a terminal";
const MAX_SUMMARY: usize = 240;
const CHILD_TIMEOUT: Duration = Duration::from_millis(1500);

/// Pure effect classification. No OS access, no state, deterministic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    GitRead(&'static str),
    /// Palette-internal: host applies the state change after this returns.
    SearchFiles,
    Recent,
    TogglePalette,
    QuickActions,
    NavBack,
    NavForward,
    OpenHome,
    OpenDesktop,
    OpenRecent,
    Reveal,
    OpenMarkdown,
    OpenImage,
    OpenDatabase,
    OpenTable,
    OpenSettings(&'static str),
    Copy,
    Refresh,
    Theme,
    PlayPause,
    Wifi,
    /// Flush recents.json + bookmarks.json + state.json to disk right now.
    SaveAll,
    /// Persist the current root into bookmarks.json.
    Bookmark,
    /// Open the default music / video application through the OS.
    OpenMusic,
    OpenVideo,
    /// Destructive / irreversible: deliberately never automated.
    Unsafe,
    /// Needs a person or an interactive system UI: honestly unavailable.
    Interactive,
    Unknown,
}

fn effect(id: &str) -> Effect {
    match id {
        "git.status" => Effect::GitRead("status"),
        "git.log" => Effect::GitRead("log"),
        "git.diff" => Effect::GitRead("diff"),
        "app.search_files" => Effect::SearchFiles,
        "app.recent" => Effect::Recent,
        "app.command_palette" => Effect::TogglePalette,
        "app.quick_actions" => Effect::QuickActions,
        "nav.back" => Effect::NavBack,
        "nav.forward" => Effect::NavForward,
        "nav.go_home" => Effect::OpenHome,
        "nav.go_desktop" => Effect::OpenDesktop,
        "file.open_recent" => Effect::OpenRecent,
        "file.reveal" => Effect::Reveal,
        "file.markdown" => Effect::OpenMarkdown,
        "file.image" => Effect::OpenImage,
        "file.database" => Effect::OpenDatabase,
        "file.table" => Effect::OpenTable,
        "nav.go_settings" | "settings.open" => Effect::OpenSettings("Settings"),
        "settings.shortcuts" => Effect::OpenSettings("Shortcuts settings"),
        "settings.notifications" => Effect::OpenSettings("Notification settings"),
        "settings.account" => Effect::OpenSettings("Account settings"),
        "action.copy_path" | "app.copy_path" => Effect::Copy,
        "action.refresh" => Effect::Refresh,
        "settings.appearance" => Effect::Theme,
        "media.play" => Effect::PlayPause,
        "media.wifi" => Effect::Wifi,
        "action.save_all" => Effect::SaveAll,
        "nav.bookmark" => Effect::Bookmark,
        "media.music" => Effect::OpenMusic,
        "media.video" => Effect::OpenVideo,
        // `action.share` is the ONLY remaining Interactive command: a share
        // sheet needs a human to pick a destination, and there is no stable
        // CLI share sheet on Linux. Its status says so explicitly.
        "git.commit" | "git.push" | "git.pull" | "git.branch"
        | "action.trash" | "file.rename" | "file.archive"
        | "action.new_file" | "action.duplicate" | "media.lock" => Effect::Unsafe,
        _ if model::COMMANDS.iter().any(|command| command.id == id) => Effect::Interactive,
        _ => Effect::Unknown,
    }
}

/// Pure mapping: what pressing this command *would* do, with an honest
/// availability verdict. Safe to call from pins and from the preview; it never
/// runs a process, re-indexes a disk or reads a clipboard.
pub fn command_outcome(id: &str) -> Outcome {
    let kind = effect(id);
    if kind == Effect::Unsafe {
        return Outcome { ok: false, summary: MANUAL.to_owned() };
    }
    if kind == Effect::Unknown {
        return Outcome { ok: false, summary: "Unknown command id".to_owned() };
    }
    let ok = !matches!(kind, Effect::Interactive);
    // One source of truth for the label: model.rs is included by the pure pins.
    Outcome { ok, summary: model::command_status(id).to_owned() }
}

/// Perform the real effect (or return the honest "unavailable" from the pure
/// mapping). Uses the process cwd as the search root; the live app calls
/// [`execute_in`] so file opens respect the drilled-into indexed root.
#[allow(dead_code)] // cwd-rooted entry point kept for unit tests and library-style callers
pub fn execute(id: &str) -> Outcome {
    execute_in(id, None)
}

/// Perform the real effect, searching `root` when an indexed root is known.
/// The host applies host-owned effects after this returns: clipboard write,
/// live theme swap, view-mode/history changes and installing a fresh index.
pub fn execute_in(id: &str, root: Option<&Path>) -> Outcome {
    match effect(id) {
        Effect::GitRead(which) => git_read(which),
        // Palette-only effects return the exact summary the host traces with
        // `AME_PALETTE_EXEC`; the state mutation itself belongs to the host.
        Effect::SearchFiles => effect_done("searching files (query cleared)"),
        Effect::Recent => effect_done("showing recent items"),
        Effect::TogglePalette => effect_done("toggling command palette"),
        Effect::QuickActions => effect_done("showing Actions"),
        Effect::NavBack => effect_done("navigating back"),
        Effect::NavForward => effect_done("navigating forward"),
        Effect::OpenHome => open_folder(home_dir(), "Home"),
        Effect::OpenDesktop => open_folder(desktop_dir(), "Desktop"),
        Effect::OpenRecent => open_recent(),
        Effect::Reveal => reveal(),
        Effect::OpenMarkdown => open_matching(root, "README", |name| {
            name.to_ascii_lowercase().starts_with("readme")
                && name.to_ascii_lowercase().ends_with(".md")
        }),
        Effect::OpenImage => open_matching(root, "Image", |name| {
            extension(name).is_some_and(|ext| matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg"))
        }),
        Effect::OpenDatabase => open_matching(root, "Database", |name| {
            extension(name).is_some_and(|ext| matches!(ext, "db" | "sqlite" | "sqlite3"))
        }),
        Effect::OpenTable => open_matching(root, "Spreadsheet", |name| {
            extension(name).is_some_and(|ext| matches!(ext, "csv" | "xls" | "xlsx"))
        }),
        Effect::OpenSettings(label) => open_folder(settings_dir(), label),
        Effect::Refresh => refresh_index(),
        Effect::Theme => toggle_theme(),
        Effect::PlayPause => play_pause(),
        Effect::Wifi => toggle_wifi(),
        Effect::SaveAll => {
            let dir = model::state_dir();
            save_all_state(&dir, &model::load_recents(&dir), &model::load_bookmarks(&dir), "All")
        }
        Effect::Bookmark => bookmark_current(root),
        Effect::OpenMusic => open_media_app(root, "Music", &["mp3", "m4a", "wav", "flac", "ogg"]),
        Effect::OpenVideo => open_media_app(root, "Video", &["mp4", "mkv", "webm", "mov", "avi"]),
        // Copy is real, but arboard ownership belongs to the app; the host
        // finishes it. Interactive/Unsafe/Unknown are honest no-ops.
        Effect::Copy | Effect::Unsafe | Effect::Interactive | Effect::Unknown =>
            command_outcome(id),
    }
}

fn effect_done(summary: &str) -> Outcome {
    Outcome { ok: true, summary: summary.to_owned() }
}

fn extension(name: &str) -> Option<&str> {
    name.rsplit_once('.').map(|(_, ext)| ext).filter(|ext| !ext.is_empty())
}

/// Mirror of the live app's light/dark choice. Initialised from itself by the
/// host at startup, toggled here and read back by the host to swap `Theme`.
static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

fn toggle_theme() -> Outcome {
    let light = !is_light();
    LIGHT.store(light, Ordering::Relaxed);
    Outcome {
        ok: true,
        summary: format!("Appearance switched to {}", if light { "light" } else { "dark" }),
    }
}

/// Clip text to a bounded, single-line, human-readable summary.
fn truncate(text: &str, max: usize) -> String {
    let mut out = String::new();
    for (index, ch) in text.chars().enumerate() {
        if index >= max {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

fn one_line(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if !out.is_empty() {
            out.push_str(" | ");
        }
        out.push_str(line);
    }
    truncate(&out, MAX_SUMMARY)
}

/// Spawn a child, cap its output, and never hang on a wedged helper. Explicit
/// program + args only: no `sh -c`, no user-controlled program name.
fn run_capture(program: &str, args: &[&str]) -> Result<String, String> {
    let mut child = Process::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{program} unavailable: {error}"))?;
    let deadline = Instant::now() + CHILD_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} timed out after {}ms", CHILD_TIMEOUT.as_millis()));
            }
            Err(error) => return Err(format!("{program} failed: {error}")),
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("{program} failed: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let detail = if stderr.trim().is_empty() { stdout } else { stderr };
        return Err(one_line(&detail));
    }
    Ok(one_line(&stdout))
}

fn spawn_program(program: &str, args: &[&str]) -> Result<(), String> {
    Process::new(program)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("{program} unavailable: {error}"))
}

fn git_read(which: &str) -> Outcome {
    let (args, label): (&[&str], &str) = match which {
        "status" => (&["status", "--short"], "git status --short"),
        "log" => (&["log", "--oneline", "-8"], "git log --oneline -8"),
        "diff" => (&["diff", "--stat"], "git diff --stat"),
        other => {
            return Outcome { ok: false, summary: format!("Unknown git read: {other}") };
        }
    };
    match run_capture("git", args) {
        Ok(output) => {
            let summary = if output.trim().is_empty() {
                format!("{label}: clean / no output")
            } else {
                format!("{label}: {output}")
            };
            Outcome { ok: true, summary }
        }
        Err(error) => {
            let detail = if error.to_ascii_lowercase().contains("not a git repository") {
                "not a git repository".to_owned()
            } else {
                error
            };
            Outcome { ok: false, summary: format!("{label}: {detail}") }
        }
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn desktop_dir() -> Option<PathBuf> {
    home_dir().map(|home| home.join("Desktop"))
}

#[cfg(target_os = "macos")]
fn open_handler(path: &Path) -> Result<&'static str, String> {
    let display = path.to_string_lossy().into_owned();
    spawn_program("open", &[display.as_str()]).map(|()| "open")
}

#[cfg(target_os = "windows")]
fn open_handler(path: &Path) -> Result<&'static str, String> {
    let display = path.to_string_lossy().into_owned();
    spawn_program("explorer.exe", &[display.as_str()]).map(|()| "explorer.exe")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn open_handler(path: &Path) -> Result<&'static str, String> {
    let display = path.to_string_lossy().into_owned();
    spawn_program("xdg-open", &[display.as_str()]).map(|()| "xdg-open")
}

fn open_folder(path: Option<PathBuf>, label: &str) -> Outcome {
    let Some(path) = path else {
        return Outcome { ok: false, summary: format!("{label}: HOME is not set") };
    };
    if !path.is_dir() {
        return Outcome {
            ok: false,
            summary: format!("{label}: {} does not exist", path.display()),
        };
    }
    match open_handler(&path) {
        Ok(program) => Outcome {
            ok: true,
            summary: format!("{label}: open requested via {program} for {}", path.display()),
        },
        Err(error) => Outcome { ok: false, summary: format!("{label}: {error}") },
    }
}

/// Open the first real file of a requested kind under the indexed root. Since
/// `index_dir` is sorted and bounded, "first" is deterministic; finding none is
/// an honest failure, never a synthetic success.
fn open_matching(root: Option<&Path>, label: &str, matches: impl Fn(&str) -> bool) -> Outcome {
    let dir = root.map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let files = model::index_dir(&dir);
    let Some(file) = files.iter().find(|file| !file.is_dir && matches(&file.name)) else {
        return Outcome {
            ok: false,
            summary: format!("{label}: no matching file under {}", dir.display()),
        };
    };
    match open_handler(&file.path) {
        Ok(program) => Outcome {
            ok: true,
            summary: format!("{label}: open requested via {program} for {}", file.path.display()),
        },
        Err(error) => Outcome { ok: false, summary: format!("{label}: {error}") },
    }
}

/// Real OS settings/preferences location. Each platform's cfg arm is the only
/// one compiled, so an unavailable location becomes an honest `open_folder`
/// failure rather than a warning or a silent no-op.
#[cfg(target_os = "macos")]
fn settings_dir() -> Option<PathBuf> {
    home_dir().map(|home| home.join("Library/Preferences"))
}

#[cfg(target_os = "windows")]
fn settings_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn settings_dir() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let classic = home_dir().map(|home| home.join(".config"));
    // Prefer a location that really exists; otherwise hand the first candidate
    // to `open_folder`, which reports the miss honestly instead of pretending.
    xdg.clone().filter(|dir| dir.is_dir())
        .or_else(|| classic.clone().filter(|dir| dir.is_dir()))
        .or(xdg)
        .or(classic)
}

fn most_recent_file() -> Option<PathBuf> {
    model::load_recents(&model::state_dir()).into_iter().next().map(|entry| entry.path)
}

fn open_recent() -> Outcome {
    let Some(path) = most_recent_file() else {
        return Outcome { ok: false, summary: "Open recent: no recent file remembered".to_owned() };
    };
    match open_handler(&path) {
        Ok(program) => Outcome {
            ok: true,
            summary: format!("Open recent: requested via {program} for {}", path.display()),
        },
        Err(error) => Outcome { ok: false, summary: format!("Open recent: {error}") },
    }
}

#[cfg(target_os = "macos")]
fn reveal_handler(path: &Path) -> Result<&'static str, String> {
    let display = path.to_string_lossy().into_owned();
    spawn_program("open", &["-R", display.as_str()]).map(|()| "open -R")
}

#[cfg(not(target_os = "macos"))]
fn reveal_handler(path: &Path) -> Result<&'static str, String> {
    let parent = path.parent().filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    open_handler(parent)
}

fn reveal() -> Outcome {
    let Some(path) = most_recent_file() else {
        return Outcome { ok: false, summary: "Reveal: no recent file remembered".to_owned() };
    };
    match reveal_handler(&path) {
        Ok(program) => Outcome {
            ok: true,
            summary: format!("Reveal: requested via {program} for {}", path.display()),
        },
        Err(error) => Outcome { ok: false, summary: format!("Reveal: {error}") },
    }
}

fn refresh_index() -> Outcome {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let count = model::index_dir(&cwd).len();
    Outcome {
        ok: true,
        summary: format!("Re-indexed {}: {count} entries", cwd.display()),
    }
}

/// Flush every piece of persistent app state in one real side effect. There is
/// no document model in this app, so "save all" honestly means recents.json +
/// bookmarks.json + state.json — all three are written (recents/bookmarks
/// atomically) and any I/O error makes the outcome fail instead of pretending.
pub fn save_all_state(
    dir: &Path,
    recent: &[model::RecentEntry],
    bookmarks: &[PathBuf],
    view_mode: &str,
) -> Outcome {
    let mut errors = Vec::new();
    if let Err(error) = model::save_recents(dir, recent) {
        errors.push(format!("recents: {error}"));
    }
    if let Err(error) = model::save_bookmarks(dir, bookmarks) {
        errors.push(format!("bookmarks: {error}"));
    }
    let state = serde_json::json!({
        "view_mode": view_mode,
        "recent_count": recent.len(),
        "bookmark_count": bookmarks.len(),
    });
    match serde_json::to_vec(&state) {
        Ok(bytes) => {
            if let Err(error) = std::fs::write(dir.join("state.json"), bytes) {
                errors.push(format!("state: {error}"));
            }
        }
        Err(error) => errors.push(format!("state: {error}")),
    }
    if errors.is_empty() {
        Outcome {
            ok: true,
            summary: format!("saved {} recents, {} bookmarks", recent.len(), bookmarks.len()),
        }
    } else {
        Outcome { ok: false, summary: format!("Save all failed: {}", errors.join("; ")) }
    }
}

/// `nav.bookmark`: persist the current root (or the indexed root the user
/// drilled into) to bookmarks.json, newest first, without duplicates.
fn bookmark_current(root: Option<&Path>) -> Outcome {
    let dir = model::state_dir();
    let mut bookmarks = model::load_bookmarks(&dir);
    let path = root.map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    if bookmarks.iter().any(|saved| saved == &path) {
        return Outcome {
            ok: true,
            summary: format!("bookmarked {} (already saved)", path.display()),
        };
    }
    bookmarks.insert(0, path.clone());
    bookmarks.truncate(model::MAX_BOOKMARKS);
    match model::save_bookmarks(&dir, &bookmarks) {
        Ok(()) => Outcome { ok: true, summary: format!("bookmarked {}", path.display()) },
        Err(error) => Outcome { ok: false, summary: format!("Bookmark: could not save: {error}") },
    }
}

/// Open the real default music/video app. macOS launches the Music/TV app
/// directly; elsewhere we hand a real local media file of that kind to the OS
/// handler. With neither an app nor a file, the failure is explicit.
#[cfg(target_os = "macos")]
fn open_media_app(_root: Option<&Path>, label: &str, _exts: &[&str]) -> Outcome {
    let app = if label == "Music" { "Music" } else { "TV" };
    match spawn_program("open", &["-a", app]) {
        Ok(()) => Outcome { ok: true, summary: format!("opened {app}") },
        Err(error) => Outcome { ok: false, summary: format!("{label}: {error}") },
    }
}

#[cfg(not(target_os = "macos"))]
fn open_media_app(root: Option<&Path>, label: &str, exts: &[&str]) -> Outcome {
    let dir = root.map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let files = model::index_dir(&dir);
    let Some(file) = files.iter().find(|file| {
        !file.is_dir
            && extension(&file.name)
                .is_some_and(|ext| exts.contains(&ext.to_ascii_lowercase().as_str()))
    }) else {
        return Outcome {
            ok: false,
            summary: format!("{label}: no media file under {} for the OS handler", dir.display()),
        };
    };
    match open_handler(&file.path) {
        Ok(program) => Outcome {
            ok: true,
            summary: format!("opened {} via {program}", file.name),
        },
        Err(error) => Outcome { ok: false, summary: format!("{label}: {error}") },
    }
}

#[cfg(target_os = "macos")]
fn play_pause() -> Outcome {
    match run_capture("osascript", &["-e", "tell application \"Music\" to playpause"]) {
        Ok(output) => Outcome { ok: true, summary: format!("Play/pause: {output}") },
        Err(error) => Outcome { ok: false, summary: format!("Play/pause: {error}") },
    }
}

#[cfg(not(target_os = "macos"))]
fn play_pause() -> Outcome {
    match run_capture("playerctl", &["play-pause"]) {
        Ok(_) => Outcome { ok: true, summary: "Play/pause: playerctl toggled playback".to_owned() },
        Err(error) => Outcome { ok: false, summary: format!("Play/pause: {error}") },
    }
}

#[cfg(target_os = "linux")]
fn toggle_wifi() -> Outcome {
    let state = match run_capture("nmcli", &["radio", "wifi"]) {
        Ok(state) => state,
        Err(error) => return Outcome { ok: false, summary: format!("Wi-Fi: {error}") },
    };
    let target = if state.trim().eq_ignore_ascii_case("enabled") { "off" } else { "on" };
    match run_capture("nmcli", &["radio", "wifi", target]) {
        Ok(_) => Outcome {
            ok: true,
            summary: format!("Wi-Fi: toggled from {} to {target}", state.trim()),
        },
        Err(error) => Outcome { ok: false, summary: format!("Wi-Fi: {error}") },
    }
}

#[cfg(target_os = "macos")]
fn toggle_wifi() -> Outcome {
    let state = match run_capture("networksetup", &["-getairportpower", "en0"]) {
        Ok(state) => state,
        Err(error) => return Outcome { ok: false, summary: format!("Wi-Fi: {error}") },
    };
    let target = if state.to_ascii_lowercase().contains("on") { "off" } else { "on" };
    match run_capture("networksetup", &["-setairportpower", "en0", target]) {
        Ok(_) => Outcome {
            ok: true,
            summary: format!("Wi-Fi: toggled en0 from {} to {target}", state.trim()),
        },
        Err(error) => Outcome { ok: false, summary: format!("Wi-Fi: {error}") },
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn toggle_wifi() -> Outcome {
    Outcome { ok: false, summary: "Wi-Fi: no safe automatic toggle on this platform".to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_mapping_is_deterministic_and_honest() {
        for id in ["git.status", "git.log", "git.diff", "nav.go_home", "action.refresh"] {
            let first = command_outcome(id);
            assert!(first.ok, "{id} should be executable: {}", first.summary);
            assert_eq!(first.summary, command_outcome(id).summary, "{id} must be pure");
        }
        for id in [
            "app.search_files", "app.recent", "app.command_palette",
            "app.quick_actions", "nav.back", "nav.forward",
            "file.markdown", "file.image", "file.database", "file.table",
            "nav.go_settings", "settings.open", "settings.shortcuts",
            "settings.notifications", "settings.account",
        ] {
            let outcome = command_outcome(id);
            assert!(outcome.ok, "{id} should be executable: {}", outcome.summary);
            assert!(!outcome.summary.contains("Interactive"), "{id} has a stale status");
            assert_eq!(outcome.summary, model::command_status(id));
        }
        for id in [
            "git.commit", "git.push", "git.pull", "git.branch", "action.trash",
            "file.rename", "file.archive", "action.new_file", "action.duplicate", "media.lock",
        ] {
            let outcome = command_outcome(id);
            assert!(!outcome.ok, "{id} must never be automated");
            assert_eq!(outcome.summary, MANUAL);
            assert_eq!(model::command_status(id), "No safe automatic execution");
        }
        assert!(!command_outcome("no.such.command").ok);
        assert_eq!(command_outcome("settings.shortcuts").summary, "Opens system settings");
        // Only sharing stays interactive; all four newly-real commands report
        // their real effect with no stale "Interactive"/"Dry run" label.
        assert!(command_outcome("action.share").summary.contains("Interactive"));
        for (id, label) in [
            ("action.save_all", "Saves all app state to disk"),
            ("nav.bookmark", "Bookmarks this folder and saves it"),
            ("media.music", "Opens the default music app"),
            ("media.video", "Opens the default video app"),
        ] {
            let outcome = command_outcome(id);
            assert!(outcome.ok && outcome.summary == label, "{id}: {}", outcome.summary);
            assert_eq!(model::command_status(id), label);
        }
        let mut stale = Vec::new();
        for command in model::COMMANDS {
            let status = model::command_status(command.id);
            let interactive_only = command.id == "action.share" && status.contains("Interactive");
            if status.contains("Dry run") || status.is_empty()
                || (status.contains("Interactive") && !interactive_only) {
                stale.push(command.id);
            }
        }
        assert!(stale.is_empty(), "stale statuses: {stale:?}");
    }

    #[test]
    fn internal_commands_report_their_real_effect() {
        for (id, summary) in [
            ("app.search_files", "searching files (query cleared)"),
            ("app.recent", "showing recent items"),
            ("app.command_palette", "toggling command palette"),
            ("app.quick_actions", "showing Actions"),
            ("nav.back", "navigating back"),
            ("nav.forward", "navigating forward"),
        ] {
            let outcome = execute(id);
            assert!(outcome.ok, "{id}: {}", outcome.summary);
            assert_eq!(outcome.summary, summary, "{id} trace must name the real effect");
            assert!(!outcome.summary.contains("Interactive"));
        }
    }

    #[test]
    fn matching_file_opens_are_honest_when_no_file_exists() {
        // A scratch root with no matching entries must report the miss instead
        // of claiming a visual open. No OS process is spawned on this path.
        let root = std::env::temp_dir().join(format!("ame_exec_no_match_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&root);
        for id in ["file.markdown", "file.image", "file.database", "file.table"] {
            let outcome = execute_in(id, Some(&root));
            assert!(!outcome.ok, "{id} must not claim an open without a file");
            assert!(outcome.summary.contains("no matching file"), "{}", outcome.summary);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn summaries_are_bounded_single_lines() {
        let summary = one_line("alpha\n beta \n\ngamma");
        assert_eq!(summary, "alpha | beta | gamma");
        assert!(truncate(&"x".repeat(500), MAX_SUMMARY).chars().count() <= MAX_SUMMARY + 3);
        assert!(command_outcome("git.status").summary.len() <= MAX_SUMMARY);
    }

    #[test]
    fn git_status_runs_for_real_or_reports_an_honest_error() {
        let outcome = execute("git.status");
        // Real git output OR "not a git repository" / "git unavailable": either
        // way the summary names the command actually attempted, never a dry run.
        assert!(outcome.summary.contains("git status --short"), "{}", outcome.summary);
        assert!(!outcome.summary.contains("dry run"));
        assert!(outcome.ok || outcome.summary.contains("git status --short:"));
    }

    struct TempDir(std::path::PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos();
            let path = std::env::temp_dir().join(format!("ame_palette_{tag}_{}_{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("fixture");
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn model_catalog_ranking_and_movement_stay_pinned() {
        assert!(model::COMMANDS.len() >= 30);
        assert_eq!(model::search("gcm", model::COMMANDS).first().map(|(i, _)| model::COMMANDS[*i].id), Some("git.commit"));
        let set: Vec<&str> = model::search("set", model::COMMANDS).into_iter().take(5).map(|(i, _)| model::COMMANDS[i].category).collect();
        assert!(set.iter().all(|category| *category == "Settings"));
        assert_eq!(model::move_selection(0, 5, -1), 4);
        assert_eq!(model::move_selection(4, 5, 1), 0);
        assert_eq!(model::clamp_selection(99, 5), 4);
    }

    #[test]
    fn selection_and_view_modes_stay_pinned() {
        let fixture = TempDir::new("model-views");
        std::fs::write(fixture.0.join("alpha-readme.txt"), b"alpha").unwrap();
        std::fs::write(fixture.0.join("beta-notes.md"), b"beta").unwrap();
        let files = model::index_dir(&fixture.0);
        let mut state = model::PaletteState::new().with_files(files, Some(fixture.0.clone()));
        state.push_text("readme");
        assert_eq!(state.selected_hit().map(|hit| hit.section), Some(model::Section::Files));
        let expected = fixture.0.join("alpha-readme.txt").to_string_lossy().into_owned();
        assert_eq!(state.last_path.as_deref(), Some(expected.as_str()));
        state.record_action("palette.open", Some(expected), "open", "Opened alpha-readme.txt".into());
        assert_eq!(state.last_kind.as_deref(), Some("open"));
        state.clear_query();
        state.note_use(&fixture.0.join("beta-notes.md"));
        assert_eq!(state.view_mode, model::ViewMode::All);
        assert_eq!(state.hits().len(), model::COMMANDS.len());
        state.set_view_mode(model::ViewMode::Recent);
        assert!(state.hits().iter().all(|hit| hit.section == model::Section::Recent));
        assert_eq!(state.hits().len(), 1);
        state.set_view_mode(model::ViewMode::Actions);
        assert!(state.hits().iter().all(|hit| hit.section == model::Section::Commands && model::COMMANDS[hit.command.unwrap()].category == "Actions"));
        state.set_view_mode(model::ViewMode::All);
        assert_eq!(state.hits().len(), model::COMMANDS.len());
    }

    #[test]
    fn bookmarks_roundtrip_corrupt_is_empty_and_browsable() {
        let fixture = TempDir::new("bookmarks");
        assert!(model::load_bookmarks(&fixture.0).is_empty());
        std::fs::write(fixture.0.join("bookmarks.json"), b"{not json").unwrap();
        assert!(model::load_bookmarks(&fixture.0).is_empty(), "corrupt file must not panic");
        let a = PathBuf::from("/fixture/alpha"); let b = PathBuf::from("/fixture/beta");
        model::save_bookmarks(&fixture.0, &[a.clone(), b.clone()]).unwrap();
        assert_eq!(model::load_bookmarks(&fixture.0), vec![a.clone(), b.clone()]);
        let mut state = model::PaletteState::new();
        state.bookmarks = vec![a.clone(), b.clone()];
        assert!(!state.note_bookmark(&a), "duplicates are rejected"); assert!(state.note_bookmark(Path::new("/fixture/gamma")));
        assert_eq!(state.bookmarks[0], PathBuf::from("/fixture/gamma"));
        state.set_query("bookmarks".into());
        let hits = state.hits();
        assert_eq!(hits.first().map(|hit| hit.section), Some(model::Section::Bookmarks));
        assert_eq!(state.top_hit().as_deref(), Some("/fixture/gamma"));
        state.set_view_mode(model::ViewMode::Bookmarks);
        assert!(state.hits().iter().all(|hit| hit.section == model::Section::Bookmarks));
        assert_eq!(model::ViewMode::Bookmarks.label(), "bookmarks");
    }

    #[test]
    fn save_all_state_writes_all_three_files_with_an_honest_count() {
        let fixture = TempDir::new("save-all");
        let recent = vec![model::RecentEntry { path: PathBuf::from("/fixture/alpha.txt"), name: "alpha.txt".into(), uses: 2 }];
        let bookmarks = vec![PathBuf::from("/fixture"), PathBuf::from("/other")];
        let outcome = save_all_state(&fixture.0, &recent, &bookmarks, "All");
        assert!(outcome.ok, "{}", outcome.summary);
        assert_eq!(outcome.summary, "saved 1 recents, 2 bookmarks");
        assert_eq!(model::load_recents(&fixture.0), recent);
        assert_eq!(model::load_bookmarks(&fixture.0), bookmarks);
        let state: serde_json::Value = serde_json::from_slice(&std::fs::read(fixture.0.join("state.json")).unwrap()).unwrap();
        assert_eq!(state["view_mode"], "All"); assert_eq!(state["bookmark_count"], 2);
    }
}
