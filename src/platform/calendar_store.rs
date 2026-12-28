//! Permission-aware OS calendar / event store contract (`EventKit` / `CalendarContract`) (#934).
//!
//! Defines explicit authorization states and event records so iOS/macOS
//! `EKEventStore` and Android `CalendarContract` bridges can share one API.

/// OS authorization state for calendar access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarAccessStatus {
    #[default]
    NotDetermined,
    Authorized,
    WriteOnly,
    Denied,
    Restricted,
}

impl CalendarAccessStatus {
    /// Returns `true` when reading calendar events is permitted.
    pub const fn can_read(self) -> bool {
        matches!(self, Self::Authorized)
    }

    /// Returns `true` when creating calendar events is permitted.
    pub const fn can_write(self) -> bool {
        matches!(self, Self::Authorized | Self::WriteOnly)
    }

    /// Returns `true` when the OS has not yet prompted the user.
    #[must_use]
    pub const fn needs_prompt(self) -> bool {
        matches!(self, Self::NotDetermined)
    }

    /// Returns `true` when access is denied or restricted by policy.
    #[must_use]
    pub const fn is_denied(self) -> bool {
        matches!(self, Self::Denied | Self::Restricted)
    }
}

/// Minimal cross-platform calendar event descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventDraft {
    pub title: String,
    pub start_epoch_ms: i64,
    pub end_epoch_ms: i64,
    pub all_day: bool,
}

impl CalendarEventDraft {
    /// Validate that the title is non-empty and `end_epoch_ms >= start_epoch_ms`.
    pub fn is_valid(&self) -> bool {
        !self.title.trim().is_empty() && self.end_epoch_ms >= self.start_epoch_ms
    }

    /// Returns the event duration in milliseconds, or `None` if reversed or overflowing.
    #[must_use]
    pub fn duration_ms(&self) -> Option<i64> {
        let diff = self.end_epoch_ms.checked_sub(self.start_epoch_ms)?;
        (diff >= 0).then_some(diff)
    }

    /// Returns `true` when this event overlaps `other` on a half-open `[start, end)` interval.
    #[must_use]
    pub const fn overlaps(&self, other: &Self) -> bool {
        self.start_epoch_ms < self.end_epoch_ms
            && other.start_epoch_ms < other.end_epoch_ms
            && self.start_epoch_ms < other.end_epoch_ms
            && other.start_epoch_ms < self.end_epoch_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_calendar_permissions_and_event_validity() {
        assert!(!CalendarAccessStatus::NotDetermined.can_read());
        assert!(CalendarAccessStatus::NotDetermined.needs_prompt());
        assert!(CalendarAccessStatus::Denied.is_denied());
        assert!(CalendarAccessStatus::Restricted.is_denied());
        assert!(CalendarAccessStatus::WriteOnly.can_write());
        assert!(!CalendarAccessStatus::WriteOnly.can_read());
        assert!(CalendarAccessStatus::Authorized.can_read());
        assert!(CalendarAccessStatus::Authorized.can_write());

        let ok = CalendarEventDraft {
            title: "Standup".to_owned(),
            start_epoch_ms: 1_000,
            end_epoch_ms: 2_000,
            all_day: false,
        };
        let overlap = CalendarEventDraft {
            title: "Sync".to_owned(),
            start_epoch_ms: 1_500,
            end_epoch_ms: 3_000,
            all_day: false,
        };
        let adjacent = CalendarEventDraft {
            title: "Next".to_owned(),
            start_epoch_ms: 2_000,
            end_epoch_ms: 3_000,
            all_day: false,
        };
        let bad = CalendarEventDraft {
            title: "  ".to_owned(),
            start_epoch_ms: 2_000,
            end_epoch_ms: 1_000,
            all_day: false,
        };
        assert!(ok.is_valid());
        assert_eq!(ok.duration_ms(), Some(1_000));
        assert!(ok.overlaps(&overlap));
        assert!(!ok.overlaps(&adjacent));
        assert!(!bad.is_valid());
        assert_eq!(bad.duration_ms(), None);
    }
}
