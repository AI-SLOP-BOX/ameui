//! REQ-231 / REQ-232 — pure primitives for a binding-dependency-aware tree
//! cache, a search-input debouncer and a stable-key list edit script.
//!
//! This is a self-contained, `std`-only *policy* slice. It deliberately does
//! **not** own a `ViewTree`, a `ViewId` registry, a layout or a wall-clock
//! scheduler. Hosts feed it the dependency map they already build during
//! lowering, the search-value stream they already receive from a TextField,
//! and the before/after key sequences of a filtered list; in return they get
//! deterministic answers they can use to decide *what* to re-lower and *which*
//! rows to reuse.
//!
//! Three pieces:
//!
//! - [`SearchDebouncer`] accepts a value only after a quiet window with no new
//!   input. A new input cancels the pending acceptance and restarts the window
//!   (latest-wins). All time is caller-supplied via the `*_at` methods, so the
//!   timing pins are reproducible without sleeping.
//! - [`ListDiff`] computes a minimal, stable-key edit script
//!   (`insert`/`remove`/`move`/`retain`). Keys present in both lists are
//!   matched by occurrence; the longest already-ordered subset is retained and
//!   only the remaining common keys are moved, which minimises the script.
//! - [`affected_views`] returns only the view ids whose declared binding
//!   dependencies are touched by a change. [`binding_dep_matches`] implements
//!   the nested-field rule (`user.name` matches `user` and `user.name.first`,
//!   but not `username`), so unrelated header/sidebar views are never marked.
//!
//! Residuals (honest scope): this module does not invalidate a real tree
//! cache, does not drive `AmeRuntime`, does not paint or run an event loop,
//! and does not schedule timers. Wiring these decisions into lowering and the
//! retained-widget cache remains host work; the pins here are the pure
//! contracts that wiring would consume.

use crate::wasm_time::Instant;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::time::Duration;

// ---------------------------------------------------------------------------
// SearchDebouncer (REQ-232)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Pending<T> {
    value: T,
    stamp: Instant,
}

/// A latest-wins quiet-window filter for an expensive search path.
///
/// Every `push` is an input event (e.g. one keystroke). It **cancels** the
/// pending acceptance and restarts the quiet window at the supplied instant;
/// only the newest value can ever be accepted. `accept_at` yields that value
/// once, and only after [`Self::quiet`] elapsed without another input.
///
/// A `Duration::ZERO` quiet window degenerates into straight-through dispatch
/// (the value is due at the very instant it is pushed).
///
/// Callers must pass monotonic instants to the `*_at` methods; `Instant` is a
/// caller-provided clock, so this slice never sleeps or reads the OS clock
/// unless the no-suffix helpers are used.
#[derive(Debug, Clone)]
pub struct SearchDebouncer<T> {
    quiet: Duration,
    pending: Option<Pending<T>>,
    sequence: u64,
    accepted: u64,
}

impl<T> SearchDebouncer<T> {
    /// Creates a debouncer with the given quiet window.
    pub fn new(quiet: Duration) -> Self {
        Self {
            quiet,
            pending: None,
            sequence: 0,
            accepted: 0,
        }
    }

    /// Records a new input at `now`, cancelling any pending acceptance and
    /// restarting the quiet window. Returns the new sequence number.
    pub fn push_at(&mut self, value: T, now: Instant) -> u64 {
        self.sequence = self.sequence.saturating_add(1);
        // Overwriting `pending` is the cancellation: the previous candidate
        // can no longer be accepted by a later `accept_at`.
        self.pending = Some(Pending { value, stamp: now });
        self.sequence
    }

    /// Records a new input using `Instant::now()` as the timestamp.
    pub fn push(&mut self, value: T) -> u64 {
        self.push_at(value, Instant::now())
    }

    /// True when a value is pending and the quiet window has fully elapsed.
    pub fn due_at(&self, now: Instant) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| now.duration_since(pending.stamp) >= self.quiet)
    }

    /// Accepts the pending value only after a full quiet window. Consumes it,
    /// so a second call yields `None` until the next `push`.
    pub fn accept_at(&mut self, now: Instant) -> Option<T> {
        if !self.due_at(now) {
            return None;
        }
        self.pending.take().map(|pending| {
            self.accepted = self.accepted.saturating_add(1);
            pending.value
        })
    }

    /// Accepts using `Instant::now()` as the timestamp.
    pub fn accept(&mut self) -> Option<T> {
        self.accept_at(Instant::now())
    }

    /// Flushes the pending value immediately, ignoring the quiet window.
    pub fn flush(&mut self) -> Option<T> {
        self.pending.take().map(|pending| {
            self.accepted = self.accepted.saturating_add(1);
            pending.value
        })
    }

    /// Drops the pending value without accepting it. Returns `true` when a
    /// candidate was actually cancelled.
    pub fn cancel(&mut self) -> bool {
        self.pending.take().is_some()
    }

    /// Borrows the pending value without consuming it.
    pub fn peek(&self) -> Option<&T> {
        self.pending.as_ref().map(|pending| &pending.value)
    }

    /// True while a candidate is waiting for its quiet window.
    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Sequence number of the most recent `push` (monotonically increasing).
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Number of values actually accepted or flushed so far.
    pub fn accepted(&self) -> u64 {
        self.accepted
    }

    /// The configured quiet window.
    pub fn quiet(&self) -> Duration {
        self.quiet
    }
}

// ---------------------------------------------------------------------------
// ListDiff (REQ-232)
// ---------------------------------------------------------------------------

/// One step of a stable-key list edit script.
///
/// `Retain` means "reuse the existing item/state at `old_index` — it already
/// sits in the right relative order"; the other three variants are structural
/// changes a host must apply (create, destroy or relocate a row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEdit<K> {
    /// Remove the item with `key` that was at `old_index` in the old list.
    Remove { key: K, old_index: usize },
    /// Create a new item with `key` at `new_index` in the new list.
    Insert { key: K, new_index: usize },
    /// Reuse the existing item at `old_index`; it lands at `new_index`.
    Retain {
        key: K,
        old_index: usize,
        new_index: usize,
    },
    /// Reuse the existing item at `old_index` but relocate it to `new_index`.
    Move {
        key: K,
        old_index: usize,
        new_index: usize,
    },
}

impl<K> ListEdit<K> {
    /// The stable key this edit refers to.
    pub fn key(&self) -> &K {
        match self {
            ListEdit::Remove { key, .. }
            | ListEdit::Insert { key, .. }
            | ListEdit::Retain { key, .. }
            | ListEdit::Move { key, .. } => key,
        }
    }

    /// True for a no-op-style reuse (no widget needs rebuilding).
    pub fn is_retain(&self) -> bool {
        matches!(self, ListEdit::Retain { .. })
    }

    /// Old-list index for edits that reuse or destroy an existing item.
    pub fn old_index(&self) -> Option<usize> {
        match self {
            ListEdit::Insert { .. } => None,
            ListEdit::Remove { old_index, .. }
            | ListEdit::Retain { old_index, .. }
            | ListEdit::Move { old_index, .. } => Some(*old_index),
        }
    }

    /// New-list index for edits that keep or create an item.
    pub fn new_index(&self) -> Option<usize> {
        match self {
            ListEdit::Remove { .. } => None,
            ListEdit::Insert { new_index, .. }
            | ListEdit::Retain { new_index, .. }
            | ListEdit::Move { new_index, .. } => Some(*new_index),
        }
    }
}

/// A minimal stable-key edit script transforming `old` into `new`.
///
/// The script is emitted with all [`ListEdit::Remove`] steps first (in
/// descending old-index order), followed by `Insert`/`Retain`/`Move` steps in
/// new-list order. [`Self::apply_to_keys`] makes that contract executable and
/// [`Self::verify`] pins it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListDiff<K> {
    old_len: usize,
    new_len: usize,
    edits: Vec<ListEdit<K>>,
}

impl<K> ListDiff<K>
where
    K: Clone + Eq + Hash,
{
    /// Computes the minimal edit script from `old` to `new`.
    ///
    /// Occurrences of a repeated key are matched in order (first old with
    /// first new, etc.) so the script stays deterministic; stable keys are
    /// expected to be unique, but duplicates still yield a valid script.
    pub fn compute(old: &[K], new: &[K]) -> Self {
        let mut old_counts: HashMap<K, usize> = HashMap::new();
        let mut new_counts: HashMap<K, usize> = HashMap::new();
        for key in old {
            *old_counts.entry(key.clone()).or_insert(0) += 1;
        }
        for key in new {
            *new_counts.entry(key.clone()).or_insert(0) += 1;
        }

        // A key occurrence is "common" while its ordinal is below the number
        // of occurrences shared by both lists. Extra occurrences on either
        // side are forced removals / insertions.
        let mut common_counts: HashMap<K, usize> = HashMap::new();
        for (key, &old_count) in &old_counts {
            if let Some(&new_count) = new_counts.get(key) {
                let shared = old_count.min(new_count);
                if shared > 0 {
                    common_counts.insert(key.clone(), shared);
                }
            }
        }

        let enumerate = |items: &[K]| -> Vec<(K, usize)> {
            let mut seen: HashMap<K, usize> = HashMap::new();
            items
                .iter()
                .map(|key| {
                    let ordinal = seen.entry(key.clone()).or_insert(0);
                    let nth = *ordinal;
                    *ordinal += 1;
                    (key.clone(), nth)
                })
                .collect()
        };
        let old_seq = enumerate(old);
        let new_seq = enumerate(new);

        let is_common = |entry: &(K, usize)| {
            common_counts
                .get(&entry.0)
                .is_some_and(|&shared| entry.1 < shared)
        };
        let old_common: Vec<(K, usize)> =
            old_seq.iter().filter(|e| is_common(e)).cloned().collect();
        let new_common: Vec<(K, usize)> =
            new_seq.iter().filter(|e| is_common(e)).cloned().collect();

        // Common keys already in the same relative order form the longest
        // common subsequence; those are retained, the rest need a move. This
        // is what makes the move count minimal.
        let retained = lcs_pairs(&old_common, &new_common);

        let mut old_positions: HashMap<(K, usize), usize> = HashMap::new();
        for (index, entry) in old_seq.iter().enumerate() {
            old_positions.insert(entry.clone(), index);
        }

        let mut edits = Vec::with_capacity(old.len() + new.len());
        for (index, entry) in old_seq.iter().enumerate().rev() {
            if !is_common(entry) {
                edits.push(ListEdit::Remove {
                    key: entry.0.clone(),
                    old_index: index,
                });
            }
        }
        for (new_index, entry) in new_seq.iter().enumerate() {
            let key = entry.0.clone();
            if !is_common(entry) {
                edits.push(ListEdit::Insert { key, new_index });
            } else {
                let old_index = old_positions[entry];
                if retained.contains(entry) {
                    edits.push(ListEdit::Retain {
                        key,
                        old_index,
                        new_index,
                    });
                } else {
                    edits.push(ListEdit::Move {
                        key,
                        old_index,
                        new_index,
                    });
                }
            }
        }

        Self {
            old_len: old.len(),
            new_len: new.len(),
            edits,
        }
    }

    /// Length of the old list this diff was computed against.
    pub fn old_len(&self) -> usize {
        self.old_len
    }

    /// Length of the new list this diff produces.
    pub fn new_len(&self) -> usize {
        self.new_len
    }

    /// The edit steps, in application order.
    pub fn edits(&self) -> &[ListEdit<K>] {
        &self.edits
    }

    /// Total number of edit steps (retains included).
    pub fn len(&self) -> usize {
        self.edits.len()
    }

    /// True when every step is a pure reuse — no structural change at all.
    pub fn is_identity(&self) -> bool {
        self.old_len == self.new_len && self.edits.iter().all(ListEdit::is_retain)
    }

    /// Number of structural steps (insert + remove + move).
    pub fn structural_len(&self) -> usize {
        self.edits.iter().filter(|edit| !edit.is_retain()).count()
    }

    /// Applies the script to the key sequence it was computed against,
    /// reproducing `new`. Retains and moves reuse the original key value.
    pub fn apply_to_keys(&self, old: &[K]) -> Vec<K> {
        let mut remaining: Vec<(K, usize)> = old
            .iter()
            .cloned()
            .enumerate()
            .map(|(index, key)| (key, index))
            .collect();

        for edit in &self.edits {
            if let ListEdit::Remove { key, old_index } = edit {
                if let Some(position) = remaining
                    .iter()
                    .position(|(candidate, index)| candidate == key && index == old_index)
                {
                    remaining.remove(position);
                }
            }
        }

        let mut result = Vec::with_capacity(self.new_len);
        for edit in &self.edits {
            match edit {
                ListEdit::Remove { .. } => {}
                ListEdit::Insert { key, .. } => result.push(key.clone()),
                ListEdit::Retain { key, old_index, .. } | ListEdit::Move { key, old_index, .. } => {
                    let position = remaining
                        .iter()
                        .position(|(candidate, index)| candidate == key && index == old_index)
                        .expect("list diff edit refers to a missing old key");
                    result.push(remaining.remove(position).0);
                }
            }
        }
        result
    }

    /// True when the script is internally consistent and reproduces `new`.
    pub fn verify(&self, old: &[K], new: &[K]) -> bool {
        self.old_len == old.len() && self.new_len == new.len() && self.apply_to_keys(old) == new
    }
}

/// Returns the matched `(key, occurrence)` pairs of a longest common
/// subsequence of `a` and `b`. Equality is by full entry, so repeated keys are
/// distinguished by their occurrence ordinal.
fn lcs_pairs<K: Eq + Hash + Clone>(a: &[(K, usize)], b: &[(K, usize)]) -> HashSet<(K, usize)> {
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut kept = HashSet::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if a[i] == b[j] {
            kept.insert(a[i].clone());
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    kept
}

// ---------------------------------------------------------------------------
// Dependency-aware invalidation (REQ-231)
// ---------------------------------------------------------------------------

/// True when a view declaring `dependency` must be re-lowered because the
/// binding `changed` was updated.
///
/// Nested-field bindings match their ancestors and descendants (`user.name`
/// matches `user`, `user.name.first` and itself). Plain string-prefix
/// coincidences such as `username` do not match. This mirrors the rule used
/// by the runtime tree-cache invalidation so hosts can compute the affected
/// view set without invalidating the whole tree.
pub fn binding_dep_matches(dependency: &str, changed: &str) -> bool {
    dependency == changed
        || dependency
            .strip_prefix(changed)
            .is_some_and(|suffix| suffix.starts_with('.'))
        || changed
            .strip_prefix(dependency)
            .is_some_and(|suffix| suffix.starts_with('.'))
}

/// Returns only the view ids whose declared binding dependencies are touched
/// by any name in `changed`. Views with no matching dependency are absent from
/// the result, so a header, sidebar or unrelated card is never marked.
///
/// The returned set is sorted/deduplicated via [`BTreeSet`], giving hosts a
/// stable iteration order for deterministic invalidation.
pub fn affected_views<V>(
    binding_deps: &[(V, Vec<String>)],
    changed: &[impl AsRef<str>],
) -> BTreeSet<V>
where
    V: Ord + Clone,
{
    binding_deps
        .iter()
        .filter(|(_, deps)| {
            deps.iter().any(|dep| {
                changed
                    .iter()
                    .any(|name| binding_dep_matches(dep, name.as_ref()))
            })
        })
        .map(|(view, _)| view.clone())
        .collect()
}

// ---------------------------------------------------------------------------
// Tests (pins)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod search_debouncer_tests {
    use super::SearchDebouncer;
    use crate::wasm_time::Instant;
    use std::time::Duration;

    #[test]
    fn accepts_only_after_full_quiet_window() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_millis(100));
        debouncer.push_at("alpha", start);
        assert_eq!(debouncer.accept_at(start + Duration::from_millis(99)), None);
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(100)),
            Some("alpha")
        );
        // Consumed: a second accept does not re-emit.
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(200)),
            None
        );
        assert_eq!(debouncer.accepted(), 1);
    }

    #[test]
    fn new_input_cancels_pending_and_restarts_quiet_window() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_millis(100));
        assert_eq!(debouncer.push_at("alpha", start), 1);
        debouncer.push_at("beta", start + Duration::from_millis(50));
        debouncer.push_at("gamma", start + Duration::from_millis(75));
        assert_eq!(debouncer.sequence(), 3);
        // The old candidate would now be due, but it was cancelled by newer
        // input; only the latest value may be accepted.
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(110)),
            None
        );
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(175)),
            Some("gamma")
        );
        assert_eq!(debouncer.peek(), None);
        assert!(!debouncer.is_pending());
    }

    #[test]
    fn cancel_drops_pending_without_accepting() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_millis(10));
        debouncer.push_at(7u32, start);
        assert!(debouncer.cancel());
        assert_eq!(debouncer.accept_at(start + Duration::from_secs(1)), None);
        assert!(!debouncer.cancel());
        assert_eq!(debouncer.accepted(), 0);
    }

    #[test]
    fn flush_bypasses_quiet_window_and_zero_window_is_immediate() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_secs(60));
        debouncer.push_at("now", start);
        assert_eq!(debouncer.flush(), Some("now"));

        let mut immediate = SearchDebouncer::new(Duration::ZERO);
        immediate.push_at("live", start);
        assert_eq!(immediate.quiet(), Duration::ZERO);
        assert_eq!(immediate.accept_at(start), Some("live"));
    }

    #[test]
    fn peek_does_not_consume_the_candidate() {
        let start = Instant::now();
        let mut debouncer = SearchDebouncer::new(Duration::from_millis(20));
        debouncer.push_at("sticky", start);
        assert_eq!(debouncer.peek(), Some(&"sticky"));
        assert!(debouncer.is_pending());
        assert_eq!(debouncer.peek(), Some(&"sticky"));
        assert_eq!(
            debouncer.accept_at(start + Duration::from_millis(20)),
            Some("sticky")
        );
    }
}

#[cfg(test)]
mod list_diff_tests {
    use super::{ListDiff, ListEdit};

    fn moves(diff: &ListDiff<&str>) -> usize {
        diff.edits()
            .iter()
            .filter(|edit| matches!(edit, ListEdit::Move { .. }))
            .count()
    }

    #[test]
    fn identical_lists_emit_only_retains() {
        let diff = ListDiff::compute(&["a", "b", "c"], &["a", "b", "c"]);
        assert!(diff.is_identity());
        assert_eq!(diff.structural_len(), 0);
        assert_eq!(diff.len(), 3);
        assert!(diff.verify(&["a", "b", "c"], &["a", "b", "c"]));
    }

    #[test]
    fn append_emits_only_one_insert() {
        let old = ["a", "b"];
        let new = ["a", "b", "c"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.structural_len(), 1);
        assert_eq!(
            diff.edits(),
            &[
                ListEdit::Retain {
                    key: "a",
                    old_index: 0,
                    new_index: 0
                },
                ListEdit::Retain {
                    key: "b",
                    old_index: 1,
                    new_index: 1
                },
                ListEdit::Insert {
                    key: "c",
                    new_index: 2
                },
            ]
        );
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn removal_emits_only_one_remove() {
        let old = ["a", "b", "c"];
        let new = ["a", "c"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.structural_len(), 1);
        assert_eq!(
            diff.edits().first(),
            Some(&ListEdit::Remove {
                key: "b",
                old_index: 1
            })
        );
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn rotation_emits_a_single_move_not_a_full_rebuild() {
        let old = ["a", "b", "c", "d"];
        let new = ["b", "c", "d", "a"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(moves(&diff), 1, "LCS keeps b/c/d, only a moves");
        assert_eq!(diff.structural_len(), 1);
        assert_eq!(
            diff.edits().last(),
            Some(&ListEdit::Move {
                key: "a",
                old_index: 0,
                new_index: 3
            })
        );
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn filter_and_reorder_reuses_surviving_rows() {
        let old = ["a", "b", "c", "d"];
        let new = ["d", "b"];
        let diff = ListDiff::compute(&old, &new);
        // a and c are removed, d moves to the front, b is retained.
        assert_eq!(diff.structural_len(), 3);
        assert_eq!(moves(&diff), 1);
        assert!(diff.edits().iter().any(ListEdit::is_retain));
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn disjoint_lists_have_no_retained_rows() {
        let old = ["a", "b"];
        let new = ["c", "d"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.structural_len(), 4);
        assert!(!diff.edits().iter().any(ListEdit::is_retain));
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn duplicate_keys_are_matched_by_occurrence() {
        let old = ["a", "a", "b"];
        let new = ["a", "b", "a"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.structural_len(), 1, "one move suffices");
        assert_eq!(moves(&diff), 1);
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn apply_to_keys_reproduces_the_new_order() {
        let old = ["田中", "佐藤", "鈴木"];
        let new = ["鈴木", "田中"];
        let diff = ListDiff::compute(&old, &new);
        assert_eq!(diff.apply_to_keys(&old), new);
        assert_eq!(diff.old_len(), 3);
        assert_eq!(diff.new_len(), 2);
        assert!(diff.verify(&old, &new));
    }

    #[test]
    fn empty_lists_are_identity() {
        let diff = ListDiff::<u32>::compute(&[], &[]);
        assert!(diff.is_identity());
        assert_eq!(diff.len(), 0);
        assert!(diff.verify(&[], &[]));
    }
}

#[cfg(test)]
mod affected_views_tests {
    use super::{affected_views, binding_dep_matches};

    #[test]
    fn only_dependent_views_are_marked() {
        let deps = vec![
            ("header", vec!["revenue".to_string()]),
            ("sidebar", vec!["nav".to_string()]),
            ("list", vec!["query".to_string()]),
            ("detail", vec!["query".to_string(), "selected".to_string()]),
        ];
        let affected = affected_views(&deps, &["query"]);
        assert_eq!(affected, ["list", "detail"].into_iter().collect());
    }

    #[test]
    fn nested_binding_matches_ancestors_and_descendants() {
        assert!(binding_dep_matches("user", "user.name"));
        assert!(binding_dep_matches("user.name", "user"));
        assert!(binding_dep_matches("user.name", "user.name.first"));
        assert!(!binding_dep_matches("username", "user.name"));
        assert!(!binding_dep_matches("user.age", "user.name"));
        assert!(!binding_dep_matches("order.total", "user.name"));

        let deps = vec![
            ("root_user", vec!["user".to_string()]),
            ("name", vec!["user.name".to_string()]),
            ("age", vec!["user.age".to_string()]),
            ("username", vec!["username".to_string()]),
            ("order", vec!["order.total".to_string()]),
        ];
        let affected = affected_views(&deps, &["user.name"]);
        assert_eq!(affected, ["root_user", "name"].into_iter().collect());
    }

    #[test]
    fn empty_changed_marks_nothing() {
        let deps = vec![("list", vec!["query".to_string()])];
        let names: [&str; 0] = [];
        assert!(affected_views(&deps, &names).is_empty());
    }

    #[test]
    fn multiple_changed_bindings_are_unioned_and_deduplicated() {
        let deps = vec![
            ("list", vec!["query".to_string()]),
            ("nav", vec!["route".to_string()]),
            ("both", vec!["query".to_string(), "route".to_string()]),
        ];
        let affected = affected_views(&deps, &["query".to_string(), "route".to_string()]);
        assert_eq!(affected, ["both", "list", "nav"].into_iter().collect());
    }
}
