//! Window user-attention request contract (taskbar flash / Dock bounce).
//!
//! Models cross-platform attention requests corresponding to winit's
//! `Window::request_user_attention` (`Informational`, `Critical`, or clearing
//! the request with `None`).

/// Urgency level for a user-attention request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UserAttentionLevel {
    /// Cancel any active attention request.
    #[default]
    None,
    /// Subtle notification (e.g. single Dock bounce or brief taskbar flash).
    Informational,
    /// Persistent attention request (e.g. repeated Dock bounce or flashing).
    Critical,
}

impl UserAttentionLevel {
    /// Returns `true` when this level actively requests user attention.
    #[must_use]
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Returns `true` when this level represents a persistent critical request.
    #[must_use]
    pub const fn is_critical(self) -> bool {
        matches!(self, Self::Critical)
    }
}

/// Errors that can occur when forwarding an attention request to the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserAttentionError {
    /// The platform or backend does not support attention requests.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

/// Host backend contract for requesting user attention on a window.
pub trait UserAttentionBackend {
    /// Requests or clears user attention with the given urgency `level`.
    fn request_user_attention(&self, level: UserAttentionLevel) -> Result<(), UserAttentionError>;
}

/// Default no-op backend returning `Unsupported` for active requests.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopUserAttentionBackend;

impl UserAttentionBackend for NoopUserAttentionBackend {
    fn request_user_attention(&self, level: UserAttentionLevel) -> Result<(), UserAttentionError> {
        if level.is_active() {
            Err(UserAttentionError::Unsupported)
        } else {
            Ok(())
        }
    }
}

/// Dispatches a user-attention request through `backend`.
pub fn request_user_attention(
    backend: &dyn UserAttentionBackend,
    level: UserAttentionLevel,
) -> Result<(), UserAttentionError> {
    backend.request_user_attention(level)
}

/// Native user-attention backend.
///
/// - macOS: `NSApplication.requestUserAttention` and
///   `cancelUserAttentionRequest` for clearing.
/// - Windows: `FlashWindowEx` on the foreground window.
/// - Linux/others: returns `Unsupported` (taskbar demand-attention is
///   compositor-specific and left to the host windowing adapter).
#[derive(Debug, Default)]
pub struct NativeUserAttentionBackend {
    target: super::window_opacity::NativeWindowTarget,
    #[cfg(target_os = "macos")]
    request_id: std::sync::Mutex<Option<isize>>,
}

impl NativeUserAttentionBackend {
    /// Creates a backend targeting the active main window.
    #[must_use]
    pub fn main_window() -> Self {
        Self {
            target: super::window_opacity::NativeWindowTarget::Main,
            #[cfg(target_os = "macos")]
            request_id: std::sync::Mutex::new(None),
        }
    }

    /// Creates a backend targeting an explicit platform window handle.
    ///
    /// # Safety
    /// `handle` must be a live platform window handle belonging to this
    /// process and remain valid for every call made through the returned
    /// backend. On macOS it is dereferenced as an `NSWindow*`.
    #[must_use]
    pub unsafe fn with_handle(handle: u64) -> Self {
        Self {
            target: super::window_opacity::NativeWindowTarget::Raw(handle),
            #[cfg(target_os = "macos")]
            request_id: std::sync::Mutex::new(None),
        }
    }
}

impl UserAttentionBackend for NativeUserAttentionBackend {
    fn request_user_attention(&self, level: UserAttentionLevel) -> Result<(), UserAttentionError> {
        if matches!(
            self.target,
            super::window_opacity::NativeWindowTarget::Raw(0)
        ) {
            return Err(UserAttentionError::Backend(
                "invalid null window handle".to_string(),
            ));
        }
        native_request_attention(self, level)
    }
}

#[cfg(target_os = "macos")]
fn native_request_attention(
    backend: &NativeUserAttentionBackend,
    level: UserAttentionLevel,
) -> Result<(), UserAttentionError> {
    use objc2_app_kit::{NSApplication, NSRequestUserAttentionType};
    use objc2_foundation::MainThreadMarker;

    let Some(mtm) = MainThreadMarker::new() else {
        return Err(UserAttentionError::Backend(
            "attention requests must be made from the main thread".to_string(),
        ));
    };
    let app = NSApplication::sharedApplication(mtm);
    match level {
        UserAttentionLevel::None => {
            let id = backend
                .request_id
                .lock()
                .map_err(|_| UserAttentionError::Backend("attention lock poisoned".to_string()))?
                .take();
            if let Some(id) = id {
                // SAFETY: cancel accepts any request id previously returned.
                unsafe { app.cancelUserAttentionRequest(id) };
            }
            Ok(())
        }
        UserAttentionLevel::Informational | UserAttentionLevel::Critical => {
            let request_type = if level.is_critical() {
                NSRequestUserAttentionType::NSCriticalRequest
            } else {
                NSRequestUserAttentionType::NSInformationalRequest
            };
            let id = app.requestUserAttention(request_type);
            if let Ok(mut slot) = backend.request_id.lock() {
                *slot = Some(id);
            }
            Ok(())
        }
    }
}

#[cfg(target_os = "windows")]
fn native_request_attention(
    backend: &NativeUserAttentionBackend,
    level: UserAttentionLevel,
) -> Result<(), UserAttentionError> {
    use super::window_opacity::NativeWindowTarget;
    use std::ffi::c_void;

    #[repr(C)]
    struct FlashWInfo {
        cb_size: u32,
        hwnd: *mut c_void,
        dw_flags: u32,
        u_count: u32,
        dw_timeout: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn FlashWindowEx(pfwi: *mut FlashWInfo) -> i32;
    }
    const FLASHW_STOP: u32 = 0;
    const FLASHW_ALL: u32 = 3;
    const FLASHW_TIMERNOFG: u32 = 12;

    let hwnd = match backend.target {
        NativeWindowTarget::Raw(handle) => handle as usize as *mut c_void,
        NativeWindowTarget::Main => {
            // SAFETY: GetForegroundWindow has no preconditions.
            let hwnd = unsafe { GetForegroundWindow() };
            if hwnd.is_null() {
                return Err(UserAttentionError::Backend("no active window".to_string()));
            }
            hwnd
        }
    };
    let (flags, count) = match level {
        UserAttentionLevel::None => (FLASHW_STOP, 0),
        UserAttentionLevel::Informational => (FLASHW_ALL, 1),
        UserAttentionLevel::Critical => (FLASHW_ALL | FLASHW_TIMERNOFG, u32::MAX),
    };
    let mut info = FlashWInfo {
        cb_size: u32::try_from(std::mem::size_of::<FlashWInfo>())
            .map_err(|_| UserAttentionError::Backend("FlashWInfo size overflow".to_string()))?,
        hwnd,
        dw_flags: flags,
        u_count: count,
        dw_timeout: 0,
    };
    // SAFETY: `info` is a valid, correctly sized FLASHWINFO.
    let ok = unsafe { FlashWindowEx(&mut info) };
    if ok == 0 && level.is_active() {
        return Err(UserAttentionError::Backend(
            "FlashWindowEx failed".to_string(),
        ));
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn native_request_attention(
    _backend: &NativeUserAttentionBackend,
    level: UserAttentionLevel,
) -> Result<(), UserAttentionError> {
    if level.is_active() {
        Err(UserAttentionError::Unsupported)
    } else {
        Ok(())
    }
}

/// Cancels any active user-attention request through `backend`.
pub fn cancel_user_attention(backend: &dyn UserAttentionBackend) -> Result<(), UserAttentionError> {
    backend.request_user_attention(UserAttentionLevel::None)
}

/// Deduplicating tracker that forwards attention requests only on level changes.
#[derive(Clone, Copy, Debug, Default)]
pub struct UserAttentionTracker {
    current: UserAttentionLevel,
}

impl UserAttentionTracker {
    /// Creates a new tracker initialized to `UserAttentionLevel::None`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            current: UserAttentionLevel::None,
        }
    }

    /// Returns the last applied attention level.
    #[must_use]
    pub const fn current(&self) -> UserAttentionLevel {
        self.current
    }

    /// Requests `level` only when it differs from the tracked state.
    pub fn request(
        &mut self,
        backend: &dyn UserAttentionBackend,
        level: UserAttentionLevel,
    ) -> Result<bool, UserAttentionError> {
        if self.current == level {
            return Ok(false);
        }
        backend.request_user_attention(level)?;
        self.current = level;
        Ok(true)
    }

    /// Clears any active attention request.
    pub fn clear(
        &mut self,
        backend: &dyn UserAttentionBackend,
    ) -> Result<bool, UserAttentionError> {
        self.request(backend, UserAttentionLevel::None)
    }

    /// Cancels any active attention request when a window closes, resetting
    /// the tracked level even if the backend reports an error.
    pub fn clear_on_close(
        &mut self,
        backend: &dyn UserAttentionBackend,
    ) -> Result<(), UserAttentionError> {
        let result = if self.current.is_active() {
            backend.request_user_attention(UserAttentionLevel::None)
        } else {
            Ok(())
        };
        self.current = UserAttentionLevel::None;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingBackend {
        last: Cell<UserAttentionLevel>,
        calls: Cell<usize>,
    }

    impl UserAttentionBackend for RecordingBackend {
        fn request_user_attention(
            &self,
            level: UserAttentionLevel,
        ) -> Result<(), UserAttentionError> {
            self.last.set(level);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn dispatches_and_clears_attention_requests() {
        let noop = NoopUserAttentionBackend;
        assert_eq!(
            request_user_attention(&noop, UserAttentionLevel::Informational),
            Err(UserAttentionError::Unsupported)
        );
        assert_eq!(cancel_user_attention(&noop), Ok(()));

        let rec = RecordingBackend {
            last: Cell::new(UserAttentionLevel::None),
            calls: Cell::new(0),
        };
        let mut tracker = UserAttentionTracker::new();
        assert_eq!(
            tracker.request(&rec, UserAttentionLevel::Critical),
            Ok(true)
        );
        assert_eq!(
            tracker.request(&rec, UserAttentionLevel::Critical),
            Ok(false)
        );
        assert_eq!(rec.calls.get(), 1);
        assert_eq!(tracker.current(), UserAttentionLevel::Critical);
        assert!(tracker.current().is_active());
        assert!(tracker.current().is_critical());
        assert_eq!(tracker.clear(&rec), Ok(true));
        assert_eq!(rec.last.get(), UserAttentionLevel::None);
    }

    #[test]
    fn native_attention_validates_handles_and_clears_on_close() {
        let bad = unsafe { NativeUserAttentionBackend::with_handle(0) };
        assert!(matches!(
            bad.request_user_attention(UserAttentionLevel::Informational),
            Err(UserAttentionError::Backend(_))
        ));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        assert_eq!(
            NativeUserAttentionBackend::main_window()
                .request_user_attention(UserAttentionLevel::Informational),
            Err(UserAttentionError::Unsupported)
        );

        let rec = RecordingBackend {
            last: Cell::new(UserAttentionLevel::None),
            calls: Cell::new(0),
        };
        let mut tracker = UserAttentionTracker::new();
        assert_eq!(
            tracker.request(&rec, UserAttentionLevel::Informational),
            Ok(true)
        );
        assert_eq!(tracker.clear_on_close(&rec), Ok(()));
        assert_eq!(rec.last.get(), UserAttentionLevel::None);
        assert_eq!(tracker.current(), UserAttentionLevel::None);
        assert_eq!(rec.calls.get(), 2);
        tracker.clear_on_close(&rec).unwrap();
        assert_eq!(rec.calls.get(), 2);
    }
}
