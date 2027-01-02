//! Window opacity and transparency configuration contract.
//!
//! Supports `transparent` window descriptor options and clamped runtime
//! `set_window_opacity(alpha)` requests for overlays and floating HUD windows.

/// Window transparency descriptor options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowOpacityConfig {
    /// Whether the window surface requests a transparent background.
    pub transparent: bool,
    /// Overall window opacity clamped to `0.0..=1.0`.
    pub opacity: f32,
}

impl Default for WindowOpacityConfig {
    fn default() -> Self {
        Self {
            transparent: false,
            opacity: 1.0,
        }
    }
}

impl WindowOpacityConfig {
    /// Returns a copy with `opacity` sanitized into `0.0..=1.0`.
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            transparent: self.transparent,
            opacity: clamp_opacity(self.opacity),
        }
    }

    /// Returns `true` when either background transparency or reduced opacity is requested.
    #[must_use]
    pub fn is_translucent(&self) -> bool {
        self.transparent || clamp_opacity(self.opacity) < 1.0
    }
}

/// Clamps an opacity value into `0.0..=1.0`, mapping `NaN` to `1.0`.
#[must_use]
pub fn clamp_opacity(alpha: f32) -> f32 {
    if alpha.is_nan() {
        return 1.0;
    }
    alpha.clamp(0.0, 1.0)
}

/// Errors reported when applying window opacity on the host backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowOpacityError {
    /// Runtime opacity adjustments are unsupported on the current platform.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

impl WindowOpacityError {
    /// Returns `true` when the platform does not support runtime opacity updates.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for setting overall window opacity.
pub trait WindowOpacityBackend {
    /// Sets overall window opacity in `0.0..=1.0`.
    fn set_window_opacity(&self, alpha: f32) -> Result<(), WindowOpacityError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWindowOpacityBackend;

impl WindowOpacityBackend for NoopWindowOpacityBackend {
    fn set_window_opacity(&self, _alpha: f32) -> Result<(), WindowOpacityError> {
        Err(WindowOpacityError::Unsupported)
    }
}

/// Clamps `alpha` to `0.0..=1.0` and forwards it to `backend`.
pub fn set_window_opacity(
    backend: &dyn WindowOpacityBackend,
    alpha: f32,
) -> Result<(), WindowOpacityError> {
    backend.set_window_opacity(clamp_opacity(alpha))
}

/// Target window for native window-effect backends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NativeWindowTarget {
    /// Resolve the OS key/main window for the current process.
    #[default]
    Main,
    /// Platform window handle: `NSWindow*` on macOS, `HWND` on Windows.
    Raw(u64),
}

impl NativeWindowTarget {
    fn validate(self) -> Result<(), String> {
        if matches!(self, Self::Raw(0)) {
            return Err("invalid null window handle".to_string());
        }
        Ok(())
    }
}

/// Native window-opacity backend.
///
/// - macOS: sets `NSWindow.alphaValue`.
/// - Windows: uses `SetLayeredWindowAttributes` with `LWA_ALPHA`.
/// - Linux: returns `Unsupported` (compositor opacity requires an X11/Wayland
///   surface handle and is left to the host windowing backend).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeWindowOpacityBackend {
    target: NativeWindowTarget,
}

impl NativeWindowOpacityBackend {
    /// Creates a backend targeting the active main window.
    #[must_use]
    pub const fn main_window() -> Self {
        Self {
            target: NativeWindowTarget::Main,
        }
    }

    /// Creates a backend targeting an explicit platform window handle.
    ///
    /// # Safety
    /// `handle` must be a live platform window handle belonging to this
    /// process and remain valid for every call made through the returned
    /// backend. On macOS it is dereferenced as an `NSWindow*`.
    #[must_use]
    pub const unsafe fn with_handle(handle: u64) -> Self {
        Self {
            target: NativeWindowTarget::Raw(handle),
        }
    }
}

impl WindowOpacityBackend for NativeWindowOpacityBackend {
    fn set_window_opacity(&self, alpha: f32) -> Result<(), WindowOpacityError> {
        if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
            return Err(WindowOpacityError::Backend(
                "opacity must be a finite value in 0.0..=1.0".to_string(),
            ));
        }
        self.target
            .validate()
            .map_err(WindowOpacityError::Backend)?;
        native_set_opacity(self.target, alpha)
    }
}

#[cfg(target_os = "macos")]
fn native_set_opacity(target: NativeWindowTarget, alpha: f32) -> Result<(), WindowOpacityError> {
    use objc2_app_kit::{NSApplication, NSWindow};
    use objc2_foundation::MainThreadMarker;

    let Some(mtm) = MainThreadMarker::new() else {
        return Err(WindowOpacityError::Backend(
            "window opacity must be applied from the main thread".to_string(),
        ));
    };
    match target {
        NativeWindowTarget::Raw(handle) => {
            // SAFETY: caller supplied an NSWindow pointer for this process.
            let window: &NSWindow = unsafe { &*(handle as usize as *const NSWindow) };
            // SAFETY: AppKit window updates run on the main thread.
            unsafe { window.setAlphaValue(f64::from(alpha)) };
            Ok(())
        }
        NativeWindowTarget::Main => {
            let app = NSApplication::sharedApplication(mtm);
            let window = app
                .keyWindow()
                // SAFETY: `mtm` proves main-thread affinity required for NSApplication's window list.
                .or_else(|| unsafe { app.mainWindow() })
                .ok_or_else(|| WindowOpacityError::Backend("no active window".to_string()))?;
            // SAFETY: AppKit window updates run on the main thread.
            unsafe { window.setAlphaValue(f64::from(alpha)) };
            Ok(())
        }
    }
}

/// Returns `true` when a window's owning process id matches the current process.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn win32_window_owned_by_current_process(window_pid: u32, current_pid: u32) -> bool {
    window_pid != 0 && window_pid == current_pid
}

/// Returns the foreground window only when it belongs to the current process.
#[cfg(target_os = "windows")]
pub(crate) fn win32_owned_foreground_window() -> Result<*mut std::ffi::c_void, String> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut std::ffi::c_void;
        fn GetWindowThreadProcessId(hwnd: *mut std::ffi::c_void, process_id: *mut u32) -> u32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcessId() -> u32;
    }
    // SAFETY: GetForegroundWindow has no preconditions.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return Err("no active window".to_string());
    }
    let mut window_pid = 0u32;
    // SAFETY: `window_pid` is a valid out pointer for GetWindowThreadProcessId.
    unsafe { GetWindowThreadProcessId(hwnd, &mut window_pid) };
    // SAFETY: GetCurrentProcessId has no preconditions.
    let current_pid = unsafe { GetCurrentProcessId() };
    if !win32_window_owned_by_current_process(window_pid, current_pid) {
        return Err("foreground window is not owned by this process".to_string());
    }
    Ok(hwnd)
}

#[cfg(target_os = "windows")]
fn native_set_opacity(target: NativeWindowTarget, alpha: f32) -> Result<(), WindowOpacityError> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowLongPtrW(hwnd: *mut std::ffi::c_void, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: *mut std::ffi::c_void, index: i32, value: isize) -> isize;
        fn SetLayeredWindowAttributes(
            hwnd: *mut std::ffi::c_void,
            color_key: u32,
            b_alpha: u8,
            flags: u32,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetLastError(error: u32);
        fn GetLastError() -> u32;
    }
    use std::ffi::c_void;
    let hwnd = match target {
        NativeWindowTarget::Raw(handle) => {
            if handle == 0 {
                return Err(WindowOpacityError::Backend(
                    "invalid null window handle".to_string(),
                ));
            }
            handle as usize as *mut c_void
        }
        NativeWindowTarget::Main => {
            win32_owned_foreground_window().map_err(WindowOpacityError::Backend)?
        }
    };
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_LAYERED: isize = 0x0008_0000;
    // SAFETY: `hwnd` is a live window handle; GWL_EXSTYLE is a documented index.
    let ex_style = unsafe {
        SetLastError(0);
        GetWindowLongPtrW(hwnd, GWL_EXSTYLE)
    };
    if ex_style == 0 {
        // SAFETY: GetLastError reads the thread-local error set above.
        let err = unsafe { GetLastError() };
        if err != 0 {
            return Err(WindowOpacityError::Backend(format!(
                "GetWindowLongPtrW failed ({err})"
            )));
        }
    }
    if (ex_style & WS_EX_LAYERED) == 0 {
        // SAFETY: `hwnd` is a live window handle; SetWindowLongPtrW updates its style.
        let previous = unsafe {
            SetLastError(0);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style | WS_EX_LAYERED)
        };
        // SAFETY: GetLastError listens for failures from the call above.
        let err = unsafe { GetLastError() };
        if previous == 0 && err != 0 {
            return Err(WindowOpacityError::Backend(format!(
                "SetWindowLongPtrW failed ({err})"
            )));
        }
    }
    const LWA_ALPHA: u32 = 0x0000_0002;
    let byte = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    // SAFETY: `hwnd` is a live window handle with WS_EX_LAYERED; LWA_ALPHA is a documented flag.
    let ok = unsafe { SetLayeredWindowAttributes(hwnd, 0, byte, LWA_ALPHA) };
    if ok == 0 {
        return Err(WindowOpacityError::Backend(
            "SetLayeredWindowAttributes failed".to_string(),
        ));
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn native_set_opacity(_target: NativeWindowTarget, _alpha: f32) -> Result<(), WindowOpacityError> {
    Err(WindowOpacityError::Unsupported)
}

/// Tracks the last applied window opacity to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowOpacityTracker {
    last_opacity: Option<f32>,
}

impl WindowOpacityTracker {
    /// Returns the last successfully applied opacity, if any.
    #[must_use]
    pub const fn last_opacity(&self) -> Option<f32> {
        self.last_opacity
    }

    /// Clamps `alpha` and forwards it only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        backend: &dyn WindowOpacityBackend,
        alpha: f32,
    ) -> Result<bool, WindowOpacityError> {
        let clamped = clamp_opacity(alpha);
        if self.last_opacity == Some(clamped) {
            return Ok(false);
        }
        backend.set_window_opacity(clamped)?;
        self.last_opacity = Some(clamped);
        Ok(true)
    }

    /// Clears the cached opacity so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_opacity = None;
    }

    /// Restores full opacity when a window closes and clears cached state.
    pub fn clear_on_close(
        &mut self,
        backend: &dyn WindowOpacityBackend,
    ) -> Result<(), WindowOpacityError> {
        let result = if self.last_opacity.is_some_and(|alpha| alpha < 1.0) {
            backend.set_window_opacity(1.0)
        } else {
            Ok(())
        };
        self.last_opacity = None;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingOpacityBackend {
        last: Cell<f32>,
        calls: Cell<usize>,
    }

    impl WindowOpacityBackend for RecordingOpacityBackend {
        fn set_window_opacity(&self, alpha: f32) -> Result<(), WindowOpacityError> {
            self.last.set(alpha);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn clamps_and_dispatches_window_opacity() {
        let cfg = WindowOpacityConfig::default();
        assert!(!cfg.transparent);
        assert_eq!(cfg.opacity, 1.0);
        assert!(!cfg.is_translucent());

        let dirty = WindowOpacityConfig {
            transparent: false,
            opacity: f32::NAN,
        };
        assert_eq!(dirty.sanitized().opacity, 1.0);
        assert!(!dirty.is_translucent());

        let hud = WindowOpacityConfig {
            transparent: false,
            opacity: 0.8,
        };
        assert!(hud.is_translucent());

        assert_eq!(clamp_opacity(-0.5), 0.0);
        assert_eq!(clamp_opacity(1.8), 1.0);
        assert_eq!(clamp_opacity(f32::NAN), 1.0);

        let rec = RecordingOpacityBackend {
            last: Cell::new(1.0),
            calls: Cell::new(0),
        };
        set_window_opacity(&rec, 0.75).unwrap();
        assert_eq!(rec.last.get(), 0.75);
        set_window_opacity(&rec, 2.0).unwrap();
        assert_eq!(rec.last.get(), 1.0);

        let err = set_window_opacity(&NoopWindowOpacityBackend, 0.5).unwrap_err();
        assert!(err.is_unsupported());
    }

    #[test]
    fn tracker_deduplicates_opacity_updates() {
        let rec = RecordingOpacityBackend {
            last: Cell::new(1.0),
            calls: Cell::new(0),
        };
        let mut tracker = WindowOpacityTracker::default();
        assert_eq!(tracker.apply(&rec, 0.5), Ok(true));
        assert_eq!(tracker.apply(&rec, 0.5), Ok(false));
        assert_eq!(tracker.apply(&rec, 1.5), Ok(true));
        assert_eq!(tracker.apply(&rec, f32::NAN), Ok(false));
        assert_eq!(tracker.last_opacity(), Some(1.0));
        assert_eq!(rec.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.last_opacity(), None);
        assert_eq!(tracker.apply(&rec, 1.0), Ok(true));
        assert_eq!(rec.calls.get(), 3);
    }

    #[test]
    fn native_backend_rejects_null_raw_handle() {
        // SAFETY: handle 0 is intentionally invalid to exercise the backend's null-handle validation path.
        let backend = unsafe { NativeWindowOpacityBackend::with_handle(0) };
        match backend.set_window_opacity(0.5) {
            Err(WindowOpacityError::Backend(message)) => {
                assert!(message.contains("null window handle"));
            }
            other => panic!("expected backend error, got {other:?}"),
        }
    }

    #[test]
    fn win32_window_ownership_requires_matching_nonzero_pid() {
        assert!(win32_window_owned_by_current_process(42, 42));
        assert!(!win32_window_owned_by_current_process(42, 43));
        assert!(!win32_window_owned_by_current_process(0, 0));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_native_set_opacity_rejects_null_raw_handle() {
        assert!(matches!(
            native_set_opacity(NativeWindowTarget::Raw(0), 0.5),
            Err(WindowOpacityError::Backend(_))
        ));
    }

    #[test]
    fn native_backend_rejects_invalid_inputs_and_cleans_up_on_close() {
        static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let backend = NativeWindowOpacityBackend::main_window();
        assert!(matches!(
            backend.set_window_opacity(f32::NAN),
            Err(WindowOpacityError::Backend(_))
        ));
        assert!(matches!(
            backend.set_window_opacity(-0.1),
            Err(WindowOpacityError::Backend(_))
        ));
        assert!(matches!(
            // SAFETY: handle 0 is intentionally invalid to exercise the backend's null-handle validation path.
            unsafe { NativeWindowOpacityBackend::with_handle(0) }.set_window_opacity(0.5),
            Err(WindowOpacityError::Backend(_))
        ));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        assert!(matches!(
            backend.set_window_opacity(0.5),
            Err(WindowOpacityError::Unsupported)
        ));

        let rec = RecordingOpacityBackend {
            last: Cell::new(0.5),
            calls: Cell::new(0),
        };
        let mut tracker = WindowOpacityTracker::default();
        assert_eq!(tracker.apply(&rec, 0.5), Ok(true));
        tracker.clear_on_close(&rec).unwrap();
        assert_eq!(rec.last.get(), 1.0);
        assert_eq!(tracker.last_opacity(), None);
        // Nothing to restore from full opacity.
        assert_eq!(tracker.apply(&rec, 1.0), Ok(true));
        tracker.clear_on_close(&rec).unwrap();
        assert_eq!(rec.calls.get(), 3);
    }
}
