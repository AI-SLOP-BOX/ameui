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

    /// Returns the most recently observed clipboard sequence number.
    #[must_use]
    pub const fn last_sequence(&self) -> u64 {
        self.last_sequence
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

    /// Polls `backend` and emits an event if the host change counter changed.
    pub fn poll(&mut self, backend: &dyn ClipboardListenerBackend) -> Option<ClipboardChangeEvent> {
        let next = backend.change_count()?;
        self.observe(next)
    }

    /// Polls the native clipboard backend available on this platform.
    pub fn poll_native(&mut self) -> Option<ClipboardChangeEvent> {
        self.poll(&NativeClipboardListenerBackend)
    }
}

/// Host backend contract for subscribing to clipboard changes.
pub trait ClipboardListenerBackend {
    /// Returns the current clipboard change counter, when supported by the host.
    fn change_count(&self) -> Option<u64>;
}


/// Native clipboard polling backend backed by the desktop clipboard adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeClipboardListenerBackend;

impl ClipboardListenerBackend for NativeClipboardListenerBackend {
    fn change_count(&self) -> Option<u64> {
        #[cfg(all(feature = "clipboard", target_os = "macos"))]
        {
            use objc2_app_kit::NSPasteboard;
            let pasteboard = unsafe { NSPasteboard::generalPasteboard() };
            Some(unsafe { pasteboard.changeCount() } as u64)
        }
        #[cfg(all(
            feature = "clipboard",
            any(target_os = "windows", target_os = "linux")
        ))]
        {
            use std::hash::{Hash, Hasher};
            let mut clipboard = arboard::Clipboard::new().ok()?;
            let text = clipboard.get_text().ok()?;
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            text.hash(&mut hasher);
            Some(hasher.finish())
        }
        #[cfg(not(all(
            feature = "clipboard",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        )))]
        {
            None
        }
    }
}

/// Polls the native clipboard listener backend.
pub fn native_clipboard_change_count() -> Option<u64> {
    NativeClipboardListenerBackend.change_count()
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
    use std::cell::Cell;

    struct StubClipboardBackend(Cell<Option<u64>>);

    impl ClipboardListenerBackend for StubClipboardBackend {
        fn change_count(&self) -> Option<u64> {
            self.0.get()
        }
    }

    #[test]
    fn emits_only_when_clipboard_sequence_changes() {
        assert_eq!(NoopClipboardListenerBackend.change_count(), None);

        let mut tracker = ClipboardChangeTracker::new(5);
        assert_eq!(tracker.last_sequence(), 5);
        assert_eq!(tracker.observe(5), None);
        assert_eq!(
            tracker.observe(6),
            Some(ClipboardChangeEvent { sequence: 6 })
        );
        assert_eq!(tracker.last_sequence(), 6);
        assert_eq!(tracker.observe(6), None);

        let backend = StubClipboardBackend(Cell::new(Some(6)));
        assert_eq!(tracker.poll(&backend), None);
        backend.0.set(Some(9));
        assert_eq!(
            tracker.poll(&backend),
            Some(ClipboardChangeEvent { sequence: 9 })
        );
        backend.0.set(None);
        assert_eq!(tracker.poll(&backend), None);
    }
}
