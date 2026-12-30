//! Linux X11 / Wayland PRIMARY selection buffer (middle-click paste) (#955).
//!
//! Keeps middle-click paste state independent of the standard Ctrl+C / Ctrl+V
//! clipboard. The in-memory buffer backs deterministic tests; Linux hosts bridge
//! it to the real X11 `PRIMARY` selection or Wayland primary selection through
//! `xclip` / `wl-copy` with the `write_native_primary_selection` /
//! `read_native_primary_selection` helpers. Non-Linux targets treat the OS
//! helpers as unavailable.

use std::sync::RwLock;

/// Returns whether PRIMARY selection is conventionally supported on `os`.
pub const fn primary_selection_supported_for_os(os: &str) -> bool {
    let bytes = os.as_bytes();
    bytes.len() == 5
        && bytes[0] == b'l'
        && bytes[1] == b'i'
        && bytes[2] == b'n'
        && bytes[3] == b'u'
        && bytes[4] == b'x'
}

/// Returns whether PRIMARY selection is conventionally supported on this target OS.
pub const fn primary_selection_supported() -> bool {
    primary_selection_supported_for_os(std::env::consts::OS)
}

static PRIMARY_SELECTION: RwLock<Option<String>> = RwLock::new(None);

/// Stores text in the PRIMARY selection buffer (independent of clipboard).
///
/// Empty strings clear the selection so stale text is never pasted.
pub fn write_primary_selection(text: &str) {
    if let Ok(mut guard) = PRIMARY_SELECTION.write() {
        if text.is_empty() {
            *guard = None;
        } else {
            *guard = Some(text.to_owned());
        }
    }
}

/// Reads the current PRIMARY selection buffer, if any.
pub fn read_primary_selection() -> Option<String> {
    PRIMARY_SELECTION
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Returns `true` when the PRIMARY selection buffer is currently empty.
#[must_use]
pub fn primary_selection_is_empty() -> bool {
    PRIMARY_SELECTION
        .read()
        .ok()
        .is_none_or(|guard| guard.is_none())
}

/// Returns the UTF-8 byte length of the current PRIMARY selection, or `0` if empty.
#[must_use]
pub fn primary_selection_byte_len() -> usize {
    PRIMARY_SELECTION
        .read()
        .ok()
        .and_then(|guard| guard.as_ref().map(String::len))
        .unwrap_or(0)
}

/// Takes and clears the current PRIMARY selection buffer.
pub fn take_primary_selection() -> Option<String> {
    PRIMARY_SELECTION
        .write()
        .ok()
        .and_then(|mut guard| guard.take())
}

/// Clears the PRIMARY selection buffer.
pub fn clear_primary_selection() {
    if let Ok(mut guard) = PRIMARY_SELECTION.write() {
        *guard = None;
    }
}

/// Writes text to the real Linux X11 PRIMARY selection or Wayland primary
/// selection using `xclip` / `wl-copy`.
pub fn write_native_primary_selection(text: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use std::io::Write as _;
        let mut candidates: Vec<(&str, Vec<&str>)> = Vec::new();
        let wayland_session = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let x11_session = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
        if wayland_session {
            candidates.push(("wl-copy", vec!["--primary"]));
        }
        if !wayland_session || x11_session {
            candidates.push(("xclip", vec!["-selection", "primary", "-i"]));
        }
        let mut saw_tool = false;
        let mut last_error = None;
        for (program, args) in candidates {
            let mut child = match std::process::Command::new(program)
                .args(&args)
                .stdin(std::process::Stdio::piped())
                .spawn()
            {
                Ok(child) => child,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    saw_tool = true;
                    last_error = Some(format!("{program} could not be launched: {error}"));
                    continue;
                }
            };
            saw_tool = true;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            match child.wait() {
                Ok(status) if status.success() => return Ok(()),
                Ok(_) => {
                    last_error = Some(format!("{program} rejected the PRIMARY selection text"));
                }
                Err(error) => last_error = Some(format!("{program} failed: {error}")),
            }
        }
        if saw_tool {
            Err(last_error.unwrap_or_else(|| "PRIMARY selection helpers rejected text".to_string()))
        } else {
            Err("neither wl-copy nor xclip is available for PRIMARY selection writes".to_string())
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = text;
        Err("native PRIMARY selection is only available on Linux".to_string())
    }
}

/// Reads the current Linux PRIMARY selection from the real X11 / Wayland
/// selection owner.
pub fn read_native_primary_selection() -> Result<Option<String>, String> {
    #[cfg(target_os = "linux")]
    {
        let mut candidates: Vec<(&str, Vec<&str>)> = Vec::new();
        let wayland_session = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let x11_session = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
        if wayland_session {
            candidates.push(("wl-paste", vec!["--primary", "--no-newline"]));
        }
        if !wayland_session || x11_session {
            candidates.push(("xclip", vec!["-selection", "primary", "-o"]));
        }
        let mut saw_tool = false;
        for (program, args) in candidates {
            let output = match std::process::Command::new(program).args(&args).output() {
                Ok(output) => output,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("{program} could not be launched: {error}")),
            };
            saw_tool = true;
            if output.status.success() {
                if output.stdout.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()));
            }
        }
        if saw_tool {
            Ok(None)
        } else {
            Err("neither wl-paste nor xclip is available for PRIMARY selection reads".to_string())
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err("native PRIMARY selection is only available on Linux".to_string())
    }
}

/// Writes to the PRIMARY selection only when supported on the current OS.
pub fn set_primary_selection_if_supported(text: &str) -> bool {
    if !primary_selection_supported() {
        return false;
    }
    write_primary_selection(text);
    #[cfg(target_os = "linux")]
    {
        let _ = write_native_primary_selection(text);
    }
    true
}

/// Reads from the PRIMARY selection only when supported on the current OS.
pub fn get_primary_selection_if_supported() -> Option<String> {
    if !primary_selection_supported() {
        return None;
    }
    #[cfg(target_os = "linux")]
    match read_native_primary_selection() {
        Ok(Some(text)) => {
            write_primary_selection(&text);
            return Some(text);
        }
        Ok(None) => {
            clear_primary_selection();
            return None;
        }
        Err(_) => {}
    }
    read_primary_selection()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn os_support_matches_linux_only() {
        assert!(primary_selection_supported_for_os("linux"));
        assert!(!primary_selection_supported_for_os("macos"));
        assert!(!primary_selection_supported_for_os("windows"));
    }

    #[test]
    fn write_read_and_clear_primary_selection() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_primary_selection();
        assert!(primary_selection_is_empty());
        assert_eq!(primary_selection_byte_len(), 0);
        assert_eq!(read_primary_selection(), None);

        write_primary_selection("selected text");
        assert!(!primary_selection_is_empty());
        assert_eq!(primary_selection_byte_len(), 13);
        assert_eq!(read_primary_selection().as_deref(), Some("selected text"));

        write_primary_selection("");
        assert!(primary_selection_is_empty());
        assert_eq!(read_primary_selection(), None);

        write_primary_selection("again");
        assert_eq!(take_primary_selection().as_deref(), Some("again"));
        assert!(primary_selection_is_empty());
        assert_eq!(read_primary_selection(), None);
    }
}
