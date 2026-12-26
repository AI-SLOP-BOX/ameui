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
pub trait BarcodeScannerBackend {
    /// Starts scanning for the requested `formats` (all supported when empty).
    fn start_scan(&self, formats: &[BarcodeFormat]) -> Result<(), BarcodeScannerError>;

    /// Stops an active camera scan session.
    fn stop_scan(&self) -> Result<(), BarcodeScannerError>;

    /// Polls the next decoded barcode result, if any.
    fn poll_result(&self) -> Option<BarcodeResult>;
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
