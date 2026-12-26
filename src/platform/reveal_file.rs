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
    fn reveal(&self, path: &Path) -> Result<(), String> {
        Err(format!(
            "reveal_in_file_manager is not connected on this platform: {}",
            path.display()
        ))
    }
}

/// Builds the platform-native CLI command `(program, args)` for revealing `path`.
///
/// Returns `None` when `path` is empty or `os` is not recognized.
pub fn reveal_command_for_target(path: &Path, os: &str) -> Option<(&'static str, Vec<String>)> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let target = path.to_string_lossy().into_owned();
    match os {
        "macos" => Some(("open", vec!["-R".to_string(), target])),
        "windows" => Some(("explorer", vec![format!("/select,{target}")])),
        "linux" => {
            let fallback = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(|parent| parent.to_string_lossy().into_owned())
                .unwrap_or(target);
            Some(("xdg-open", vec![fallback]))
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

/// Highlights `path` inside the OS file manager using the default platform backend.
///
/// Currently returns an error until native macOS (`open -R`), Windows (`explorer /select,`),
/// and Linux (`org.freedesktop.FileManager1.ShowItems`) backends are linked.
pub fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    reveal_in_file_manager_with(path, &NoopRevealFileBackend)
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
            ("open", vec!["-R".to_string(), "/tmp/a.txt".to_string()])
        );

        let win = reveal_command_for_target(Path::new("C:\\a.txt"), "windows").unwrap();
        assert_eq!(win, ("explorer", vec!["/select,C:\\a.txt".to_string()]));

        let linux = reveal_command_for_target(Path::new("/tmp/dir/a.txt"), "linux").unwrap();
        assert_eq!(linux, ("xdg-open", vec!["/tmp/dir".to_string()]));

        assert!(reveal_in_file_manager(Path::new("")).is_err());
        assert!(reveal_in_file_manager(Path::new("/tmp/a.txt")).is_err());

        let backend = RecordingRevealBackend(RefCell::new(Vec::new()));
        reveal_in_file_manager_with(Path::new("/tmp/a.txt"), &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), &["/tmp/a.txt".to_string()]);
    }
}
