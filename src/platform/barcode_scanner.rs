//! Opt-in QR / barcode scanner plugin contract (`Vision` / `ML Kit`).
//!
//! Wraps native camera preview start/stop and decoded symbol callbacks.
//!
//! - iOS: `AVCaptureSession` + `AVCaptureMetadataOutput` (Swift helper in
//!   `swift/Mobile/AmeBarcodeScanner.swift`).
//! - Android: CameraX `ImageAnalysis` + ML Kit `BarcodeScanning` (Kotlin
//!   helper in `kotlin/android/AmeBarcodeScanner.kt`).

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
        if let Some(backend) = host_barcode_scanner_backend() {
            return backend.start_scan(formats);
        }
        platform_start_scan(formats)
    }

    fn stop_scan(&self) -> Result<(), BarcodeScannerError> {
        if let Some(backend) = host_barcode_scanner_backend() {
            return backend.stop_scan();
        }
        platform_stop_scan()
    }

    fn poll_result(&self) -> Option<BarcodeResult> {
        if let Some(backend) = host_barcode_scanner_backend() {
            return backend.poll_result();
        }
        native_result_queue().lock().ok()?.pop_front()
    }
}

/// Canonical Apple `AVMetadataObjectType*` identifier for `format`.
#[must_use]
pub const fn format_apple_metadata_identifier(format: BarcodeFormat) -> &'static str {
    match format {
        BarcodeFormat::QrCode => "org.iso.QRCode",
        BarcodeFormat::Ean13 => "org.gs1.EAN-13",
        BarcodeFormat::Ean8 => "org.gs1.EAN-8",
        BarcodeFormat::UpcA => "org.gs1.UPC-A",
        BarcodeFormat::Code128 => "org.iso.Code128",
        BarcodeFormat::DataMatrix => "org.iso.DataMatrix",
        BarcodeFormat::Pdf417 => "org.pdf417.PDF417",
    }
}

/// Canonical ML Kit `Barcode.FORMAT_*` name for `format`.
#[must_use]
pub const fn format_mlkit_name(format: BarcodeFormat) -> &'static str {
    match format {
        BarcodeFormat::QrCode => "FORMAT_QR_CODE",
        BarcodeFormat::Ean13 => "FORMAT_EAN_13",
        BarcodeFormat::Ean8 => "FORMAT_EAN_8",
        BarcodeFormat::UpcA => "FORMAT_UPC_A",
        BarcodeFormat::Code128 => "FORMAT_CODE_128",
        BarcodeFormat::DataMatrix => "FORMAT_DATA_MATRIX",
        BarcodeFormat::Pdf417 => "FORMAT_PDF417",
    }
}

/// Resolves a format from its canonical `as_str()` identifier, ML Kit name,
/// or Apple metadata identifier.
#[must_use]
pub fn format_from_identifier(identifier: &str) -> Option<BarcodeFormat> {
    match identifier {
        "qr_code" | "FORMAT_QR_CODE" | "org.iso.QRCode" => Some(BarcodeFormat::QrCode),
        "ean_13" | "FORMAT_EAN_13" | "org.gs1.EAN-13" => Some(BarcodeFormat::Ean13),
        "ean_8" | "FORMAT_EAN_8" | "org.gs1.EAN-8" => Some(BarcodeFormat::Ean8),
        "upc_a" | "FORMAT_UPC_A" | "org.gs1.UPC-A" => Some(BarcodeFormat::UpcA),
        "code_128" | "FORMAT_CODE_128" | "org.iso.Code128" => Some(BarcodeFormat::Code128),
        "data_matrix" | "FORMAT_DATA_MATRIX" | "org.iso.DataMatrix" => {
            Some(BarcodeFormat::DataMatrix)
        }
        "pdf417" | "FORMAT_PDF417" | "org.pdf417.PDF417" => Some(BarcodeFormat::Pdf417),
        _ => None,
    }
}

static NATIVE_BARCODE_RESULTS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::VecDeque<BarcodeResult>>,
> = std::sync::OnceLock::new();
static NATIVE_BARCODE_SCANNING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn native_result_queue() -> &'static std::sync::Mutex<std::collections::VecDeque<BarcodeResult>> {
    NATIVE_BARCODE_RESULTS.get_or_init(|| std::sync::Mutex::new(std::collections::VecDeque::new()))
}

/// Queues a decoded [`BarcodeResult`] delivered by a native camera callback.
pub fn push_barcode_result(result: BarcodeResult) {
    if let Ok(mut queue) = native_result_queue().lock() {
        if queue.len() >= 32 {
            queue.pop_front();
        }
        queue.push_back(result);
    }
}

/// Returns `true` while a native camera scan session is active.
#[must_use]
pub fn barcode_scan_active() -> bool {
    NATIVE_BARCODE_SCANNING.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn ame_ios_barcode_start(formats: *const u32, count: usize) -> i32;
    fn ame_ios_barcode_stop();
}

fn platform_start_scan(formats: &[BarcodeFormat]) -> Result<(), BarcodeScannerError> {
    let selected: Vec<BarcodeFormat> = if formats.is_empty() {
        vec![
            BarcodeFormat::QrCode,
            BarcodeFormat::Ean13,
            BarcodeFormat::Ean8,
            BarcodeFormat::UpcA,
            BarcodeFormat::Code128,
            BarcodeFormat::DataMatrix,
            BarcodeFormat::Pdf417,
        ]
    } else {
        formats.to_vec()
    };
    #[cfg(target_os = "ios")]
    {
        let codes: Vec<u32> = selected.iter().map(|format| *format as u32 + 1).collect();
        // SAFETY: implemented by the Swift AVCaptureMetadataOutput helper.
        let status = unsafe { ame_ios_barcode_start(codes.as_ptr(), codes.len()) };
        return match status {
            1 => {
                NATIVE_BARCODE_SCANNING.store(true, std::sync::atomic::Ordering::Release);
                native_result_queue().lock().ok().map(|mut q| q.clear());
                Ok(())
            }
            -1 => Err(BarcodeScannerError::PermissionDenied),
            0 => Err(BarcodeScannerError::Unsupported),
            _ => Err(BarcodeScannerError::Backend(
                "barcode scanner failed to start".to_string(),
            )),
        };
    }
    #[cfg(target_os = "android")]
    {
        return android_start_scan(&selected);
    }
    #[allow(unreachable_code)]
    {
        let _ = selected;
        Err(BarcodeScannerError::Unsupported)
    }
}

fn platform_stop_scan() -> Result<(), BarcodeScannerError> {
    #[cfg(target_os = "ios")]
    {
        // SAFETY: implemented by the Swift AVCaptureMetadataOutput helper.
        unsafe { ame_ios_barcode_stop() };
        NATIVE_BARCODE_SCANNING.store(false, std::sync::atomic::Ordering::Release);
        return Ok(());
    }
    #[cfg(target_os = "android")]
    {
        return android_stop_scan();
    }
    #[allow(unreachable_code)]
    Err(BarcodeScannerError::Unsupported)
}

#[cfg(target_os = "android")]
fn android_barcode_bridge(method: &str) -> bool {
    use jni::{Env, JavaVM, jni_sig, jni_str};
    let Some(app) = crate::platform::android::android_app() else {
        return false;
    };
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    if vm_ptr.is_null() {
        return false;
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    let method = jni::strings::JNIString::from(method);
    vm.attach_current_thread(|env: &mut Env<'_>| -> Result<bool, jni::errors::Error> {
        let class = env.find_class(jni_str!("ui/ame/AmeBarcodeScanner"))?;
        let ok = env
            .call_static_method(class, &method, jni_sig!("()V"), &[])
            .is_ok();
        Ok(ok)
    })
    .unwrap_or(false)
}

#[cfg(target_os = "android")]
fn android_start_scan(formats: &[BarcodeFormat]) -> Result<(), BarcodeScannerError> {
    use jni::objects::JValue;
    use jni::{Env, JavaVM, jni_sig, jni_str};

    let app =
        crate::platform::android::android_app().ok_or(BarcodeScannerError::PermissionDenied)?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return Err(BarcodeScannerError::Unsupported);
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    let names: Vec<&str> = formats.iter().map(|f| format_mlkit_name(*f)).collect();
    let status = vm
        .attach_current_thread(|env: &mut Env<'_>| -> Result<i32, jni::errors::Error> {
            let class = env.find_class(jni_str!("ui/ame/AmeBarcodeScanner"))?;
            let activity = std::mem::ManuallyDrop::new(unsafe {
                jni::objects::JObject::from_raw(env, act_ptr)
            });
            let string_class = env.find_class(jni_str!("java/lang/String"))?;
            let array = env.new_object_array(
                names.len() as i32,
                &string_class,
                jni::objects::JObject::null(),
            )?;
            for (index, name) in names.iter().enumerate() {
                let string = env.new_string(name)?;
                array.set_element(env, index, &string)?;
            }
            let value = env
                .call_static_method(
                    &class,
                    jni_str!("start"),
                    jni_sig!("(Landroid/app/Activity;[Ljava/lang/String;)I"),
                    &[JValue::Object(&*activity), JValue::Object(&array)],
                )?
                .i()?;
            Ok(value)
        })
        .unwrap_or(0);
    match status {
        1 => {
            NATIVE_BARCODE_SCANNING.store(true, std::sync::atomic::Ordering::Release);
            if let Ok(mut q) = native_result_queue().lock() {
                q.clear();
            }
            Ok(())
        }
        -1 => Err(BarcodeScannerError::PermissionDenied),
        0 => Err(BarcodeScannerError::Unsupported),
        _ => Err(BarcodeScannerError::Backend(
            "barcode scanner failed to start".to_string(),
        )),
    }
}

#[cfg(target_os = "android")]
fn android_stop_scan() -> Result<(), BarcodeScannerError> {
    let ok = android_barcode_bridge("stop");
    NATIVE_BARCODE_SCANNING.store(false, std::sync::atomic::Ordering::Release);
    if ok {
        Ok(())
    } else {
        Err(BarcodeScannerError::Unsupported)
    }
}

/// C-ABI bridge used by native camera adapters to deliver a decoded barcode.
#[unsafe(no_mangle)]
pub extern "C" fn ame_barcode_push_result(format: i32, value: *const std::os::raw::c_char) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if value.is_null() {
            return;
        }
        let Ok(value) = unsafe { std::ffi::CStr::from_ptr(value) }.to_str() else {
            return;
        };
        let format = match format {
            1 => BarcodeFormat::QrCode,
            2 => BarcodeFormat::Ean13,
            3 => BarcodeFormat::Ean8,
            4 => BarcodeFormat::UpcA,
            5 => BarcodeFormat::Code128,
            6 => BarcodeFormat::DataMatrix,
            7 => BarcodeFormat::Pdf417,
            _ => return,
        };
        push_barcode_result(BarcodeResult {
            format,
            value: value.to_string(),
        });
    }));
}

/// C-ABI bridge used by native camera adapters to signal scan state changes.
#[unsafe(no_mangle)]
pub extern "C" fn ame_barcode_set_scanning(active: bool) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        NATIVE_BARCODE_SCANNING.store(active, std::sync::atomic::Ordering::Release);
    }));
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
        assert_eq!(native.stop_scan(), Err(BarcodeScannerError::Unsupported));
        register_host_barcode_scanner_backend(None);
    }
}

#[cfg(test)]
mod native_scanner_tests {
    use super::*;

    #[test]
    fn formats_map_to_native_identifiers_and_back() {
        for format in [
            BarcodeFormat::QrCode,
            BarcodeFormat::Ean13,
            BarcodeFormat::Ean8,
            BarcodeFormat::UpcA,
            BarcodeFormat::Code128,
            BarcodeFormat::DataMatrix,
            BarcodeFormat::Pdf417,
        ] {
            assert_eq!(format_from_identifier(format.as_str()), Some(format));
            assert_eq!(
                format_from_identifier(format_apple_metadata_identifier(format)),
                Some(format)
            );
            assert_eq!(
                format_from_identifier(format_mlkit_name(format)),
                Some(format)
            );
        }
        assert_eq!(format_from_identifier("unknown"), None);
    }

    #[test]
    fn native_queue_delivers_pushed_results() {
        push_barcode_result(BarcodeResult {
            format: BarcodeFormat::QrCode,
            value: "hello".into(),
        });
        let native = NativeBarcodeScannerBackend;
        let result = native.poll_result();
        assert_eq!(
            result,
            Some(BarcodeResult {
                format: BarcodeFormat::QrCode,
                value: "hello".into()
            })
        );
    }
}
