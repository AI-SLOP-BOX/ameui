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

    /// Maps a boolean OS setting (e.g. `isDarkerSystemColorsEnabled`) to a preference.
    #[must_use]
    pub const fn from_bool(increased: bool) -> Self {
        if increased {
            Self::More
        } else {
            Self::Standard
        }
    }

    /// Maps an XDG Desktop Portal `org.freedesktop.appearance.contrast` value (`0`/`1`).
    #[must_use]
    pub const fn from_xdg_portal_value(value: u32) -> Self {
        match value {
            0 => Self::Standard,
            1 => Self::More,
            _ => Self::Unknown,
        }
    }

    /// Combines two contrast preferences, returning the stronger one.
    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::High, _) | (_, Self::High) => Self::High,
            (Self::More, _) | (_, Self::More) => Self::More,
            (Self::Standard, _) | (_, Self::Standard) => Self::Standard,
            (Self::Unknown, Self::Unknown) => Self::Unknown,
        }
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

    /// Returns `true` when the last observed preference asks for increased contrast.
    #[must_use]
    pub const fn prefers_increased_contrast(&self) -> bool {
        self.current.prefers_increased_contrast()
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
        assert!(!tracker.prefers_increased_contrast());
        assert_eq!(tracker.update(ContrastPreference::Standard), None);

        let more = tracker
            .update(ContrastPreference::More)
            .expect("expected contrast change event");
        assert!(more.preference.prefers_increased_contrast());
        assert!(tracker.prefers_increased_contrast());
        assert_eq!(tracker.current(), ContrastPreference::More);

        let high = tracker
            .update(ContrastPreference::High)
            .expect("expected high contrast event");
        assert!(high.preference.prefers_increased_contrast());
        assert_eq!(tracker.update(ContrastPreference::High), None);
    }

    #[test]
    fn maps_portal_bool_and_merges_stronger_preference() {
        assert_eq!(
            ContrastPreference::from_bool(false),
            ContrastPreference::Standard
        );
        assert_eq!(
            ContrastPreference::from_bool(true),
            ContrastPreference::More
        );
        assert_eq!(
            ContrastPreference::from_xdg_portal_value(0),
            ContrastPreference::Standard
        );
        assert_eq!(
            ContrastPreference::from_xdg_portal_value(1),
            ContrastPreference::More
        );
        assert_eq!(
            ContrastPreference::from_xdg_portal_value(99),
            ContrastPreference::Unknown
        );
        assert_eq!(
            ContrastPreference::More.merge(ContrastPreference::High),
            ContrastPreference::High
        );
        assert_eq!(
            ContrastPreference::Unknown.merge(ContrastPreference::Standard),
            ContrastPreference::Standard
        );
    }
}
