//! Priority-aware notification queue for host-rendered toasts.
//!
//! Ownership (#3288): this module is the in-app toast queue only. OS
//! notification/channel and badge contracts live in `crate::platform`
//! (`local_notification`, `push_notifications`, `app_badge`).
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

use crate::wasm_time::Instant;
use std::collections::VecDeque;
use std::time::Duration;

/// Severity classification carried by a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToastTone {
    Info,
    Success,
    Warning,
    Error,
}

/// Priority class of a toast; orders the overlay and drives eviction under
/// queue pressure (lowest priority evicted first).
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ToastPriority {
    Low = 0,
    #[default]
    Normal = 1,
    High = 2,
    Critical = 3,
}

/// One item in the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastEntry {
    pub id: u64,
    pub message: String,
    pub tone: ToastTone,
    pub duration: Duration,
    pub created_at: Instant,
    pub priority: ToastPriority,
    /// Optional retry action id (e.g. from `.ame` `.toast(retry: <action>)`).
    /// Hosts may render a Retry affordance; AmeRuntime re-dispatches it on
    /// `AmeEvent::NotificationRetry { action_id }` if they choose to.
    pub retry_action: Option<String>,
    /// Optional cancel action id (e.g. from `.ame` `.toast(cancel: <action>)`).
    /// Hosts may render a Cancel affordance; AmeRuntime re-dispatches it on
    /// `AmeEvent::NotificationCancel { action_id }` if they choose to.
    pub cancel_action: Option<String>,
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
    history: VecDeque<ToastEntry>,
    next_id: u64,
}

impl ToastQueue {
    pub const DEFAULT_MAX_VISIBLE: usize = 4;
    pub const DEFAULT_DURATION: Duration = Duration::from_millis(4_000);
    pub const HISTORY_CAPACITY: usize = 50;

    /// Creates a queue limited to `max_visible` simultaneous toasts.
    pub fn with_max_visible(max_visible: usize) -> Self {
        let max_visible = max_visible.clamp(1, 64);
        Self {
            max_visible,
            entries: VecDeque::with_capacity(max_visible),
            history: VecDeque::with_capacity(Self::HISTORY_CAPACITY),
            next_id: 1,
        }
    }

    /// Recency-ordered snapshot of notifications that expired or were
    /// dismissed (oldest first). Bounded to `HISTORY_CAPACITY`.
    pub fn history(&self) -> Vec<ToastEntry> {
        self.history.iter().cloned().collect()
    }

    /// Moves the currently queued entries into history. Hosts poll this when a
    /// notification is presented/acknowledged so the inbox can list them.
    pub fn take_into_history(&mut self, now: Instant) -> Vec<ToastEntry> {
        let taken = self.take(now);
        for entry in &taken {
            self.record_history(entry.clone());
        }
        taken
    }

    fn record_history(&mut self, entry: ToastEntry) {
        if self.history.len() >= Self::HISTORY_CAPACITY {
            self.history.pop_front();
        }
        self.history.push_back(entry);
    }

    /// Dismiss a specific entry by id (user clicked its close button). Moves
    /// it to history so the inbox can reflect the dismissal. Returns true if
    /// the entry was found.
    pub fn dismiss(&mut self, id: u64) -> bool {
        if let Some(position) = self.entries.iter().position(|entry| entry.id == id) {
            let entry = self.entries.remove(position).expect("position checked");
            self.record_history(entry);
            true
        } else {
            false
        }
    }

    /// Dismiss every queued entry. Returns the dismissed entries (moved to history).
    pub fn dismiss_all(&mut self) -> Vec<ToastEntry> {
        let taken = std::mem::take(&mut self.entries)
            .into_iter()
            .collect::<Vec<_>>();
        for entry in &taken {
            self.record_history(entry.clone());
        }
        taken
    }

    /// Clear the inbox history entirely.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Pushes a toast with default duration.
    pub fn push(&mut self, message: impl Into<String>, tone: ToastTone) -> u64 {
        self.push_with_duration(message, tone, Self::DEFAULT_DURATION)
    }

    /// Pushes a toast with an explicit duration and default (Normal) priority.
    pub fn push_with_duration(
        &mut self,
        message: impl Into<String>,
        tone: ToastTone,
        duration: Duration,
    ) -> u64 {
        self.push_with_options(message, tone, duration, ToastPriority::Normal)
    }

    /// Pushes a toast with an explicit priority and default duration.
    pub fn push_with_priority(
        &mut self,
        message: impl Into<String>,
        tone: ToastTone,
        priority: ToastPriority,
    ) -> u64 {
        self.push_with_options(message, tone, Self::DEFAULT_DURATION, priority)
    }

    /// Pushes a toast with an explicit duration and priority.
    pub fn push_with_options(
        &mut self,
        message: impl Into<String>,
        tone: ToastTone,
        duration: Duration,
        priority: ToastPriority,
    ) -> u64 {
        self.push_with_retry(message, tone, duration, priority, None)
    }

    /// Pushes a toast with an explicit duration, priority and retry action.
    pub fn push_with_retry(
        &mut self,
        message: impl Into<String>,
        tone: ToastTone,
        duration: Duration,
        priority: ToastPriority,
        retry_action: Option<String>,
    ) -> u64 {
        self.push_with_actions(message, tone, duration, priority, retry_action, None)
    }

    /// Pushes a toast carrying both a retry and a cancel action.
    pub fn push_with_actions(
        &mut self,
        message: impl Into<String>,
        tone: ToastTone,
        duration: Duration,
        priority: ToastPriority,
        retry_action: Option<String>,
        cancel_action: Option<String>,
    ) -> u64 {
        let message = message.into();
        let now = Instant::now();
        self.dismiss_expired(now);
        // Debounce duplicates: reset the timer of a matching tone+message
        // created within one second instead of queueing twice.
        if let Some(existing) = self.entries.iter_mut().find(|entry| {
            entry.tone == tone
                && entry.message == message
                && entry.priority == priority
                && entry.retry_action == retry_action
                && entry.cancel_action == cancel_action
                && entry.age(now) < Duration::from_millis(1_000)
        }) {
            existing.created_at = now;
            existing.duration = duration;
            return existing.id;
        }
        let id = self.next_id;
        self.next_id += 1;
        if self.entries.len() == self.max_visible {
            // Evict the lowest priority entry (oldest of those) only when the
            // incoming toast has equal or higher priority, so informational spam
            // can never displace a higher-priority toast.
            let (evict_index, evict_priority) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(index, entry)| (entry.priority, *index))
                .map(|(index, entry)| (index, entry.priority))
                .expect("queue non-empty at capacity");
            if priority < evict_priority {
                return id;
            }
            self.entries.remove(evict_index);
        }
        self.entries.push_back(ToastEntry {
            id,
            message,
            tone,
            duration,
            created_at: now,
            priority,
            retry_action,
            cancel_action,
        });
        id
    }

    /// Removes every entry whose duration has elapsed by `now`, recording
    /// them into history.
    pub fn dismiss_expired(&mut self, now: Instant) -> Vec<ToastEntry> {
        let mut expired = Vec::new();
        let mut remaining = VecDeque::with_capacity(self.entries.len());
        while let Some(entry) = self.entries.pop_front() {
            if entry.is_expired(now) {
                expired.push(entry);
            } else {
                remaining.push_back(entry);
            }
        }
        self.entries = remaining;
        for entry in &expired {
            self.record_history(entry.clone());
        }
        expired
    }

    /// Returns a snapshot of the messages currently in flight, highest
    /// priority first; ties keep FIFO order.
    pub fn active(&self) -> Vec<ToastEntry> {
        let mut entries: Vec<ToastEntry> = self.entries.iter().cloned().collect();
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.priority));
        entries
    }

    /// Drain the queue: returns all non-expired entries and clears the queue,
    /// highest priority first (ties FIFO). Hosts typically call this after
    /// each dispatch/action pump so a toast is presented exactly once.
    pub fn take(&mut self, now: Instant) -> Vec<ToastEntry> {
        self.dismiss_expired(now);
        let mut entries: Vec<ToastEntry> = std::mem::take(&mut self.entries).into_iter().collect();
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.priority));
        entries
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
    fn toast_queue_debounces_duplicate_even_when_not_at_tail() {
        let mut queue = ToastQueue::default();
        let first = queue.push("Saved", ToastTone::Success);
        queue.push("Other", ToastTone::Info);
        let duplicate = queue.push("Saved", ToastTone::Success);
        assert_eq!(first, duplicate);
        assert_eq!(queue.len(), 2);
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
    fn toast_queue_evicts_lowest_priority_at_capacity() {
        let mut queue = ToastQueue::with_max_visible(2);
        queue.push_with_priority("info 0", ToastTone::Info, ToastPriority::Low);
        queue.push_with_priority("critical", ToastTone::Error, ToastPriority::Critical);
        queue.push_with_priority("info 1", ToastTone::Info, ToastPriority::Low);
        let active = queue.active();
        let messages: Vec<&str> = active.iter().map(|entry| entry.message.as_str()).collect();
        // Critical survives; oldest Low evicted.
        assert_eq!(active.len(), 2);
        assert_eq!(messages[0], "critical", "priority ordering, not FIFO");
        assert!(messages.contains(&"info 1"));
        assert!(!messages.contains(&"info 0"));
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

    #[test]
    fn toast_queue_dismisses_expired_entries_behind_longer_lived_front() {
        let mut queue = ToastQueue::with_max_visible(3);
        queue.push_with_duration("long", ToastTone::Info, Duration::from_secs(60));
        let short = queue.push_with_duration("short", ToastTone::Info, Duration::from_millis(5));
        let tail = queue.push_with_duration("tail", ToastTone::Info, Duration::from_secs(60));
        let now = Instant::now() + Duration::from_secs(1);

        let expired = queue.dismiss_expired(now);
        let expired_ids: Vec<u64> = expired.iter().map(|entry| entry.id).collect();
        assert_eq!(expired_ids, [short]);
        assert!(!queue.active().iter().any(|entry| entry.id == short));
        assert_eq!(queue.history().len(), 1);
        assert_eq!(queue.history()[0].id, short);

        let taken = queue.take(now);
        let taken_messages: Vec<&str> = taken.iter().map(|entry| entry.message.as_str()).collect();
        assert_eq!(taken_messages, ["long", "tail"]);
        assert_eq!(taken[1].id, tail);
        assert_eq!(queue.history().len(), 1);
    }

    #[test]
    fn toast_queue_low_priority_does_not_evict_higher_priority_when_full() {
        let mut queue = ToastQueue::with_max_visible(1);
        queue.push_with_priority("critical", ToastTone::Error, ToastPriority::Critical);
        queue.push_with_priority("low", ToastTone::Info, ToastPriority::Low);
        let active = queue.active();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].message, "critical");
        assert_eq!(active[0].priority, ToastPriority::Critical);

        let mut high_queue = ToastQueue::with_max_visible(2);
        high_queue.push_with_priority("high-1", ToastTone::Warning, ToastPriority::High);
        high_queue.push_with_priority("high-2", ToastTone::Warning, ToastPriority::High);
        high_queue.push_with_priority("normal", ToastTone::Info, ToastPriority::Normal);
        let high_active = high_queue.active();
        let high_messages: Vec<&str> = high_active
            .iter()
            .map(|entry| entry.message.as_str())
            .collect();
        assert_eq!(high_messages, ["high-1", "high-2"]);

        // Equal priority still evicts oldest (FIFO).
        high_queue.push_with_priority("high-3", ToastTone::Warning, ToastPriority::High);
        let high_active = high_queue.active();
        let high_messages: Vec<&str> = high_active
            .iter()
            .map(|entry| entry.message.as_str())
            .collect();
        assert_eq!(high_messages, ["high-2", "high-3"]);

        // Once an entry expires and is dismissed, lower priority can enter.
        let mut expiring = ToastQueue::with_max_visible(1);
        expiring.push_with_actions(
            "short-critical",
            ToastTone::Error,
            Duration::from_millis(5),
            ToastPriority::Critical,
            None,
            None,
        );
        expiring.dismiss_expired(Instant::now() + Duration::from_secs(1));
        expiring.push_with_priority("low-after-expire", ToastTone::Info, ToastPriority::Low);
        assert_eq!(expiring.active().len(), 1);
        assert_eq!(expiring.active()[0].message, "low-after-expire");
    }
}
