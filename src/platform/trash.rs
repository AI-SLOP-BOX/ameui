//! OS Trash / Recycle Bin contract (`recycleURLs` / `SHFileOperationW` / XDG Trash) (#893).

use std::path::{Component, Path};

const MAX_ERROR_CHARS: usize = 256;

/// Host backend contract for moving files or directories to the OS Trash / Recycle Bin.
pub trait TrashBackend {
    /// Moves `path` to the OS Trash instead of permanently deleting it.
    ///
    /// Errors should be sanitized and must not embed raw user paths.
    fn move_to_trash(&self, path: &Path) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTrashBackend;

impl TrashBackend for NoopTrashBackend {
    fn move_to_trash(&self, _path: &Path) -> Result<(), String> {
        Err("move_to_trash is not connected on this platform".to_string())
    }
}

fn contains_forbidden_path_chars(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        if path
            .as_os_str()
            .as_bytes()
            .iter()
            .any(|&b| b == 0 || b < 0x20 || b == 0x7f)
        {
            return true;
        }
    }
    #[cfg(not(unix))]
    {
        if path
            .to_string_lossy()
            .chars()
            .any(|c| c == '\0' || c.is_control())
        {
            return true;
        }
    }
    false
}

/// Validates that `path` is a safe, non-root, lexical file target.
///
/// Rejects empty paths, root/current-directory targets, `..` traversal,
/// NUL or control characters, leading dashes, and symlink targets. A path that
/// does not exist yet is accepted so the backend can report its own error.
pub fn validate_trash_path(path: &Path) -> Result<&Path, String> {
    if path.as_os_str().is_empty() {
        return Err("path must not be empty".to_string());
    }
    if contains_forbidden_path_chars(path) {
        return Err("path must not contain NUL or control characters".to_string());
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("path must not contain `..` components".to_string());
    }
    if path.file_name().is_none() {
        return Err("path must not target the root or a directory entry".to_string());
    }
    if path.to_string_lossy().starts_with('-') {
        return Err("path must not start with `-`".to_string());
    }
    if std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err("path must not be a symbolic link".to_string());
    }
    Ok(path)
}

/// Moves `path` to the OS Trash via `backend`.
pub fn move_to_trash_with(path: &Path, backend: &dyn TrashBackend) -> Result<(), String> {
    backend.move_to_trash(validate_trash_path(path)?)
}

/// A single failed path within a trash batch, with its position in the
/// deduplicated input and a sanitized backend error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashFailure {
    pub index: usize,
    pub error: String,
}

/// Result of attempting every path in a trash batch.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TrashBatchReport {
    pub moved: usize,
    pub failures: Vec<TrashFailure>,
}

fn dedup_paths<'a>(paths: &[&'a Path]) -> Vec<&'a Path> {
    let mut unique: Vec<&'a Path> = Vec::with_capacity(paths.len());
    for path in paths {
        if !unique.iter().any(|seen| *seen == *path) {
            unique.push(path);
        }
    }
    unique
}

fn sanitize_error_text(message: &str) -> String {
    let mut out = String::new();
    for ch in message.chars() {
        if out.chars().count() >= MAX_ERROR_CHARS {
            break;
        }
        out.push(if ch.is_control() { ' ' } else { ch });
    }
    out.trim().to_string()
}

fn sanitize_backend_error(message: &str, path: &Path) -> String {
    let path_text = path.to_string_lossy();
    let scrubbed = if path_text.is_empty() {
        message.to_string()
    } else {
        message.replace(path_text.as_ref(), "<redacted>")
    };
    sanitize_error_text(&scrubbed)
}

/// Validates every unique path, then attempts to trash each one, reporting
/// per-path failures instead of stopping at the first backend error.
///
/// Deduplication preserves input order. If any path is invalid, no paths are
/// sent to `backend`.
pub fn move_to_trash_all_with_report(
    paths: &[&Path],
    backend: &dyn TrashBackend,
) -> Result<TrashBatchReport, String> {
    let unique = dedup_paths(paths);
    for path in &unique {
        validate_trash_path(path)?;
    }
    let mut report = TrashBatchReport::default();
    for (index, path) in unique.iter().enumerate() {
        match backend.move_to_trash(path) {
            Ok(()) => report.moved += 1,
            Err(error) => report.failures.push(TrashFailure {
                index,
                error: sanitize_backend_error(&error, path),
            }),
        }
    }
    Ok(report)
}

/// Validates every path and moves them all to the OS Trash via `backend`.
///
/// Returns the number of unique paths moved on success. If any path is
/// invalid, no paths are sent to `backend`. If a backend fails for one path,
/// the remaining paths are still attempted and the error reports the partial
/// outcome without exposing raw paths.
pub fn move_to_trash_all_with(
    paths: &[&Path],
    backend: &dyn TrashBackend,
) -> Result<usize, String> {
    let unique_count = dedup_paths(paths).len();
    let report = move_to_trash_all_with_report(paths, backend)?;
    if report.failures.is_empty() {
        return Ok(report.moved);
    }
    let details = report
        .failures
        .iter()
        .map(|failure| format!("path #{}: {}", failure.index, failure.error))
        .collect::<Vec<_>>()
        .join("; ");
    Err(format!(
        "moved {} of {} path(s); {} failed: {details}",
        report.moved,
        unique_count,
        report.failures.len()
    ))
}

/// Moves `path` to the OS Trash using the default platform backend.
///
/// Currently returns an error until native macOS (`NSWorkspace.recycleURLs`),
/// Windows (`SHFileOperationW` / `IFileOperation`), and Linux (FreeDesktop Trash)
/// backends are linked.
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    move_to_trash_with(path, &NoopTrashBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingTrashBackend(RefCell<Vec<String>>);

    impl TrashBackend for RecordingTrashBackend {
        fn move_to_trash(&self, path: &Path) -> Result<(), String> {
            self.0
                .borrow_mut()
                .push(path.to_string_lossy().into_owned());
            Ok(())
        }
    }

    struct PartialFailureBackend(RefCell<Vec<String>>);

    impl TrashBackend for PartialFailureBackend {
        fn move_to_trash(&self, path: &Path) -> Result<(), String> {
            let rendered = path.to_string_lossy().into_owned();
            self.0.borrow_mut().push(rendered.clone());
            if rendered.contains("fail") {
                Err(format!("cannot trash {rendered}\n"))
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn rejects_empty_and_forwards_valid_path() {
        assert!(move_to_trash(Path::new("")).is_err());
        assert!(move_to_trash(Path::new("/tmp/doc.txt")).is_err());

        let backend = RecordingTrashBackend(RefCell::new(Vec::new()));
        move_to_trash_with(Path::new("/tmp/doc.txt"), &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), &["/tmp/doc.txt".to_string()]);
    }

    #[test]
    fn rejects_root_dotdot_nul_control_and_dash_paths() {
        assert!(validate_trash_path(Path::new("/")).is_err());
        assert!(validate_trash_path(Path::new("/tmp/../etc/passwd")).is_err());
        assert!(validate_trash_path(Path::new("/tmp/bad\0name")).is_err());
        assert!(validate_trash_path(Path::new("/tmp/bad\nname")).is_err());
        assert!(validate_trash_path(Path::new("-rf")).is_err());
        assert!(validate_trash_path(Path::new("--help")).is_err());
        assert!(validate_trash_path(Path::new(".")).is_err());
        assert!(validate_trash_path(Path::new("/tmp/doc.txt")).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_targets() {
        use std::os::unix::fs::symlink;

        let base = std::env::temp_dir().join(format!("ameui-trash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let target = base.join("real.txt");
        std::fs::write(&target, b"x").unwrap();
        let link = base.join("link.txt");
        symlink(&target, &link).unwrap();

        assert!(validate_trash_path(&link).is_err());
        assert!(validate_trash_path(&target).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn batch_trash_validates_before_invoking_backend() {
        let backend = RecordingTrashBackend(RefCell::new(Vec::new()));
        assert!(
            move_to_trash_all_with(&[Path::new("/tmp/a.txt"), Path::new("")], &backend).is_err()
        );
        assert!(backend.0.borrow().is_empty());

        let count = move_to_trash_all_with(
            &[Path::new("/tmp/a.txt"), Path::new("/tmp/b.txt")],
            &backend,
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            backend.0.borrow().as_slice(),
            &["/tmp/a.txt".to_string(), "/tmp/b.txt".to_string()]
        );
    }

    #[test]
    fn batch_trash_dedupes_and_reports_partial_failures_without_paths() {
        let backend = RecordingTrashBackend(RefCell::new(Vec::new()));
        let count = move_to_trash_all_with(
            &[
                Path::new("/tmp/a.txt"),
                Path::new("/tmp/a.txt"),
                Path::new("/tmp/b.txt"),
            ],
            &backend,
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            backend.0.borrow().as_slice(),
            &["/tmp/a.txt".to_string(), "/tmp/b.txt".to_string()]
        );

        let partial = PartialFailureBackend(RefCell::new(Vec::new()));
        let report = move_to_trash_all_with_report(
            &[Path::new("/tmp/ok.txt"), Path::new("/tmp/fail.txt")],
            &partial,
        )
        .unwrap();
        assert_eq!(report.moved, 1);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(partial.0.borrow().len(), 2);
        assert!(!report.failures[0].error.contains("/tmp/fail.txt"));
        assert!(!report.failures[0].error.contains('\n'));

        let err = move_to_trash_all_with(
            &[Path::new("/tmp/ok.txt"), Path::new("/tmp/fail.txt")],
            &partial,
        )
        .unwrap_err();
        assert!(err.contains("moved 1 of 2"));
        assert!(!err.contains("/tmp/fail.txt"));
    }
}
