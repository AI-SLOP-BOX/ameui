use std::process::Command;

// ---------------------------------------------------------------------------
// Pure helpers (argv builders + process runner).
// ---------------------------------------------------------------------------

pub(super) fn program_for(operation: &str) -> &'static str {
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

pub(super) fn volume_args(fraction: f32) -> Vec<String> {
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

pub(super) fn brightness_args(fraction: f32) -> Vec<String> {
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

pub(super) fn step_args(next: bool) -> Vec<String> {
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

pub(super) fn bool_args(operation: &str, enabled: bool) -> Vec<String> {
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

pub(super) fn run(program: &str, args: &[String]) -> Result<(), String> {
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

pub(super) fn one_line(text: &str) -> String {
    text.trim()
        .chars()
        .take(240)
        .collect::<String>()
        .replace(['\n', '\r'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn tool_available(name: &str) -> bool {
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            if directory.join(name).is_file() {
                return true;
            }
        }
    }
    false
}

pub(super) fn tool_list() -> &'static [&'static str] {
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
pub(super) fn first_connected_output() -> Result<String, String> {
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
