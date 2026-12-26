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
}
