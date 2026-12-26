//! Outgoing OS file drag-and-drop contract (`NSDraggingSession` / `DoDragDrop` / XDnD) (#885).

use std::path::PathBuf;

/// Host backend contract for starting an outgoing drag operation carrying OS file paths.
pub trait FileDragBackend {
    /// Initiates an outgoing drag session for `paths`.
    fn start_drag(&self, paths: &[PathBuf]) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopFileDragBackend;

impl FileDragBackend for NoopFileDragBackend {
    fn start_drag(&self, _paths: &[PathBuf]) -> Result<(), String> {
        Err("start_file_drag is not connected on this platform".to_string())
    }
}

/// Validates that `paths` is non-empty and contains no empty entries.
pub fn validate_drag_paths(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("at least one path is required for file drag".to_string());
    }
    if paths.iter().any(|p| p.as_os_str().is_empty()) {
        return Err("drag paths must not be empty".to_string());
    }
    Ok(())
}

/// Filters out empty path entries from `paths`.
#[must_use]
pub fn filter_non_empty_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| !p.as_os_str().is_empty())
        .cloned()
        .collect()
}

/// Validates `paths` and initiates an outgoing file drag via `backend`.
pub fn start_file_drag_with(
    paths: &[PathBuf],
    backend: &dyn FileDragBackend,
) -> Result<(), String> {
    validate_drag_paths(paths)?;
    backend.start_drag(paths)
}

/// Initiates an outgoing file drag using the default platform backend.
pub fn start_file_drag(paths: &[PathBuf]) -> Result<(), String> {
    start_file_drag_with(paths, &NoopFileDragBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingDrag(RefCell<Vec<PathBuf>>);

    impl FileDragBackend for RecordingDrag {
        fn start_drag(&self, paths: &[PathBuf]) -> Result<(), String> {
            self.0.borrow_mut().extend_from_slice(paths);
            Ok(())
        }
    }

    #[test]
    fn validates_paths_and_starts_drag() {
        assert!(start_file_drag(&[]).is_err());
        assert!(start_file_drag(&[PathBuf::new()]).is_err());
        let sample = vec![PathBuf::from("/tmp/report.pdf")];
        assert!(start_file_drag(&sample).is_err());

        let mixed = vec![PathBuf::new(), PathBuf::from("/tmp/a.txt")];
        assert_eq!(
            filter_non_empty_paths(&mixed),
            vec![PathBuf::from("/tmp/a.txt")]
        );
        assert!(validate_drag_paths(&mixed).is_err());

        let backend = RecordingDrag(RefCell::new(Vec::new()));
        start_file_drag_with(&sample, &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), sample.as_slice());
    }
}
