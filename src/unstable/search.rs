//! Bounded registry of saved/global searches for hosts (Kagari Studio's
//! cross-project search and "saved queries" pattern, genericized).
//!
//! The registry tracks labels, queries, scopes and usage; *executing* a search
//! is always the host's job (bind to a `TextField`, dispatch to your backend,
//! feed results into your `Table` or `List`). AmeUI keeps the policy: capacity,
//! usage ranking and least-used eviction, so every host gets the same
//! behavior without reimplementing it.
//!
//! Typical flow:
//!
//! ```no_run
//! # use ame_ui::search::{SavedSearchRegistry};
//! let mut queries = SavedSearchRegistry::default();
//! let id = queries.save("Failed builds, last 7 days", "status:failed", "builds");
//! let query = queries.apply(id); // bumps usage
//! let pinned = queries.most_used(5);
//! # let _ = (query, pinned);
//! ```

use crate::wasm_time::Instant;
use std::collections::VecDeque;

/// One saved query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSearch {
    pub id: u64,
    pub label: String,
    pub query: String,
    pub scope: String,
    pub usage: u64,
    pub created_at: Instant,
}

/// Bounded registry with least-used-first eviction at capacity.
#[derive(Debug, Clone)]
pub struct SavedSearchRegistry {
    pub max_entries: usize,
    entries: VecDeque<SavedSearch>,
    next_id: u64,
}

impl SavedSearchRegistry {
    pub const DEFAULT_MAX_ENTRIES: usize = 25;

    pub fn with_capacity(max_entries: usize) -> Self {
        let max_entries = max_entries.clamp(1, 1_000);
        Self {
            max_entries,
            entries: VecDeque::with_capacity(max_entries),
            next_id: 1,
        }
    }

    /// Save a query. Labels may repeat (`"Failed CI · 7d"` bookmarked twice
    /// is allowed); the registry keys by id, not by label.
    pub fn save(
        &mut self,
        label: impl Into<String>,
        query: impl Into<String>,
        scope: impl Into<String>,
    ) -> u64 {
        let label = label.into();
        let query = query.into();
        let scope = scope.into();
        if label.trim().is_empty() || query.trim().is_empty() {
            return 0;
        }
        let limit = self.max_entries.max(1);
        while self.entries.len() >= limit {
            if let Some(index) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(index, entry)| (entry.usage, *index))
                .map(|(index, _)| index)
            {
                self.entries.remove(index);
            } else {
                break;
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push_back(SavedSearch {
            id,
            label,
            query,
            scope,
            usage: 0,
            created_at: Instant::now(),
        });
        id
    }

    /// Return the query string for this id and count one use.
    /// Unknown id returns None.
    pub fn apply(&mut self, id: u64) -> Option<String> {
        let entry = self.entries.iter_mut().find(|entry| entry.id == id)?;
        entry.usage = entry.usage.saturating_add(1);
        Some(entry.query.clone())
    }

    /// Increment the usage counter without returning the query.
    pub fn record_use(&mut self, id: u64) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        entry.usage = entry.usage.saturating_add(1);
        true
    }

    /// Rename a saved query.
    pub fn rename(&mut self, id: u64, label: impl Into<String>) -> bool {
        let label = label.into();
        if label.trim().is_empty() {
            return false;
        }
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        entry.label = label;
        true
    }

    /// Rewrite a saved query's text (keeping usage and id).
    pub fn requery(&mut self, id: u64, query: impl Into<String>) -> bool {
        let query = query.into();
        if query.trim().is_empty() {
            return false;
        }
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        entry.query = query;
        true
    }

    /// Remove one saved query. Returns true if it existed.
    pub fn remove(&mut self, id: u64) -> bool {
        let Some(index) = self.entries.iter().position(|entry| entry.id == id) else {
            return false;
        };
        self.entries.remove(index);
        true
    }

    /// Recency-ordered snapshot (oldest first, ties keep declaration order).
    pub fn searches(&self) -> Vec<SavedSearch> {
        self.entries.iter().cloned().collect()
    }

    /// Top-`limit` saved searches by usage; ties break by most recently created.
    pub fn most_used(&self, limit: usize) -> Vec<SavedSearch> {
        let mut entries: Vec<SavedSearch> = self.entries.iter().cloned().collect();
        entries.sort_by(|a, b| b.usage.cmp(&a.usage).then(b.id.cmp(&a.id)));
        entries.truncate(limit);
        entries
    }

    /// Empty the registry.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for SavedSearchRegistry {
    fn default() -> Self {
        Self::with_capacity(Self::DEFAULT_MAX_ENTRIES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_apply_and_usage_counter() {
        let mut registry = SavedSearchRegistry::default();
        let id = registry.save("name", "status:open", "builds");
        assert_eq!(registry.apply(id).as_deref(), Some("status:open"));
        assert_eq!(registry.apply(id).as_deref(), Some("status:open"));
        let entries = registry.searches();
        assert_eq!(entries[0].usage, 2);
    }

    #[test]
    fn capacity_evicts_least_used() {
        let mut registry = SavedSearchRegistry::with_capacity(2);
        let a = registry.save("A", "a", "s");
        let b = registry.save("B", "b", "s");
        registry.apply(a); // a: 1
        registry.apply(b); // b: 1
        registry.apply(b); // b: 2
        let c = registry.save("C", "c", "s"); // evicts a (least used)
        let entries = registry.searches();
        let labels: Vec<&str> = entries.iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(labels, ["B", "C"]);
        assert_eq!(registry.apply(c).as_deref(), Some("c"));
        assert!(registry.apply(a).is_none());
    }

    #[test]
    fn most_used_orders_by_usage_then_recency() {
        let mut registry = SavedSearchRegistry::default();
        let a = registry.save("A", "a", "s");
        let b = registry.save("B", "b", "s");
        let c = registry.save("C", "c", "s");
        registry.apply(a);
        registry.apply(b);
        registry.apply(c);
        registry.apply(c);
        registry.apply(b);
        let top = registry.most_used(2);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].label, "C");
        assert_eq!(top[1].label, "B");
    }

    #[test]
    fn rename_requery_and_remove() {
        let mut registry = SavedSearchRegistry::default();
        let id = registry.save("old", "status:open", "builds");
        assert!(registry.rename(id, "new"));
        assert!(registry.requery(id, "status:failed"));
        let entry = &registry.searches()[0];
        assert_eq!(entry.label, "new");
        assert_eq!(entry.query, "status:failed");
        assert_eq!(entry.usage, 0, "requery keeps usage history");
        assert!(registry.remove(id));
        assert!(!registry.remove(id));
        assert!(registry.is_empty());
    }

    #[test]
    fn rename_and_requery_reject_blank_text() {
        let mut registry = SavedSearchRegistry::default();
        let id = registry.save("Label", "status:open", "builds");
        assert!(!registry.rename(id, "   "));
        assert!(!registry.requery(id, "\t"));
        let entries = registry.searches();
        assert_eq!(entries[0].label, "Label");
        assert_eq!(entries[0].query, "status:open");
    }

    #[test]
    fn clear_empties_registry() {
        let mut registry = SavedSearchRegistry::default();
        registry.save("A", "a", "s");
        registry.save("B", "b", "s");
        registry.clear();
        assert!(registry.is_empty());
    }
}

/// Latest-wins debouncer with quiet-window semantics. Higher level hosts use
/// it to throttle expensive searches: every `push` supersedes the previous
/// pending value, and `take_due` yields only after `duration` of quiet
/// typing has elapsed — at most one execution per pause.
///
/// The registry is intentionally host-agnostic; nothing here touches the
/// bind or the view tree. The typical flow is: TextField emits `query_changed`
/// on every keystroke → host pushes the query → the next frame/tick calls
/// `take_due` → the host runs its query path once.
/// Latest-wins debouncer with quiet-window semantics.
///
/// This is a thin compatibility wrapper over the canonical
/// [`crate::diff_update::SearchDebouncer`] so the two debounce models cannot drift.
/// The shared model adds `accept` / `flush` / `accepted` / `is_pending` on top
/// of the same latest-wins quiet-window behaviour this API has always offered.
#[derive(Debug, Clone)]
pub struct Debouncer<T>(crate::diff_update::SearchDebouncer<T>);

impl<T> Debouncer<T> {
    /// Creates a debouncer with the given quiet-window.
    /// `Duration::ZERO` degenerates into a straight-through dispatch.
    pub fn new(delay: std::time::Duration) -> Self {
        Self(crate::diff_update::SearchDebouncer::new(delay))
    }

    /// Records a new event. The newest value wins; callers starting a new
    /// burst supersede older queued work.
    pub fn push(&mut self, value: T) {
        let _ = self.0.push(value);
    }

    /// Records an event with an explicit timestamp. Useful in tests and in
    /// hosts driven by an external clock.
    pub fn push_at(&mut self, value: T, at: Instant) {
        let _ = self.0.push_at(value, at);
    }

    /// Returns a reference to the pending value, or `None` when idle.
    pub fn peek(&self) -> Option<&T> {
        self.0.peek()
    }

    /// True when `duration` of quiet time has elapsed since the last push
    /// and the host may take the value.
    pub fn take_due(&mut self) -> Option<T> {
        self.0.accept()
    }

    /// Same semantics as `take_due` with an external clock.
    pub fn take_due_at(&mut self, now: Instant) -> Option<T> {
        self.0.accept_at(now)
    }

    /// Flushes whatever is pending, regardless of the quiet window.
    pub fn take_now(&mut self) -> Option<T> {
        self.0.flush()
    }

    /// Sequence number of the most recent push; monotonically increasing.
    pub fn sequence(&self) -> u64 {
        self.0.sequence()
    }

    /// Quiet window for this debouncer.
    pub fn delay(&self) -> std::time::Duration {
        self.0.quiet()
    }

    /// Drops the pending value without executing it.
    pub fn cancel(&mut self) -> bool {
        self.0.cancel()
    }
}

#[cfg(test)]
mod debounce_tests {
    use super::Debouncer;
    use std::time::{Duration, Instant};

    #[test]
    fn push_replaces_quiet_window_and_latest_wins() {
        let start = Instant::now();
        let mut debouncer = Debouncer::new(Duration::from_millis(100));
        debouncer.push_at("alpha", start);
        debouncer.push_at("beta", start + Duration::from_millis(50));
        debouncer.push_at("gamma", start + Duration::from_millis(75));
        assert_eq!(
            debouncer.take_due_at(start + Duration::from_millis(90)),
            None
        );
        assert_eq!(
            debouncer.take_due_at(start + Duration::from_millis(200)),
            Some("gamma")
        );
        // Second call does not re-emit.
        assert_eq!(
            debouncer.take_due_at(start + Duration::from_millis(300)),
            None
        );
    }

    #[test]
    fn take_now_flushes_immediately_and_cancel_drops() {
        let mut debouncer = Debouncer::new(Duration::from_secs(60));
        debouncer.push(1u32);
        assert_eq!(debouncer.take_now(), Some(1));
        debouncer.push(2u32);
        assert!(debouncer.cancel());
        assert_eq!(debouncer.take_now(), None);
    }

    #[test]
    fn sequence_increments_and_zero_delay_dispatches_immediately() {
        let start = Instant::now();
        let mut debouncer = Debouncer::new(Duration::ZERO);
        assert_eq!(debouncer.sequence(), 0);
        debouncer.push_at("live", start);
        assert_eq!(debouncer.sequence(), 1);
        assert_eq!(debouncer.take_due_at(start), Some("live"));
    }

    #[test]
    fn peek_does_not_consume() {
        let start = Instant::now();
        let mut debouncer = Debouncer::new(Duration::from_millis(50));
        debouncer.push_at("sticky", start);
        assert_eq!(debouncer.peek(), Some(&"sticky"));
        assert!(debouncer.peek().is_some(), "peek must not take the value");
        assert_eq!(debouncer.peek(), Some(&"sticky"));
    }
}
