//! Opt-in QR / barcode scanner plugin contract (`Vision` / `ML Kit`).
//!
//! Wraps native camera preview start/stop and decoded symbol callbacks.

/// Supported 1D / 2D barcode symbologies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarcodeFormat {
    QrCode,
    Ean13,
    Ean8,
    UpcA,
    Code128,
    DataMatrix,
    Pdf417,
}

impl BarcodeFormat {
    /// Returns `true` for 2D matrix or stacked symbologies.
    #[must_use]
    pub const fn is_2d(self) -> bool {
        matches!(self, Self::QrCode | Self::DataMatrix | Self::Pdf417)
    }

    /// Returns `true` for linear 1D barcode symbologies.
    #[must_use]
    pub const fn is_1d(self) -> bool {
        !self.is_2d()
    }

    /// Canonical lowercase identifier for diagnostics and serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::QrCode => "qr_code",
            Self::Ean13 => "ean_13",
            Self::Ean8 => "ean_8",
            Self::UpcA => "upc_a",
            Self::Code128 => "code_128",
            Self::DataMatrix => "data_matrix",
            Self::Pdf417 => "pdf417",
        }
    }
}

/// A decoded barcode payload returned by the scanner backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarcodeResult {
    pub format: BarcodeFormat,
    pub value: String,
}

impl BarcodeResult {
    /// Returns `true` when the decoded payload contains no non-whitespace characters.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.value.trim().is_empty()
    }
}

/// Errors reported by a barcode scanner backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BarcodeScannerError {
    /// Camera scanning is unavailable on the current platform.
    Unsupported,
    /// Camera permission was denied by the user or OS policy.
    PermissionDenied,
    /// Host backend returned an error description.
    Backend(String),
}

impl BarcodeScannerError {
    /// Returns `true` when scanning is unsupported on the current platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when camera permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for camera-based QR / barcode scanning.
pub trait BarcodeScannerBackend: Send + Sync {
    /// Starts scanning for the requested `formats` (all supported when empty).
    fn start_scan(&self, formats: &[BarcodeFormat]) -> Result<(), BarcodeScannerError>;

    /// Stops an active camera scan session.
    fn stop_scan(&self) -> Result<(), BarcodeScannerError>;

    /// Polls the next decoded barcode result, if any.
    fn poll_result(&self) -> Option<BarcodeResult>;
}

type HostBarcodeScannerBackend = std::sync::Arc<dyn BarcodeScannerBackend>;

static HOST_BARCODE_SCANNER_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostBarcodeScannerBackend>>,
> = std::sync::OnceLock::new();

fn host_barcode_scanner_slot() -> &'static std::sync::Mutex<Option<HostBarcodeScannerBackend>> {
    HOST_BARCODE_SCANNER_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_barcode_scanner_backend() -> Option<HostBarcodeScannerBackend> {
    let slot = host_barcode_scanner_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host barcode scanner backend (for example an
/// Android ML Kit / CameraX or iOS `AVCaptureMetadataOutput` shim).
/// Registering `None` clears the host backend, causing
/// [`NativeBarcodeScannerBackend`] to return
/// [`BarcodeScannerError::Unsupported`].
pub fn register_host_barcode_scanner_backend(
    backend: Option<std::sync::Arc<dyn BarcodeScannerBackend>>,
) {
    if let Ok(mut slot) = host_barcode_scanner_slot().lock() {
        *slot = backend;
    }
}

/// Native barcode scanner backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards scan lifecycle and result polling.
/// - No adapter registered: returns explicit
///   [`BarcodeScannerError::Unsupported`] and no results.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBarcodeScannerBackend;

impl BarcodeScannerBackend for NativeBarcodeScannerBackend {
    fn start_scan(&self, formats: &[BarcodeFormat]) -> Result<(), BarcodeScannerError> {
        host_barcode_scanner_backend().map_or(Err(BarcodeScannerError::Unsupported), |backend| {
            backend.start_scan(formats)
        })
    }

    fn stop_scan(&self) -> Result<(), BarcodeScannerError> {
        host_barcode_scanner_backend().map_or(Err(BarcodeScannerError::Unsupported), |backend| {
            backend.stop_scan()
        })
    }

    fn poll_result(&self) -> Option<BarcodeResult> {
        host_barcode_scanner_backend().and_then(|backend| backend.poll_result())
    }
}

/// Default no-op scanner backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopBarcodeScannerBackend;

impl BarcodeScannerBackend for NoopBarcodeScannerBackend {
    fn start_scan(&self, _formats: &[BarcodeFormat]) -> Result<(), BarcodeScannerError> {
        Err(BarcodeScannerError::Unsupported)
    }

    fn stop_scan(&self) -> Result<(), BarcodeScannerError> {
        Err(BarcodeScannerError::Unsupported)
    }

    fn poll_result(&self) -> Option<BarcodeResult> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_scanner_returns_unsupported_and_no_results() {
        let scanner = NoopBarcodeScannerBackend;
        let err = scanner.start_scan(&[BarcodeFormat::QrCode]).unwrap_err();
        assert!(err.is_unsupported());
        assert!(!err.is_permission_denied());
        assert!(BarcodeScannerError::PermissionDenied.is_permission_denied());
        assert_eq!(scanner.stop_scan(), Err(BarcodeScannerError::Unsupported));
        assert_eq!(scanner.poll_result(), None);
    }

    #[test]
    fn classifies_formats_and_result_emptiness() {
        assert!(BarcodeFormat::QrCode.is_2d());
        assert!(!BarcodeFormat::QrCode.is_1d());
        assert!(BarcodeFormat::Ean13.is_1d());
        assert_eq!(BarcodeFormat::Code128.as_str(), "code_128");

        let empty = BarcodeResult {
            format: BarcodeFormat::QrCode,
            value: "  ".to_string(),
        };
        let filled = BarcodeResult {
            format: BarcodeFormat::Ean13,
            value: "4901234567894".to_string(),
        };
        assert!(empty.is_empty());
        assert!(!filled.is_empty());
    }
}

#[cfg(test)]
mod host_callback_tests {
    use super::*;

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct ClearingScanner;

    impl BarcodeScannerBackend for ClearingScanner {
        fn start_scan(&self, _formats: &[BarcodeFormat]) -> Result<(), BarcodeScannerError> {
            register_host_barcode_scanner_backend(None);
            Ok(())
        }

        fn stop_scan(&self) -> Result<(), BarcodeScannerError> {
            Ok(())
        }

        fn poll_result(&self) -> Option<BarcodeResult> {
            None
        }
    }

    #[test]
    fn host_adapter_can_re_register_during_scan_start_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        register_host_barcode_scanner_backend(Some(std::sync::Arc::new(ClearingScanner)));
        let native = NativeBarcodeScannerBackend;
        assert_eq!(native.start_scan(&[BarcodeFormat::QrCode]), Ok(()));
        assert_eq!(
            native.stop_scan(),
            Err(BarcodeScannerError::Unsupported)
        );
        register_host_barcode_scanner_backend(None);
    }
}
