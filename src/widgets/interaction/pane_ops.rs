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
//! Wired: `DockLayout::validate` gates split ratios through [`is_valid_ratio`],
//! `DockLayout::apply_action` verifies real tab-drop split and close merges
//! through [`split_leaf`] / [`merge_pane`] / [`collect_leaves`], and
//! `DockLayout::divider_at` locates a split divider with [`hit_test_divider`].
//! The `.ame` `DockWorkspace` / `DockPane` / `DockTabs` / `DockSplit` pane
//! declarations lower into the same `DockLayout` tree (`lang/lower/widgets/dock.rs`),
//! so their topology is validated against these rewrites too.

use crate::workspace::Rect;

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

/// The split divider under a pointer in a pane tree laid out over a rectangle.
#[allow(dead_code)] // host-facing divider hit-test API (tested here, wired via DockLayout::divider_at)
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PaneDividerHit {
    /// Steps from the root to the hit split: `0` enters `first`, `1` enters
    /// `second`. Empty means the root split itself.
    pub(crate) path: Vec<u8>,
    /// Axis of the hit split (`'x'` for a left/right split, `'y'` for top/bottom).
    pub(crate) axis: char,
    /// Ratio that moves the hit divider to the pointer position, clamped to
    /// the same `0.05..=0.95` window the interactive split drag uses.
    pub(crate) ratio: f32,
}

#[allow(dead_code)]
const DIVIDER_RATIO_MIN: f32 = 0.05;
#[allow(dead_code)]
const DIVIDER_RATIO_MAX: f32 = 0.95;

/// Split `rect` for a pane tree node, repairing a non-finite ratio to `0.5`.
#[allow(dead_code)]
fn split_pane_rect(rect: Rect, axis: char, ratio: f32) -> (Rect, Rect) {
    let ratio = if is_valid_ratio(ratio) { ratio } else { 0.5 };
    let ratio = ratio.clamp(DIVIDER_RATIO_MIN, DIVIDER_RATIO_MAX);
    if axis == 'y' {
        let top = rect.height * ratio;
        (
            Rect::new(rect.x, rect.y, rect.width, top),
            Rect::new(rect.x, rect.y + top, rect.width, rect.height - top),
        )
    } else {
        let left = rect.width * ratio;
        (
            Rect::new(rect.x, rect.y, left, rect.height),
            Rect::new(rect.x + left, rect.y, rect.width - left, rect.height),
        )
    }
}

#[allow(dead_code)]
fn divider_hit_in(
    rect: Rect,
    tree: &PaneTree,
    x: f32,
    y: f32,
    tolerance: f32,
    path: &mut Vec<u8>,
    out: &mut Option<PaneDividerHit>,
) {
    let PaneTree::Split {
        axis,
        first,
        second,
        ratio,
    } = tree
    else {
        return;
    };
    let (first_rect, second_rect) = split_pane_rect(rect, *axis, *ratio);
    // Prefer the deepest divider under the pointer: recurse first, then test
    // this node so a nested split wins over an enclosing one.
    path.push(0);
    divider_hit_in(first_rect, first.as_ref(), x, y, tolerance, path, out);
    path.pop();
    if out.is_some() {
        return;
    }
    path.push(1);
    divider_hit_in(second_rect, second.as_ref(), x, y, tolerance, path, out);
    path.pop();
    if out.is_some() {
        return;
    }
    if *axis == 'y' {
        if rect.height <= 0.0 || rect.width <= 0.0 {
            return;
        }
        let divider_y = rect.y + rect.height * ratio.clamp(DIVIDER_RATIO_MIN, DIVIDER_RATIO_MAX);
        if x >= rect.x - tolerance
            && x <= rect.right() + tolerance
            && (y - divider_y).abs() <= tolerance
        {
            let new_ratio =
                ((y - rect.y) / rect.height).clamp(DIVIDER_RATIO_MIN, DIVIDER_RATIO_MAX);
            *out = Some(PaneDividerHit {
                path: path.clone(),
                axis: 'y',
                ratio: new_ratio,
            });
        }
    } else {
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let divider_x = rect.x + rect.width * ratio.clamp(DIVIDER_RATIO_MIN, DIVIDER_RATIO_MAX);
        if y >= rect.y - tolerance
            && y <= rect.bottom() + tolerance
            && (x - divider_x).abs() <= tolerance
        {
            let new_ratio = ((x - rect.x) / rect.width).clamp(DIVIDER_RATIO_MIN, DIVIDER_RATIO_MAX);
            *out = Some(PaneDividerHit {
                path: path.clone(),
                axis: 'x',
                ratio: new_ratio,
            });
        }
    }
}

/// Locate the split divider nearest to `(x, y)` inside `rect` within `tolerance`.
///
/// The tree is walked depth-first in [`collect_leaves`] order, so when two
/// dividers both fall under the tolerance the deepest (smallest) split wins.
/// Returns `None` for non-finite or non-positive tolerance/coordinates, a
/// lone leaf, or a pointer that misses every divider.
#[allow(dead_code)] // host-facing divider hit-test API
pub(crate) fn hit_test_divider(
    rect: Rect,
    tree: &PaneTree,
    x: f32,
    y: f32,
    tolerance: f32,
) -> Option<PaneDividerHit> {
    if !x.is_finite() || !y.is_finite() || !tolerance.is_finite() || tolerance <= 0.0 {
        return None;
    }
    if !(rect.x.is_finite()
        && rect.y.is_finite()
        && rect.width.is_finite()
        && rect.height.is_finite()
        && rect.width > 0.0
        && rect.height > 0.0)
    {
        return None;
    }
    let mut path = Vec::new();
    let mut out = None;
    divider_hit_in(rect, tree, x, y, tolerance, &mut path, &mut out);
    out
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

    /// PIN (REQ-466): divider hit-testing finds the split under the pointer
    /// and reports the ratio that moves it to the pointer position.
    #[test]
    fn divider_hit_test_reports_split_and_ratio() {
        let root = Rect::new(0.0, 0.0, 200.0, 100.0);
        let mut tree = leaf("a");
        tree = split_leaf(&tree, "a", "b", 'x', 0.5).unwrap();
        let hit = hit_test_divider(root, &tree, 101.0, 50.0, 4.0).expect("divider at x=100");
        assert!(hit.path.is_empty());
        assert_eq!(hit.axis, 'x');
        assert!((hit.ratio - 0.505).abs() < 1e-4, "ratio {}", hit.ratio);
        assert!(hit_test_divider(root, &tree, 50.0, 50.0, 4.0).is_none());
        assert!(hit_test_divider(root, &tree, 104.0, 50.0, 2.0).is_none());
        assert!(hit_test_divider(root, &leaf("a"), 100.0, 50.0, 4.0).is_none());
        assert!(hit_test_divider(root, &tree, f32::NAN, 50.0, 4.0).is_none());
        assert!(hit_test_divider(root, &tree, 100.0, 50.0, 0.0).is_none());
    }

    /// PIN (REQ-466): a nested divider is reported with its path, and both
    /// axes clamp the new ratio to the interactive drag window.
    #[test]
    fn divider_hit_test_finds_nested_split_and_clamps_ratio() {
        let root = Rect::new(0.0, 0.0, 400.0, 200.0);
        let mut tree = leaf("a");
        tree = split_leaf(&tree, "a", "b", 'x', 0.5).unwrap();
        tree = split_leaf(&tree, "b", "c", 'y', 0.5).unwrap();
        // Second half is x in [200, 400]; the nested y split runs at y = 100.
        let hit = hit_test_divider(root, &tree, 300.0, 98.0, 3.0).expect("nested divider");
        assert_eq!(hit.path, vec![1]);
        assert_eq!(hit.axis, 'y');
        assert!((hit.ratio - 0.49).abs() < 1e-4, "ratio {}", hit.ratio);
        // Dragging past the edge clamps into the 0.05..=0.95 window.
        let mut wide = leaf("a");
        wide = split_leaf(&wide, "a", "b", 'x', 0.94).unwrap();
        let edge = hit_test_divider(root, &wide, 399.0, 100.0, 30.0).expect("root divider");
        assert!((edge.ratio - 0.95).abs() < 1e-4, "ratio {}", edge.ratio);
    }
}
