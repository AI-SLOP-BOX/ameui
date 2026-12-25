//! Opt-in OS clipboard change notification contract.
//!
//! Covers Windows `AddClipboardFormatListener`, macOS `NSPasteboard.changeCount`,
//! and Linux X11 XFixes / Wayland data-control best-effort change tracking.

/// Event emitted when the OS clipboard sequence number advances.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipboardChangeEvent {
    pub sequence: u64,
}

/// Tracks OS clipboard change-counter transitions without emitting duplicates.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClipboardChangeTracker {
    last_sequence: u64,
}

impl ClipboardChangeTracker {
    /// Creates a new tracker seeded with the initial OS sequence count.
    #[must_use]
    pub const fn new(initial_sequence: u64) -> Self {
        Self {
            last_sequence: initial_sequence,
        }
    }

    /// Returns an event only when `next_sequence` differs from the last observed value.
    pub fn observe(&mut self, next_sequence: u64) -> Option<ClipboardChangeEvent> {
        if self.last_sequence == next_sequence {
            return None;
        }
        self.last_sequence = next_sequence;
        Some(ClipboardChangeEvent {
            sequence: next_sequence,
        })
    }
}

/// Host backend contract for subscribing to clipboard changes.
pub trait ClipboardListenerBackend {
    /// Returns the current clipboard change counter, when supported by the host.
    fn change_count(&self) -> Option<u64>;
}

/// Default no-op backend reporting no clipboard change counter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopClipboardListenerBackend;

impl ClipboardListenerBackend for NoopClipboardListenerBackend {
    fn change_count(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_only_when_clipboard_sequence_changes() {
        assert_eq!(NoopClipboardListenerBackend.change_count(), None);

        let mut tracker = ClipboardChangeTracker::new(5);
        assert_eq!(tracker.observe(5), None);
        assert_eq!(
            tracker.observe(6),
            Some(ClipboardChangeEvent { sequence: 6 })
        );
        assert_eq!(tracker.observe(6), None);
    }
}
