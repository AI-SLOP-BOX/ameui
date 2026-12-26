//! OS print dialog contract (`NSPrintOperation` / CUPS / `UIPrintInteractionController` / `PrintManager`) (#886).

use std::path::PathBuf;

/// Document payload passed to the OS print dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrintSource {
    /// Raw PDF bytes.
    PdfBytes(Vec<u8>),
    /// Path to a printable file on disk.
    FilePath(PathBuf),
}

/// Request parameters for printing a document via the OS dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintRequest {
    /// Optional job title shown in the OS print queue.
    pub job_name: Option<String>,
    /// Document source to print.
    pub source: PrintSource,
}

impl PrintRequest {
    /// Creates a print request from raw PDF bytes.
    #[must_use]
    pub fn pdf_bytes(job_name: Option<String>, bytes: Vec<u8>) -> Self {
        Self {
            job_name,
            source: PrintSource::PdfBytes(bytes),
        }
    }

    /// Creates a print request from a file path.
    #[must_use]
    pub fn file_path(job_name: Option<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            job_name,
            source: PrintSource::FilePath(path.into()),
        }
    }

    /// Returns `true` when a non-blank job name is provided.
    #[must_use]
    pub fn has_job_name(&self) -> bool {
        self.job_name
            .as_deref()
            .is_some_and(|name| !name.trim().is_empty())
    }

    /// Validates that the print source is non-empty.
    pub fn validate(&self) -> Result<(), String> {
        match &self.source {
            PrintSource::PdfBytes(bytes) if bytes.is_empty() => {
                Err("print PDF payload must not be empty".to_string())
            }
            PrintSource::FilePath(path) if path.as_os_str().is_empty() => {
                Err("print file path must not be empty".to_string())
            }
            _ => Ok(()),
        }
    }
}

/// Host backend contract for presenting the OS print dialog.
pub trait PrintBackend {
    /// Presents the native print dialog for `request`.
    fn print(&self, request: &PrintRequest) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPrintBackend;

impl PrintBackend for NoopPrintBackend {
    fn print(&self, _request: &PrintRequest) -> Result<(), String> {
        Err("print_document is not connected on this platform".to_string())
    }
}

/// Validates and sends `request` to `backend`.
pub fn print_document_with(
    request: &PrintRequest,
    backend: &dyn PrintBackend,
) -> Result<(), String> {
    request.validate()?;
    backend.print(request)
}

/// Presents the OS print dialog using the default platform backend.
pub fn print_document(request: &PrintRequest) -> Result<(), String> {
    print_document_with(request, &NoopPrintBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingPrint(RefCell<Vec<String>>);

    impl PrintBackend for RecordingPrint {
        fn print(&self, request: &PrintRequest) -> Result<(), String> {
            self.0
                .borrow_mut()
                .push(request.job_name.clone().unwrap_or_default());
            Ok(())
        }
    }

    #[test]
    fn validates_and_forwards_print_request() {
        let empty_pdf = PrintRequest::pdf_bytes(Some("Empty".to_string()), Vec::new());
        assert!(print_document(&empty_pdf).is_err());

        let empty_path = PrintRequest::file_path(None, PathBuf::new());
        assert!(!empty_path.has_job_name());
        assert!(print_document(&empty_path).is_err());

        let valid = PrintRequest::pdf_bytes(Some("Invoice #42".to_string()), b"%PDF-1.7".to_vec());
        assert!(valid.has_job_name());
        assert!(print_document(&valid).is_err());

        let backend = RecordingPrint(RefCell::new(Vec::new()));
        print_document_with(&valid, &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), &["Invoice #42".to_string()]);
    }
}
