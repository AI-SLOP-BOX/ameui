//! Click-through / `ignore_cursor_events` contract for overlay windows.
//!
//! Maps to winit's `Window::set_cursor_hittest(!ignore)` on desktop platforms
//! so pointer events can pass through floating HUDs and annotation overlays.

/// Errors returned when changing window cursor hit-testing behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CursorHittestError {
    /// Cursor hit-test toggling is unsupported on the current platform.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

impl CursorHittestError {
    /// Returns `true` when click-through toggling is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for toggling click-through window behavior.
pub trait CursorHittestBackend {
    /// Enables (`true`) or disables (`false`) ignoring pointer events on this window.
    fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), CursorHittestError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopCursorHittestBackend;

impl CursorHittestBackend for NoopCursorHittestBackend {
    fn set_ignore_cursor_events(&self, _ignore: bool) -> Result<(), CursorHittestError> {
        Err(CursorHittestError::Unsupported)
    }
}

/// Forwards a click-through toggle to `backend`.
pub fn set_ignore_cursor_events(
    backend: &dyn CursorHittestBackend,
    ignore: bool,
) -> Result<(), CursorHittestError> {
    backend.set_ignore_cursor_events(ignore)
}

/// Enables click-through mode so pointer events pass through the window.
pub fn enable_click_through(backend: &dyn CursorHittestBackend) -> Result<(), CursorHittestError> {
    set_ignore_cursor_events(backend, true)
}

/// Disables click-through mode so the window receives pointer events normally.
pub fn disable_click_through(backend: &dyn CursorHittestBackend) -> Result<(), CursorHittestError> {
    set_ignore_cursor_events(backend, false)
}

/// Native click-through backend.
///
/// - macOS: toggles `NSWindow.ignoresMouseEvents`.
/// - Windows: toggles `WS_EX_TRANSPARENT | WS_EX_LAYERED` on the window.
/// - Linux: returns `Unsupported` (input-shape regions require an XFixes/Wayland
///   surface integration owned by the host windowing adapter).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeCursorHittestBackend {
    target: super::window_opacity::NativeWindowTarget,
}

impl NativeCursorHittestBackend {
    /// Creates a backend targeting the active main window.
    #[must_use]
    pub const fn main_window() -> Self {
        Self {
            target: super::window_opacity::NativeWindowTarget::Main,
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
            target: super::window_opacity::NativeWindowTarget::Raw(handle),
        }
    }
}

impl CursorHittestBackend for NativeCursorHittestBackend {
    fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), CursorHittestError> {
        if matches!(
            self.target,
            super::window_opacity::NativeWindowTarget::Raw(0)
        ) {
            return Err(CursorHittestError::Backend(
                "invalid null window handle".to_string(),
            ));
        }
        native_set_ignore(self.target, ignore)
    }
}

#[cfg(target_os = "macos")]
fn native_set_ignore(
    target: super::window_opacity::NativeWindowTarget,
    ignore: bool,
) -> Result<(), CursorHittestError> {
    use super::window_opacity::NativeWindowTarget;
    use objc2_app_kit::{NSApplication, NSWindow};
    use objc2_foundation::MainThreadMarker;

    let Some(mtm) = MainThreadMarker::new() else {
        return Err(CursorHittestError::Backend(
            "cursor hit-testing must be changed from the main thread".to_string(),
        ));
    };
    match target {
        NativeWindowTarget::Raw(handle) => {
            // SAFETY: caller supplied an NSWindow pointer for this process.
            let window: &NSWindow = unsafe { &*(handle as usize as *const NSWindow) };
            window.setIgnoresMouseEvents(ignore);
            Ok(())
        }
        NativeWindowTarget::Main => {
            let app = NSApplication::sharedApplication(mtm);
            let window = app
                .keyWindow()
                .or_else(|| unsafe { app.mainWindow() })
                .ok_or_else(|| CursorHittestError::Backend("no active window".to_string()))?;
            window.setIgnoresMouseEvents(ignore);
            Ok(())
        }
    }
}

#[cfg(any(target_os = "windows", test))]
const WS_EX_TRANSPARENT: isize = 0x0000_0020;

#[cfg(any(target_os = "windows", test))]
const WS_EX_LAYERED: isize = 0x0008_0000;

#[cfg(any(target_os = "windows", test))]
fn win32_click_through_ex_style(current: isize, ignore: bool) -> isize {
    if ignore {
        current | WS_EX_TRANSPARENT | WS_EX_LAYERED
    } else {
        current & !WS_EX_TRANSPARENT
    }
}

#[cfg(any(target_os = "windows", test))]
fn win32_style_update_failed(previous: isize, last_error: u32) -> bool {
    previous == 0 && last_error != 0
}

#[cfg(target_os = "windows")]
fn native_set_ignore(
    target: super::window_opacity::NativeWindowTarget,
    ignore: bool,
) -> Result<(), CursorHittestError> {
    use super::window_opacity::NativeWindowTarget;
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowLongPtrW(hwnd: *mut c_void, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, value: isize) -> isize;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLastError() -> u32;
        fn SetLastError(error: u32);
    }
    const GWL_EXSTYLE: i32 = -20;
    let hwnd = match target {
        NativeWindowTarget::Raw(handle) => handle as usize as *mut c_void,
        NativeWindowTarget::Main => {
            // SAFETY: GetForegroundWindow has no preconditions.
            let hwnd = unsafe { GetForegroundWindow() };
            if hwnd.is_null() {
                return Err(CursorHittestError::Backend("no active window".to_string()));
            }
            hwnd
        }
    };
    // SAFETY: `hwnd` is a live window handle.
    let previous_style = unsafe {
        SetLastError(0);
        GetWindowLongPtrW(hwnd, GWL_EXSTYLE)
    };
    if win32_style_update_failed(previous_style, unsafe { GetLastError() }) {
        return Err(CursorHittestError::Backend(
            "GetWindowLongPtrW failed".to_string(),
        ));
    }
    let ex_style = win32_click_through_ex_style(previous_style, ignore);
    // SAFETY: same handle, writing back the modified extended style.
    let previous = unsafe {
        SetLastError(0);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style)
    };
    if win32_style_update_failed(previous, unsafe { GetLastError() }) {
        return Err(CursorHittestError::Backend(
            "SetWindowLongPtrW failed".to_string(),
        ));
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn native_set_ignore(
    _target: super::window_opacity::NativeWindowTarget,
    _ignore: bool,
) -> Result<(), CursorHittestError> {
    Err(CursorHittestError::Unsupported)
}

/// Tracks the last applied click-through state to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorHittestTracker {
    last_ignore: Option<bool>,
}

impl CursorHittestTracker {
    /// Returns the last successfully applied `ignore_cursor_events` value, if any.
    #[must_use]
    pub const fn last_ignore(&self) -> Option<bool> {
        self.last_ignore
    }

    /// Dispatches `ignore` to `backend` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        backend: &dyn CursorHittestBackend,
        ignore: bool,
    ) -> Result<bool, CursorHittestError> {
        if self.last_ignore == Some(ignore) {
            return Ok(false);
        }
        backend.set_ignore_cursor_events(ignore)?;
        self.last_ignore = Some(ignore);
        Ok(true)
    }

    /// Clears the cached state so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_ignore = None;
    }

    /// Restores normal pointer hit-testing when a click-through window closes.
    pub fn clear_on_close(
        &mut self,
        backend: &dyn CursorHittestBackend,
    ) -> Result<(), CursorHittestError> {
        let result = if self.last_ignore == Some(true) {
            backend.set_ignore_cursor_events(false)
        } else {
            Ok(())
        };
        self.last_ignore = None;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingHittestBackend {
        last: Cell<bool>,
        calls: Cell<usize>,
    }

    impl CursorHittestBackend for RecordingHittestBackend {
        fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), CursorHittestError> {
            self.last.set(ignore);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn dispatches_ignore_cursor_events() {
        let err = set_ignore_cursor_events(&NoopCursorHittestBackend, true).unwrap_err();
        assert!(err.is_unsupported());

        let rec = RecordingHittestBackend {
            last: Cell::new(false),
            calls: Cell::new(0),
        };
        enable_click_through(&rec).unwrap();
        assert!(rec.last.get());
        disable_click_through(&rec).unwrap();
        assert!(!rec.last.get());
        assert_eq!(rec.calls.get(), 2);
    }

    #[test]
    fn tracker_deduplicates_click_through_toggles() {
        let rec = RecordingHittestBackend {
            last: Cell::new(false),
            calls: Cell::new(0),
        };
        let mut tracker = CursorHittestTracker::default();
        assert_eq!(tracker.apply(&rec, true), Ok(true));
        assert_eq!(tracker.apply(&rec, true), Ok(false));
        assert_eq!(tracker.apply(&rec, false), Ok(true));
        assert_eq!(tracker.last_ignore(), Some(false));
        assert_eq!(rec.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.last_ignore(), None);
        assert_eq!(tracker.apply(&rec, false), Ok(true));
        assert_eq!(rec.calls.get(), 3);
    }

    #[test]
    fn native_hittest_backend_validates_handles_and_cleans_up_on_close() {
        let bad = unsafe { NativeCursorHittestBackend::with_handle(0) };
        assert!(matches!(
            bad.set_ignore_cursor_events(true),
            Err(CursorHittestError::Backend(_))
        ));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        assert!(matches!(
            NativeCursorHittestBackend::main_window().set_ignore_cursor_events(true),
            Err(CursorHittestError::Unsupported)
        ));

        let rec = RecordingHittestBackend {
            last: Cell::new(false),
            calls: Cell::new(0),
        };
        let mut tracker = CursorHittestTracker::default();
        assert_eq!(tracker.apply(&rec, true), Ok(true));
        tracker.clear_on_close(&rec).unwrap();
        assert!(!rec.last.get());
        assert_eq!(tracker.last_ignore(), None);
        assert_eq!(rec.calls.get(), 2);
        tracker.clear_on_close(&rec).unwrap();
        assert_eq!(rec.calls.get(), 2);
    }

    #[test]
    fn win32_click_through_style_and_error_detection() {
        let ignoring = win32_click_through_ex_style(WS_EX_LAYERED, true);
        assert_eq!(ignoring & WS_EX_TRANSPARENT, WS_EX_TRANSPARENT);
        assert_eq!(ignoring & WS_EX_LAYERED, WS_EX_LAYERED);

        let restored = win32_click_through_ex_style(ignoring, false);
        assert_eq!(restored & WS_EX_TRANSPARENT, 0);
        assert_eq!(restored & WS_EX_LAYERED, WS_EX_LAYERED);

        assert!(!win32_style_update_failed(0, 0));
        assert!(win32_style_update_failed(0, 5));
        assert!(!win32_style_update_failed(0x10, 0));
    }
}
