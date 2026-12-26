//! OS Trash / Recycle Bin contract (`recycleURLs` / `SHFileOperationW` / XDG Trash) (#893).

use std::path::Path;

/// Host backend contract for moving files or directories to the OS Trash / Recycle Bin.
pub trait TrashBackend {
    /// Moves `path` to the OS Trash instead of permanently deleting it.
    fn move_to_trash(&self, path: &Path) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTrashBackend;

impl TrashBackend for NoopTrashBackend {
    fn move_to_trash(&self, path: &Path) -> Result<(), String> {
        Err(format!(
            "move_to_trash is not connected on this platform: {}",
            path.display()
        ))
    }
}

/// Validates that `path` is non-empty before forwarding it to a trash backend.
pub fn validate_trash_path(path: &Path) -> Result<&Path, String> {
    if path.as_os_str().is_empty() {
        return Err("path must not be empty".to_string());
    }
    Ok(path)
}

/// Moves `path` to the OS Trash via `backend`.
pub fn move_to_trash_with(path: &Path, backend: &dyn TrashBackend) -> Result<(), String> {
    backend.move_to_trash(validate_trash_path(path)?)
}

/// Validates every path and moves them all to the OS Trash via `backend`.
///
/// Returns the number of paths moved on success. If any path is invalid, no
/// paths are sent to `backend`.
pub fn move_to_trash_all_with(
    paths: &[&Path],
    backend: &dyn TrashBackend,
) -> Result<usize, String> {
    for path in paths {
        validate_trash_path(path)?;
    }
    for path in paths {
        backend.move_to_trash(path)?;
    }
    Ok(paths.len())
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

    #[test]
    fn rejects_empty_and_forwards_valid_path() {
        assert!(move_to_trash(Path::new("")).is_err());
        assert!(move_to_trash(Path::new("/tmp/doc.txt")).is_err());

        let backend = RecordingTrashBackend(RefCell::new(Vec::new()));
        move_to_trash_with(Path::new("/tmp/doc.txt"), &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), &["/tmp/doc.txt".to_string()]);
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
}
