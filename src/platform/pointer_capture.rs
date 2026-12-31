//! OS-level pointer capture for outbound drags (#2279).
//!
//! A drag that starts inside an Ame window must keep receiving pointer updates
//! after the cursor leaves that window. [`PointerCaptureBackend`] is the
//! platform seam:
//!
//! * **macOS:** a global `NSEvent` monitor for mouse-drag/up events delivers
//!   out-of-window samples through AppKit (requires Accessibility/Input
//!   Monitoring permission for other applications; otherwise `start` fails
//!   honestly with [`PointerCaptureError::Denied`]).
//! * **Windows:** `SetCapture` on the window's `HWND` with `GetCursorPos` /
//!   `GetAsyncKeyState` polling, released with `ReleaseCapture`.
//! * **Other platforms (Linux/X11/Wayland, mobile, wasm):** the native backend
//!   reports [`PointerCaptureError::Unsupported`]; callers keep their in-window
//!   drag transaction alive as a documented fallback.
//!
//! [`PointerCaptureController`] owns the start/poll/release lifecycle and
//! guarantees a failed start or focus loss leaves no capture behind.

use std::fmt;

/// Why a pointer capture could not be started or why a sample ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PointerCaptureError {
    /// No OS-level capture backend exists on this platform.
    Unsupported,
    /// The OS refused the capture (for example missing macOS permission).
    Denied(String),
    /// Capture was requested but the OS did not hand over the pointer.
    Failed(String),
}

impl fmt::Display for PointerCaptureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => {
                formatter.write_str("pointer capture is not supported on this platform")
            }
            Self::Denied(reason) => write!(formatter, "pointer capture denied: {reason}"),
            Self::Failed(reason) => write!(formatter, "pointer capture failed: {reason}"),
        }
    }
}

impl std::error::Error for PointerCaptureError {}

/// Phase of one captured pointer sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerCapturePhase {
    Moved,
    Released,
    Cancelled,
}

/// One OS pointer update delivered while capture is active. Coordinates are
/// desktop/screen logical pixels reported by the native monitor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSample {
    pub x: f64,
    pub y: f64,
    pub phase: PointerCapturePhase,
}

/// Native window handle passed to the backend. `raw` carries the platform
/// handle (`HWND` on Windows) when the backend needs one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureWindowHandle {
    pub raw: usize,
}

/// Maximum samples buffered between [`PointerCaptureBackend::poll`] calls.
/// When the queue is full the oldest sample is dropped so a stalled consumer
/// cannot grow memory without bound.
#[cfg(any(target_os = "macos", test))]
const MAX_PENDING_POINTER_SAMPLES: usize = 256;

#[cfg(any(target_os = "macos", test))]
fn push_bounded_sample(
    queue: &mut std::collections::VecDeque<PointerSample>,
    sample: PointerSample,
) {
    while queue.len() >= MAX_PENDING_POINTER_SAMPLES {
        queue.pop_front();
    }
    queue.push_back(sample);
}

/// Platform pointer-capture implementation.
pub trait PointerCaptureBackend {
    fn start(&mut self, window: CaptureWindowHandle) -> Result<(), PointerCaptureError>;
    fn poll(&mut self) -> Vec<PointerSample> {
        Vec::new()
    }
    fn release(&mut self);
    fn is_active(&self) -> bool;
}

/// Honest no-op fallback: capture is explicitly unsupported.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPointerCaptureBackend;

impl PointerCaptureBackend for NoopPointerCaptureBackend {
    fn start(&mut self, _window: CaptureWindowHandle) -> Result<(), PointerCaptureError> {
        Err(PointerCaptureError::Unsupported)
    }

    fn release(&mut self) {}

    fn is_active(&self) -> bool {
        false
    }
}

/// Owns the capture lifecycle for an outbound drag.
#[derive(Clone, Debug)]
pub struct PointerCaptureController<B: PointerCaptureBackend = NativePointerCaptureBackend> {
    backend: B,
    active: bool,
    last_error: Option<PointerCaptureError>,
}

impl<B: PointerCaptureBackend> PointerCaptureController<B> {
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            active: false,
            last_error: None,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The most recent start failure, cleared by a successful start.
    pub fn last_error(&self) -> Option<&PointerCaptureError> {
        self.last_error.as_ref()
    }

    /// Requests OS capture. A failed start is rolled back (release is invoked)
    /// so no half-installed monitor survives, and the error is retained.
    pub fn start(&mut self, window: CaptureWindowHandle) -> Result<(), PointerCaptureError> {
        if self.active && self.backend.is_active() {
            return Ok(());
        }
        match self.backend.start(window) {
            Ok(()) => {
                self.active = true;
                self.last_error = None;
                Ok(())
            }
            Err(error) => {
                self.backend.release();
                self.active = false;
                self.last_error = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Drains captured updates. A release/cancel sample ends the capture so
    /// the caller receives it and the OS grab is torn down.
    pub fn poll(&mut self) -> Vec<PointerSample> {
        if !self.active {
            return Vec::new();
        }
        let samples = self.backend.poll();
        if samples.iter().any(|sample| {
            matches!(
                sample.phase,
                PointerCapturePhase::Released | PointerCapturePhase::Cancelled
            )
        }) {
            self.release();
        }
        samples
    }

    /// Releases the OS capture. Idempotent; returns whether it was active.
    pub fn release(&mut self) -> bool {
        let was_active = self.active;
        self.active = false;
        self.backend.release();
        was_active
    }

    /// Focus loss tears the capture down and reports whether the drag
    /// transaction must be cancelled.
    pub fn on_focus_lost(&mut self) -> bool {
        let was_active = self.active;
        if was_active {
            self.release();
        }
        was_active
    }

    /// Cancels an active capture (Escape, window closed).
    pub fn cancel(&mut self) -> bool {
        self.release()
    }
}

impl Default for PointerCaptureController<NativePointerCaptureBackend> {
    fn default() -> Self {
        Self::new(NativePointerCaptureBackend::default())
    }
}

impl<B: PointerCaptureBackend> Drop for PointerCaptureController<B> {
    fn drop(&mut self) {
        if self.active {
            self.release();
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{
        CaptureWindowHandle, PointerCaptureBackend, PointerCaptureError, PointerCapturePhase,
        PointerSample, push_bounded_sample,
    };
    use block2::StackBlock;
    use objc2::{rc::Retained, runtime::AnyObject};
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
    use objc2_foundation::MainThreadMarker;
    use std::collections::VecDeque;
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// Global AppKit monitor delivering pointer updates outside the window.
    pub struct NativePointerCaptureBackend {
        token: Option<Retained<AnyObject>>,
        queue: Arc<Mutex<VecDeque<PointerSample>>>,
        active: Arc<AtomicBool>,
    }

    impl Default for NativePointerCaptureBackend {
        fn default() -> Self {
            Self {
                token: None,
                queue: Arc::new(Mutex::new(VecDeque::new())),
                active: Arc::new(AtomicBool::new(false)),
            }
        }
    }

    impl PointerCaptureBackend for NativePointerCaptureBackend {
        fn start(&mut self, _window: CaptureWindowHandle) -> Result<(), PointerCaptureError> {
            if MainThreadMarker::new().is_none() {
                return Err(PointerCaptureError::Failed(
                    "pointer capture must be started on the main thread".to_owned(),
                ));
            }
            if self.is_active() {
                return Ok(());
            }
            if let Some(token) = self.token.take() {
                // SAFETY: this token came from AppKit and is removed on the
                // main thread before installing a fresh monitor.
                unsafe { NSEvent::removeMonitor(&token) };
            }
            let queue = Arc::clone(&self.queue);
            let active = Arc::clone(&self.active);
            let handled_active = Arc::clone(&self.active);
            active.store(true, Ordering::SeqCst);
            queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
            let handler = StackBlock::new(move |event: NonNull<NSEvent>| {
                // SAFETY: AppKit supplies a live event for the callback.
                let event = unsafe { event.as_ref() };
                // SAFETY: type and location are valid on every NSEvent.
                let event_type = unsafe { event.r#type() };
                let phase = match event_type {
                    NSEventType::LeftMouseDragged
                    | NSEventType::RightMouseDragged
                    | NSEventType::OtherMouseDragged => PointerCapturePhase::Moved,
                    NSEventType::LeftMouseUp
                    | NSEventType::RightMouseUp
                    | NSEventType::OtherMouseUp => PointerCapturePhase::Released,
                    _ => return,
                };
                if !handled_active.load(Ordering::SeqCst) {
                    return;
                }
                // SAFETY: locationInWindow is a screen point for global events.
                let location = unsafe { event.locationInWindow() };
                push_bounded_sample(
                    &mut queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner),
                    PointerSample {
                        x: location.x,
                        y: location.y,
                        phase,
                    },
                );
            })
            .copy();
            let mask = NSEventMask::LeftMouseDragged
                | NSEventMask::RightMouseDragged
                | NSEventMask::OtherMouseDragged
                | NSEventMask::LeftMouseUp
                | NSEventMask::RightMouseUp
                | NSEventMask::OtherMouseUp;
            // SAFETY: called on the main thread; AppKit retains the copied block.
            match unsafe { NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &handler) }
            {
                Some(token) => {
                    self.token = Some(token);
                    Ok(())
                }
                None => {
                    active.store(false, Ordering::SeqCst);
                    Err(PointerCaptureError::Denied(
                        "AppKit refused to install a global pointer monitor".to_owned(),
                    ))
                }
            }
        }

        fn poll(&mut self) -> Vec<PointerSample> {
            self.queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .drain(..)
                .collect()
        }

        fn release(&mut self) {
            self.active.store(false, Ordering::SeqCst);
            if MainThreadMarker::new().is_some() {
                if let Some(token) = self.token.take() {
                    // SAFETY: this token is the exact object AppKit returned
                    // and we are on the main thread.
                    unsafe { NSEvent::removeMonitor(&token) };
                }
            }
            self.queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
        }

        fn is_active(&self) -> bool {
            self.active.load(Ordering::SeqCst)
        }
    }

    impl Drop for NativePointerCaptureBackend {
        fn drop(&mut self) {
            self.active.store(false, Ordering::SeqCst);
            if MainThreadMarker::new().is_some() {
                if let Some(token) = self.token.take() {
                    // SAFETY: this token is the exact object AppKit returned
                    // and we are on the main thread.
                    unsafe { NSEvent::removeMonitor(&token) };
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use macos::NativePointerCaptureBackend;

#[cfg(windows)]
mod windows_impl {
    use super::{
        CaptureWindowHandle, PointerCaptureBackend, PointerCaptureError, PointerCapturePhase,
        PointerSample,
    };
    use windows_sys::Win32::Foundation::{HWND, POINT};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCapture, GetCursorPos, ReleaseCapture, SetCapture,
    };

    #[derive(Default)]
    pub struct NativePointerCaptureBackend {
        active: bool,
    }

    impl PointerCaptureBackend for NativePointerCaptureBackend {
        fn start(&mut self, window: CaptureWindowHandle) -> Result<(), PointerCaptureError> {
            let hwnd = window.raw as HWND;
            if hwnd.is_null() {
                return Err(PointerCaptureError::Failed(
                    "window has no Win32 handle".to_owned(),
                ));
            }
            // SAFETY: hwnd belongs to the calling thread's live window.
            unsafe { SetCapture(hwnd) };
            if unsafe { GetCapture() } != hwnd {
                unsafe { ReleaseCapture() };
                return Err(PointerCaptureError::Failed(
                    "SetCapture did not capture the pointer".to_owned(),
                ));
            }
            self.active = true;
            Ok(())
        }

        fn poll(&mut self) -> Vec<PointerSample> {
            if !self.active {
                return Vec::new();
            }
            let mut point = POINT { x: 0, y: 0 };
            // SAFETY: point is a valid out-parameter.
            if unsafe { GetCursorPos(&mut point) } == 0 {
                return Vec::new();
            }
            let down = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|key| {
                // SAFETY: GetAsyncKeyState reads global key state.
                (unsafe { GetAsyncKeyState(*key as i32) } & 0x8000u16 as i16) != 0
            });
            vec![PointerSample {
                x: f64::from(point.x),
                y: f64::from(point.y),
                phase: if down {
                    PointerCapturePhase::Moved
                } else {
                    PointerCapturePhase::Released
                },
            }]
        }

        fn release(&mut self) {
            if self.active {
                // SAFETY: balances SetCapture on this thread.
                unsafe { ReleaseCapture() };
                self.active = false;
            }
        }

        fn is_active(&self) -> bool {
            self.active
        }
    }
}

#[cfg(windows)]
pub use windows_impl::NativePointerCaptureBackend;

#[cfg(not(any(target_os = "macos", windows)))]
mod fallback {
    use super::{CaptureWindowHandle, PointerCaptureBackend, PointerCaptureError, PointerSample};

    /// Fallback for platforms without an OS-level capture implementation.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct NativePointerCaptureBackend;

    impl PointerCaptureBackend for NativePointerCaptureBackend {
        fn start(&mut self, _window: CaptureWindowHandle) -> Result<(), PointerCaptureError> {
            Err(PointerCaptureError::Unsupported)
        }

        fn poll(&mut self) -> Vec<PointerSample> {
            Vec::new()
        }

        fn release(&mut self) {}

        fn is_active(&self) -> bool {
            false
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub use fallback::NativePointerCaptureBackend;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct MockBackend {
        start_result: Result<(), PointerCaptureError>,
        starts: usize,
        releases: usize,
        active: bool,
        queued: VecDeque<PointerSample>,
    }

    impl MockBackend {
        fn ok() -> Self {
            Self {
                start_result: Ok(()),
                starts: 0,
                releases: 0,
                active: false,
                queued: VecDeque::new(),
            }
        }
    }

    impl PointerCaptureBackend for MockBackend {
        fn start(&mut self, _window: CaptureWindowHandle) -> Result<(), PointerCaptureError> {
            self.starts += 1;
            self.start_result.clone()?;
            self.active = true;
            Ok(())
        }

        fn poll(&mut self) -> Vec<PointerSample> {
            self.queued.drain(..).collect()
        }

        fn release(&mut self) {
            self.releases += 1;
            self.active = false;
        }

        fn is_active(&self) -> bool {
            self.active
        }
    }

    #[test]
    fn starts_polls_routes_samples_and_releases_idempotently() {
        let mut controller = PointerCaptureController::new(MockBackend::ok());
        assert!(!controller.is_active());
        assert!(controller.poll().is_empty());

        controller
            .start(CaptureWindowHandle::default())
            .expect("mock start succeeds");
        assert!(controller.is_active());
        assert_eq!(controller.backend().starts, 1);
        // A second start while active is a no-op.
        controller.start(CaptureWindowHandle::default()).unwrap();
        assert_eq!(controller.backend().starts, 1);

        controller.backend.queued.push_back(PointerSample {
            x: 10.0,
            y: 20.0,
            phase: PointerCapturePhase::Moved,
        });
        let samples = controller.poll();
        assert_eq!(samples.len(), 1);
        assert!(controller.is_active(), "moves keep capture active");

        controller.backend.queued.push_back(PointerSample {
            x: 30.0,
            y: 40.0,
            phase: PointerCapturePhase::Released,
        });
        let samples = controller.poll();
        assert_eq!(samples[0].phase, PointerCapturePhase::Released);
        assert!(!controller.is_active(), "release sample ends capture");
        assert!(controller.backend().releases >= 1);
        assert!(!controller.release(), "already released");
    }

    #[test]
    fn failed_start_cleans_up_and_reports_error() {
        let mut backend = MockBackend::ok();
        backend.start_result = Err(PointerCaptureError::Denied("no permission".to_owned()));
        let mut controller = PointerCaptureController::new(backend);
        let error = controller
            .start(CaptureWindowHandle::default())
            .unwrap_err();
        assert_eq!(
            error,
            PointerCaptureError::Denied("no permission".to_owned())
        );
        assert!(!controller.is_active());
        assert_eq!(controller.backend().releases, 1, "failed start rolls back");
        assert_eq!(
            controller.last_error(),
            Some(&PointerCaptureError::Denied("no permission".to_owned()))
        );
        assert!(controller.poll().is_empty(), "no samples after failure");

        // Unsupported backends surface an honest error and leave nothing active.
        let mut unsupported = PointerCaptureController::new(NoopPointerCaptureBackend);
        assert_eq!(
            unsupported.start(CaptureWindowHandle::default()),
            Err(PointerCaptureError::Unsupported)
        );
        assert!(!unsupported.is_active());
    }

    #[test]
    fn focus_loss_releases_capture_and_cancels_only_when_active() {
        let mut controller = PointerCaptureController::new(MockBackend::ok());
        assert!(!controller.on_focus_lost(), "idle focus loss is a no-op");
        controller.start(CaptureWindowHandle::default()).unwrap();
        assert!(controller.on_focus_lost(), "active capture reports cancel");
        assert!(!controller.is_active());
        assert_eq!(controller.backend().releases, 1);
        assert!(!controller.on_focus_lost());

        controller.start(CaptureWindowHandle::default()).unwrap();
        assert!(controller.cancel());
        assert!(!controller.is_active());
        assert!(!controller.cancel());
    }

    #[test]
    fn pending_sample_queue_is_bounded_and_drops_oldest() {
        let mut queue = VecDeque::new();
        let total = MAX_PENDING_POINTER_SAMPLES + 5;
        for index in 0..total {
            push_bounded_sample(
                &mut queue,
                PointerSample {
                    x: index as f64,
                    y: 0.0,
                    phase: PointerCapturePhase::Moved,
                },
            );
        }
        assert_eq!(queue.len(), MAX_PENDING_POINTER_SAMPLES);
        assert_eq!(queue.front().unwrap().x, 5.0);
        assert_eq!(queue.back().unwrap().x, (total - 1) as f64);
    }
}
