//! Drag/scrub undo coalescing policy (REQ-462).
//!
//! A slider or drag-value emits a value on every pointer-move step — dozens or
//! hundreds of them per gesture. Recording each one as its own undo entry makes
//! a single drag require dozens of `undo` calls to reverse. This module holds
//! the pure policy that folds one gesture into exactly ONE undo entry:
//!
//! - `begin_drag(key)` opens a transaction for a binding.
//! - `update(key, value)` refreshes the gesture's latest value; it never
//!   produces an entry on its own.
//! - `end_drag(key)` commits a single [`CoalescedEntry`] carrying the value the
//!   gesture started from (`before`) and the value it ended on (`after`).
//! - `cancel_drag(key)` drops the in-flight gesture without committing.
//!
//! The coordinator is keyed by binding name and is entirely deterministic:
//! entries are returned in release order, and the in-flight map is never
//! iterated for output. The `before` value is the first value observed for a
//! drag (callers make that first `update` at pointer-down with the pre-drag
//! value); later updates only move `after`.
//!
//! This is the pure policy slice only. The `undo.rs` runtime, the `Slider` /
//! `DragValue` pointer handlers, and the `coalesce` DSL flag are all pending, so
//! nothing in the widget tree consults this coordinator yet — only the tests
//! below do.
#![allow(dead_code)] // undo-runtime / Slider wiring pending; tests consume this today

use std::collections::HashMap;

/// The single undo entry produced by one completed drag.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CoalescedEntry<V> {
    /// Binding name the drag operated on.
    pub(crate) key: String,
    /// Value at drag start (what one `undo` restores).
    pub(crate) before: V,
    /// Value at release (what one `redo` reapplies).
    pub(crate) after: V,
}

/// One open drag gesture. `values` stays `None` until the first `update`, which
/// establishes both the baseline and the latest value.
#[derive(Debug, Clone, PartialEq)]
struct DragTxn<V> {
    values: Option<(V, V)>,
}

/// Keyed coordinator that collapses many updates per gesture into one commit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct UndoCoalescer<V> {
    active: HashMap<String, DragTxn<V>>,
    committed: Vec<CoalescedEntry<V>>,
}

impl<V> Default for UndoCoalescer<V> {
    fn default() -> Self {
        Self {
            active: HashMap::new(),
            committed: Vec::new(),
        }
    }
}

impl<V> UndoCoalescer<V> {
    /// Creates an empty coordinator.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Whether `key` currently has an open drag.
    pub(crate) fn is_dragging(&self, key: &str) -> bool {
        self.active.contains_key(key)
    }

    /// Number of currently open drags (useful for assertions on independence).
    pub(crate) fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Committed entries so far, in release order.
    pub(crate) fn entries(&self) -> &[CoalescedEntry<V>] {
        &self.committed
    }

    /// Drains committed entries, e.g. to hand them to an undo runtime later.
    pub(crate) fn take_entries(&mut self) -> Vec<CoalescedEntry<V>> {
        std::mem::take(&mut self.committed)
    }
}

impl<V: Clone> UndoCoalescer<V> {
    /// Opens a drag transaction for `key`. A duplicate `begin` for a key that
    /// is already dragging is a no-op and returns `false`.
    pub(crate) fn begin_drag(&mut self, key: impl Into<String>) -> bool {
        let key = key.into();
        if self.active.contains_key(&key) {
            return false;
        }
        self.active.insert(key, DragTxn { values: None });
        true
    }

    /// Records the latest value for an open drag. The first `update` fixes the
    /// gesture's `before` value; every later one only advances `after`. Returns
    /// `false` when `key` has no open drag (updates outside a drag are ignored).
    pub(crate) fn update(&mut self, key: &str, value: V) -> bool {
        let Some(txn) = self.active.get_mut(key) else {
            return false;
        };
        match &mut txn.values {
            Some((_, latest)) => *latest = value,
            None => txn.values = Some((value.clone(), value)),
        }
        true
    }

    /// Closes the drag and commits exactly one entry, or `None` if there was no
    /// open drag or no value was ever observed. The committed entry is also
    /// appended to the coordinator's log in release order.
    pub(crate) fn end_drag(&mut self, key: &str) -> Option<CoalescedEntry<V>> {
        let txn = self.active.remove(key)?;
        let (before, after) = txn.values?;
        let entry = CoalescedEntry {
            key: key.to_owned(),
            before,
            after,
        };
        self.committed.push(entry.clone());
        Some(entry)
    }

    /// Drops the in-flight drag for `key` without committing anything. Returns
    /// `true` when a drag was actually discarded.
    pub(crate) fn cancel_drag(&mut self, key: &str) -> bool {
        self.active.remove(key).is_some()
    }

    /// Drops every in-flight drag without committing anything.
    pub(crate) fn cancel_all(&mut self) {
        self.active.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-462): five value updates during one drag commit exactly ONE
    /// entry, whose `before` is the first observed value and whose `after` is
    /// the last — a single `undo` therefore restores the pre-drag value.
    #[test]
    fn many_updates_produce_one_commit_with_correct_before_after() {
        let mut c = UndoCoalescer::new();
        assert!(c.begin_drag("opacity"));
        assert!(c.is_dragging("opacity"));

        // Pointer-down fixes the baseline; four more steps drag the value up.
        for value in [10, 20, 30, 40, 50] {
            assert!(c.update("opacity", value));
        }

        let entry = c.end_drag("opacity").expect("release commits one entry");
        assert_eq!(entry.key, "opacity");
        assert_eq!(entry.before, 10, "first observed value is the undo target");
        assert_eq!(entry.after, 50, "last observed value is the redo target");

        assert_eq!(
            c.entries().len(),
            1,
            "no intermediate update added an entry"
        );
        assert_eq!(c.entries(), &[entry]);
        assert!(!c.is_dragging("opacity"));
        assert_eq!(
            c.end_drag("opacity"),
            None,
            "releasing with no open drag commits nothing"
        );
    }

    /// PIN (REQ-462): drags on the same binding at different times produce
    /// separate entries, each carrying its own before/after pair.
    #[test]
    fn separate_drags_produce_separate_entries() {
        let mut c = UndoCoalescer::new();

        c.begin_drag("x");
        c.update("x", 0);
        c.update("x", 1);
        c.end_drag("x");

        c.begin_drag("x");
        c.update("x", 1);
        c.update("x", 9);
        c.end_drag("x");

        let entries = c.entries();
        assert_eq!(entries.len(), 2, "each drag is its own undo step");
        assert_eq!(entries[0].before, 0);
        assert_eq!(entries[0].after, 1);
        assert_eq!(entries[1].before, 1);
        assert_eq!(entries[1].after, 9);
    }

    /// PIN (REQ-462): drags on different bindings are independent and keep
    /// their identity; duplicate begins do not open a second transaction.
    #[test]
    fn concurrent_drags_are_keyed_independently() {
        let mut c = UndoCoalescer::new();
        assert!(c.begin_drag("a"));
        assert!(c.begin_drag("b"));
        assert!(!c.begin_drag("a"), "duplicate begin is a no-op");
        assert_eq!(c.active_count(), 2);

        c.update("a", 1);
        c.update("a", 2);
        c.update("b", 7);
        assert!(!c.update("missing", 99), "updates need an open drag");

        let a = c.end_drag("a").expect("a commits");
        let b = c.end_drag("b").expect("b commits");
        assert_eq!((a.key.as_str(), a.before, a.after), ("a", 1, 2));
        assert_eq!((b.key.as_str(), b.before, b.after), ("b", 7, 7));
        assert_eq!(c.entries().len(), 2);
    }

    /// PIN (REQ-462): cancelling a drag discards all its updates and emits no
    /// entry, so the binding keeps its pre-drag value for undo purposes.
    #[test]
    fn cancel_drops_changes_without_committing() {
        let mut c = UndoCoalescer::new();
        c.begin_drag("width");
        c.update("width", 10);
        c.update("width", 99);

        assert!(c.cancel_drag("width"));
        assert!(!c.is_dragging("width"));
        assert!(c.entries().is_empty(), "a cancelled drag must not commit");
        assert_eq!(c.end_drag("width"), None, "nothing left to release");
        assert!(!c.cancel_drag("width"), "cancelling twice is a no-op");

        // A fresh drag after a cancel still commits normally.
        c.begin_drag("width");
        c.update("width", 10);
        c.update("width", 12);
        assert_eq!(c.end_drag("width").unwrap().after, 12);
        assert_eq!(c.entries().len(), 1);
    }

    /// PIN (REQ-462): `cancel_all` drops every open gesture at once (e.g. when
    /// a window loses focus mid-drag) without emitting entries.
    #[test]
    fn cancel_all_drops_every_open_drag() {
        let mut c = UndoCoalescer::new();
        c.begin_drag("a");
        c.begin_drag("b");
        c.update("a", 1);
        c.update("b", 2);

        c.cancel_all();
        assert_eq!(c.active_count(), 0);
        assert!(c.entries().is_empty());
    }

    /// PIN (REQ-462): committed entries can be drained for the undo runtime.
    #[test]
    fn take_entries_drains_the_log() {
        let mut c = UndoCoalescer::new();
        c.begin_drag("k");
        c.update("k", 1);
        c.update("k", 3);
        c.end_drag("k");

        let taken = c.take_entries();
        assert_eq!(taken.len(), 1);
        assert_eq!((taken[0].before, taken[0].after), (1, 3));
        assert!(c.entries().is_empty());
    }
}
