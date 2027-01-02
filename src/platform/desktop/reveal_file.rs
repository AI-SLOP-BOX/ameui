//! OS file manager reveal contract (`open -R` / `explorer /select,` / FileManager1) (#895).

use std::path::Path;

/// Host backend contract for revealing and selecting a file in the OS file manager.
pub trait RevealFileBackend {
    /// Highlights `path` inside the user's file manager.
    fn reveal(&self, path: &Path) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopRevealFileBackend;

impl RevealFileBackend for NoopRevealFileBackend {
    fn reveal(&self, _path: &Path) -> Result<(), String> {
        Err("reveal_in_file_manager is not connected on this platform".to_string())
    }
}

/// Absolute macOS `open` executable path.
const MACOS_OPEN: &str = "/usr/bin/open";
/// Absolute Windows Explorer executable path.
const WINDOWS_EXPLORER: &str = "C:\\Windows\\explorer.exe";
/// Absolute Linux `xdg-open` executable path.
const LINUX_XDG_OPEN: &str = "/usr/bin/xdg-open";

/// Builds the platform-native CLI command `(program, args)` for revealing `path`.
///
/// The executable path is absolute so the caller never resolves a program
/// through `PATH`, and argument terminators prevent paths beginning with `-`
/// from being parsed as options. Returns `None` when `path` is empty, not
/// valid UTF-8, or `os` is not recognized.
pub fn reveal_command_for_target(path: &Path, os: &str) -> Option<(&'static str, Vec<String>)> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let target = path.to_str()?.to_owned();
    match os {
        "macos" => Some((MACOS_OPEN, vec!["-R".to_string(), "--".to_string(), target])),
        "windows" => Some((WINDOWS_EXPLORER, vec![format!("/select,{target}")])),
        "linux" => {
            let parent = match path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent,
                Some(_) => Path::new("."),
                None => path,
            };
            let fallback = parent.to_str()?;
            let arg = if fallback.starts_with('-') && !Path::new(fallback).is_absolute() {
                format!("./{fallback}")
            } else {
                fallback.to_owned()
            };
            Some((LINUX_XDG_OPEN, vec![arg]))
        }
        _ => None,
    }
}

/// Builds the reveal CLI command for the current compilation target OS.
pub fn reveal_command(path: &Path) -> Option<(&'static str, Vec<String>)> {
    reveal_command_for_target(path, std::env::consts::OS)
}

/// Highlights `path` inside the OS file manager via `backend`.
pub fn reveal_in_file_manager_with(
    path: &Path,
    backend: &dyn RevealFileBackend,
) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("path must not be empty".to_string());
    }
    backend.reveal(path)
}

fn file_uri_for_path(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    let text = path.to_str()?;
    let mut encoded = String::from("file://");
    for byte in text.bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~');
        if keep {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(encoded)
}

/// Builds `dbus-send` arguments for `org.freedesktop.FileManager1.ShowItems`.
#[must_use]
pub fn file_manager_show_items_args(uri: &str) -> Vec<String> {
    vec![
        "--session".to_string(),
        "--print-reply".to_string(),
        "--dest=org.freedesktop.FileManager1".to_string(),
        "--type=method_call".to_string(),
        "/org/freedesktop/FileManager1".to_string(),
        "org.freedesktop.FileManager1.ShowItems".to_string(),
        format!("array:string:{uri}"),
        "string:".to_string(),
    ]
}

/// Native OS file-manager reveal backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeRevealFileBackend;

impl RevealFileBackend for NativeRevealFileBackend {
    fn reveal(&self, path: &Path) -> Result<(), String> {
        let (program, args) = reveal_command(path)
            .ok_or_else(|| "reveal_in_file_manager is not supported for this path".to_string())?;
        #[cfg(target_os = "linux")]
        {
            if let Some(uri) = file_uri_for_path(path)
                && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
            {
                let mut command = super::cli_runner::CliCommand::new("dbus-send");
                command.args(file_manager_show_items_args(&uri));
                command.timeout(std::time::Duration::from_secs(3));
                if command.run_checked().is_ok() {
                    return Ok(());
                }
            }
        }
        let mut command = super::cli_runner::CliCommand::new(program);
        command.args(args);
        command
            .run_checked()
            .map(|_| ())
            .map_err(|_| "could not reveal the path in the file manager".to_string())
    }
}

/// Highlights `path` inside the OS file manager using the default platform backend.
pub fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    reveal_in_file_manager_with(path, &NativeRevealFileBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingRevealBackend(RefCell<Vec<String>>);

    impl RevealFileBackend for RecordingRevealBackend {
        fn reveal(&self, path: &Path) -> Result<(), String> {
            self.0
                .borrow_mut()
                .push(path.to_string_lossy().into_owned());
            Ok(())
        }
    }

    #[test]
    fn builds_commands_and_forwards_to_backend() {
        assert_eq!(reveal_command_for_target(Path::new(""), "macos"), None);
        assert_eq!(reveal_command(Path::new("")), None);

        let mac = reveal_command_for_target(Path::new("/tmp/a.txt"), "macos").unwrap();
        assert_eq!(
            mac,
            (
                MACOS_OPEN,
                vec!["-R".to_string(), "--".to_string(), "/tmp/a.txt".to_string()]
            )
        );

        let win = reveal_command_for_target(Path::new("C:\\a.txt"), "windows").unwrap();
        assert_eq!(
            win,
            (WINDOWS_EXPLORER, vec!["/select,C:\\a.txt".to_string()])
        );

        let linux = reveal_command_for_target(Path::new("/tmp/dir/a.txt"), "linux").unwrap();
        assert_eq!(linux, (LINUX_XDG_OPEN, vec!["/tmp/dir".to_string()]));
        let linux_relative = reveal_command_for_target(Path::new("a.txt"), "linux").unwrap();
        assert_eq!(linux_relative, (LINUX_XDG_OPEN, vec![".".to_string()]));
        let linux_root = reveal_command_for_target(Path::new("/"), "linux").unwrap();
        assert_eq!(linux_root, (LINUX_XDG_OPEN, vec!["/".to_string()]));
        let linux_dashed = reveal_command_for_target(Path::new("-dir/a.txt"), "linux").unwrap();
        assert_eq!(linux_dashed, (LINUX_XDG_OPEN, vec!["./-dir".to_string()]));

        let dashed = reveal_command_for_target(Path::new("-dash.txt"), "macos").unwrap();
        assert_eq!(dashed.1[1], "--");

        #[cfg(unix)]
        {
            use std::ffi::OsStr;
            use std::os::unix::ffi::OsStrExt;
            let non_utf8 = Path::new(OsStr::from_bytes(b"/tmp/\xff.txt"));
            assert_eq!(reveal_command_for_target(non_utf8, "macos"), None);
            assert_eq!(reveal_command_for_target(non_utf8, "linux"), None);
        }

        assert!(reveal_in_file_manager(Path::new("")).is_err());
        let noop_error =
            reveal_in_file_manager_with(Path::new("/tmp/a.txt"), &NoopRevealFileBackend)
                .unwrap_err();
        assert!(!noop_error.contains("/tmp/a.txt"));
        let args = file_manager_show_items_args("file:///tmp/a%20b.txt");
        assert!(args.iter().any(|arg| arg == "--print-reply"));
        assert!(
            args.iter()
                .any(|arg| arg.contains("FileManager1.ShowItems"))
        );
        assert!(args.iter().any(|arg| arg.contains("a%20b.txt")));

        assert_eq!(file_uri_for_path(Path::new("relative/a.txt")), None);
        assert_eq!(
            file_uri_for_path(Path::new("/tmp/a b.txt")).as_deref(),
            Some("file:///tmp/a%20b.txt")
        );

        let backend = RecordingRevealBackend(RefCell::new(Vec::new()));
        reveal_in_file_manager_with(Path::new("/tmp/a.txt"), &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), &["/tmp/a.txt".to_string()]);
    }
}
