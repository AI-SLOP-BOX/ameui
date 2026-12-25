//! OS screen-reader active state query and change notification contract.
//!
//! Covers VoiceOver (`UIAccessibility.isVoiceOverRunning`), Android
//! `AccessibilityManager`, Windows `SPI_GETSCREENREADER`, and Linux AT-SPI2.

/// Current screen-reader status reported by the host platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScreenReaderState {
    /// No active screen reader was detected.
    Inactive,
    /// A screen reader is actively running.
    Active,
    /// The platform does not expose screen-reader state.
    #[default]
    Unknown,
}

impl ScreenReaderState {
    /// Returns `true` when a screen reader is known to be active.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Event emitted when the OS screen-reader active state changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenReaderEvent {
    pub state: ScreenReaderState,
}

impl ScreenReaderEvent {
    /// Returns `true` when this event reports an active screen reader.
    #[must_use]
    pub const fn is_active(self) -> bool {
        self.state.is_active()
    }
}

/// Host backend contract for querying screen-reader status.
pub trait ScreenReaderBackend {
    /// Returns the current screen-reader state.
    fn state(&self) -> ScreenReaderState;

    /// Convenience helper returning `true` when a screen reader is active.
    fn is_screen_reader_active(&self) -> bool {
        self.state().is_active()
    }
}

/// Default no-op backend when the host does not expose screen-reader status.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopScreenReaderBackend;

impl ScreenReaderBackend for NoopScreenReaderBackend {
    fn state(&self) -> ScreenReaderState {
        ScreenReaderState::Unknown
    }
}

/// Queries whether a screen reader is currently active via `backend`.
#[must_use]
pub fn is_screen_reader_active(backend: &dyn ScreenReaderBackend) -> bool {
    backend.is_screen_reader_active()
}

/// Tracks screen-reader state transitions and emits events only on change.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScreenReaderTracker {
    current: ScreenReaderState,
}

impl ScreenReaderTracker {
    /// Creates a new tracker initialized with `initial`.
    #[must_use]
    pub const fn new(initial: ScreenReaderState) -> Self {
        Self { current: initial }
    }

    /// Returns the last observed state.
    #[must_use]
    pub const fn current(&self) -> ScreenReaderState {
        self.current
    }

    /// Updates the tracked state and returns an event only when it changed.
    pub fn update(&mut self, next: ScreenReaderState) -> Option<ScreenReaderEvent> {
        if self.current == next {
            return None;
        }
        self.current = next;
        Some(ScreenReaderEvent { state: next })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_screen_reader_state_transitions() {
        let noop = NoopScreenReaderBackend;
        assert_eq!(noop.state(), ScreenReaderState::Unknown);
        assert!(!is_screen_reader_active(&noop));

        let mut tracker = ScreenReaderTracker::new(ScreenReaderState::Inactive);
        assert_eq!(tracker.update(ScreenReaderState::Inactive), None);

        let on = tracker
            .update(ScreenReaderState::Active)
            .expect("expected active event");
        assert!(on.is_active());
        assert_eq!(tracker.current(), ScreenReaderState::Active);

        assert_eq!(tracker.update(ScreenReaderState::Active), None);
        let off = tracker
            .update(ScreenReaderState::Inactive)
            .expect("expected inactive event");
        assert!(!off.is_active());
    }
}
