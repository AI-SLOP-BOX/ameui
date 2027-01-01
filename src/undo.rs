//! Snapshot-based undo and redo history for editing applications.
//!
//! The history is independent of Ame's `State` so applications can choose
//! which model snapshot to store. Use transactions to combine many updates
//! (such as pointer-move events during a drag) into one undo step.

use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
struct Snapshot<T> {
    value: T,
    label: Arc<str>,
    value_estimated_bytes: usize,
    estimated_bytes: usize,
}

/// Bounded undo/redo history for cloneable application snapshots.
///
/// Call [`record`](Self::record) for a single completed edit. For edits that
/// emit many intermediate states, call [`begin_transaction`](Self::begin_transaction),
/// [`update_transaction`](Self::update_transaction), then
/// [`commit_transaction`](Self::commit_transaction). While a transaction is
/// open, undo, redo, and standalone records are rejected. Call
/// [`cancel_transaction`](Self::cancel_transaction) to restore its starting
/// snapshot.
#[derive(Debug, Clone)]
pub struct UndoHistory<T> {
    current: T,
    current_estimated_bytes: usize,
    undo: VecDeque<Snapshot<T>>,
    redo: VecDeque<Snapshot<T>>,
    undo_bytes: usize,
    redo_bytes: usize,
    transaction: Option<Snapshot<T>>,
    last_action_label: Option<Arc<str>>,
    limit: usize,
    byte_budget: Option<usize>,
    estimate_snapshot_bytes: fn(&T) -> usize,
}

impl<T: PartialEq> PartialEq for UndoHistory<T> {
    fn eq(&self, other: &Self) -> bool {
        self.current == other.current
            && self.current_estimated_bytes == other.current_estimated_bytes
            && self.undo == other.undo
            && self.redo == other.redo
            && self.undo_bytes == other.undo_bytes
            && self.redo_bytes == other.redo_bytes
            && self.transaction == other.transaction
            && self.last_action_label == other.last_action_label
            && self.limit == other.limit
            && self.byte_budget == other.byte_budget
    }
}

impl<T: Clone + PartialEq> UndoHistory<T> {
    /// Creates a history with an initial state and a maximum number of undo steps.
    pub fn new(initial: T, limit: usize) -> Self {
        Self {
            current: initial,
            current_estimated_bytes: 0,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            undo_bytes: 0,
            redo_bytes: 0,
            transaction: None,
            last_action_label: None,
            limit,
            byte_budget: None,
            estimate_snapshot_bytes: |_| 0,
        }
    }

    /// Creates a history bounded by both undo-step count and estimated retained
    /// snapshot bytes. The estimator should include the snapshot's owned heap
    /// data; shared allocations may be counted once per snapshot conservatively.
    /// Ame also counts each retained label's UTF-8 bytes. The current live
    /// value is not part of the history budget.
    pub fn with_memory_budget(
        initial: T,
        limit: usize,
        byte_budget: usize,
        estimate_snapshot_bytes: fn(&T) -> usize,
    ) -> Self {
        let current_estimated_bytes = estimate_snapshot_bytes(&initial);
        Self {
            current: initial,
            current_estimated_bytes,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            undo_bytes: 0,
            redo_bytes: 0,
            transaction: None,
            last_action_label: None,
            limit,
            byte_budget: Some(byte_budget),
            estimate_snapshot_bytes,
        }
    }

    /// Returns the current application snapshot.
    pub fn current(&self) -> &T {
        &self.current
    }

    /// Aligns the live value with externally-controlled state without recording
    /// an undo step. A drag host calls this at pointer-down, because the widget
    /// may have changed since the history last observed it; a differing value
    /// invalidates the redo branch just like a normal edit would. Ignored while
    /// an edit transaction is open.
    pub fn set_current(&mut self, next: T) {
        if self.transaction.is_some() || self.current == next {
            return;
        }
        self.clear_redo();
        self.current = next;
        self.current_estimated_bytes = (self.estimate_snapshot_bytes)(&self.current);
        self.last_action_label = None;
    }

    /// Returns whether an edit transaction is open.
    pub fn is_transaction_open(&self) -> bool {
        self.transaction.is_some()
    }

    /// Records one completed edit, storing the previous state for undo.
    /// Returns `false` when a transaction is open or the state did not change.
    /// If the previous snapshot exceeds the configured memory budget, the edit
    /// still becomes current but that undo step is evicted to honor the budget.
    pub fn record(&mut self, label: impl Into<String>, next: T) -> bool {
        if self.transaction.is_some() || self.current == next {
            return false;
        }
        let label: Arc<str> = Arc::from(label.into());
        self.last_action_label = None;
        let estimated_bytes = self.snapshot_bytes(&self.current, &label);
        self.clear_redo();
        self.push_undo(Snapshot {
            value: self.current.clone(),
            value_estimated_bytes: self.current_estimated_bytes,
            estimated_bytes,
            label,
        });
        self.current = next;
        self.current_estimated_bytes = (self.estimate_snapshot_bytes)(&self.current);
        self.last_action_label = None;
        true
    }

    /// Starts a transaction that groups subsequent snapshot updates into one undo step.
    /// Returns `false` if another transaction is already open or its starting
    /// snapshot and label exceed the configured byte budget.
    pub fn begin_transaction(&mut self, label: impl Into<String>) -> bool {
        if self.transaction.is_some() {
            return false;
        }
        let label: Arc<str> = Arc::from(label.into());
        let estimated_bytes = self.snapshot_bytes(&self.current, &label);
        if self
            .byte_budget
            .is_some_and(|budget| estimated_bytes > budget)
        {
            return false;
        }
        self.transaction = Some(Snapshot {
            value: self.current.clone(),
            label,
            value_estimated_bytes: self.current_estimated_bytes,
            estimated_bytes,
        });
        self.trim_history();
        true
    }

    /// Replaces the current snapshot inside an open transaction.
    /// Returns `false` if no transaction is open.
    pub fn update_transaction(&mut self, next: T) -> bool {
        if self.transaction.is_none() {
            return false;
        }
        self.current = next;
        self.current_estimated_bytes = (self.estimate_snapshot_bytes)(&self.current);
        self.last_action_label = None;
        true
    }

    /// Commits an open transaction as one undo step.
    /// Returns `false` if no transaction is open or the state did not change.
    pub fn commit_transaction(&mut self) -> bool {
        let Some(start) = self.transaction.take() else {
            return false;
        };
        if self.current == start.value {
            return false;
        }
        self.last_action_label = None;
        self.clear_redo();
        self.push_undo(start);
        self.last_action_label = None;
        true
    }

    /// Cancels an open transaction and restores its starting snapshot.
    /// Returns `false` if no transaction is open.
    pub fn cancel_transaction(&mut self) -> bool {
        let Some(start) = self.transaction.take() else {
            return false;
        };
        self.current = start.value;
        self.current_estimated_bytes = start.value_estimated_bytes;
        self.last_action_label = None;
        true
    }

    /// Restores the previous snapshot and returns its edit label.
    pub fn undo(&mut self) -> Option<&str> {
        if self.transaction.is_some() {
            return None;
        }
        let previous = self.undo.pop_back()?;
        self.last_action_label = Some(Arc::clone(&previous.label));
        self.undo_bytes = self.undo_bytes.saturating_sub(previous.estimated_bytes);
        let redo_label = Arc::clone(&previous.label);
        let redo_bytes = self.snapshot_bytes(&self.current, &redo_label);
        self.redo.push_back(Snapshot {
            value: self.current.clone(),
            label: redo_label,
            value_estimated_bytes: self.current_estimated_bytes,
            estimated_bytes: redo_bytes,
        });
        self.redo_bytes = self.redo_bytes.saturating_add(redo_bytes);
        self.current = previous.value;
        self.current_estimated_bytes = previous.value_estimated_bytes;
        self.trim_history();
        self.last_action_label.as_deref()
    }

    /// Reapplies the next snapshot and returns its edit label.
    pub fn redo(&mut self) -> Option<&str> {
        if self.transaction.is_some() {
            return None;
        }
        let next = self.redo.pop_back()?;
        self.last_action_label = Some(Arc::clone(&next.label));
        self.redo_bytes = self.redo_bytes.saturating_sub(next.estimated_bytes);
        let undo_label = Arc::clone(&next.label);
        let undo_bytes = self.snapshot_bytes(&self.current, &undo_label);
        self.undo.push_back(Snapshot {
            value: self.current.clone(),
            label: undo_label,
            value_estimated_bytes: self.current_estimated_bytes,
            estimated_bytes: undo_bytes,
        });
        self.undo_bytes = self.undo_bytes.saturating_add(undo_bytes);
        self.current = next.value;
        self.current_estimated_bytes = next.value_estimated_bytes;
        self.trim_history();
        self.last_action_label.as_deref()
    }

    /// Returns the label of the next undo operation, if any.
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.back().map(|snapshot| snapshot.label.as_ref())
    }

    /// Returns the label of the next redo operation, if any.
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.back().map(|snapshot| snapshot.label.as_ref())
    }

    /// Returns the number of retained undo steps.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Returns the number of retained redo steps.
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// Returns the configured retained-history budget, if this history is
    /// memory bounded. The live current value is excluded from this budget.
    pub fn memory_budget_bytes(&self) -> Option<usize> {
        self.byte_budget
    }

    /// Returns the caller-estimated size of the live current snapshot. It is
    /// reported separately because the history budget covers only undo, redo,
    /// and an open transaction.
    pub fn current_estimated_bytes(&self) -> usize {
        self.current_estimated_bytes
    }

    /// Estimated bytes retained by undo, redo, and an open transaction.
    pub fn retained_history_bytes(&self) -> usize {
        let last_action_label_bytes = self.last_action_label.as_ref().map_or(0, |label| {
            let retained_by_snapshot = self
                .undo
                .iter()
                .chain(self.redo.iter())
                .chain(self.transaction.iter())
                .any(|snapshot| Arc::ptr_eq(&snapshot.label, label));
            if retained_by_snapshot { 0 } else { label.len() }
        });
        self.undo_bytes
            .saturating_add(self.redo_bytes)
            .saturating_add(
                self.transaction
                    .as_ref()
                    .map_or(0, |snapshot| snapshot.estimated_bytes),
            )
            .saturating_add(last_action_label_bytes)
    }

    fn snapshot_bytes(&self, value: &T, label: &str) -> usize {
        (self.estimate_snapshot_bytes)(value).saturating_add(label.len())
    }

    fn push_undo(&mut self, snapshot: Snapshot<T>) {
        if self.limit == 0 {
            return;
        }
        self.undo_bytes = self.undo_bytes.saturating_add(snapshot.estimated_bytes);
        self.undo.push_back(snapshot);
        self.trim_history();
    }

    fn clear_redo(&mut self) {
        self.redo.clear();
        self.redo_bytes = 0;
    }

    fn trim_history(&mut self) {
        while self.undo.len() > self.limit {
            if let Some(snapshot) = self.undo.pop_front() {
                self.undo_bytes = self.undo_bytes.saturating_sub(snapshot.estimated_bytes);
            }
        }
        while let Some(budget) = self.byte_budget {
            if self.retained_history_bytes() <= budget {
                break;
            }
            // Preserve the newest undo steps first. Redo is discarded before
            // undo so crossing the budget does not unexpectedly erase recent edits.
            if let Some(snapshot) = self.redo.pop_front() {
                self.redo_bytes = self.redo_bytes.saturating_sub(snapshot.estimated_bytes);
            } else if let Some(snapshot) = self.undo.pop_front() {
                self.undo_bytes = self.undo_bytes.saturating_sub(snapshot.estimated_bytes);
            } else {
                break;
            }
        }
    }
}

#[derive(Debug, Clone)]
enum CrdtUndoAction {
    Delete(crate::crdt_text::OpId),
    Undelete(crate::crdt_text::OpId),
}

/// Collaborative text history wrapper pairing [`UndoHistory`] with [`crate::crdt_text::CrdtText`].
#[derive(Debug, Clone)]
pub struct CrdtUndoDocument {
    crdt: crate::crdt_text::CrdtText,
    history: UndoHistory<String>,
    undo_ops: VecDeque<Vec<CrdtUndoAction>>,
}

impl CrdtUndoDocument {
    pub fn new(client_id: u64, max_undo: usize) -> Self {
        let crdt = crate::crdt_text::CrdtText::new(client_id);
        let history = UndoHistory::new(crdt.text(), max_undo);
        Self {
            crdt,
            history,
            undo_ops: VecDeque::new(),
        }
    }

    pub fn insert_char(&mut self, index: usize, ch: char) -> crate::crdt_text::TextOp {
        let before = self.crdt.visible_ids();
        let op = self.crdt.insert_at(index, ch);
        self.record_visible_change("insert", &before);
        op
    }

    pub fn apply_remote(&mut self, op: &crate::crdt_text::TextOp) {
        let before = self.crdt.visible_ids();
        self.crdt.apply(op);
        self.record_visible_change("remote", &before);
    }

    fn record_visible_change(&mut self, label: &str, before: &[crate::crdt_text::OpId]) {
        if !self.history.record(label, self.crdt.text()) {
            return;
        }
        let after = self.crdt.visible_ids();
        let mut actions = Vec::new();
        for id in &after {
            if !before.contains(id) {
                actions.push(CrdtUndoAction::Delete(*id));
            }
        }
        for id in before {
            if !after.contains(id) {
                actions.push(CrdtUndoAction::Undelete(*id));
            }
        }
        self.undo_ops.push_back(actions);
        self.sync_undo_ops_bound();
    }

    pub fn text(&self) -> String {
        self.crdt.text()
    }

    pub fn undo(&mut self) -> Option<&str> {
        let _ = self.history.undo()?;
        if let Some(actions) = self.undo_ops.pop_back() {
            for action in actions.into_iter().rev() {
                match action {
                    CrdtUndoAction::Delete(target) => {
                        self.crdt
                            .apply(&crate::crdt_text::TextOp::Delete { target });
                    }
                    CrdtUndoAction::Undelete(target) => {
                        self.crdt.undelete(target);
                    }
                }
            }
        }
        // Keep the undo snapshot aligned with the live CRDT text even when
        // out-of-order pending inserts or interleaved remote ops resolved.
        let label = self.history.last_action_label.clone();
        self.history.set_current(self.crdt.text());
        self.history.last_action_label = label;
        self.history.last_action_label.as_deref()
    }

    pub fn snapshot_text(&self) -> &str {
        self.history.current()
    }

    fn sync_undo_ops_bound(&mut self) {
        while self.undo_ops.len() > self.history.undo_len() {
            self.undo_ops.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::UndoHistory;

    #[test]
    fn record_undo_redo_and_branching() {
        let mut history = UndoHistory::new(vec![1], 10);
        assert!(history.record("Add item", vec![1, 2]));
        assert_eq!(history.undo_label(), Some("Add item"));
        assert_eq!(history.undo(), Some("Add item"));
        assert_eq!(history.current(), &vec![1]);
        assert_eq!(history.redo(), Some("Add item"));
        assert_eq!(history.current(), &vec![1, 2]);

        assert!(history.undo().is_some());
        assert!(history.record("Replace item", vec![3]));
        assert_eq!(history.redo_len(), 0);
        assert_eq!(history.current(), &vec![3]);
    }

    #[test]
    fn set_current_aligns_live_value_without_recording_an_undo_step() {
        let mut history = UndoHistory::new(0, 4);
        assert!(history.record("one", 1));
        assert!(history.record("two", 2));
        assert!(history.undo().is_some());
        assert_eq!(history.current(), &1);
        assert_eq!(history.undo_len(), 1);
        assert_eq!(history.redo_len(), 1);

        history.set_current(7);
        assert_eq!(history.current(), &7, "external value is adopted");
        assert_eq!(history.undo_len(), 1, "no entry was recorded");
        assert_eq!(history.redo_len(), 0, "stale redo branch is invalidated");

        assert!(history.begin_transaction("drag"));
        history.set_current(9);
        assert_eq!(history.current(), &7, "sync is ignored mid-transaction");
        assert!(history.cancel_transaction());
    }

    #[test]
    fn transaction_groups_many_updates_and_can_cancel() {
        let mut history = UndoHistory::new((0, 0), 10);
        assert!(history.begin_transaction("Move selection"));
        assert!(history.update_transaction((2, 3)));
        assert!(history.update_transaction((4, 6)));
        assert_eq!(history.undo_len(), 0);
        assert!(history.commit_transaction());
        assert_eq!(history.undo_len(), 1);
        assert_eq!(history.undo(), Some("Move selection"));
        assert_eq!(history.current(), &(0, 0));

        assert!(history.begin_transaction("Temporary move"));
        assert!(history.update_transaction((9, 9)));
        assert!(history.cancel_transaction());
        assert_eq!(history.current(), &(0, 0));
    }

    #[test]
    fn history_is_bounded_and_noop_edits_are_ignored() {
        let mut history = UndoHistory::new(0, 2);
        assert!(!history.record("No change", 0));
        assert!(history.record("one", 1));
        assert!(history.record("two", 2));
        assert!(history.record("three", 3));
        assert_eq!(history.undo_len(), 2);
        assert_eq!(history.undo(), Some("three"));
        assert_eq!(history.current(), &2);
        assert_eq!(history.undo(), Some("two"));
        assert_eq!(history.current(), &1);
        assert_eq!(history.undo(), None);
    }

    #[test]
    fn memory_budget_bounds_undo_and_redo_snapshots() {
        let mut history = UndoHistory::with_memory_budget(vec![0], 10, 4, |value| value.len());
        assert_eq!(history.memory_budget_bytes(), Some(4));
        assert_eq!(history.current_estimated_bytes(), 1);
        assert!(history.record("A", vec![0, 1]));
        assert!(history.record("B", vec![0, 1, 2]));
        assert_eq!(history.retained_history_bytes(), 3);

        assert_eq!(history.undo(), Some("B"));
        assert_eq!(history.retained_history_bytes(), 4);
        assert_eq!(history.current(), &vec![0, 1]);
        assert_eq!(history.current_estimated_bytes(), 2);
        assert_eq!(history.redo(), Some("B"));
        assert_eq!(history.retained_history_bytes(), 3);
        assert_eq!(history.current(), &vec![0, 1, 2]);
        assert_eq!(history.current_estimated_bytes(), 3);
    }

    #[test]
    fn memory_pressure_evicts_redo_before_older_undo_snapshots() {
        let mut history = UndoHistory::with_memory_budget(vec![0], 10, 9, |value| value.len());
        assert!(history.record("A", vec![0, 1]));
        assert!(history.record("B", vec![0, 1, 2]));
        assert!(history.record("C", vec![0; 20]));
        assert_eq!(history.retained_history_bytes(), 9);

        // Undoing C would retain a large redo snapshot for the 20-byte current
        // value. The budget must discard that redo snapshot before older undo.
        assert_eq!(history.undo(), Some("C"));
        assert_eq!(history.current(), &vec![0, 1, 2]);
        assert_eq!(history.redo_len(), 0);
        assert_eq!(history.undo_len(), 2);
        assert_eq!(history.undo(), Some("B"));
        assert_eq!(history.current(), &vec![0, 1]);
    }

    #[test]
    fn memory_budget_applies_to_transactions_and_rejects_oversized_starts() {
        let mut history = UndoHistory::with_memory_budget(vec![0], 10, 3, |value| value.len());
        assert!(history.begin_transaction("E"));
        assert!(history.update_transaction(vec![0, 1, 2]));
        assert!(history.commit_transaction());
        assert_eq!(history.undo_len(), 1);
        assert_eq!(history.retained_history_bytes(), 2);

        let mut oversized = UndoHistory::with_memory_budget(vec![0; 4], 10, 3, |value| value.len());
        assert!(!oversized.begin_transaction("Too large to retain"));
        assert_eq!(oversized.retained_history_bytes(), 0);
    }

    #[test]
    fn an_oversized_undo_snapshot_is_evicted_to_keep_the_budget() {
        let mut history = UndoHistory::with_memory_budget(vec![0; 4], 10, 3, |value| value.len());
        assert!(history.record("Replace large document", vec![1]));
        assert_eq!(history.current(), &vec![1]);
        assert_eq!(history.undo_len(), 0);
        assert_eq!(history.retained_history_bytes(), 0);
    }

    #[test]
    fn label_allocations_are_included_in_memory_budget() {
        let mut history = UndoHistory::with_memory_budget(vec![0], 10, 5, |value| value.len());
        assert!(history.record("a very long edit label", vec![1]));
        assert_eq!(history.current(), &vec![1]);
        assert_eq!(history.undo_len(), 0);
        assert_eq!(history.retained_history_bytes(), 0);

        assert!(history.record("x", vec![1, 2]));
        assert!(history.retained_history_bytes() <= 5);
        assert_eq!(history.undo_len(), 1);
    }

    #[test]
    fn transaction_label_is_checked_before_opening_history_snapshot() {
        let mut history = UndoHistory::with_memory_budget(vec![0], 10, 3, |value| value.len());
        assert!(!history.begin_transaction("label too long"));
        assert!(!history.is_transaction_open());
        assert_eq!(history.retained_history_bytes(), 0);
    }

    #[test]
    fn last_action_label_stays_accounted_when_redo_is_evicted() {
        let mut history = UndoHistory::with_memory_budget(vec![0], 10, 2, |value| value.len());
        assert!(history.record("A", vec![0, 1]));
        assert_eq!(history.undo(), Some("A"));
        assert_eq!(history.redo_len(), 0);
        assert_eq!(history.retained_history_bytes(), 1);
        assert!(history.retained_history_bytes() <= history.memory_budget_bytes().unwrap());
    }

    #[test]
    fn crdt_undo_document_tracks_local_and_remote_edits() {
        let mut doc_a = crate::undo::CrdtUndoDocument::new(1, 16);
        let mut doc_b = crate::undo::CrdtUndoDocument::new(2, 16);
        let op_a = doc_a.insert_char(0, 'A');
        let op_b = doc_b.insert_char(0, 'B');
        doc_a.apply_remote(&op_b);
        doc_b.apply_remote(&op_a);
        assert_eq!(doc_a.text(), doc_b.text());
        assert_eq!(doc_a.undo(), Some("remote"));
        assert_eq!(doc_a.text(), doc_a.snapshot_text());
        assert_eq!(doc_a.text(), "A");
    }

    #[test]
    fn crdt_undo_updates_live_text_and_subsequent_edits() {
        let mut doc = crate::undo::CrdtUndoDocument::new(1, 16);
        doc.insert_char(0, 'A');
        assert_eq!(doc.text(), "A");
        assert_eq!(doc.undo(), Some("insert"));
        assert_eq!(doc.text(), "");
        assert_eq!(doc.snapshot_text(), "");
        doc.insert_char(0, 'B');
        assert_eq!(doc.text(), "B");
        assert_eq!(doc.snapshot_text(), "B");
    }

    #[test]
    fn crdt_undo_removes_characters_resolved_from_pending_inserts() {
        let mut peer = crate::crdt_text::CrdtText::new(1);
        let mut doc = crate::undo::CrdtUndoDocument::new(2, 16);
        let parent = peer.insert_at(0, 'A');
        let child = peer.insert_at(1, 'B');
        doc.apply_remote(&child);
        doc.apply_remote(&parent);
        assert_eq!(doc.text(), "AB");
        assert_eq!(doc.snapshot_text(), "AB");
        assert_eq!(doc.undo(), Some("remote"));
        assert_eq!(doc.text(), "", "undo must also remove resolved pending child");
        assert_eq!(doc.snapshot_text(), doc.text());
    }

    #[test]
    fn crdt_undo_reverses_remote_delete_and_keeps_snapshot_in_sync() {
        let mut doc = crate::undo::CrdtUndoDocument::new(1, 16);
        let crate::crdt_text::TextOp::Insert { id, .. } = doc.insert_char(0, 'A') else {
            unreachable!()
        };
        doc.apply_remote(&crate::crdt_text::TextOp::Delete { target: id });
        assert_eq!(doc.text(), "");
        assert_eq!(doc.snapshot_text(), "");
        assert_eq!(doc.undo(), Some("remote"));
        assert_eq!(doc.text(), "A");
        assert_eq!(doc.snapshot_text(), doc.text());
    }
}
