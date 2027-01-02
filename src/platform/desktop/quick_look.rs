//! macOS Quick Look (`QLPreviewPanel` / `qlmanage`) file preview contract (#2651).

use std::path::{Path, PathBuf};

/// Maximum number of files handed to one Quick Look preview session.
pub const MAX_QUICK_LOOK_FILES: usize = 100;

/// Errors reported by Quick Look backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickLookError {
    /// Quick Look is only available on macOS.
    Unsupported,
    /// Invalid request (empty list, bad index, unacceptable path).
    InvalidRequest(String),
    /// Backend launch or control failure.
    Backend(String),
}

impl std::fmt::Display for QuickLookError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(formatter, "Quick Look is only available on macOS"),
            Self::InvalidRequest(reason) => {
                write!(formatter, "invalid Quick Look request: {reason}")
            }
            Self::Backend(reason) => write!(formatter, "Quick Look backend failed: {reason}"),
        }
    }
}

impl std::error::Error for QuickLookError {}

/// Backend presenting files in the macOS Quick Look panel.
pub trait QuickLookBackend {
    /// Opens the preview panel with `paths`, selecting `index`.
    fn show(&self, paths: &[PathBuf], index: usize) -> Result<(), QuickLookError>;
    /// Updates the previewed file list and selection.
    fn update(&self, paths: &[PathBuf], index: usize) -> Result<(), QuickLookError>;
    /// Closes the preview panel.
    fn close(&self) -> Result<(), QuickLookError>;
    /// Returns `true` when the panel is currently visible.
    fn is_visible(&self) -> bool;
}

/// No-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopQuickLookBackend;

impl QuickLookBackend for NoopQuickLookBackend {
    fn show(&self, _paths: &[PathBuf], _index: usize) -> Result<(), QuickLookError> {
        Err(QuickLookError::Unsupported)
    }
    fn update(&self, _paths: &[PathBuf], _index: usize) -> Result<(), QuickLookError> {
        Err(QuickLookError::Unsupported)
    }
    fn close(&self) -> Result<(), QuickLookError> {
        Err(QuickLookError::Unsupported)
    }
    fn is_visible(&self) -> bool {
        false
    }
}

/// Validates a Quick Look request.
pub fn validate_quick_look_request(paths: &[PathBuf], index: usize) -> Result<(), QuickLookError> {
    if paths.is_empty() {
        return Err(QuickLookError::InvalidRequest(
            "at least one file is required".to_string(),
        ));
    }
    if paths.len() > MAX_QUICK_LOOK_FILES {
        return Err(QuickLookError::InvalidRequest(format!(
            "at most {MAX_QUICK_LOOK_FILES} files are supported"
        )));
    }
    if index >= paths.len() {
        return Err(QuickLookError::InvalidRequest(
            "index is out of range".to_string(),
        ));
    }
    for path in paths {
        if path.as_os_str().is_empty() {
            return Err(QuickLookError::InvalidRequest(
                "paths must not be empty".to_string(),
            ));
        }
        if path.to_string_lossy().chars().any(char::is_control) {
            return Err(QuickLookError::InvalidRequest(
                "paths must not contain control characters".to_string(),
            ));
        }
    }
    Ok(())
}

/// Builds the `qlmanage` command arguments used to preview `path`.
#[must_use]
pub fn quick_look_command_args(path: &Path) -> Vec<String> {
    vec![
        "-p".to_string(),
        "--".to_string(),
        path.to_string_lossy().into_owned(),
    ]
}

/// Native Quick Look backend.
///
/// On macOS, files are previewed by spawning `/usr/bin/qlmanage -p`. The
/// separate quick-look panel update/visibility operations require an active
/// `QLPreviewPanel` controller and report an explicit error when unavailable.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeQuickLookBackend;

impl QuickLookBackend for NativeQuickLookBackend {
    fn show(&self, paths: &[PathBuf], index: usize) -> Result<(), QuickLookError> {
        validate_quick_look_request(paths, index)?;
        #[cfg(target_os = "macos")]
        {
            let args = quick_look_command_args(&paths[index]);
            let mut command = std::process::Command::new("/usr/bin/qlmanage");
            command
                .args(&args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let mut child = command
                .spawn()
                .map_err(|e| QuickLookError::Backend(format!("qlmanage launch failed: {e}")))?;
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(QuickLookError::Unsupported)
        }
    }

    fn update(&self, paths: &[PathBuf], index: usize) -> Result<(), QuickLookError> {
        validate_quick_look_request(paths, index)?;
        Err(QuickLookError::Unsupported)
    }

    fn close(&self) -> Result<(), QuickLookError> {
        Err(QuickLookError::Unsupported)
    }

    fn is_visible(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_requests() {
        let paths = vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")];
        assert!(validate_quick_look_request(&paths, 0).is_ok());
        assert!(validate_quick_look_request(&paths, 1).is_ok());
        assert!(validate_quick_look_request(&paths, 2).is_err());
        assert!(validate_quick_look_request(&[], 0).is_err());
        assert!(validate_quick_look_request(&[PathBuf::from("")], 0).is_err());
        assert!(validate_quick_look_request(&[PathBuf::from("/tmp/a\nb")], 0).is_err());
        let many: Vec<PathBuf> = (0..=MAX_QUICK_LOOK_FILES)
            .map(|i| PathBuf::from(format!("/tmp/{i}")))
            .collect();
        assert!(validate_quick_look_request(&many, 0).is_err());
    }

    #[test]
    fn noop_and_args() {
        assert_eq!(
            quick_look_command_args(Path::new("/tmp/file.pdf")),
            vec!["-p", "--", "/tmp/file.pdf"]
        );
        assert_eq!(
            quick_look_command_args(Path::new("-draft.pdf")),
            vec!["-p", "--", "-draft.pdf"]
        );
        let noop = NoopQuickLookBackend;
        assert_eq!(
            noop.show(&[PathBuf::from("/tmp/a")], 0),
            Err(QuickLookError::Unsupported)
        );
        assert_eq!(noop.close(), Err(QuickLookError::Unsupported));
        assert!(!noop.is_visible());
        assert_eq!(
            NativeQuickLookBackend.show(&[], 0),
            Err(QuickLookError::InvalidRequest(
                "at least one file is required".to_string()
            ))
        );
    }
}
