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

    fn minimal_pdf() -> Vec<u8> {
        let objects = [
            "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
            "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << >> >>\nendobj\n",
            "4 0 obj\n<< /Length 0 >>\nstream\n\nendstream\nendobj\n",
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for obj in objects {
            offsets.push(pdf.len());
            pdf.extend_from_slice(obj.as_bytes());
        }
        let xref_pos = pdf.len();
        pdf.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
        );
        for off in offsets {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }

    #[test]
    fn parses_pdfinfo_output_and_enforces_limits() {
        assert_eq!(parse_pdfinfo_page_count("Pages:           3\n"), Some(3));
        assert_eq!(parse_pdfinfo_page_count("Title: x"), None);
        let size = parse_pdfinfo_page_size("Page    1 size: 612 x 792 pts (letter)\n").unwrap();
        assert_eq!(
            size,
            PdfPageSize {
                width_pt: 612.0,
                height_pt: 792.0
            }
        );
        let limits = PdfRenderLimits::default();
        assert_eq!(limits.check_raster_size(10, 10).unwrap(), 400);
        assert!(limits.check_raster_size(0, 10).is_err());
        let small = PdfRenderLimits {
            max_memory_bytes: 100,
            ..limits
        };
        assert!(small.check_raster_size(10, 10).is_err());
        assert!(
            raster_dimensions(
                PdfPageSize {
                    width_pt: 200.0,
                    height_pt: 100.0
                },
                f32::NAN,
                &limits
            )
            .is_err()
        );
        assert_eq!(
            raster_dimensions(
                PdfPageSize {
                    width_pt: 200.0,
                    height_pt: 100.0
                },
                2.0,
                &limits
            )
            .unwrap(),
            (400, 200)
        );
    }

    #[test]
    fn open_file_reads_only_five_byte_header() {
        let dir =
            std::env::temp_dir().join(format!("ameui-pdf-header-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let valid = dir.join("valid.pdf");
        std::fs::write(&valid, minimal_pdf()).unwrap();
        let backend =
            NativePdfRenderBackend::open_file_with_limits(&valid, PdfRenderLimits::default())
                .unwrap();
        assert_eq!(backend.path, valid);
        assert!(!backend.owned_temp);

        for (name, bytes) in [
            ("corrupt.pdf", b"%PDX-1.4".as_slice()),
            ("short.pdf", b"PDF".as_slice()),
            ("empty.pdf", b"".as_slice()),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            assert!(
                NativePdfRenderBackend::open_file_with_limits(&path, PdfRenderLimits::default())
                    .is_err()
            );
        }

        let sparse = dir.join("sparse.pdf");
        let mut file = std::fs::File::create(&sparse).unwrap();
        file.write_all(b"%PDF-1.7\n").unwrap();
        file.set_len(16 * 1024 * 1024).unwrap();
        drop(file);
        assert!(
            NativePdfRenderBackend::open_file_with_limits(&sparse, PdfRenderLimits::default())
                .is_ok()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn open_bytes_stages_private_temp_pdf_and_cleans_up() {
        use std::os::unix::fs::PermissionsExt;

        let bytes = minimal_pdf();
        let backend = NativePdfRenderBackend::open_bytes(&bytes).unwrap();
        assert!(backend.owned_temp);
        let path = backend.path.clone();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(backend);
        assert!(!path.exists());
    }

    fn png_crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    0xEDB8_8320 ^ (crc >> 1)
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
        chunk.extend_from_slice(kind);
        chunk.extend_from_slice(data);
        let mut crc_input = kind.to_vec();
        crc_input.extend_from_slice(data);
        chunk.extend_from_slice(&png_crc32(&crc_input).to_be_bytes());
        chunk
    }

    fn oversized_png_header(width: u32, height: u32) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
        png.extend_from_slice(&png_chunk(b"IDAT", &[]));
        png.extend_from_slice(&png_chunk(b"IEND", &[]));
        png
    }

    #[test]
    fn rejects_oversized_raster_dimensions_before_decoding_pixels() {
        let dir = create_private_temp_dir(&std::env::temp_dir(), "ameui-pdf-dims-test-").unwrap();
        let png = dir.join("oversized.png");
        std::fs::write(&png, oversized_png_header(20_000, 20_000)).unwrap();
        let limits = PdfRenderLimits::default();
        let err = decode_raster_png(&png, &limits).unwrap_err();
        let PdfRenderError::Backend(message) = err else {
            panic!("expected backend limit error");
        };
        assert!(
            message.contains("exceed limits"),
            "unexpected error: {message}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn temp_dir_guard_removes_rendered_artifacts() {
        use std::os::unix::fs::PermissionsExt;

        let dir = create_private_temp_dir(&std::env::temp_dir(), "ameui-pdf-guard-test-").unwrap();
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        std::fs::write(dir.join("page.png"), b"png").unwrap();
        {
            let _guard = TempDirGuard(dir.clone());
        }
        assert!(!dir.exists());
    }

    #[test]
    fn cli_args_place_option_terminator_before_positional_paths() {
        let pdf = std::path::Path::new("-secret.pdf");
        let args = pdfinfo_args(
            pdf,
            &[
                "-f".to_string(),
                "1".to_string(),
                "-l".to_string(),
                "1".to_string(),
            ],
        );
        let terminator = args.iter().position(|arg| arg == "--").unwrap();
        assert_eq!(terminator, 4);
        assert_eq!(args[terminator + 1], std::ffi::OsStr::new("-secret.pdf"));

        let args = pdftoppm_args(pdf, std::path::Path::new("-secret-prefix"), 1, 100, 200);
        let terminator = args.iter().position(|arg| arg == "--").unwrap();
        assert_eq!(args[terminator + 1], std::ffi::OsStr::new("-secret.pdf"));
        assert_eq!(args[terminator + 2], std::ffi::OsStr::new("-secret-prefix"));
    }

    #[test]
    fn rejects_corrupt_pdf_and_renders_single_page_when_poppler_exists() {
        assert!(NativePdfRenderBackend::open_bytes(b"not a pdf").is_err());
        let truncated = NativePdfRenderBackend::open_bytes(b"%PDF-1.4 truncated");
        assert!(truncated.and_then(|backend| backend.page_count()).is_err());

        let Ok(backend) = NativePdfRenderBackend::open_bytes(&minimal_pdf()) else {
            return;
        };
        let Ok(count) = backend.page_count() else {
            // Poppler is not installed; the limit/validation tests still ran.
            return;
        };
        assert_eq!(count, 1);
        let size = backend.page_size(0).unwrap();
        assert!((size.width_pt - 200.0).abs() < 0.01);
        assert!((size.height_pt - 100.0).abs() < 0.01);
        assert_eq!(backend.page_size(1), Err(PdfRenderError::PageOutOfRange));
        let raster = backend.render_page(0, 1.0).unwrap();
        assert_eq!((raster.width_px, raster.height_px), (200, 100));
        assert!(raster.is_buffer_valid());
        assert_eq!(raster.rgba.len(), 200 * 100 * 4);
        assert!(
            raster
                .rgba
                .chunks_exact(4)
                .any(|px| px[0] > 200 && px[1] > 200)
        );
        assert!(backend.render_page(0, 0.0).is_err());
        assert!(backend.render_page(1, 1.0).is_err());

        let limited = NativePdfRenderBackend::open_bytes_with_limits(
            &minimal_pdf(),
            PdfRenderLimits {
                max_memory_bytes: 16,
                ..PdfRenderLimits::default()
            },
        )
        .unwrap();
        assert!(limited.render_page(0, 1.0).is_err());

        let page_limited = NativePdfRenderBackend::open_bytes_with_limits(
            &minimal_pdf(),
            PdfRenderLimits {
                max_pages: 0,
                ..PdfRenderLimits::default()
            },
        )
        .unwrap();
        assert!(page_limited.page_count().is_err());
    }

    #[test]
    fn missing_tool_maps_to_unsupported() {
        let missing = super::super::cli_runner::CliError::Missing {
            program: "pdfinfo".into(),
        };
        assert_eq!(
            pdf_spawn_error("pdfinfo", missing),
            PdfRenderError::Unsupported
        );
        let launch = super::super::cli_runner::CliError::Launch {
            program: "pdftoppm".into(),
            message: "boom".into(),
        };
        assert!(matches!(
            pdf_spawn_error("pdftoppm", launch),
            PdfRenderError::Backend(_)
        ));
    }
}
