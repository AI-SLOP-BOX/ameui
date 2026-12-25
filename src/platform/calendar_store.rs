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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_calendar_permissions_and_event_validity() {
        assert!(!CalendarAccessStatus::NotDetermined.can_read());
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
        let bad = CalendarEventDraft {
            title: "  ".to_owned(),
            start_epoch_ms: 2_000,
            end_epoch_ms: 1_000,
            all_day: false,
        };
        assert!(ok.is_valid());
        assert!(!bad.is_valid());
    }
}
