//! Dependency-free OS control layer for the macOS Control Center recreation.
//!
//! Every setter uses `std::process::Command` with an explicit program and an
//! explicit argument vector — no shell strings, no interpolation of untrusted
//! text into a command line, and no panics. Failures carry the exact command
//! and the captured stderr (or stdout) so they can be reported verbatim.
//!
//! Backends are selected with `#[cfg(target_os = ...)]`. Nothing here launches
//! a GUI or forces any state at startup; the host only calls a setter after a
//! real user action has changed the corresponding `CcState` value.
//!
//! `command_for` / `clamp_fraction` are pure mapping helpers used by the pins
//! so the action -> OS mapping can be verified without touching a live OS.

// Every setter is used by the real example binary; a cfg(test) host build (or
// a pin-only build that includes this file) may use only the pure helpers.
#![allow(dead_code)]

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A pure description of the OS operation an action maps to on this target.
///
/// `operation` is the stable logical name (`"volume"`, `"wifi"`, ...),
/// `value` is the new value handed to the setter, and `preview` is a
/// human-readable command line (empty/`unsupported` when this target has no
/// backend for the operation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OsCommand {
    pub operation: &'static str,
    pub value: String,
    pub preview: String,
}

/// Clamp any fraction into `0.0..=1.0`. Non-finite inputs are treated as an
/// explicit off (NaN / -inf) or full (inf) value so a setter can never panic or
/// pass a nonsense number to the OS.
pub fn clamp_fraction(fraction: f32) -> f32 {
    if fraction.is_nan() || fraction == f32::NEG_INFINITY {
        0.0
    } else if fraction == f32::INFINITY {
        1.0
    } else {
        fraction.clamp(0.0, 1.0)
    }
}

/// Format the outcome of one OS call for `CcState::last_os`.
///
/// Success is terse (`"volume=0.30 ok"`). Errors keep the command + stderr but
/// are capped so the stderr trace stays readable.
pub fn format_outcome(label: &str, result: Result<(), String>) -> String {
    match result {
        Ok(()) => format!("{label} ok"),
        Err(error) => {
            let short: String = error.chars().take(160).collect();
            format!("{label} err: {short}")
        }
    }
}

/// Pure action -> OS mapping. Unknown actions return `None`; known actions
/// always return a description, even when this target cannot execute it
/// (`preview` then says `unsupported`).
pub fn command_for(action: &str, value: &str) -> Option<OsCommand> {
    let (operation, program, args) = match action {
        "cc.volume" => {
            let fraction = clamp_fraction(value.parse::<f32>().unwrap_or(0.0));
            ("volume", program_for("volume"), volume_args(fraction))
        }
        "cc.brightness" => {
            let fraction = clamp_fraction(value.parse::<f32>().unwrap_or(0.0));
            (
                "brightness",
                program_for("brightness"),
                brightness_args(fraction),
            )
        }
        "cc.toggle.wifi" => (
            "wifi",
            program_for("wifi"),
            bool_args("wifi", value == "true"),
        ),
        "cc.toggle.bluetooth" => (
            "bluetooth",
            program_for("bluetooth"),
            bool_args("bluetooth", value == "true"),
        ),
        "cc.toggle.focus" => (
            "focus",
            program_for("focus"),
            bool_args("focus", value == "true"),
        ),
        "cc.media.play" | "cc.music.play" => (
            "media",
            program_for("media"),
            bool_args("media", value == "true"),
        ),
        "cc.media.prev" => ("media_prev", program_for("media"), step_args(false)),
        "cc.media.next" => ("media_next", program_for("media"), step_args(true)),
        "cc.dark" => (
            "dark",
            program_for("dark"),
            bool_args("dark", value == "true"),
        ),
        _ => return None,
    };
    let preview = if program.is_empty() || args.is_empty() {
        format!("{operation}: unsupported on this target")
    } else {
        format!("{program} {}", args.join(" "))
    };
    Some(OsCommand {
        operation,
        value: value.to_owned(),
        preview,
    })
}

/// Read the machine's REAL active Wi-Fi SSID. Never returns a hardcoded or
/// reference-image value: when nothing can be read it returns `None`, and the
/// UI shows an honest "接続なし" caption instead.
///
/// Linux: `nmcli -t -f active,ssid dev wifi`, then `iwgetid -r` as fallback.
/// macOS: `networksetup -getairportnetwork en0`.
/// Read-only, bounded by a short timeout, and never launches any GUI.
pub fn active_ssid() -> Option<String> {
    const TIMEOUT: Duration = Duration::from_millis(900);
    #[cfg(target_os = "linux")]
    {
        let nmcli_args = [
            "-t".to_owned(),
            "-f".to_owned(),
            "active,ssid".to_owned(),
            "dev".to_owned(),
            "wifi".to_owned(),
        ];
        if let Some(output) = run_capture_timeout("nmcli", &nmcli_args, TIMEOUT) {
            for line in output.lines() {
                if let Some((flag, ssid)) = line.split_once(':')
                    && flag.trim() == "yes"
                    && let Some(name) = clean_ssid(ssid)
                {
                    return Some(name);
                }
            }
        }
        let no_args: [String; 0] = [];
        if let Some(output) = run_capture_timeout("iwgetid", &no_args, TIMEOUT) {
            return clean_ssid(&output);
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let args = ["-getairportnetwork".to_owned(), "en0".to_owned()];
        if let Some(output) = run_capture_timeout("networksetup", &args, TIMEOUT) {
            if let Some((_, ssid)) = output.split_once(':') {
                return clean_ssid(ssid);
            }
        }
        None
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = TIMEOUT;
        None
    }
}

/// Capture a short-lived, read-only command's stdout. Kills and reaps the
/// child if it exceeds `timeout`, so a stuck network tool can never hang the
/// app at startup. No shell, no untrusted argument interpolation.
fn run_capture_timeout(program: &str, args: &[String], timeout: Duration) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let mut stdout = child.stdout.take()?;
                let mut text = String::new();
                let _ = stdout.read_to_string(&mut text);
                return Some(text);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Sanitize a tool-provided SSID: trim quotes/whitespace, cap length and
/// reject obvious error strings. This is the only path from OS output into a
/// rendered caption — the UI never supplies its own network name.
fn clean_ssid(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("not associated") || lower.contains("not found") || lower.contains("error") {
        return None;
    }
    Some(trimmed.chars().take(48).collect())
}

/// One-line diagnostic: which backends exist and which actions are mapped.
/// Read-only; safe to emit once at startup under `AME_DEBUG_KEYS`.
pub fn describe() -> String {
    let tools = tool_list()
        .iter()
        .map(|tool| {
            format!(
                "{}={}",
                tool,
                if tool_available(tool) { "yes" } else { "no" }
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mappings = [
        "cc.volume",
        "cc.brightness",
        "cc.toggle.wifi",
        "cc.toggle.bluetooth",
        "cc.toggle.focus",
        "cc.media.play",
    ]
    .iter()
    .filter_map(|action| command_for(action, "0.50"))
    .map(|cmd| {
        let ready = if cmd.preview.contains("unsupported") {
            "no"
        } else {
            "yes"
        };
        format!("{}={}:{}", cmd.operation, cmd.value, ready)
    })
    .collect::<Vec<_>>()
    .join(",");
    format!(
        "target={} tools[{}] mappings[{}]",
        std::env::consts::OS,
        tools,
        mappings
    )
}

// ---------------------------------------------------------------------------
// Readers. Read-only, time-bounded, and used ONLY to seed the UI at startup —
// never to force the OS. `None` means "could not be read", in which case the
// host keeps its documented default instead of inventing a value.
// ---------------------------------------------------------------------------

/// Read the current output volume as a `0.0..=1.0` fraction.
///
/// Linux: the first `NN%` token of `pactl get-sink-volume @DEFAULT_SINK@`,
/// falling back to the `Volume:` line of `wpctl get-volume @DEFAULT_AUDIO_SINK@`.
/// macOS: `osascript -e 'output volume of (get volume settings)'` (0..100).
pub fn read_volume() -> Option<f32> {
    const TIMEOUT: Duration = Duration::from_millis(900);
    #[cfg(target_os = "linux")]
    {
        let pactl_args = ["get-sink-volume".to_owned(), "@DEFAULT_SINK@".to_owned()];
        if let Some(output) = run_capture_timeout("pactl", &pactl_args, TIMEOUT)
            && let Some(value) = parse_percent(&output)
        {
            return Some(value);
        }
        let wpctl_args = ["get-volume".to_owned(), "@DEFAULT_AUDIO_SINK@".to_owned()];
        if let Some(output) = run_capture_timeout("wpctl", &wpctl_args, TIMEOUT)
            && let Some(value) = parse_labeled_float(&output, "Volume")
        {
            return Some(clamp_fraction(value));
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let args = [
            "-e".to_owned(),
            "output volume of (get volume settings)".to_owned(),
        ];
        let output = run_capture_timeout("osascript", &args, TIMEOUT)?;
        let level: f32 = output.trim().parse().ok()?;
        Some(clamp_fraction(level / 100.0))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = TIMEOUT;
        None
    }
}

/// Read the current display brightness as a `0.0..=1.0` fraction.
///
/// Linux: the `Brightness:` line of `xrandr --verbose --output <first connected>`.
/// macOS: no stable built-in CLI exposes this, so this is honestly `None` —
/// the host keeps its default and a press reports the real setter's error.
pub fn read_brightness() -> Option<f32> {
    const TIMEOUT: Duration = Duration::from_millis(900);
    #[cfg(target_os = "linux")]
    {
        // Xvfb's single "screen" pseudo-output does not answer
        // `xrandr --verbose --output <name>`, but the plain verbose dump
        // carries the Brightness line. Read the full dump first, then fall
        // back to an explicit output for real multi-monitor X servers.
        let plain = run_capture_timeout("xrandr", &["--verbose".to_owned()], TIMEOUT);
        if let Some(text) = plain
            && let Some(value) = parse_labeled_float(&text, "Brightness")
        {
            return Some(clamp_fraction(value));
        }
        let output_name = first_connected_output().ok()?;
        let args = ["--verbose".to_owned(), "--output".to_owned(), output_name];
        let text = run_capture_timeout("xrandr", &args, TIMEOUT)?;
        parse_labeled_float(&text, "Brightness").map(clamp_fraction)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = TIMEOUT;
        None
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = TIMEOUT;
        None
    }
}

/// Parse the first unsigned `NN%` token (pactl prints e.g.
/// `Volume: front-left: 19661 /  30% / -31.75 dB`). Signs are rejected so an
/// error message containing a number can never be mistaken for a volume.
fn parse_percent(text: &str) -> Option<f32> {
    let token = text.split_whitespace().find(|word| word.ends_with('%'))?;
    let digits = token.trim_end_matches('%');
    if digits.is_empty() || !digits.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    let percent: f32 = digits.parse().ok()?;
    Some(clamp_fraction(percent / 100.0))
}

/// Parse a labelled float such as `Brightness: 0.65` or `Volume: 0.30`.
fn parse_labeled_float(text: &str, label: &str) -> Option<f32> {
    for line in text.lines() {
        if let Some((name, value)) = line.split_once(':') {
            if !name.trim().eq_ignore_ascii_case(label) {
                continue;
            }
            let number: f32 = value.split_whitespace().next()?.parse().ok()?;
            if number.is_finite() {
                return Some(number);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Setters. Each one applies the NEW value supplied by the caller.
// ---------------------------------------------------------------------------

/// Set system output volume. Linux: `pactl` then `wpctl`; macOS: `osascript`.
pub fn set_volume(fraction: f32) -> Result<(), String> {
    let value = clamp_fraction(fraction);
    #[cfg(target_os = "linux")]
    {
        let percent = (value * 100.0).round() as u32;
        let primary = vec![
            "set-sink-volume".to_owned(),
            "@DEFAULT_SINK@".to_owned(),
            format!("{percent}%"),
        ];
        match run("pactl", &primary) {
            Ok(()) => Ok(()),
            Err(primary_error) => {
                let fallback = vec![
                    "set-volume".to_owned(),
                    "@DEFAULT_AUDIO_SINK@".to_owned(),
                    format!("{value:.2}"),
                ];
                match run("wpctl", &fallback) {
                    Ok(()) => Ok(()),
                    Err(fallback_error) => Err(format!("{primary_error}; {fallback_error}")),
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let level = (value * 10.0).round() as u32;
        let args = vec!["-e".to_owned(), format!("set volume {level}")];
        run("osascript", &args)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = value;
        Err("volume control is not supported on this target".to_owned())
    }
}

/// Set display brightness. Linux: `xrandr` on the first connected output.
/// macOS: the third-party `brightness` / corebrightness CLI when installed,
/// otherwise an honest error (there is no stable built-in CLI for this).
pub fn set_brightness(fraction: f32) -> Result<(), String> {
    let value = clamp_fraction(fraction);
    #[cfg(target_os = "linux")]
    {
        let output = first_connected_output()?;
        let args = vec![
            "--output".to_owned(),
            output,
            "--brightness".to_owned(),
            format!("{value:.2}"),
        ];
        run("xrandr", &args)
    }
    #[cfg(target_os = "macos")]
    {
        if !tool_available("brightness") {
            return Err("brightness not supported on this macOS setup (install the `brightness`/corebrightness CLI)".to_owned());
        }
        let args = vec![format!("{value:.2}")];
        run("brightness", &args)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = value;
        Err("brightness control is not supported on this target".to_owned())
    }
}

/// Enable or disable Wi-Fi.
pub fn set_wifi(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let state = if enabled { "on" } else { "off" };
        run(
            "nmcli",
            &["radio".to_owned(), "wifi".to_owned(), state.to_owned()],
        )
    }
    #[cfg(target_os = "macos")]
    {
        let state = if enabled { "on" } else { "off" };
        run(
            "networksetup",
            &[
                "-setairportpower".to_owned(),
                "en0".to_owned(),
                state.to_owned(),
            ],
        )
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = enabled;
        Err("Wi-Fi control is not supported on this target".to_owned())
    }
}

/// Enable or disable Bluetooth.
pub fn set_bluetooth(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let action = if enabled { "unblock" } else { "block" };
        run("rfkill", &[action.to_owned(), "bluetooth".to_owned()])
    }
    #[cfg(target_os = "macos")]
    {
        if !tool_available("blueutil") {
            return Err("bluetooth control unavailable on this macOS setup (install `blueutil`; macOS exposes no stable CLI)".to_owned());
        }
        let state = if enabled { "1" } else { "0" };
        run("blueutil", &["-p".to_owned(), state.to_owned()])
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = enabled;
        Err("Bluetooth control is not supported on this target".to_owned())
    }
}

/// Toggle Do Not Disturb / focus.
pub fn set_focus(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        if !tool_available("gdbus") {
            return Err("DND not available: gdbus missing".to_owned());
        }
        let state = format!("<{}>", enabled);
        let args = vec![
            "call".to_owned(),
            "--session".to_owned(),
            "--dest".to_owned(),
            "org.freedesktop.Notifications".to_owned(),
            "--object-path".to_owned(),
            "/org/freedesktop/Notifications".to_owned(),
            "--method".to_owned(),
            "org.freedesktop.DBus.Properties.Set".to_owned(),
            "org.freedesktop.Notifications".to_owned(),
            "DoNotDisturb".to_owned(),
            state,
        ];
        match run("gdbus", &args) {
            Ok(()) => Ok(()),
            Err(error) => Err(format!("DND not available: {error}")),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let state = enabled.to_string();
        let args = vec![
            "write".to_owned(),
            "com.apple.notificationcenterui".to_owned(),
            "doNotDisturb".to_owned(),
            "-bool".to_owned(),
            state,
        ];
        run("defaults", &args)?;
        // The preference is written synchronously; restarting NotificationCenter
        // is best-effort and deliberately does not launch any GUI from this
        // process. A missing/already-stopped process is not a failure.
        let _ = Command::new("killall").arg("NotificationCenter").output();
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = enabled;
        Err("focus / DND control is not supported on this target".to_owned())
    }
}

/// Start or pause media playback.
pub fn set_media_playing(playing: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let action = if playing { "play" } else { "pause" };
        run("playerctl", &[action.to_owned()])
    }
    #[cfg(target_os = "macos")]
    {
        let action = if playing { "play" } else { "pause" };
        let script = format!("tell application \"iTunes\" to {action}");
        run("osascript", &["-e".to_owned(), script])
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = playing;
        Err("media control is not supported on this target".to_owned())
    }
}

/// Read Wi-Fi radio state (`Some(true)` = on, `Some(false)` = off).
pub fn read_wifi() -> Option<bool> {
    const TIMEOUT: Duration = Duration::from_millis(900);
    #[cfg(target_os = "linux")]
    {
        let out = run_capture_timeout("nmcli", &["radio".into(), "wifi".into()], TIMEOUT)?;
        let v = out.trim().to_ascii_lowercase();
        if v == "enabled" {
            Some(true)
        } else if v == "disabled" {
            Some(false)
        } else {
            None
        }
    }
    #[cfg(target_os = "macos")]
    {
        let out = run_capture_timeout(
            "networksetup",
            &["-getairportpower".into(), "en0".into()],
            TIMEOUT,
        )?;
        let lower = out.to_ascii_lowercase();
        if lower.contains("on") {
            Some(true)
        } else if lower.contains("off") {
            Some(false)
        } else {
            None
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = TIMEOUT;
        None
    }
}

/// Read Bluetooth soft-block state.
pub fn read_bluetooth() -> Option<bool> {
    const TIMEOUT: Duration = Duration::from_millis(900);
    #[cfg(target_os = "linux")]
    {
        let out = run_capture_timeout("rfkill", &["list".into(), "bluetooth".into()], TIMEOUT)?;
        for line in out.lines() {
            let lower = line.to_ascii_lowercase();
            if lower.contains("soft blocked:") {
                return Some(lower.contains("no"));
            }
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let out = run_capture_timeout("blueutil", &["-p".into()], TIMEOUT)?;
        match out.trim() {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = TIMEOUT;
        None
    }
}

/// Read Do Not Disturb / Focus state.
pub fn read_focus() -> Option<bool> {
    const TIMEOUT: Duration = Duration::from_millis(900);
    #[cfg(target_os = "linux")]
    {
        let args = [
            "call".into(),
            "--session".into(),
            "--dest".into(),
            "org.freedesktop.Notifications".into(),
            "--object-path".into(),
            "/org/freedesktop/Notifications".into(),
            "--method".into(),
            "org.freedesktop.DBus.Properties.Get".into(),
            "org.freedesktop.Notifications".into(),
            "DoNotDisturb".into(),
        ];
        let out = run_capture_timeout("gdbus", &args, TIMEOUT)?;
        if out.contains("true") {
            Some(true)
        } else if out.contains("false") {
            Some(false)
        } else {
            None
        }
    }
    #[cfg(target_os = "macos")]
    {
        let out = run_capture_timeout(
            "defaults",
            &[
                "read".into(),
                "com.apple.notificationcenterui".into(),
                "doNotDisturb".into(),
            ],
            TIMEOUT,
        )?;
        match out.trim() {
            "1" | "true" => Some(true),
            "0" | "false" => Some(false),
            _ => None,
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = TIMEOUT;
        None
    }
}

/// Read system dark mode state.
pub fn read_dark_mode() -> Option<bool> {
    const TIMEOUT: Duration = Duration::from_millis(900);
    #[cfg(target_os = "linux")]
    {
        let out = run_capture_timeout(
            "gsettings",
            &[
                "get".into(),
                "org.gnome.desktop.interface".into(),
                "color-scheme".into(),
            ],
            TIMEOUT,
        )?;
        let lower = out.to_ascii_lowercase();
        if lower.contains("prefer-dark") {
            Some(true)
        } else if lower.contains("default") || lower.contains("prefer-light") {
            Some(false)
        } else {
            None
        }
    }
    #[cfg(target_os = "macos")]
    {
        let out = run_capture_timeout(
            "defaults",
            &["read".into(), "-g".into(), "AppleInterfaceStyle".into()],
            TIMEOUT,
        );
        Some(out.is_some_and(|s| s.to_ascii_lowercase().contains("dark")))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = TIMEOUT;
        None
    }
}

/// Step media playback to previous (`next = false`) or next (`next = true`) track.
pub fn set_media_step(next: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let action = if next { "next" } else { "previous" };
        run("playerctl", &[action.to_owned()])
    }
    #[cfg(target_os = "macos")]
    {
        let action = if next { "next track" } else { "previous track" };
        run(
            "osascript",
            &[
                "-e".to_owned(),
                format!("tell application "Music" to {action}"),
            ],
        )
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = next;
        Err("media track control is not supported on this target".to_owned())
    }
}

/// Toggle system dark mode appearance.
pub fn set_dark_mode(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let scheme = if enabled { "prefer-dark" } else { "default" };
        run(
            "gsettings",
            &[
                "set".into(),
                "org.gnome.desktop.interface".into(),
                "color-scheme".into(),
                scheme.into(),
            ],
        )
    }
    #[cfg(target_os = "macos")]
    {
        let flag = if enabled { "true" } else { "false" };
        run(
            "osascript",
            &[
                "-e".into(),
                format!(
                    "tell application \"System Events\" to tell appearance preferences to set dark mode to {flag}"
                ),
            ],
        )
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = enabled;
        Err("dark mode control is not supported on this target".to_owned())
    }
}

// ---------------------------------------------------------------------------
// Pure helpers (argv builders + process runner).
// ---------------------------------------------------------------------------

fn program_for(operation: &str) -> &'static str {
    #[cfg(target_os = "linux")]
    {
        match operation {
            "volume" => "pactl",
            "brightness" => "xrandr",
            "wifi" => "nmcli",
            "bluetooth" => "rfkill",
            "focus" => "gdbus",
            "media" => "playerctl",
            "dark" => "gsettings",
            _ => "",
        }
    }
    #[cfg(target_os = "macos")]
    {
        match operation {
            "volume" | "media" => "osascript",
            "brightness" => "brightness",
            "wifi" => "networksetup",
            "bluetooth" => "blueutil",
            "focus" => "defaults",
            "dark" => "osascript",
            _ => "",
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = operation;
        ""
    }
}

fn volume_args(fraction: f32) -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        let percent = (fraction * 100.0).round() as u32;
        vec![
            "set-sink-volume".to_owned(),
            "@DEFAULT_SINK@".to_owned(),
            format!("{percent}%"),
        ]
    }
    #[cfg(target_os = "macos")]
    {
        let level = (fraction * 10.0).round() as u32;
        vec!["-e".to_owned(), format!("set volume {level}")]
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = fraction;
        Vec::new()
    }
}

fn brightness_args(fraction: f32) -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        // `@OUTPUT@` is replaced with the first connected output by
        // `set_brightness`; keeping it as a token makes `command_for` pure.
        vec![
            "--output".to_owned(),
            "@OUTPUT@".to_owned(),
            "--brightness".to_owned(),
            format!("{fraction:.2}"),
        ]
    }
    #[cfg(target_os = "macos")]
    {
        vec![format!("{fraction:.2}")]
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = fraction;
        Vec::new()
    }
}

fn step_args(next: bool) -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        vec![if next { "next" } else { "previous" }.to_owned()]
    }
    #[cfg(target_os = "macos")]
    {
        vec![
            "-e".to_owned(),
            format!(
                "tell application \"Music\" to {}",
                if next { "next track" } else { "previous track" }
            ),
        ]
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = next;
        Vec::new()
    }
}

fn bool_args(operation: &str, enabled: bool) -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        match operation {
            "wifi" => vec![
                "radio".to_owned(),
                "wifi".to_owned(),
                if enabled { "on" } else { "off" }.to_owned(),
            ],
            "bluetooth" => vec![
                if enabled { "unblock" } else { "block" }.to_owned(),
                "bluetooth".to_owned(),
            ],
            "focus" => vec![
                "call".to_owned(),
                "--session".to_owned(),
                "--dest".to_owned(),
                "org.freedesktop.Notifications".to_owned(),
                "--object-path".to_owned(),
                "/org/freedesktop/Notifications".to_owned(),
                "--method".to_owned(),
                "org.freedesktop.DBus.Properties.Set".to_owned(),
                "org.freedesktop.Notifications".to_owned(),
                "DoNotDisturb".to_owned(),
                format!("<{enabled}>"),
            ],
            "media" => vec![if enabled { "play" } else { "pause" }.to_owned()],
            "dark" => vec![
                "set".into(),
                "org.gnome.desktop.interface".into(),
                "color-scheme".into(),
                if enabled { "prefer-dark" } else { "default" }.into(),
            ],
            _ => Vec::new(),
        }
    }
    #[cfg(target_os = "macos")]
    {
        match operation {
            "wifi" => vec![
                "-setairportpower".to_owned(),
                "en0".to_owned(),
                if enabled { "on" } else { "off" }.to_owned(),
            ],
            "bluetooth" => vec!["-p".to_owned(), if enabled { "1" } else { "0" }.to_owned()],
            "focus" => vec![
                "write".to_owned(),
                "com.apple.notificationcenterui".to_owned(),
                "doNotDisturb".to_owned(),
                "-bool".to_owned(),
                enabled.to_string(),
            ],
            "media" => vec![
                "-e".to_owned(),
                format!(
                    "tell application \"iTunes\" to {}",
                    if enabled { "play" } else { "pause" }
                ),
            ],
            "dark" => vec![
                "-e".to_owned(),
                format!(
                    "tell application \"System Events\" to tell appearance preferences to set dark mode to {enabled}"
                ),
            ],
            _ => Vec::new(),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (operation, enabled);
        Vec::new()
    }
}

fn run(program: &str, args: &[String]) -> Result<(), String> {
    let shown = format!("{program} {}", args.join(" "));
    match Command::new(program).args(args).output() {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let detail = if stderr.trim().is_empty() {
                &stdout
            } else {
                &stderr
            };
            Err(format!("{shown} -> {}", one_line(detail)))
        }
        Err(error) => Err(format!("{shown} -> {program} not available: {error}")),
    }
}

fn one_line(text: &str) -> String {
    text.trim()
        .chars()
        .take(240)
        .collect::<String>()
        .replace(['\n', '\r'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn tool_available(name: &str) -> bool {
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            if directory.join(name).is_file() {
                return true;
            }
        }
    }
    false
}

fn tool_list() -> &'static [&'static str] {
    #[cfg(target_os = "linux")]
    {
        &[
            "pactl",
            "wpctl",
            "xrandr",
            "nmcli",
            "iwgetid",
            "rfkill",
            "gdbus",
            "playerctl",
        ]
    }
    #[cfg(target_os = "macos")]
    {
        &[
            "osascript",
            "networksetup",
            "defaults",
            "killall",
            "blueutil",
            "brightness",
        ]
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        &[]
    }
}

#[cfg(target_os = "linux")]
fn first_connected_output() -> Result<String, String> {
    let output = Command::new("xrandr")
        .arg("--query")
        .output()
        .map_err(|error| format!("xrandr --query -> spawn failed: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "xrandr --query -> {}",
            one_line(&String::from_utf8_lossy(&output.stderr))
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        if let (Some(name), Some(state)) = (fields.next(), fields.next())
            && state == "connected"
        {
            return Ok(name.to_owned());
        }
    }
    Err("xrandr --query -> no connected output".to_owned())
}
