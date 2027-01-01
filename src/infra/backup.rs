//! Bounded, host-owned backup/version history for applications (the Kagari
//! Studio snapshot model, genericized).
//!
//! AmeUI deliberately does not snapshot your in-memory state — hosts own the
//! bytes. This module owns the *policy* around backups so every host gets the
//! same contracts for free: bounded capacity with FIFO eviction, lifecycle
//! states with notes, a retention budget by bytes, and counts for badge UIs.
//!
//! Typical host flow (Ame runtime also exposes these on `AmeRuntime`):
//!
//! ```no_run
//! # use ame_ui::backup::{BackupHistory, BackupTrigger, BackupState};
//! let mut history = BackupHistory::default();
//! let id = history.record("Auto-save · every 60s", BackupTrigger::AutoSave, 245_760);
//! history.mark(id, BackupState::Completed, None);
//! let pruned = history.prune_to_budget(512 * 1024 * 1024); // drop oldest under budget
//! # let _ = pruned;
//! ```

use crate::wasm_time::Instant;
use std::collections::VecDeque;

/// How the backup was triggered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupTrigger {
    Manual,
    AutoSave,
    Scheduled,
    /// Safety copy taken before a destructive or restorative operation.
    PreRestore,
}

/// Lifecycle of one snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupState {
    Pending,
    Verifying,
    Completed,
    Failed,
}

/// One snapshot entry in the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSnapshot {
    pub id: u64,
    pub label: String,
    pub trigger: BackupTrigger,
    pub state: BackupState,
    pub size_bytes: u64,
    pub note: Option<String>,
    pub created_at: Instant,
}

impl BackupSnapshot {
    /// Whether the entry is still in flight (Pending or Verifying).
    pub fn is_in_flight(&self) -> bool {
        matches!(self.state, BackupState::Pending | BackupState::Verifying)
    }
}

/// Bounded FIFO history of snapshots. Oldest completed/failed entries are
/// evicted first at capacity; in-flight entries are never evicted.
#[derive(Debug, Clone)]
pub struct BackupHistory {
    pub max_entries: usize,
    entries: VecDeque<BackupSnapshot>,
    next_id: u64,
}

impl BackupHistory {
    pub const DEFAULT_MAX_ENTRIES: usize = 50;

    pub fn with_capacity(max_entries: usize) -> Self {
        let max_entries = max_entries.clamp(1, 10_000);
        Self {
            max_entries,
            entries: VecDeque::with_capacity(max_entries),
            next_id: 1,
        }
    }

    /// Record a new snapshot intent. Returns its id; state starts Pending.
    pub fn record(
        &mut self,
        label: impl Into<String>,
        trigger: BackupTrigger,
        size_bytes: u64,
    ) -> u64 {
        // Evict the oldest terminal entry when at capacity; in-flight entries
        // are never evicted because the host still owns work that must finish.
        while self.entries.len() >= self.max_entries {
            let Some(index) = self.entries.iter().position(|entry| !entry.is_in_flight()) else {
                break;
            };
            self.entries.remove(index);
        }
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push_back(BackupSnapshot {
            id,
            label: label.into(),
            trigger,
            state: BackupState::Pending,
            size_bytes,
            note: None,
            created_at: Instant::now(),
        });
        id
    }

    /// Transition an entry. Unknown ids return false.
    pub fn mark(&mut self, id: u64, state: BackupState, note: Option<String>) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        entry.state = state;
        entry.note = note;
        true
    }

    /// Most recent successfully completed snapshot, if any.
    pub fn latest_successful(&self) -> Option<&BackupSnapshot> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.state == BackupState::Completed)
    }

    /// Recency-ordered snapshot of the history (oldest first).
    pub fn snapshots(&self) -> Vec<BackupSnapshot> {
        self.entries.iter().cloned().collect()
    }

    /// `[pending, verifying, completed, failed]` for badge UIs.
    pub fn counts(&self) -> [usize; 4] {
        let mut counts = [0; 4];
        for entry in &self.entries {
            match entry.state {
                BackupState::Pending => counts[0] += 1,
                BackupState::Verifying => counts[1] += 1,
                BackupState::Completed => counts[2] += 1,
                BackupState::Failed => counts[3] += 1,
            }
        }
        counts
    }

    /// Number of retained entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Total bytes across all retained snapshots (including in-flight ones).
    pub fn total_bytes(&self) -> u64 {
        self.entries
            .iter()
            .fold(0u64, |acc, entry| acc.saturating_add(entry.size_bytes))
    }

    /// Most recent completed [`BackupTrigger::PreRestore`] safety snapshot.
    pub fn latest_pre_restore(&self) -> Option<&BackupSnapshot> {
        self.entries.iter().rev().find(|entry| {
            entry.trigger == BackupTrigger::PreRestore && entry.state == BackupState::Completed
        })
    }

    /// Remove a terminal snapshot by id. Returns `None` if missing or still in flight.
    pub fn remove_terminal(&mut self, id: u64) -> Option<BackupSnapshot> {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.id == id && !entry.is_in_flight())?;
        self.entries.remove(index)
    }

    /// Drop oldest terminal entries until total size of everything kept fits
    /// within `max_bytes`. In-flight entries are never pruned. Returns the
    /// evicted entries (for hosts that also delete their backing stores).
    pub fn prune_to_budget(&mut self, max_bytes: u64) -> Vec<BackupSnapshot> {
        let total: u128 = self
            .entries
            .iter()
            .map(|entry| u128::from(entry.size_bytes))
            .sum();
        let budget = u128::from(max_bytes);
        if total <= budget {
            return Vec::new();
        }
        let mut to_drop = Vec::new();
        let mut overflow = total.saturating_sub(budget);
        for entry in self.entries.iter() {
            if overflow == 0 {
                break;
            }
            if entry.is_in_flight() {
                continue;
            }
            overflow = overflow.saturating_sub(u128::from(entry.size_bytes));
            to_drop.push(entry.id);
        }
        to_drop.sort_unstable();
        let mut evicted = Vec::new();
        for id in to_drop {
            if let Some(index) = self.entries.iter().position(|entry| entry.id == id) {
                evicted.push(self.entries.remove(index).expect("position checked"));
            }
        }
        evicted
    }

    /// Drop every retained entry (hosts that only need pending cleanup).
    /// In-flight entries are kept and returned to... actually kept, not returned.
    pub fn clear_completed(&mut self) -> Vec<BackupSnapshot> {
        let mut cleared = Vec::new();
        let mut kept = VecDeque::new();
        for entry in self.entries.drain(..) {
            if entry.is_in_flight() {
                kept.push_back(entry);
            } else {
                cleared.push(entry);
            }
        }
        self.entries = kept;
        cleared
    }
}

impl Default for BackupHistory {
    fn default() -> Self {
        Self::with_capacity(Self::DEFAULT_MAX_ENTRIES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_and_mark_transitions() {
        let mut history = BackupHistory::default();
        let id = history.record("snap", BackupTrigger::Manual, 100);
        assert_eq!(history.counts(), [1, 0, 0, 0]);
        assert!(history.mark(id, BackupState::Verifying, None));
        assert_eq!(history.counts(), [0, 1, 0, 0]);
        assert!(history.mark(id, BackupState::Completed, Some("ok".to_owned())));
        assert_eq!(history.counts(), [0, 0, 1, 0]);
        assert!(!history.mark(id + 99, BackupState::Failed, None));
    }

    #[test]
    fn capacity_evicts_oldest_terminal_never_in_flight() {
        let mut history = BackupHistory::with_capacity(2);
        let first = history.record("first", BackupTrigger::Manual, 10);
        history.mark(first, BackupState::Completed, None);
        let _in_flight = history.record("second", BackupTrigger::AutoSave, 10);
        // History holds [Completed first, Pending second]; adding third evicts
        // the oldest Completed — never the Pending one.
        let _third = history.record("third", BackupTrigger::AutoSave, 10);
        let snapshots = history.snapshots();
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots[0].label, "second");
        assert_eq!(snapshots[1].label, "third");
    }

    #[test]
    fn prune_to_budget_drops_oldest_completed() {
        let mut history = BackupHistory::default();
        for index in 0..4 {
            let id = history.record(format!("snap {index}"), BackupTrigger::AutoSave, 100);
            history.mark(id, BackupState::Completed, None);
        }
        // Budget 200 fits at most two recent; two oldest evicted.
        let evicted = history.prune_to_budget(200);
        let labels: Vec<&str> = evicted.iter().map(|entry| entry.label.as_str()).collect();
        assert_eq!(labels, ["snap 0", "snap 1"]);
        assert_eq!(history.snapshots().len(), 2);
    }

    #[test]
    fn prune_to_budget_never_prunes_in_flight() {
        let mut history = BackupHistory::default();
        let old = history.record("old", BackupTrigger::Manual, 9000);
        history.mark(old, BackupState::Completed, None);
        let _pending = history.record("in flight", BackupTrigger::AutoSave, 9000);
        let evicted = history.prune_to_budget(100);
        assert_eq!(evicted.len(), 1);
        assert_eq!(evicted[0].label, "old");
        assert_eq!(history.snapshots().len(), 1);
        assert_eq!(history.snapshots()[0].label, "in flight");
    }

    #[test]
    fn latest_successful_ignores_failures() {
        let mut history = BackupHistory::default();
        let ok = history.record("good", BackupTrigger::Manual, 10);
        history.mark(ok, BackupState::Completed, None);
        let bad = history.record("bad", BackupTrigger::Manual, 10);
        history.mark(bad, BackupState::Failed, Some("io".to_owned()));
        assert_eq!(
            history
                .latest_successful()
                .map(|entry| entry.label.as_str()),
            Some("good")
        );
    }

    #[test]
    fn clear_completed_keeps_in_flight() {
        let mut history = BackupHistory::default();
        let done = history.record("done", BackupTrigger::Manual, 10);
        history.mark(done, BackupState::Completed, None);
        let _pending = history.record("pending", BackupTrigger::AutoSave, 10);
        let cleared = history.clear_completed();
        assert_eq!(cleared.len(), 1);
        assert_eq!(history.snapshots().len(), 1);
        assert_eq!(history.snapshots()[0].label, "pending");
    }

    #[test]
    fn total_bytes_pre_restore_and_remove_terminal() {
        let mut history = BackupHistory::default();
        let pre = history.record("pre", BackupTrigger::PreRestore, 120);
        history.mark(pre, BackupState::Completed, None);
        let pending = history.record("live", BackupTrigger::AutoSave, 80);
        assert_eq!(history.total_bytes(), 200);
        assert_eq!(
            history.latest_pre_restore().map(|entry| entry.id),
            Some(pre)
        );
        assert!(history.remove_terminal(pending).is_none());
        assert_eq!(
            history.remove_terminal(pre).map(|entry| entry.id),
            Some(pre)
        );
        assert_eq!(history.total_bytes(), 80);
    }
}

#[cfg(test)]
mod capacity_eviction_tests {
    use super::*;

    #[test]
    fn evicts_completed_entries_down_to_capacity() {
        let mut b = BackupHistory::with_capacity(2);
        let ids: Vec<_> = (0..4)
            .map(|_| b.record("test", BackupTrigger::Manual, 10))
            .collect();
        for id in ids {
            b.mark(id, BackupState::Completed, None);
        }
        let id = b.record("next", BackupTrigger::Manual, 10);
        b.mark(id, BackupState::Completed, None);
        assert_eq!(b.len(), 2);
    }
}
