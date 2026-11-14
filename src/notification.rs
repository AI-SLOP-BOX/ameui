//! Priority-aware notification queue for host-rendered toasts.
//!
//! The `.ame` runtime exposes `AmeEvent::ToastProposed` without tying the
//! framework to any particular toast presentation style; this module is the
//! matching **queue foundation** for hosts (native window, Android, iOS,
//! headless harness) that choose to render toasts in-app.
//!
//! Guarantees:
//! - At most `max_visible` entries are active at once.
//! - Entries expire automatically once `duration_ms` elapses.
//! - Re-pushing an identical message within one second resets its timer
//!   instead of double-rendering (debounce for duplicate button presses).
//! - Counts of pending Info/Success/Warning/Error are exposed for badge UIs.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Severity classification carried by a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToastTone {
    Info,
    Success,
    Warning,
    Error,
}

/// One item in the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastEntry {
    pub id: u64,
    pub message: String,
    pub tone: ToastTone,
    pub duration: Duration,
    pub created_at: Instant,
}

impl ToastEntry {
    /// Age of the entry relative to `now`.
    pub fn age(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.created_at)
    }

    /// Whether the entry should still be shown at `now`.
    pub fn is_expired(&self, now: Instant) -> bool {
        self.age(now) >= self.duration
    }
}

/// Bounded FIFO toast queue. Hosts poll this from their tick (native window
/// redraw, Android `Choreographer`, iOS `CADisplayLink`, or a headless driver).
#[derive(Debug, Clone)]
pub struct ToastQueue {
    pub max_visible: usize,
    entries: VecDeque<ToastEntry>,
    next_id: u64,
}

impl ToastQueue {
    pub const DEFAULT_MAX_VISIBLE: usize = 4;
    pub const DEFAULT_DURATION: Duration = Duration::from_millis(4_000);

    /// Creates a queue limited to `max_visible` simultaneous toasts.
    pub fn with_max_visible(max_visible: usize) -> Self {
        Self {
            max_visible: max_visible.clamp(1, 64),
            entries: VecDeque::with_capacity(max_visible),
            next_id: 1,
        }
    }

    /// Pushes a toast with default duration.
    pub fn push(&mut self, message: impl Into<String>, tone: ToastTone) -> u64 {
        self.push_with_duration(message, tone, Self::DEFAULT_DURATION)
    }

    /// Pushes a toast with an explicit duration.
    pub fn push_with_duration(
        &mut self,
        message: impl Into<String>,
        tone: ToastTone,
        duration: Duration,
    ) -> u64 {
        let message = message.into();
        let now = Instant::now();
        // Debounce adjacent duplicates: reset the timer of a matching tone+
        // message created within one second instead of queueing twice.
        if let Some(tail) = self.entries.back_mut()
            && tail.tone == tone
            && tail.message == message
            && tail.age(now) < Duration::from_millis(1_000)
        {
            tail.created_at = now;
            tail.duration = duration;
            return tail.id;
        }
        let id = self.next_id;
        self.next_id += 1;
        if self.entries.len() == self.max_visible {
            self.entries.pop_front();
        }
        self.entries.push_back(ToastEntry {
            id,
            message,
            tone,
            duration,
            created_at: now,
        });
        id
    }

    /// Removes every entry whose duration has elapsed by `now`.
    pub fn dismiss_expired(&mut self, now: Instant) -> Vec<ToastEntry> {
        let mut expired = Vec::new();
        while let Some(entry) = self.entries.front() {
            if !entry.is_expired(now) {
                break;
            }
            expired.push(self.entries.pop_front().expect("front exists"));
        }
        expired
    }

    /// Returns a snapshot of the messages currently in flight.
    pub fn active(&self) -> Vec<ToastEntry> {
        self.entries.iter().cloned().collect()
    }

    /// Drain the queue: returns all non-expired entries and clears the queue.
    /// Hosts typically call this after each dispatch/action pump so a toast
    /// is presented exactly once.
    pub fn take(&mut self, now: Instant) -> Vec<ToastEntry> {
        self.dismiss_expired(now);
        std::mem::take(&mut self.entries).into_iter().collect()
    }

    /// Tone histogram for badge UIs.
    pub fn counts(&self) -> [usize; 4] {
        let mut counts = [0usize; 4];
        for entry in &self.entries {
            match entry.tone {
                ToastTone::Info => counts[0] += 1,
                ToastTone::Success => counts[1] += 1,
                ToastTone::Warning => counts[2] += 1,
                ToastTone::Error => counts[3] += 1,
            }
        }
        counts
    }

    /// Number of active entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for ToastQueue {
    fn default() -> Self {
        Self::with_max_visible(Self::DEFAULT_MAX_VISIBLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn toast_queue_debounces_duplicate_push_within_one_second() {
        let mut queue = ToastQueue::default();
        let first = queue.push("Saved", ToastTone::Success);
        let second = queue.push("Saved", ToastTone::Success);
        assert_eq!(first, second);
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn toast_queue_evicts_oldest_when_full() {
        let mut queue = ToastQueue::with_max_visible(2);
        queue.push("first", ToastTone::Info);
        queue.push("second", ToastTone::Info);
        queue.push("third", ToastTone::Info);
        assert_eq!(queue.len(), 2);
        let entries = queue.active();
        assert_eq!(entries[0].message, "second");
        assert_eq!(entries[1].message, "third");
    }

    #[test]
    fn toast_queue_counts_tones() {
        let mut queue = ToastQueue::default();
        queue.push("a", ToastTone::Info);
        queue.push("b", ToastTone::Success);
        queue.push("c", ToastTone::Success);
        assert_eq!(queue.counts(), [1, 2, 0, 0]);
    }

    #[test]
    fn toast_queue_expires_after_duration() {
        let mut queue = ToastQueue::default();
        queue.push_with_duration("gone", ToastTone::Info, Duration::from_millis(1));
        std::thread::sleep(Duration::from_millis(4));
        let expired = queue.dismiss_expired(Instant::now());
        assert_eq!(expired.len(), 1);
        assert!(queue.is_empty());
    }
}
