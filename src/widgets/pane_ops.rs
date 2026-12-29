//! VSCode-style split & merge panes: pure pane-tree operations (REQ-466).
//!
//! A single window's panes form a binary tree: every [`PaneTree::Leaf`] is one
//! named pane, and every [`PaneTree::Split`] divides its parent region along
//! `axis` at `ratio`. Dragging a pane divider (split) or dropping a pane onto
//! its neighbour (merge) can therefore be expressed as a whole-tree rewrite.
//! This module holds only those deterministic, finite-safe rewrites:
//!
//! - [`split_leaf`] replaces one named leaf with a split of that pane and a
//!   freshly named sibling.
//! - [`merge_pane`] collapses the split that directly owns a named pane into
//!   that pane's sibling.
//! - [`collect_leaves`] lists the pane IDs left-to-right (split `first` before
//!   `second`), which is also the definition of "in order" for the tree.
//! - [`is_valid_ratio`] gates the only float stored in the tree, so a split can
//!   never carry `NaN`/`inf` or a fully collapsed `0.0`/`1.0` ratio.
//!
//! Every function is pure: inputs are borrowed, results are newly owned trees,
//! and traversal order is fixed (first, then second), so the output never
//! depends on hash/map iteration. The caller keeps the original tree.
//!
//! This is the tree-only slice. The `.ame` DSL declarations, divider/corner
//! drag hit-testing, tab-drop gesture, and renderer tree rebuild are all
//! pending. Nothing in the renderer consults these helpers yet — only the
//! unit tests below do.
#![allow(dead_code)] // DSL/drag/tab-drop wiring pending; tests consume this today

/// A binary tree of panes in one window.
///
/// `axis` is an opaque layout hint by convention (`'x'` / `'y'` for a vertical
/// / horizontal divider); this slice stores and preserves it without
/// interpreting it. `ratio` is the fraction of the split given to `first` and
/// is always validated through [`is_valid_ratio`] when a split is created.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PaneTree {
    /// A single named pane. This is the only node kind that holds content.
    Leaf(String),
    /// A region divided into two children.
    Split {
        axis: char,
        first: Box<PaneTree>,
        second: Box<PaneTree>,
        ratio: f32,
    },
}

/// Whether `ratio` can be stored in a [`PaneTree::Split`].
///
/// Valid ratios are finite and strictly between `0.0` and `1.0`: both ends
/// would give one side zero space (a collapsed pane), and a non-finite value
/// would poison any later divider math. Rejecting all four cases here keeps
/// every tree built through [`split_leaf`] finite-safe.
pub(crate) fn is_valid_ratio(ratio: f32) -> bool {
    ratio.is_finite() && ratio > 0.0 && ratio < 1.0
}

/// Rebuild a split node, preserving its axis/ratio while swapping one side.
fn rebuilt_split(axis: char, ratio: f32, first: &PaneTree, second: &PaneTree) -> PaneTree {
    PaneTree::Split {
        axis,
        first: Box::new(first.clone()),
        second: Box::new(second.clone()),
        ratio,
    }
}

/// Whether `side` is exactly the target leaf (not merely a subtree containing
/// it). Only a direct side may be collapsed by [`merge_pane`].
fn is_direct_leaf(side: &PaneTree, pane_id: &str) -> bool {
    matches!(side, PaneTree::Leaf(id) if id == pane_id)
}

/// Replace the leaf named `pane_id` with a split of that pane and a new pane
/// named `new_id`.
///
/// The original pane becomes `first` and the new pane `second`, so the
/// left-to-right leaf order is unchanged except for the inserted neighbour.
/// The split keeps the caller's `axis` and validated `ratio`.
///
/// Returns `None` (leaving the tree untouched) when:
/// - `ratio` is not a valid split ratio (see [`is_valid_ratio`]);
/// - `new_id == pane_id`, which would create two indistinguishable leaves;
/// - `new_id` already names a pane in `tree`, which would break the
///   ID-addressed split/merge invariant;
/// - no leaf named `pane_id` exists.
///
/// If several leaves share `pane_id`, only the first in [`collect_leaves`]
/// order is split, which keeps the operation deterministic.
pub(crate) fn split_leaf(
    tree: &PaneTree,
    pane_id: &str,
    new_id: &str,
    axis: char,
    ratio: f32,
) -> Option<PaneTree> {
    if !is_valid_ratio(ratio) || pane_id == new_id {
        return None;
    }
    if collect_leaves(tree).iter().any(|id| id == new_id) {
        return None;
    }

    match tree {
        PaneTree::Leaf(id) if id == pane_id => Some(PaneTree::Split {
            axis,
            first: Box::new(PaneTree::Leaf(id.clone())),
            second: Box::new(PaneTree::Leaf(new_id.to_owned())),
            ratio,
        }),
        PaneTree::Leaf(_) => None,
        PaneTree::Split {
            axis: split_axis,
            first,
            second,
            ratio: split_ratio,
        } => {
            // Recurse depth-first (first, then second) and rebuild only the
            // path to the replaced leaf; every other node is cloned as-is.
            if let Some(new_first) = split_leaf(first.as_ref(), pane_id, new_id, axis, ratio) {
                return Some(rebuilt_split(
                    *split_axis,
                    *split_ratio,
                    &new_first,
                    second.as_ref(),
                ));
            }
            let new_second = split_leaf(second.as_ref(), pane_id, new_id, axis, ratio)?;
            Some(rebuilt_split(
                *split_axis,
                *split_ratio,
                first.as_ref(),
                &new_second,
            ))
        }
    }
}

/// Collapse the split whose direct child is the pane named `pane_id`, keeping
/// that pane's sibling (which may itself be a subtree).
///
/// Merging searches for the *innermost* split that owns the target directly:
/// an ancestor is never collapsed just because the target lives somewhere in
/// its subtree, since that would delete panes the caller did not name. The
/// surviving sibling takes the removed split's place, so exactly one leaf is
/// removed; the surrounding splits keep their original axis/ratio.
///
/// Returns `None` when `pane_id` is not a direct child of any split (including
/// the case where the whole tree is a single leaf with no sibling to merge
/// into).
pub(crate) fn merge_pane(tree: &PaneTree, pane_id: &str) -> Option<PaneTree> {
    let PaneTree::Split {
        axis,
        first,
        second,
        ratio,
    } = tree
    else {
        // A lone leaf has no sibling and no split to collapse.
        return None;
    };

    if is_direct_leaf(first.as_ref(), pane_id) {
        return Some((**second).clone());
    }
    if is_direct_leaf(second.as_ref(), pane_id) {
        return Some((**first).clone());
    }

    if let Some(new_first) = merge_pane(first.as_ref(), pane_id) {
        return Some(rebuilt_split(*axis, *ratio, &new_first, second.as_ref()));
    }
    let new_second = merge_pane(second.as_ref(), pane_id)?;
    Some(rebuilt_split(*axis, *ratio, first.as_ref(), &new_second))
}

/// Pane IDs in left-to-right order: `first` then `second` at every split.
pub(crate) fn collect_leaves(tree: &PaneTree) -> Vec<String> {
    match tree {
        PaneTree::Leaf(id) => vec![id.clone()],
        PaneTree::Split { first, second, .. } => {
            let mut leaves = collect_leaves(first.as_ref());
            leaves.extend(collect_leaves(second.as_ref()));
            leaves
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(id: &str) -> PaneTree {
        PaneTree::Leaf(id.to_owned())
    }

    /// PIN (REQ-466): splitting the only pane adds exactly one leaf, with the
    /// original pane first and the new pane second, and leaves the input
    /// untouched (pure operation).
    #[test]
    fn split_leaf_adds_exactly_one_leaf() {
        let tree = leaf("a");
        let split = split_leaf(&tree, "a", "b", 'x', 0.5).expect("valid split");
        assert_eq!(collect_leaves(&split), vec!["a", "b"]);
        assert!(
            matches!(split, PaneTree::Split { axis: 'x', ratio, .. } if ratio == 0.5),
            "split keeps axis and ratio: {split:?}"
        );
        assert_eq!(collect_leaves(&tree), vec!["a"], "input unchanged");
    }

    /// PIN (REQ-466): merging an inner split removes exactly one leaf and
    /// keeps its sibling — no other pane is disturbed.
    #[test]
    fn merge_pane_removes_target_and_keeps_sibling() {
        let mut tree = leaf("a");
        tree = split_leaf(&tree, "a", "b", 'x', 0.5).unwrap();
        tree = split_leaf(&tree, "b", "c", 'y', 0.4).unwrap();
        assert_eq!(collect_leaves(&tree), vec!["a", "b", "c"]);

        let merged = merge_pane(&tree, "b").expect("target is a direct child");
        assert_eq!(collect_leaves(&merged), vec!["a", "c"]);
        // The other side of that same split keeps `b` instead.
        let merged = merge_pane(&tree, "c").expect("target is a direct child");
        assert_eq!(collect_leaves(&merged), vec!["a", "b"]);
        // A lone leaf cannot be merged.
        assert!(merge_pane(&leaf("a"), "a").is_none());
        assert!(merge_pane(&tree, "missing").is_none());
    }

    /// PIN (REQ-466): leaves are reported in fixed first-then-second order,
    /// including when splits are nested on both sides of the root.
    #[test]
    fn collect_leaves_is_in_order() {
        let mut tree = leaf("a");
        tree = split_leaf(&tree, "a", "b", 'x', 0.5).unwrap();
        tree = split_leaf(&tree, "b", "c", 'y', 0.5).unwrap();
        tree = split_leaf(&tree, "a", "d", 'y', 0.3).unwrap();
        // Root: (a|d) then (b|c).
        assert_eq!(collect_leaves(&tree), vec!["a", "d", "b", "c"]);
    }

    /// PIN (REQ-466): only finite ratios strictly inside (0,1) are valid, and
    /// `split_leaf` refuses to store an invalid one.
    #[test]
    fn invalid_ratio_is_rejected() {
        assert!(is_valid_ratio(0.5));
        assert!(is_valid_ratio(f32::MIN_POSITIVE));
        for bad in [
            0.0,
            1.0,
            -0.25,
            1.25,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ] {
            assert!(!is_valid_ratio(bad), "ratio {bad} must be rejected");
            assert!(
                split_leaf(&leaf("a"), "a", "b", 'x', bad).is_none(),
                "split with ratio {bad} must be rejected"
            );
        }
    }

    /// PIN (REQ-466): a split requires an existing target and a genuinely
    /// fresh id, so later ID-addressed operations stay unambiguous.
    #[test]
    fn split_requires_existing_target_and_fresh_id() {
        let tree = leaf("a");
        assert!(split_leaf(&tree, "missing", "b", 'x', 0.5).is_none());
        assert!(split_leaf(&tree, "a", "a", 'x', 0.5).is_none());
        let two = split_leaf(&tree, "a", "b", 'x', 0.5).unwrap();
        assert!(split_leaf(&two, "a", "b", 'y', 0.5).is_none());
    }
}
