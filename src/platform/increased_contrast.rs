//! OS increased-contrast / high-contrast preference contract.
//!
//! Covers platform preferences such as iOS
//! `UIAccessibility.isDarkerSystemColorsEnabled`, macOS
//! `NSWorkspace.accessibilityDisplayShouldIncreaseContrast`, Windows
//! `SPI_GETHIGHCONTRAST`, and Linux XDG Desktop Portal `contrast`.

/// Contrast preference reported by the host operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ContrastPreference {
    /// Follow the default system appearance without extra contrast.
    #[default]
    Standard,
    /// User requested increased contrast (e.g. macOS/iOS Increase Contrast).
    More,
    /// User enabled a high-contrast system theme (e.g. Windows High Contrast).
    High,
    /// Platform does not expose an explicit contrast preference.
    Unknown,
}

impl ContrastPreference {
    /// Returns `true` when the user prefers stronger-than-standard contrast.
    #[must_use]
    pub const fn prefers_increased_contrast(self) -> bool {
        matches!(self, Self::More | Self::High)
    }
}

/// Event emitted when the OS contrast preference changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContrastPreferenceEvent {
    pub preference: ContrastPreference,
}

/// Host backend contract for querying OS contrast preferences.
pub trait IncreasedContrastBackend {
    /// Returns the current OS contrast preference.
    fn preference(&self) -> ContrastPreference;

    /// Returns `true` when increased or high contrast is preferred.
    fn prefers_increased_contrast(&self) -> bool {
        self.preference().prefers_increased_contrast()
    }
}

/// Default no-op backend when the platform does not expose contrast settings.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopIncreasedContrastBackend;

impl IncreasedContrastBackend for NoopIncreasedContrastBackend {
    fn preference(&self) -> ContrastPreference {
        ContrastPreference::Unknown
    }
}

/// Queries whether the OS prefers increased contrast via `backend`.
#[must_use]
pub fn prefers_increased_contrast(backend: &dyn IncreasedContrastBackend) -> bool {
    backend.prefers_increased_contrast()
}

/// Tracks OS contrast preference transitions and emits events on change.
#[derive(Clone, Copy, Debug, Default)]
pub struct ContrastPreferenceTracker {
    current: ContrastPreference,
}

impl ContrastPreferenceTracker {
    /// Creates a new tracker initialized with `initial`.
    #[must_use]
    pub const fn new(initial: ContrastPreference) -> Self {
        Self { current: initial }
    }

    /// Returns the last observed contrast preference.
    #[must_use]
    pub const fn current(&self) -> ContrastPreference {
        self.current
    }

    /// Updates the preference and returns an event only when it changed.
    pub fn update(&mut self, next: ContrastPreference) -> Option<ContrastPreferenceEvent> {
        if self.current == next {
            return None;
        }
        self.current = next;
        Some(ContrastPreferenceEvent { preference: next })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_contrast_preference_changes() {
        let noop = NoopIncreasedContrastBackend;
        assert_eq!(noop.preference(), ContrastPreference::Unknown);
        assert!(!prefers_increased_contrast(&noop));

        let mut tracker = ContrastPreferenceTracker::new(ContrastPreference::Standard);
        assert_eq!(tracker.update(ContrastPreference::Standard), None);

        let more = tracker
            .update(ContrastPreference::More)
            .expect("expected contrast change event");
        assert!(more.preference.prefers_increased_contrast());
        assert_eq!(tracker.current(), ContrastPreference::More);

        let high = tracker
            .update(ContrastPreference::High)
            .expect("expected high contrast event");
        assert!(high.preference.prefers_increased_contrast());
        assert_eq!(tracker.update(ContrastPreference::High), None);
    }
}
