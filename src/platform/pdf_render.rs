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

impl PdfPageSize {
    /// Returns `true` when both dimensions are finite and strictly positive.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.width_pt.is_finite()
            && self.height_pt.is_finite()
            && self.width_pt > 0.0
            && self.height_pt > 0.0
    }

    /// Returns `width_pt / height_pt` when the page size is valid.
    #[must_use]
    pub fn aspect_ratio(self) -> Option<f32> {
        self.is_valid().then_some(self.width_pt / self.height_pt)
    }
}

/// Rasterized RGBA8 pixel buffer for a rendered PDF page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfRasterPage {
    pub width_px: u32,
    pub height_px: u32,
    pub rgba: Vec<u8>,
}

impl PdfRasterPage {
    /// Returns the expected RGBA8 byte length (`width_px * height_px * 4`), checking overflow.
    #[must_use]
    pub fn expected_byte_len(&self) -> Option<usize> {
        let pixels = (self.width_px as usize).checked_mul(self.height_px as usize)?;
        pixels.checked_mul(4)
    }

    /// Returns `true` when `rgba.len()` matches `width_px * height_px * 4`.
    #[must_use]
    pub fn is_buffer_valid(&self) -> bool {
        self.expected_byte_len() == Some(self.rgba.len())
    }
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

    fn render_page(
        &self,
        _page_index: usize,
        _scale: f32,
    ) -> Result<PdfRasterPage, PdfRenderError> {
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

    #[test]
    fn validates_page_size_and_raster_buffer() {
        let letter = PdfPageSize {
            width_pt: 612.0,
            height_pt: 792.0,
        };
        assert!(letter.is_valid());
        assert!(letter.aspect_ratio().unwrap() > 0.7);
        assert!(
            !PdfPageSize {
                width_pt: f32::NAN,
                height_pt: 792.0,
            }
            .is_valid()
        );

        let page = PdfRasterPage {
            width_px: 2,
            height_px: 3,
            rgba: vec![0; 24],
        };
        assert_eq!(page.expected_byte_len(), Some(24));
        assert!(page.is_buffer_valid());

        let short = PdfRasterPage {
            width_px: 2,
            height_px: 3,
            rgba: vec![0; 12],
        };
        assert!(!short.is_buffer_valid());
    }
}
