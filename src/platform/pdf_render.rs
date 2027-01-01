//! Opt-in PDF rendering / preview hook (`PDFKit` / `WinRT PdfDocument` / `pdfium`).
//!
//! Exposes page count, page size queries, and rasterization of a page into
//! RGBA8 pixel buffers at a target scale factor.

use std::io::{Read, Write};

use crate::atomic_file::{TempFileGuard, create_private_temp_dir, create_private_temp_file};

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

/// Resource limits enforced by the native PDF renderer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfRenderLimits {
    /// Maximum number of pages accepted for a document.
    pub max_pages: usize,
    /// Maximum raster width in pixels.
    pub max_width_px: u32,
    /// Maximum raster height in pixels.
    pub max_height_px: u32,
    /// Maximum scale factor accepted by [`PdfRenderBackend::render_page`].
    pub max_scale: f32,
    /// Maximum RGBA buffer size in bytes.
    pub max_memory_bytes: usize,
}

impl Default for PdfRenderLimits {
    fn default() -> Self {
        Self {
            max_pages: 10_000,
            max_width_px: 16_384,
            max_height_px: 16_384,
            max_scale: 16.0,
            max_memory_bytes: 512 * 1024 * 1024,
        }
    }
}

impl PdfRenderLimits {
    /// Validates a requested raster size and returns the expected RGBA byte count.
    pub fn check_raster_size(
        &self,
        width_px: u32,
        height_px: u32,
    ) -> Result<usize, PdfRenderError> {
        if width_px == 0 || height_px == 0 {
            return Err(PdfRenderError::Backend(
                "raster dimensions must be non-zero".to_string(),
            ));
        }
        if width_px > self.max_width_px || height_px > self.max_height_px {
            return Err(PdfRenderError::Backend(format!(
                "raster dimensions {width_px}x{height_px} exceed limits {}x{}",
                self.max_width_px, self.max_height_px
            )));
        }
        let bytes = (width_px as usize)
            .checked_mul(height_px as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| PdfRenderError::Backend("raster size overflow".to_string()))?;
        if bytes > self.max_memory_bytes {
            return Err(PdfRenderError::Backend(format!(
                "raster buffer of {bytes} bytes exceeds memory limit {}",
                self.max_memory_bytes
            )));
        }
        Ok(bytes)
    }
}

/// Parses `pdfinfo` output and returns the declared page count.
pub fn parse_pdfinfo_page_count(stdout: &str) -> Option<usize> {
    stdout.lines().find_map(|line| {
        let rest = line.strip_prefix("Pages:")?;
        rest.trim().parse::<usize>().ok()
    })
}

/// Parses `pdfinfo -f N -l N` output for the page size in PDF points.
pub fn parse_pdfinfo_page_size(stdout: &str) -> Option<PdfPageSize> {
    for line in stdout.lines() {
        if !line.contains("size:") {
            continue;
        }
        let Some((_, rhs)) = line.split_once("size:") else {
            continue;
        };
        let mut parts = rhs.split_whitespace();
        let Some(width) = parts.next().and_then(|v| v.parse::<f32>().ok()) else {
            continue;
        };
        let Some(x) = parts.next() else { continue };
        if x != "x" {
            continue;
        }
        let Some(height) = parts.next().and_then(|v| v.parse::<f32>().ok()) else {
            continue;
        };
        let size = PdfPageSize {
            width_pt: width,
            height_pt: height,
        };
        if size.is_valid() {
            return Some(size);
        }
    }
    None
}

/// Computes the raster dimensions (clamped by limits) for a page at `scale`.
pub fn raster_dimensions(
    size: PdfPageSize,
    scale: f32,
    limits: &PdfRenderLimits,
) -> Result<(u32, u32), PdfRenderError> {
    if !size.is_valid() {
        return Err(PdfRenderError::Backend("invalid PDF page size".to_string()));
    }
    if !scale.is_finite() || scale <= 0.0 || scale > limits.max_scale {
        return Err(PdfRenderError::Backend(format!(
            "scale {scale} is outside 0..={}",
            limits.max_scale
        )));
    }
    let width_px = (size.width_pt * scale).ceil().max(1.0) as u32;
    let height_px = (size.height_pt * scale).ceil().max(1.0) as u32;
    limits.check_raster_size(width_px, height_px)?;
    Ok((width_px, height_px))
}

/// Builds the `pdfinfo` argument list with `--` before the positional path.
fn pdfinfo_args(path: &std::path::Path, extra: &[String]) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = extra
        .iter()
        .map(|arg| std::ffi::OsString::from(arg.as_str()))
        .collect();
    args.push(std::ffi::OsString::from("--"));
    args.push(path.as_os_str().to_os_string());
    args
}

/// Builds the `pdftoppm` argument list with `--` before the positional paths.
fn pdftoppm_args(
    path: &std::path::Path,
    prefix: &std::path::Path,
    page: usize,
    width_px: u32,
    height_px: u32,
) -> Vec<std::ffi::OsString> {
    let page = page.to_string();
    let width_px = width_px.to_string();
    let height_px = height_px.to_string();
    let options: [&str; 11] = [
        "-f",
        &page,
        "-l",
        &page,
        "-singlefile",
        "-png",
        "-scale-to-x",
        &width_px,
        "-scale-to-y",
        &height_px,
        "--",
    ];
    options
        .into_iter()
        .map(std::ffi::OsString::from)
        .chain([
            path.as_os_str().to_os_string(),
            prefix.as_os_str().to_os_string(),
        ])
        .collect()
}

/// Native PDF rendering backend backed by Poppler (`pdfinfo` / `pdftoppm`).
///
/// The tools ship with most desktop Linux distributions and with Homebrew on
/// macOS. When they are missing, every operation returns
/// [`PdfRenderError::Unsupported`].
#[derive(Debug)]
pub struct NativePdfRenderBackend {
    path: std::path::PathBuf,
    owned_temp: bool,
    limits: PdfRenderLimits,
}

impl NativePdfRenderBackend {
    /// Opens an existing PDF file with default limits.
    pub fn open_file(path: impl Into<std::path::PathBuf>) -> Result<Self, PdfRenderError> {
        Self::open_file_with_limits(path, PdfRenderLimits::default())
    }

    /// Opens an existing PDF file and validates its header.
    pub fn open_file_with_limits(
        path: impl Into<std::path::PathBuf>,
        limits: PdfRenderLimits,
    ) -> Result<Self, PdfRenderError> {
        let path = path.into();
        let file = std::fs::File::open(&path)
            .map_err(|e| PdfRenderError::Backend(format!("cannot read PDF: {e}")))?;
        let mut header = Vec::with_capacity(5);
        file.take(5)
            .read_to_end(&mut header)
            .map_err(|e| PdfRenderError::Backend(format!("cannot read PDF: {e}")))?;
        if !header.starts_with(b"%PDF-") {
            return Err(PdfRenderError::Backend(
                "corrupt PDF: missing %PDF- header".to_string(),
            ));
        }
        Ok(Self {
            path,
            owned_temp: false,
            limits,
        })
    }

    /// Writes `bytes` to a temporary PDF file and opens it.
    pub fn open_bytes(bytes: &[u8]) -> Result<Self, PdfRenderError> {
        Self::open_bytes_with_limits(bytes, PdfRenderLimits::default())
    }

    /// Writes `bytes` to a temporary PDF file and opens it with `limits`.
    pub fn open_bytes_with_limits(
        bytes: &[u8],
        limits: PdfRenderLimits,
    ) -> Result<Self, PdfRenderError> {
        if !bytes.starts_with(b"%PDF-") {
            return Err(PdfRenderError::Backend(
                "corrupt PDF: missing %PDF- header".to_string(),
            ));
        }
        let (path, mut file) =
            create_private_temp_file(&std::env::temp_dir(), "ameui-pdf-", ".pdf")
                .map_err(|e| PdfRenderError::Backend(format!("cannot stage PDF: {e}")))?;
        let mut guard = TempFileGuard::new(path.clone());
        file.write_all(bytes)
            .map_err(|e| PdfRenderError::Backend(format!("cannot stage PDF: {e}")))?;
        file.sync_all()
            .map_err(|e| PdfRenderError::Backend(format!("cannot stage PDF: {e}")))?;
        drop(file);
        guard.disarm();
        Ok(Self {
            path,
            owned_temp: true,
            limits,
        })
    }

    fn run_pdfinfo(&self, extra: &[String]) -> Result<String, PdfRenderError> {
        let output = super::cli_runner::CliCommand::new("pdfinfo")
            .args(pdfinfo_args(&self.path, extra))
            .timeout(std::time::Duration::from_secs(30))
            .run()
            .map_err(|e| pdf_spawn_error("pdfinfo", e))?;
        if !output.status.success() {
            return Err(PdfRenderError::Backend(format!(
                "pdfinfo failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn page_count_inner(&self) -> Result<usize, PdfRenderError> {
        let stdout = self.run_pdfinfo(&[])?;
        let count = parse_pdfinfo_page_count(&stdout)
            .ok_or_else(|| PdfRenderError::Backend("pdfinfo reported no page count".to_string()))?;
        if count == 0 {
            return Err(PdfRenderError::Backend("PDF contains no pages".to_string()));
        }
        if count > self.limits.max_pages {
            return Err(PdfRenderError::Backend(format!(
                "PDF page count {count} exceeds limit {}",
                self.limits.max_pages
            )));
        }
        Ok(count)
    }

    fn page_size_with_count(
        &self,
        page_index: usize,
        count: usize,
    ) -> Result<PdfPageSize, PdfRenderError> {
        if page_index >= count {
            return Err(PdfRenderError::PageOutOfRange);
        }
        let page = page_index + 1;
        let stdout = self.run_pdfinfo(&[
            "-f".to_string(),
            page.to_string(),
            "-l".to_string(),
            page.to_string(),
        ])?;
        parse_pdfinfo_page_size(&stdout)
            .ok_or_else(|| PdfRenderError::Backend("pdfinfo reported no page size".to_string()))
    }
}

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Drop for NativePdfRenderBackend {
    fn drop(&mut self) {
        if self.owned_temp {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl PdfRenderBackend for NativePdfRenderBackend {
    fn page_count(&self) -> Result<usize, PdfRenderError> {
        self.page_count_inner()
    }

    fn page_size(&self, page_index: usize) -> Result<PdfPageSize, PdfRenderError> {
        let count = self.page_count_inner()?;
        self.page_size_with_count(page_index, count)
    }

    fn render_page(&self, page_index: usize, scale: f32) -> Result<PdfRasterPage, PdfRenderError> {
        let count = self.page_count_inner()?;
        let size = self.page_size_with_count(page_index, count)?;
        let (width_px, height_px) = raster_dimensions(size, scale, &self.limits)?;
        let page = page_index + 1;
        let temp_dir = create_private_temp_dir(&std::env::temp_dir(), "ameui-pdf-page-")
            .map_err(|e| PdfRenderError::Backend(format!("cannot create PDF temp dir: {e}")))?;
        let _temp_dir_guard = TempDirGuard(temp_dir.clone());
        let prefix = temp_dir.join("page");
        let output = super::cli_runner::CliCommand::new("pdftoppm")
            .args(pdftoppm_args(
                &self.path, &prefix, page, width_px, height_px,
            ))
            .timeout(std::time::Duration::from_secs(60))
            .run()
            .map_err(|e| pdf_spawn_error("pdftoppm", e))?;
        let png_path = prefix.with_extension("png");
        if !output.status.success() {
            return Err(PdfRenderError::Backend(format!(
                "pdftoppm failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        decode_raster_png(&png_path, &self.limits)
    }
}

/// Maps a tool spawn failure: a missing binary means PDF rendering is
/// unavailable (`Unsupported`) rather than a backend failure.
fn pdf_spawn_error(tool: &str, error: super::cli_runner::CliError) -> PdfRenderError {
    match error {
        super::cli_runner::CliError::Missing { .. } => PdfRenderError::Unsupported,
        other => PdfRenderError::Backend(format!("{tool} failed to start: {other}")),
    }
}

/// Decodes a rendered page PNG only after checking its declared dimensions
/// against the configured limits, so an oversized raster is never fully allocated.
fn decode_raster_png(
    png_path: &std::path::Path,
    limits: &PdfRenderLimits,
) -> Result<PdfRasterPage, PdfRenderError> {
    let (actual_w, actual_h) = image::image_dimensions(png_path).map_err(|e| {
        PdfRenderError::Backend(format!("cannot read rendered page dimensions: {e}"))
    })?;
    limits.check_raster_size(actual_w, actual_h)?;
    let decoded = image::open(png_path)
        .map_err(|e| PdfRenderError::Backend(format!("cannot decode rendered page: {e}")))?
        .to_rgba8();
    Ok(PdfRasterPage {
        width_px: actual_w,
        height_px: actual_h,
        rgba: decoded.into_raw(),
    })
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
#[path = "pdf_render_tests.rs"]
mod tests;
