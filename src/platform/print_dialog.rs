//! OS print dialog contract (`NSPrintOperation` / CUPS / `UIPrintInteractionController` / `PrintManager`) (#886).

use std::path::{Path, PathBuf};

use crate::atomic_file::{TempFileGuard, create_private_temp_file};

/// Document payload passed to the OS print dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrintSource {
    /// Raw PDF bytes.
    PdfBytes(Vec<u8>),
    /// Path to a printable file on disk.
    FilePath(PathBuf),
}

/// Optional print-job settings forwarded to the OS print bridge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintSettings {
    /// Number of copies to print (must be at least 1).
    pub copies: u32,
    /// Print on both sides of the paper when supported.
    pub duplex: bool,
    /// Inclusive 1-based page range, when the caller wants a subset.
    pub page_range: Option<(u32, u32)>,
    /// Print in color; `false` requests monochrome/grayscale output.
    pub color: bool,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            copies: 1,
            duplex: false,
            page_range: None,
            color: true,
        }
    }
}

impl PrintSettings {
    /// Validates copies and page-range bounds.
    pub fn validate(&self) -> Result<(), String> {
        if self.copies == 0 {
            return Err("print copies must be at least 1".to_string());
        }
        if let Some((first, last)) = self.page_range
            && (first == 0 || last < first)
        {
            return Err(format!("invalid print page range {first}-{last}"));
        }
        Ok(())
    }
}

/// Request parameters for printing a document via the OS dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintRequest {
    /// Optional job title shown in the OS print queue.
    pub job_name: Option<String>,
    /// Document source to print.
    pub source: PrintSource,
    /// Copies, duplex, page-range and color settings.
    pub settings: PrintSettings,
}

impl PrintRequest {
    /// Creates a print request from raw PDF bytes.
    #[must_use]
    pub fn pdf_bytes(job_name: Option<String>, bytes: Vec<u8>) -> Self {
        Self {
            job_name,
            source: PrintSource::PdfBytes(bytes),
            settings: PrintSettings::default(),
        }
    }

    /// Creates a print request from a file path.
    #[must_use]
    pub fn file_path(job_name: Option<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            job_name,
            source: PrintSource::FilePath(path.into()),
            settings: PrintSettings::default(),
        }
    }

    /// Replaces the job settings.
    #[must_use]
    pub fn with_settings(mut self, settings: PrintSettings) -> Self {
        self.settings = settings;
        self
    }

    /// Returns `true` when a non-blank job name is provided.
    #[must_use]
    pub fn has_job_name(&self) -> bool {
        self.job_name
            .as_deref()
            .is_some_and(|name| !name.trim().is_empty())
    }

    /// Validates that the print source and settings are usable.
    pub fn validate(&self) -> Result<(), String> {
        match &self.source {
            PrintSource::PdfBytes(bytes) if bytes.is_empty() => {
                return Err("print PDF payload must not be empty".to_string());
            }
            PrintSource::FilePath(path) if path.as_os_str().is_empty() => {
                return Err("print file path must not be empty".to_string());
            }
            _ => {}
        }
        self.settings.validate()
    }
}

/// Failure states reported by a print backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrintError {
    /// The user dismissed the print dialog without printing.
    Cancelled,
    /// The print request was rejected or the print command failed.
    Failed(String),
    /// No print backend is available on this host.
    Unavailable(String),
}

impl std::fmt::Display for PrintError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("print cancelled"),
            Self::Failed(reason) => write!(f, "print failed: {reason}"),
            Self::Unavailable(reason) => write!(f, "print unavailable: {reason}"),
        }
    }
}

impl std::error::Error for PrintError {}

impl From<PrintError> for String {
    fn from(error: PrintError) -> Self {
        error.to_string()
    }
}

/// Host backend contract for presenting the OS print dialog.
pub trait PrintBackend {
    /// Presents the native print dialog for `request`.
    fn print(&self, request: &PrintRequest) -> Result<(), PrintError>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPrintBackend;

impl PrintBackend for NoopPrintBackend {
    fn print(&self, _request: &PrintRequest) -> Result<(), PrintError> {
        Err(PrintError::Unavailable(
            "print_document is not connected on this platform".to_string(),
        ))
    }
}

/// Native print backend using `lp` (CUPS) on macOS/Linux and the Windows shell
/// print verb. It submits to the default queue without a modal dialog.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativePrintBackend;

impl PrintBackend for NativePrintBackend {
    fn print(&self, request: &PrintRequest) -> Result<(), PrintError> {
        request.validate().map_err(PrintError::Failed)?;
        let temp = match &request.source {
            PrintSource::PdfBytes(bytes) => Some(stage_print_pdf(bytes)?),
            PrintSource::FilePath(path) => {
                if !path.exists() {
                    return Err(PrintError::Failed(format!(
                        "print file does not exist: {}",
                        path.display()
                    )));
                }
                None
            }
        };
        let path = match (&temp, &request.source) {
            (Some(temp), _) => temp.path(),
            (None, PrintSource::FilePath(path)) => path.as_path(),
            (None, PrintSource::PdfBytes(_)) => unreachable!("PDF bytes are always staged"),
        };
        submit_print(request, path)
    }
}

fn stage_print_pdf(bytes: &[u8]) -> Result<TempFileGuard, PrintError> {
    use std::io::Write;

    let (path, mut file) = create_private_temp_file(&std::env::temp_dir(), "ameui-print-", ".pdf")
        .map_err(|error| PrintError::Failed(format!("cannot stage print payload: {error}")))?;
    let guard = TempFileGuard::new(path);
    file.write_all(bytes)
        .map_err(|error| PrintError::Failed(format!("cannot stage print payload: {error}")))?;
    Ok(guard)
}

#[cfg(any(target_os = "macos", target_os = "linux", test))]
fn build_lp_args(request: &PrintRequest, path: &Path) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(name) = request.job_name.as_deref().filter(|n| !n.trim().is_empty()) {
        args.push("-t".to_string());
        args.push(name.to_string());
    }
    if request.settings.copies > 1 {
        args.push("-n".to_string());
        args.push(request.settings.copies.to_string());
    }
    args.push("-o".to_string());
    args.push(if request.settings.duplex {
        "sides=two-sided-long-edge".to_string()
    } else {
        "sides=one-sided".to_string()
    });
    if let Some((first, last)) = request.settings.page_range {
        args.push("-o".to_string());
        args.push(format!("page-ranges={first}-{last}"));
    }
    if !request.settings.color {
        args.push("-o".to_string());
        args.push("print-color-mode=monochrome".to_string());
    }
    args.push("--".to_string());
    args.push(path.display().to_string());
    args
}

#[cfg(any(target_os = "windows", test))]
fn powershell_print_command(path: &Path) -> String {
    let escaped = super::escape_powershell_single_quoted(&path.display().to_string());
    format!(
        "$p = Start-Process -FilePath '{escaped}' -Verb Print -PassThru -ErrorAction Stop; if ($p) {{ 'SUBMITTED' }} else {{ 'FAILED' }}"
    )
}

#[cfg(any(target_os = "windows", test))]
fn classify_windows_print_result(
    success: bool,
    stdout: &str,
    stderr: &str,
) -> Result<(), PrintError> {
    let out = stdout.trim();
    if out.eq_ignore_ascii_case("SUBMITTED") || (success && out.is_empty()) {
        return Ok(());
    }
    if out.eq_ignore_ascii_case("CANCELLED") {
        return Err(PrintError::Cancelled);
    }
    let detail = if stderr.trim().is_empty() {
        if out.is_empty() { "no output" } else { out }
    } else {
        stderr.trim()
    };
    Err(PrintError::Failed(format!(
        "Windows print verb failed: {detail}"
    )))
}

fn submit_print(request: &PrintRequest, path: &Path) -> Result<(), PrintError> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let args = build_lp_args(request, path);
        match super::cli_runner::CliCommand::new("lp")
            .args(&args)
            .timeout(std::time::Duration::from_secs(30))
            .run()
        {
            Ok(output) if output.status.success() => Ok(()),
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if stderr.to_ascii_lowercase().contains("cancel") {
                    Err(PrintError::Cancelled)
                } else {
                    Err(PrintError::Failed(format!(
                        "lp exited with {}: {}",
                        output.status,
                        stderr.trim()
                    )))
                }
            }
            Err(super::cli_runner::CliError::Missing { .. }) => Err(PrintError::Unavailable(
                "lp (CUPS) is not installed on this host".to_string(),
            )),
            Err(error) => Err(PrintError::Failed(format!("cannot launch lp: {error}"))),
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = request;
        let script = powershell_print_command(path);
        match super::cli_runner::powershell_command(&script).run() {
            Ok(output) => classify_windows_print_result(
                output.status.success(),
                &String::from_utf8_lossy(&output.stdout),
                &String::from_utf8_lossy(&output.stderr),
            ),
            Err(super::cli_runner::CliError::Missing { .. }) => Err(PrintError::Unavailable(
                "powershell is not available on this host".to_string(),
            )),
            Err(error) => Err(PrintError::Failed(format!(
                "cannot launch powershell: {error}"
            ))),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = (request, path);
        Err(PrintError::Unavailable(
            "no native print bridge is available on this platform".to_string(),
        ))
    }
}

/// Validates and sends `request` to `backend`.
pub fn print_document_with(
    request: &PrintRequest,
    backend: &dyn PrintBackend,
) -> Result<(), PrintError> {
    request.validate().map_err(PrintError::Failed)?;
    backend.print(request)
}

/// Presents the OS print dialog using the default platform backend.
pub fn print_document(request: &PrintRequest) -> Result<(), PrintError> {
    print_document_with(request, &NativePrintBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct RecordingPrint(RefCell<Vec<PrintRequest>>);

    impl PrintBackend for RecordingPrint {
        fn print(&self, request: &PrintRequest) -> Result<(), PrintError> {
            self.0.borrow_mut().push(request.clone());
            Ok(())
        }
    }

    struct FailingPrint(PrintError);

    impl PrintBackend for FailingPrint {
        fn print(&self, _request: &PrintRequest) -> Result<(), PrintError> {
            Err(self.0.clone())
        }
    }

    #[test]
    fn validates_and_forwards_print_request() {
        let empty_pdf = PrintRequest::pdf_bytes(Some("Empty".to_string()), Vec::new());
        assert!(matches!(
            print_document(&empty_pdf),
            Err(PrintError::Failed(_))
        ));

        let empty_path = PrintRequest::file_path(None, PathBuf::new());
        assert!(!empty_path.has_job_name());
        assert!(print_document(&empty_path).is_err());

        let valid = PrintRequest::pdf_bytes(Some("Invoice #42".to_string()), b"%PDF-1.7".to_vec());
        assert!(valid.has_job_name());

        let backend = RecordingPrint::default();
        print_document_with(&valid, &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), &[valid.clone()]);
    }

    #[test]
    fn validates_settings_bounds() {
        let mut request = PrintRequest::pdf_bytes(None, b"%PDF".to_vec());
        assert!(request.validate().is_ok());

        request.settings.copies = 0;
        assert!(request.validate().is_err());

        request.settings.copies = 2;
        request.settings.duplex = true;
        request.settings.color = false;
        request.settings.page_range = Some((1, 3));
        assert!(request.validate().is_ok());

        request.settings.page_range = Some((3, 1));
        assert!(request.validate().is_err());
        request.settings.page_range = Some((0, 2));
        assert!(request.validate().is_err());
    }

    #[test]
    fn reports_cancellation_failure_and_unavailable() {
        let request = PrintRequest::pdf_bytes(None, b"%PDF".to_vec());

        let cancelled =
            print_document_with(&request, &FailingPrint(PrintError::Cancelled)).unwrap_err();
        assert_eq!(cancelled, PrintError::Cancelled);
        assert_eq!(cancelled.to_string(), "print cancelled");

        let failed = print_document_with(
            &request,
            &FailingPrint(PrintError::Failed("printer offline".into())),
        )
        .unwrap_err();
        assert!(matches!(failed, PrintError::Failed(_)));

        let unavailable = print_document_with(&request, &NoopPrintBackend).unwrap_err();
        assert!(matches!(unavailable, PrintError::Unavailable(_)));
        assert!(String::from(unavailable).contains("unavailable"));
    }

    #[test]
    fn builds_platform_print_arguments() {
        let mut settings = PrintSettings::default();
        settings.copies = 3;
        settings.duplex = true;
        settings.color = false;
        settings.page_range = Some((2, 5));
        let request = PrintRequest::file_path(Some("Report".into()), "/tmp/report.pdf")
            .with_settings(settings);
        assert_eq!(
            build_lp_args(&request, Path::new("/tmp/report.pdf")),
            vec![
                "-t",
                "Report",
                "-n",
                "3",
                "-o",
                "sides=two-sided-long-edge",
                "-o",
                "page-ranges=2-5",
                "-o",
                "print-color-mode=monochrome",
                "--",
                "/tmp/report.pdf",
            ]
        );
        let default_request = PrintRequest::file_path(None, "/tmp/plain.pdf");
        assert_eq!(
            build_lp_args(&default_request, Path::new("/tmp/plain.pdf")),
            vec!["-o", "sides=one-sided", "--", "/tmp/plain.pdf"]
        );
        let dashed = build_lp_args(&default_request, Path::new("-plain.pdf"));
        assert_eq!(dashed[dashed.len() - 2], "--");
        assert_eq!(dashed.last().unwrap(), "-plain.pdf");

        let script = powershell_print_command(Path::new("/tmp/it's.pdf"));
        assert!(script.contains("-Verb Print"));
        assert!(script.contains("it''s.pdf"));
        let hostile = powershell_print_command(Path::new("/tmp/it\u{2019}s.pdf"));
        assert!(hostile.contains("it''s.pdf"));
        assert!(!hostile.contains('\u{2019}'));

        assert!(classify_windows_print_result(true, "SUBMITTED\r\n", "").is_ok());
        assert!(classify_windows_print_result(true, "", "").is_ok());
        assert_eq!(
            classify_windows_print_result(true, "FAILED\r\n", ""),
            Err(PrintError::Failed(
                "Windows print verb failed: FAILED".to_string()
            ))
        );
        assert_eq!(
            classify_windows_print_result(false, "CANCELLED", ""),
            Err(PrintError::Cancelled)
        );
        assert!(matches!(
            classify_windows_print_result(false, "", "boom"),
            Err(PrintError::Failed(message)) if message.contains("boom")
        ));
    }

    #[test]
    fn native_backend_reports_missing_files_before_spawning() {
        let missing = PrintRequest::file_path(None, "/nonexistent/ameui-print-test.pdf");
        assert!(matches!(
            print_document(&missing),
            Err(PrintError::Failed(_))
        ));
    }

    #[test]
    fn stages_private_temp_pdf_with_unpredictable_name_and_cleans_up() {
        let first = stage_print_pdf(b"%PDF-1.7 payload").unwrap();
        let second = stage_print_pdf(b"%PDF-1.7 payload").unwrap();
        let first_path = first.path().to_path_buf();
        let second_path = second.path().to_path_buf();
        assert_ne!(first_path, second_path);
        assert_eq!(std::fs::read(&first_path).unwrap(), b"%PDF-1.7 payload");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&first_path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        drop(first);
        drop(second);
        assert!(!first_path.exists());
        assert!(!second_path.exists());
    }
}
