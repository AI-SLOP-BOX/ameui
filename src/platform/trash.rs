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

/// Moves `path` to the OS Trash via `backend`.
pub fn move_to_trash_with(path: &Path, backend: &dyn TrashBackend) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("path must not be empty".to_string());
    }
    backend.move_to_trash(path)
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
}
