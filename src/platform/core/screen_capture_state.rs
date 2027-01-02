//! Best-effort screen-recording and mirroring state query contract.
//!
//! Separate from capture blocking (`FLAG_SECURE`), this module models
//! detection of active screen recording or display mirroring so apps can
//! display a warning banner or redact sensitive content (for example,
//! iOS `UIScreen.isCaptured` or Android 15 `ScreenCaptureCallback`).

#![warn(clippy::undocumented_unsafe_blocks)]
use std::sync::atomic::{AtomicU8, Ordering};

/// Current screen-capture state reported by the host platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScreenCaptureState {
    /// No active screen recording or mirroring was detected.
    Inactive,
    /// Active screen recording or mirroring was detected.
    Active,
    /// The platform does not expose screen-capture state.
    #[default]
    Unknown,
}

impl ScreenCaptureState {
    /// Returns `true` when screen capture is known to be active.
    #[must_use]
    pub const fn is_captured(self) -> bool {
        matches!(self, Self::Active)
    }

    /// Converts a boolean OS capture flag into a [`ScreenCaptureState`].
    #[must_use]
    pub const fn from_bool(captured: bool) -> Self {
        if captured {
            Self::Active
        } else {
            Self::Inactive
        }
    }

    /// Combines two capture states (`Active` wins over `Inactive`/`Unknown`).
    #[must_use]
    pub const fn combine(self, other: Self) -> Self {
        match (self, other) {
            (Self::Active, _) | (_, Self::Active) => Self::Active,
            (Self::Inactive, _) | (_, Self::Inactive) => Self::Inactive,
            (Self::Unknown, Self::Unknown) => Self::Unknown,
        }
    }
}

/// Event emitted when the platform screen-capture state changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenCaptureEvent {
    pub state: ScreenCaptureState,
}

impl ScreenCaptureEvent {
    /// Returns `true` when this event reports active capture.
    #[must_use]
    pub const fn is_captured(self) -> bool {
        self.state.is_captured()
    }
}

/// Host backend contract for querying screen-recording / mirroring state.
pub trait ScreenCaptureBackend {
    /// Returns the current screen-capture state.
    fn state(&self) -> ScreenCaptureState;

    /// Convenience helper returning `true` when capture is active.
    fn is_screen_captured(&self) -> bool {
        self.state().is_captured()
    }
}

/// Default no-op backend for platforms without capture-state detection.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopScreenCaptureBackend;

impl ScreenCaptureBackend for NoopScreenCaptureBackend {
    fn state(&self) -> ScreenCaptureState {
        ScreenCaptureState::Unknown
    }
}

const HOST_STATE_UNKNOWN: u8 = 0;
const HOST_STATE_INACTIVE: u8 = 1;
const HOST_STATE_ACTIVE: u8 = 2;

static HOST_SCREEN_CAPTURE_STATE: AtomicU8 = AtomicU8::new(HOST_STATE_UNKNOWN);

/// Reports a host-observed capture state (for example from Android 15's
/// `ScreenCaptureCallback` or an iOS `UIScreenCapturedDidChange` observer).
///
/// This lets mobile hosts forward OS callbacks without a JNI/Objective-C shim
/// in this crate; [`NativeScreenCaptureBackend`] consumes the latest value.
pub fn report_screen_capture_state(state: ScreenCaptureState) {
    let raw = match state {
        ScreenCaptureState::Unknown => HOST_STATE_UNKNOWN,
        ScreenCaptureState::Inactive => HOST_STATE_INACTIVE,
        ScreenCaptureState::Active => HOST_STATE_ACTIVE,
    };
    HOST_SCREEN_CAPTURE_STATE.store(raw, Ordering::Release);
}

/// Returns the host-reported capture state, defaulting to `Unknown`.
#[must_use]
pub fn host_reported_screen_capture_state() -> ScreenCaptureState {
    match HOST_SCREEN_CAPTURE_STATE.load(Ordering::Acquire) {
        HOST_STATE_INACTIVE => ScreenCaptureState::Inactive,
        HOST_STATE_ACTIVE => ScreenCaptureState::Active,
        _ => ScreenCaptureState::Unknown,
    }
}

/// Native screen-capture backend.
///
/// - iOS: queries `UIScreen.isCaptured` (`screenCaptureState` on newer SDKs).
/// - Android: returns the state reported by the host's ScreenCaptureCallback.
/// - macOS/Windows/Linux: privacy-safe `Unknown` because those platforms do
///   not expose a supported public capture-state query to sandboxed apps.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeScreenCaptureBackend;

impl ScreenCaptureBackend for NativeScreenCaptureBackend {
    fn state(&self) -> ScreenCaptureState {
        let host = host_reported_screen_capture_state();
        if host != ScreenCaptureState::Unknown {
            return host;
        }
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::MainThreadMarker;
            use objc2_ui_kit::UIScreen;
            let Some(marker) = MainThreadMarker::new() else {
                return ScreenCaptureState::Unknown;
            };
            let screen = UIScreen::mainScreen(marker);
            // SAFETY: `isCaptured` is a property getter with no preconditions.
            #[allow(deprecated)]
            let captured = unsafe { screen.isCaptured() };
            ScreenCaptureState::from_bool(captured)
        }
        #[cfg(not(target_os = "ios"))]
        {
            ScreenCaptureState::Unknown
        }
    }
}

/// Queries screen-capture state using the native platform backend.
#[must_use]
pub fn current_screen_capture_state() -> ScreenCaptureState {
    NativeScreenCaptureBackend.state()
}

/// Change notifier that invokes registered listeners when capture state changes.
#[derive(Default)]
pub struct ScreenCaptureNotifier {
    tracker: ScreenCaptureTracker,
    listeners: Vec<Box<dyn Fn(ScreenCaptureEvent) + Send + Sync>>,
}

impl ScreenCaptureNotifier {
    /// Creates a notifier initialized to `initial`.
    #[must_use]
    pub fn new(initial: ScreenCaptureState) -> Self {
        Self {
            tracker: ScreenCaptureTracker::new(initial),
            listeners: Vec::new(),
        }
    }

    /// Registers a listener invoked on every state transition.
    pub fn subscribe(&mut self, listener: impl Fn(ScreenCaptureEvent) + Send + Sync + 'static) {
        self.listeners.push(Box::new(listener));
    }

    /// Returns the last observed state.
    #[must_use]
    pub const fn current(&self) -> ScreenCaptureState {
        self.tracker.current()
    }

    /// Applies `next`, returning the emitted event after notifying listeners.
    pub fn update(&mut self, next: ScreenCaptureState) -> Option<ScreenCaptureEvent> {
        let event = self.tracker.update(next)?;
        for listener in &self.listeners {
            listener(event);
        }
        Some(event)
    }

    /// Polls the native backend and notifies listeners on any change.
    pub fn poll_native(&mut self) -> Option<ScreenCaptureEvent> {
        self.update(NativeScreenCaptureBackend.state())
    }
}

/// Queries whether screen capture is currently active via `backend`.
#[must_use]
pub fn is_screen_captured(backend: &dyn ScreenCaptureBackend) -> bool {
    backend.is_screen_captured()
}

/// Tracks screen-capture state transitions and produces change events.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScreenCaptureTracker {
    current: ScreenCaptureState,
}

impl ScreenCaptureTracker {
    /// Creates a new tracker initialized to `initial`.
    #[must_use]
    pub const fn new(initial: ScreenCaptureState) -> Self {
        Self { current: initial }
    }

    /// Returns the last observed state.
    #[must_use]
    pub const fn current(&self) -> ScreenCaptureState {
        self.current
    }

    /// Returns `true` when the last observed state is active capture.
    #[must_use]
    pub const fn is_captured(&self) -> bool {
        self.current.is_captured()
    }

    /// Updates the tracked state and returns an event only when it changed.
    pub fn update(&mut self, next: ScreenCaptureState) -> Option<ScreenCaptureEvent> {
        if self.current == next {
            return None;
        }
        self.current = next;
        Some(ScreenCaptureEvent { state: next })
    }

    /// Polls `backend` and emits an event if the capture state changed.
    pub fn poll(&mut self, backend: &dyn ScreenCaptureBackend) -> Option<ScreenCaptureEvent> {
        self.update(backend.state())
    }

    /// Polls the native platform backend and emits an event on change.
    pub fn poll_native(&mut self) -> Option<ScreenCaptureEvent> {
        self.update(NativeScreenCaptureBackend.state())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedBackend(ScreenCaptureState);

    impl ScreenCaptureBackend for FixedBackend {
        fn state(&self) -> ScreenCaptureState {
            self.0
        }
    }

    #[test]
    fn tracker_emits_only_on_change() {
        let noop = NoopScreenCaptureBackend;
        assert_eq!(noop.state(), ScreenCaptureState::Unknown);
        assert!(!is_screen_captured(&noop));

        let mut tracker = ScreenCaptureTracker::new(ScreenCaptureState::Inactive);
        assert!(!tracker.is_captured());
        assert_eq!(tracker.update(ScreenCaptureState::Inactive), None);

        let ev = tracker
            .update(ScreenCaptureState::Active)
            .expect("expected change event");
        assert!(ev.is_captured());
        assert!(tracker.is_captured());
        assert_eq!(tracker.current(), ScreenCaptureState::Active);

        assert_eq!(tracker.update(ScreenCaptureState::Active), None);
        let ev_off = tracker
            .update(ScreenCaptureState::Inactive)
            .expect("expected inactive event");
        assert!(!ev_off.is_captured());
    }

    #[test]
    fn combines_states_and_polls_backend() {
        assert_eq!(
            ScreenCaptureState::from_bool(true),
            ScreenCaptureState::Active
        );
        assert_eq!(
            ScreenCaptureState::from_bool(false),
            ScreenCaptureState::Inactive
        );
        assert_eq!(
            ScreenCaptureState::Inactive.combine(ScreenCaptureState::Active),
            ScreenCaptureState::Active
        );
        assert_eq!(
            ScreenCaptureState::Unknown.combine(ScreenCaptureState::Inactive),
            ScreenCaptureState::Inactive
        );

        let mut tracker = ScreenCaptureTracker::new(ScreenCaptureState::Unknown);
        let ev = tracker
            .poll(&FixedBackend(ScreenCaptureState::Active))
            .expect("should emit active event");
        assert!(ev.is_captured());
        assert_eq!(
            tracker.poll(&FixedBackend(ScreenCaptureState::Active)),
            None
        );
    }

    #[test]
    fn native_backend_and_notifier_report_capture_changes() {
        use std::sync::{Arc, Mutex};
        static TEST_LOCK: Mutex<()> = Mutex::new(());
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        report_screen_capture_state(ScreenCaptureState::Unknown);
        assert_eq!(
            host_reported_screen_capture_state(),
            ScreenCaptureState::Unknown
        );
        let native = NativeScreenCaptureBackend.state();
        assert!(matches!(
            native,
            ScreenCaptureState::Unknown | ScreenCaptureState::Inactive | ScreenCaptureState::Active
        ));

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let mut notifier = ScreenCaptureNotifier::new(ScreenCaptureState::Inactive);
        notifier.subscribe(move |event| sink.lock().unwrap().push(event));
        assert_eq!(notifier.update(ScreenCaptureState::Inactive), None);
        let event = notifier
            .update(ScreenCaptureState::Active)
            .expect("active transition");
        assert!(event.is_captured());
        assert_eq!(notifier.current(), ScreenCaptureState::Active);
        assert_eq!(seen.lock().unwrap().as_slice(), &[event]);

        report_screen_capture_state(ScreenCaptureState::Active);
        assert_eq!(
            host_reported_screen_capture_state(),
            ScreenCaptureState::Active
        );
        assert!(NativeScreenCaptureBackend.is_screen_captured());

        report_screen_capture_state(ScreenCaptureState::Inactive);
        assert!(!is_screen_captured(&NativeScreenCaptureBackend));
        let mut tracker = ScreenCaptureTracker::new(ScreenCaptureState::Active);
        let off = tracker.poll_native().expect("native inactive transition");
        assert_eq!(off.state, ScreenCaptureState::Inactive);

        report_screen_capture_state(ScreenCaptureState::Unknown);
        let unavailable = NoopScreenCaptureBackend;
        assert_eq!(unavailable.state(), ScreenCaptureState::Unknown);
    }
}
