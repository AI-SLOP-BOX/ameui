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

/// A decoded barcode payload returned by the scanner backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarcodeResult {
    pub format: BarcodeFormat,
    pub value: String,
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
        assert_eq!(
            scanner.start_scan(&[BarcodeFormat::QrCode]),
            Err(BarcodeScannerError::Unsupported)
        );
        assert_eq!(scanner.stop_scan(), Err(BarcodeScannerError::Unsupported));
        assert_eq!(scanner.poll_result(), None);
    }
}
