//! REQ-205〜218 pure incremental-lowering slice: dependency-driven rebuild
//! planning plus a minimal, ordered edit script for applying view-tree diffs.
//!
//! This module is deliberately pure: no clock, no I/O, no renderer and no
//! widget state. Hosts record which bindings each rebuildable view subtree read
//! during lowering, then feed a [`BindingDelta`] to [`plan_rebuild`] to learn
//! exactly which subtrees must be lowered again. [`apply_diff`] compares two
//! ordered sequences (e.g. the old and new child lists of one retained
//! subtree) and returns an [`EditScript`] that hosts replay to patch the tree.
//!
//! Two pins hold for every input:
//! 1. A rebuild plan contains *only* subtrees whose recorded dependencies
//!    intersect the change set; an unrelated change yields an empty plan.
//! 2. The edit script is LCS-minimal and emitted in one deterministic,
//!    front-to-back order that rebuilds `new` when replayed.

use std::collections::{HashMap, HashSet};

use crate::view::ViewId;

/// Changed binding names from a single state commit (REQ-205 / REQ-218).
///
/// Names are canonicalized on construction (sorted and deduplicated) so equal
/// change sets always produce equal plans, regardless of notification order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BindingDelta {
    changed: Vec<String>,
}

impl BindingDelta {
    /// Builds a canonical delta from any iterable of binding names.
    pub fn new(names: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        let mut changed: Vec<String> = names
            .into_iter()
            .map(|name| name.as_ref().to_owned())
            .collect();
        changed.sort();
        changed.dedup();
        Self { changed }
    }

    /// Builds a delta from an already-materialized changed-name slice.
    pub fn from_changed(changed: &[String]) -> Self {
        Self::new(changed.iter())
    }

    /// Changed binding names in canonical (sorted, unique) order.
    pub fn changed(&self) -> &[String] {
        &self.changed
    }

    /// Number of distinct changed bindings.
    pub fn len(&self) -> usize {
        self.changed.len()
    }

    /// True when no binding changed.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty()
    }

    /// True when `name` is part of this delta.
    pub fn contains(&self, name: &str) -> bool {
        self.changed.iter().any(|changed| changed == name)
    }

    /// True when a recorded dependency set reads at least one changed binding.
    pub fn touches(&self, dependencies: &HashSet<String>) -> bool {
        self.changed
            .iter()
            .any(|name| dependencies.contains(name.as_str()))
    }
}

impl From<&[String]> for BindingDelta {
    fn from(changed: &[String]) -> Self {
        Self::from_changed(changed)
    }
}

impl From<Vec<String>> for BindingDelta {
    fn from(changed: Vec<String>) -> Self {
        Self::new(changed)
    }
}

/// The set of view subtrees a commit must rebuild.
///
/// Roots are sorted by [`ViewId`] so plans are deterministic even though the
/// recorded dependency map is a `HashMap`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RebuildSet {
    roots: Vec<ViewId>,
}

impl RebuildSet {
    /// Subtree roots to rebuild, in ascending `ViewId` order.
    pub fn roots(&self) -> &[ViewId] {
        &self.roots
    }

    /// Number of subtrees to rebuild.
    pub fn len(&self) -> usize {
        self.roots.len()
    }

    /// True when no subtree needs rebuilding.
    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// True when `view` is scheduled for rebuilding.
    pub fn contains(&self, view: ViewId) -> bool {
        self.roots.contains(&view)
    }
}

/// Recorded per-subtree dependencies plus the planning operations over them.
///
/// A `LowerPlan` is the reusable half of incremental lowering: the dependency
/// map is recorded once when a view tree is built, and a fresh [`BindingDelta`]
/// is planned against it on every commit.
#[derive(Debug, Clone, Default)]
pub struct LowerPlan {
    dependencies: HashMap<ViewId, HashSet<String>>,
}

impl LowerPlan {
    /// Creates a plan from a recorded dependency map.
    pub fn new(dependencies: HashMap<ViewId, HashSet<String>>) -> Self {
        Self { dependencies }
    }

    /// Records (or extends) the dependency set of one rebuildable subtree.
    pub fn record(
        &mut self,
        view: ViewId,
        dependencies: impl IntoIterator<Item = impl Into<String>>,
    ) {
        self.dependencies
            .entry(view)
            .or_default()
            .extend(dependencies.into_iter().map(Into::into));
    }

    /// The recorded dependency map, exposed for diagnostics.
    pub fn dependencies(&self) -> &HashMap<ViewId, HashSet<String>> {
        &self.dependencies
    }

    /// Plans the subtrees affected by `delta`.
    pub fn plan(&self, delta: &BindingDelta) -> RebuildSet {
        plan_rebuild(&self.dependencies, delta.changed())
    }

    /// Plans the subtrees affected by a raw changed-name slice.
    pub fn plan_changed(&self, changed: &[String]) -> RebuildSet {
        plan_rebuild(&self.dependencies, changed)
    }
}

/// Returns exactly the view subtrees whose recorded dependencies intersect
/// `changed`. Empty inputs (no bindings changed, or no dependencies recorded)
/// always produce an empty plan.
pub fn plan_rebuild(deps: &HashMap<ViewId, HashSet<String>>, changed: &[String]) -> RebuildSet {
    if deps.is_empty() || changed.is_empty() {
        return RebuildSet::default();
    }
    let changed: HashSet<&str> = changed.iter().map(String::as_str).collect();
    let mut roots: Vec<ViewId> = deps
        .iter()
        .filter(|(_, dependencies)| {
            dependencies
                .iter()
                .any(|dependency| changed.contains(dependency.as_str()))
        })
        .map(|(&view, _)| view)
        .collect();
    // HashMap iteration order is arbitrary; the pin requires a stable plan.
    roots.sort_unstable_by_key(|view| view.0);
    RebuildSet { roots }
}

/// One operation in an [`EditScript`]. Indices are positions in the old and
/// new sequences respectively, carried so hosts can patch by position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit<T> {
    /// Element read from both sequences and retained as-is.
    Keep {
        old_index: usize,
        new_index: usize,
        value: T,
    },
    /// Element present only in the old sequence.
    Delete { old_index: usize, value: T },
    /// Element present only in the new sequence.
    Insert { new_index: usize, value: T },
}

/// An ordered edit script produced by [`apply_diff`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditScript<T> {
    edits: Vec<Edit<T>>,
}

impl<T> Default for EditScript<T> {
    fn default() -> Self {
        Self { edits: Vec::new() }
    }
}

impl<T> EditScript<T> {
    /// The edits in replay order.
    pub fn edits(&self) -> &[Edit<T>] {
        &self.edits
    }

    /// Number of actual changes (deletions plus insertions); `Keep` is not a change.
    pub fn change_count(&self) -> usize {
        self.edits
            .iter()
            .filter(|edit| !matches!(edit, Edit::Keep { .. }))
            .count()
    }

    /// True when the diff found no changes (the script is all `Keep`).
    pub fn is_noop(&self) -> bool {
        self.change_count() == 0
    }

    /// True when every edit advances monotonically through both sequences.
    pub fn is_ordered(&self) -> bool {
        let (mut last_old, mut last_new) = (0usize, 0usize);
        for edit in &self.edits {
            match edit {
                Edit::Keep {
                    old_index,
                    new_index,
                    ..
                } => {
                    if *old_index < last_old || *new_index < last_new {
                        return false;
                    }
                    last_old = *old_index + 1;
                    last_new = *new_index + 1;
                }
                Edit::Delete { old_index, .. } => {
                    if *old_index < last_old {
                        return false;
                    }
                    last_old = *old_index + 1;
                }
                Edit::Insert { new_index, .. } => {
                    if *new_index < last_new {
                        return false;
                    }
                    last_new = *new_index + 1;
                }
            }
        }
        true
    }

    /// Rebuilds the new sequence by walking the script once.
    pub fn materialize(&self) -> Vec<T>
    where
        T: Clone,
    {
        let mut out = Vec::with_capacity(self.edits.len());
        for edit in &self.edits {
            match edit {
                Edit::Keep { value, .. } | Edit::Insert { value, .. } => out.push(value.clone()),
                Edit::Delete { .. } => {}
            }
        }
        out
    }
}

/// Computes an LCS-minimal, ordered edit script turning `old` into `new`.
///
/// Unmatched old elements are emitted as `Delete` before the unmatched new
/// elements are emitted as `Insert`, so the whole script can be replayed with a
/// single forward cursor. A move is therefore represented as delete+insert;
/// keeping the script an LCS edit script is what makes the result minimal.
pub fn apply_diff<T: Clone + PartialEq>(old: &[T], new: &[T]) -> EditScript<T> {
    let matches = lcs_matches(old, new);
    let mut edits = Vec::with_capacity(old.len() + new.len());
    let (mut old_index, mut new_index) = (0usize, 0usize);

    for &(match_old, match_new) in &matches {
        while old_index < match_old {
            edits.push(Edit::Delete {
                old_index,
                value: old[old_index].clone(),
            });
            old_index += 1;
        }
        while new_index < match_new {
            edits.push(Edit::Insert {
                new_index,
                value: new[new_index].clone(),
            });
            new_index += 1;
        }
        edits.push(Edit::Keep {
            old_index,
            new_index,
            value: old[match_old].clone(),
        });
        old_index += 1;
        new_index += 1;
    }
    while old_index < old.len() {
        edits.push(Edit::Delete {
            old_index,
            value: old[old_index].clone(),
        });
        old_index += 1;
    }
    while new_index < new.len() {
        edits.push(Edit::Insert {
            new_index,
            value: new[new_index].clone(),
        });
        new_index += 1;
    }
    EditScript { edits }
}

/// Front-to-back LCS match pairs. The tie-break (delete from `old` first) makes
/// the resulting script deterministic for inputs with duplicate elements.
fn lcs_matches<T: PartialEq>(old: &[T], new: &[T]) -> Vec<(usize, usize)> {
    let (a_len, b_len) = (old.len(), new.len());
    if a_len == 0 || b_len == 0 {
        return Vec::new();
    }
    let stride = b_len + 1;
    let mut table = vec![0usize; (a_len + 1) * stride];
    for a in (0..a_len).rev() {
        for b in (0..b_len).rev() {
            table[a * stride + b] = if old[a] == new[b] {
                table[(a + 1) * stride + b + 1] + 1
            } else {
                table[(a + 1) * stride + b].max(table[a * stride + b + 1])
            };
        }
    }
    let mut matches = Vec::new();
    let (mut a, mut b) = (0usize, 0usize);
    while a < a_len && b < b_len {
        if old[a] == new[b] && table[a * stride + b] == table[(a + 1) * stride + b + 1] + 1 {
            matches.push((a, b));
            a += 1;
            b += 1;
        } else if table[(a + 1) * stride + b] >= table[a * stride + b + 1] {
            a += 1;
        } else {
            b += 1;
        }
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(id: u64) -> ViewId {
        ViewId(id)
    }

    fn deps(entries: &[(u64, &[&str])]) -> HashMap<ViewId, HashSet<String>> {
        entries
            .iter()
            .map(|&(id, names)| {
                (
                    view(id),
                    names.iter().map(|name| (*name).to_owned()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn only_dependent_subtrees_are_rebuilt() {
        let recorded = deps(&[
            (1, &["count"]),
            (2, &["title"]),
            (3, &["count", "title"]),
            (4, &[]),
        ]);
        let changed = ["count".to_owned()];
        let plan = plan_rebuild(&recorded, &changed);
        assert_eq!(plan.roots(), &[view(1), view(3)]);
        assert_eq!(plan.len(), 2);
        assert!(plan.contains(view(3)));
        assert!(!plan.contains(view(2)));
        assert!(!plan.contains(view(4)));
    }

    #[test]
    fn unrelated_changes_produce_an_empty_plan() {
        let recorded = deps(&[(1, &["count"]), (2, &["title"])]);
        assert!(plan_rebuild(&recorded, &["other".to_owned()]).is_empty());
        assert!(plan_rebuild(&recorded, &[]).is_empty());
        assert!(plan_rebuild(&HashMap::new(), &["count".to_owned()]).is_empty());
    }

    #[test]
    fn plan_roots_are_sorted_and_deterministic() {
        let recorded = deps(&[(9, &["x"]), (2, &["x"]), (5, &["x"]), (7, &["y"])]);
        let changed = ["x".to_owned()];
        let first = plan_rebuild(&recorded, &changed);
        assert_eq!(first.roots(), &[view(2), view(5), view(9)]);
        for _ in 0..8 {
            assert_eq!(plan_rebuild(&recorded, &changed), first);
        }
    }

    #[test]
    fn binding_delta_is_canonical_and_supports_membership() {
        let delta = BindingDelta::new(["count", "title", "count"]);
        assert_eq!(delta.changed(), &["count".to_owned(), "title".to_owned()]);
        assert_eq!(delta.len(), 2);
        assert!(delta.contains("count"));
        assert!(!delta.contains("other"));
        assert!(BindingDelta::default().is_empty());

        let reads: HashSet<String> = ["title".to_owned()].into_iter().collect();
        assert!(delta.touches(&reads));
        let unrelated: HashSet<String> = ["other".to_owned()].into_iter().collect();
        assert!(!delta.touches(&unrelated));
    }

    #[test]
    fn lower_plan_records_dependencies_and_plans_a_delta() {
        let mut plan = LowerPlan::default();
        plan.record(view(7), ["count"]);
        plan.record(view(8), ["title"]);
        plan.record(view(8), ["subtitle"]);
        assert_eq!(plan.dependencies()[&view(8)].len(), 2);

        let delta = BindingDelta::from_changed(&["title".to_owned()]);
        assert_eq!(plan.plan(&delta).roots(), &[view(8)]);
        assert!(plan.plan_changed(&["missing".to_owned()]).is_empty());
    }

    #[test]
    fn identical_sequences_produce_a_noop_script() {
        let sequence = ["a", "b", "c"];
        let script = apply_diff(&sequence, &sequence);
        assert!(script.is_noop());
        assert_eq!(script.change_count(), 0);
        assert_eq!(script.edits().len(), 3);
        assert!(script.is_ordered());
        assert_eq!(script.materialize(), sequence.to_vec());
    }

    #[test]
    fn insert_only_and_delete_only_scripts() {
        let insert = apply_diff(&[] as &[&str], &["a", "b"]);
        assert_eq!(insert.change_count(), 2);
        assert!(
            insert
                .edits()
                .iter()
                .all(|edit| matches!(edit, Edit::Insert { .. }))
        );
        assert_eq!(insert.materialize(), vec!["a", "b"]);
        assert!(insert.is_ordered());

        let delete = apply_diff(&["a", "b"], &[] as &[&str]);
        assert_eq!(delete.change_count(), 2);
        assert!(
            delete
                .edits()
                .iter()
                .all(|edit| matches!(edit, Edit::Delete { .. }))
        );
        assert!(delete.materialize().is_empty());
        assert!(delete.is_ordered());
    }

    #[test]
    fn replacement_is_lcs_minimal() {
        let script = apply_diff(&["a", "b", "c"], &["a", "x", "c"]);
        assert_eq!(script.change_count(), 2);
        assert!(script.is_ordered());
        assert_eq!(script.materialize(), vec!["a", "x", "c"]);

        // Two independent replacements: 4 edits is the LCS optimum here.
        let two = apply_diff(&["a", "b", "c", "d"], &["a", "x", "c", "y"]);
        assert_eq!(two.change_count(), 4);
        assert_eq!(two.materialize(), vec!["a", "x", "c", "y"]);
    }

    #[test]
    fn script_is_ordered_and_replays_multiple_edits() {
        let script = apply_diff(&["a", "b", "c", "d", "e"], &["b", "c", "x", "e", "z"]);
        assert!(script.is_ordered());
        assert_eq!(script.materialize(), vec!["b", "c", "x", "e", "z"]);
        let kept: Vec<usize> = script
            .edits()
            .iter()
            .filter_map(|edit| match edit {
                Edit::Keep { old_index, .. } => Some(*old_index),
                _ => None,
            })
            .collect();
        assert!(kept.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn duplicate_elements_keep_a_deterministic_prefix() {
        let script = apply_diff(&["a", "a"], &["a"]);
        assert_eq!(script.change_count(), 1);
        match script.edits().first() {
            Some(Edit::Keep {
                old_index,
                new_index,
                ..
            }) => assert_eq!((*old_index, *new_index), (0, 0)),
            other => panic!("expected leading keep, got {other:?}"),
        }
        assert_eq!(script.materialize(), vec!["a"]);
    }

    #[test]
    fn identical_edits_are_produced_on_every_call() {
        let first = apply_diff(&["a", "b", "c"], &["c", "a", "b"]);
        for _ in 0..8 {
            assert_eq!(apply_diff(&["a", "b", "c"], &["c", "a", "b"]), first);
        }
        assert_eq!(first.change_count(), 2);
        assert!(first.is_ordered());
    }
}
