//! Best-effort screen-recording and mirroring state query contract.
//!
//! Separate from capture blocking (`FLAG_SECURE`), this module models
//! detection of active screen recording or display mirroring so apps can
//! display a warning banner or redact sensitive content (for example,
//! iOS `UIScreen.isCaptured` or Android 15 `ScreenCaptureCallback`).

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

    /// Updates the tracked state and returns an event only when it changed.
    pub fn update(&mut self, next: ScreenCaptureState) -> Option<ScreenCaptureEvent> {
        if self.current == next {
            return None;
        }
        self.current = next;
        Some(ScreenCaptureEvent { state: next })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_emits_only_on_change() {
        let noop = NoopScreenCaptureBackend;
        assert_eq!(noop.state(), ScreenCaptureState::Unknown);
        assert!(!is_screen_captured(&noop));

        let mut tracker = ScreenCaptureTracker::new(ScreenCaptureState::Inactive);
        assert_eq!(tracker.update(ScreenCaptureState::Inactive), None);

        let ev = tracker
            .update(ScreenCaptureState::Active)
            .expect("expected change event");
        assert!(ev.is_captured());
        assert_eq!(tracker.current(), ScreenCaptureState::Active);

        assert_eq!(tracker.update(ScreenCaptureState::Active), None);
        let ev_off = tracker
            .update(ScreenCaptureState::Inactive)
            .expect("expected inactive event");
        assert!(!ev_off.is_captured());
    }
}
