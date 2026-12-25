//! Opt-in PDF rendering / preview hook (`PDFKit` / `WinRT PdfDocument` / `pdfium`).
//!
//! Exposes page count, page size queries, and rasterization of a page into
//! RGBA8 pixel buffers at a target scale factor.

/// Logical page dimensions in PDF points (1/72 inch).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfPageSize {
    pub width_pt: f32,
    pub height_pt: f32,
}

/// Rasterized RGBA8 pixel buffer for a rendered PDF page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfRasterPage {
    pub width_px: u32,
    pub height_px: u32,
    pub rgba: Vec<u8>,
}

/// Errors reported by a PDF rendering backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfRenderError {
    /// PDF rendering is unavailable on the current platform.
    Unsupported,
    /// The requested zero-based page index is out of bounds.
    PageOutOfRange,
    /// Host backend returned an error description.
    Backend(String),
}

/// Host backend contract for inspecting and rasterizing PDF documents.
pub trait PdfRenderBackend {
    /// Returns the total number of pages in the loaded document.
    fn page_count(&self) -> Result<usize, PdfRenderError>;

    /// Returns the logical size of the zero-based `page_index`.
    fn page_size(&self, page_index: usize) -> Result<PdfPageSize, PdfRenderError>;

    /// Renders `page_index` at `scale` into an RGBA8 buffer.
    fn render_page(&self, page_index: usize, scale: f32) -> Result<PdfRasterPage, PdfRenderError>;
}

/// Default no-op PDF backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPdfRenderBackend;

impl PdfRenderBackend for NoopPdfRenderBackend {
    fn page_count(&self) -> Result<usize, PdfRenderError> {
        Err(PdfRenderError::Unsupported)
    }

    fn page_size(&self, _page_index: usize) -> Result<PdfPageSize, PdfRenderError> {
        Err(PdfRenderError::Unsupported)
    }

    fn render_page(&self, _page_index: usize, _scale: f32) -> Result<PdfRasterPage, PdfRenderError> {
        Err(PdfRenderError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_pdf_backend_returns_unsupported() {
        let backend = NoopPdfRenderBackend;
        assert_eq!(backend.page_count(), Err(PdfRenderError::Unsupported));
        assert_eq!(backend.page_size(0), Err(PdfRenderError::Unsupported));
        assert_eq!(
            backend.render_page(0, 1.0),
            Err(PdfRenderError::Unsupported)
        );
    }
}
