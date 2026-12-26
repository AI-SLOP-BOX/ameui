//! OS recent-documents integration contract.
//!
//! Covers Windows Jump List Recent (`SHAddToRecentDocs`), macOS Open Recent
//! (`NSDocumentController`), and Linux `recently-used.xbel`.

use std::path::Path;

/// Errors reported by a recent-documents store backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecentDocsError {
    /// The platform does not provide a system recent-documents store.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

impl RecentDocsError {
    /// Returns `true` when recent documents are unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for registering and clearing recent documents.
pub trait RecentDocsBackend {
    /// Adds `path` to the OS recent-documents list.
    fn add_recent_document(&self, path: &Path) -> Result<(), RecentDocsError>;

    /// Clears the OS recent-documents list for this application.
    fn clear_recent_documents(&self) -> Result<(), RecentDocsError>;
}

/// Default no-op backend for platforms without a system recent-docs store.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopRecentDocsBackend;

impl RecentDocsBackend for NoopRecentDocsBackend {
    fn add_recent_document(&self, _path: &Path) -> Result<(), RecentDocsError> {
        Ok(())
    }

    fn clear_recent_documents(&self) -> Result<(), RecentDocsError> {
        Ok(())
    }
}

/// Registers `path` with the OS recent-documents list via `backend`.
pub fn add_recent_document(
    backend: &dyn RecentDocsBackend,
    path: &Path,
) -> Result<(), RecentDocsError> {
    backend.add_recent_document(path)
}

/// Rejects empty paths before registering `path` with `backend`.
pub fn add_recent_document_validated(
    backend: &dyn RecentDocsBackend,
    path: &Path,
) -> Result<(), RecentDocsError> {
    if path.as_os_str().is_empty() {
        return Err(RecentDocsError::Backend(
            "recent document path must not be empty".to_string(),
        ));
    }
    add_recent_document(backend, path)
}

/// Clears the OS recent-documents list via `backend`.
pub fn clear_recent_documents(backend: &dyn RecentDocsBackend) -> Result<(), RecentDocsError> {
    backend.clear_recent_documents()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::path::PathBuf;

    #[derive(Default)]
    struct RecordingRecentDocs(RefCell<Vec<PathBuf>>);

    impl RecentDocsBackend for RecordingRecentDocs {
        fn add_recent_document(&self, path: &Path) -> Result<(), RecentDocsError> {
            self.0.borrow_mut().push(path.to_path_buf());
            Ok(())
        }

        fn clear_recent_documents(&self) -> Result<(), RecentDocsError> {
            self.0.borrow_mut().clear();
            Ok(())
        }
    }

    #[test]
    fn records_and_clears_recent_documents() {
        let noop = NoopRecentDocsBackend;
        assert_eq!(add_recent_document(&noop, Path::new("a.txt")), Ok(()));
        assert_eq!(clear_recent_documents(&noop), Ok(()));
        assert!(RecentDocsError::Unsupported.is_unsupported());

        let rec = RecordingRecentDocs::default();
        assert!(add_recent_document_validated(&rec, Path::new("")).is_err());
        add_recent_document_validated(&rec, Path::new("doc.md")).unwrap();
        assert_eq!(rec.0.borrow().len(), 1);
        clear_recent_documents(&rec).unwrap();
        assert!(rec.0.borrow().is_empty());
    }
}
