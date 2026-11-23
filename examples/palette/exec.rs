//! Honest command execution for Ame Command.
//!
//! The pure classification lives in [`command_outcome`]: it touches no OS and
//! is safe for the measurement pins to call. [`execute`] adds only real, safe
//! effects (read-only git, opening folders, index refresh, theme, playback,
//! Wi-Fi) and returns an explicit, honest failure when the host tool is absent
//! or the action is deliberately not automated (destructive git, trash, etc.).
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
    OpenHome,
    OpenDesktop,
    OpenRecent,
    Reveal,
    Copy,
    Refresh,
    Theme,
    PlayPause,
    Wifi,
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
        "nav.go_home" => Effect::OpenHome,
        "nav.go_desktop" => Effect::OpenDesktop,
        "file.open_recent" => Effect::OpenRecent,
        "file.reveal" => Effect::Reveal,
        "action.copy_path" | "app.copy_path" => Effect::Copy,
        "action.refresh" => Effect::Refresh,
        "settings.appearance" => Effect::Theme,
        "media.play" => Effect::PlayPause,
        "media.wifi" => Effect::Wifi,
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
/// mapping). The host applies host-owned effects after this returns: clipboard
/// write, live theme swap and installing the refreshed index into the state.
pub fn execute(id: &str) -> Outcome {
    match effect(id) {
        Effect::GitRead(which) => git_read(which),
        Effect::OpenHome => open_folder(home_dir(), "Home"),
        Effect::OpenDesktop => open_folder(desktop_dir(), "Desktop"),
        Effect::OpenRecent => open_recent(),
        Effect::Reveal => reveal(),
        Effect::Refresh => refresh_index(),
        Effect::Theme => toggle_theme(),
        Effect::PlayPause => play_pause(),
        Effect::Wifi => toggle_wifi(),
        // Copy is real, but arboard ownership belongs to the app; the host
        // finishes it. Interactive/Unsafe/Unknown are honest no-ops.
        Effect::Copy | Effect::Unsafe | Effect::Interactive | Effect::Unknown =>
            command_outcome(id),
    }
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
            "git.commit", "git.push", "git.pull", "git.branch",
            "action.trash", "file.rename", "action.new_file", "media.lock",
        ] {
            let outcome = command_outcome(id);
            assert!(!outcome.ok, "{id} must never be automated");
            assert_eq!(outcome.summary, MANUAL);
        }
        assert!(!command_outcome("no.such.command").ok);
        assert!(command_outcome("settings.shortcuts").summary.contains("Interactive"));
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
}
