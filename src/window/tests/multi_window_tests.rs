// Tests moved out of multi_window.rs so the production file stays
// below the inline-test unwrap/clippy targets tracked by #3157.
use super::*;

/// Discriminating pin (modal half): a modal blocks its owner and the rest
/// of the owner's subtree (including siblings), while its own subtree stays
/// focusable; closing it unblocks the owner and restores focus to it.
/// Removing the `is_blocked` guard in `focus`, the modal focus grab in
/// `create`, or the ancestor focus restore in `close` fails this pin.
#[test]
fn pin_modal_blocks_owner_focus_and_restores_it_on_close() {
    let mut graph = WindowGraph::new();
    let root = graph.create(WindowKind::Normal, None).unwrap();
    let editor = graph.create(WindowKind::Normal, Some(root)).unwrap();
    graph.focus(editor).unwrap();
    let modal = graph.create(WindowKind::Modal, Some(editor)).unwrap();

    // The modal grabs focus and blocks its owner's subtree. Unrelated
    // ancestors are not blocked (window-modal, not application-modal).
    assert_eq!(graph.focused(), Some(modal));
    assert!(graph.is_blocked(editor));
    assert!(!graph.is_blocked(root));
    assert_eq!(graph.focus(editor), Err(WindowError::FocusBlocked));
    assert_eq!(graph.focused(), Some(modal), "rejected focus is a no-op");
    assert_eq!(graph.focus(root), Ok(()));
    assert_eq!(graph.focus(modal), Ok(()));

    // A sibling under the blocked owner is blocked too, but the modal's own
    // subtree remains focusable.
    let help = graph.create(WindowKind::Popup, Some(editor)).unwrap();
    assert_eq!(graph.focus(help), Err(WindowError::FocusBlocked));
    let confirm = graph.create(WindowKind::Normal, Some(modal)).unwrap();
    assert_eq!(graph.focus(confirm), Ok(()));

    // Closing the modal (with its subtree) unblocks and restores the owner.
    let report = graph.close(modal).unwrap();
    assert_eq!(report.closed, vec![modal, confirm]);
    assert!(report.focus_moved);
    assert!(!graph.is_blocked(editor));
    assert_eq!(graph.focused(), Some(editor));
    assert_eq!(report.focus_moved_to, Some(editor));
    assert_eq!(graph.focus(editor), Ok(()));
}

/// Discriminating pin (close half): closing a parent cascades to its entire
/// descendant subtree, leaves unrelated windows alive and moves focus to the
/// nearest surviving ancestor. Replacing the cascade with a single-window
/// removal, or dropping focus cleanup, fails this pin.
#[test]
fn pin_close_cascades_whole_subtree_and_moves_focus_to_ancestor() {
    let mut graph = WindowGraph::new();
    let root = graph.create(WindowKind::Normal, None).unwrap();
    let panel = graph.create(WindowKind::Normal, Some(root)).unwrap();
    let child = graph.create(WindowKind::Normal, Some(panel)).unwrap();
    let grandchild = graph.create(WindowKind::Normal, Some(child)).unwrap();
    let other = graph.create(WindowKind::Normal, Some(root)).unwrap();
    assert_eq!(
        graph.descendants_inclusive(panel),
        vec![panel, child, grandchild]
    );
    graph.focus(grandchild).unwrap();

    let report = graph.close(panel).unwrap();
    assert_eq!(report.closed, vec![panel, child, grandchild]);
    assert!(report.focus_moved);
    assert_eq!(report.focus_moved_to, Some(root));
    assert!(!graph.contains(panel));
    assert!(!graph.contains(child));
    assert!(!graph.contains(grandchild));
    assert!(graph.contains(root) && graph.contains(other));
    assert_eq!(graph.focused(), Some(root));
    assert_eq!(graph.len(), 2);

    // Ids are never reused and a second close is a harmless no-op.
    let fresh = graph.create(WindowKind::Normal, None).unwrap();
    assert_eq!(fresh.get(), 6);
    assert_ne!(fresh, panel);
    assert!(graph.close(panel).is_none());
    assert_eq!(graph.len(), 3);
    assert_eq!(graph.focus(grandchild), Err(WindowError::UnknownWindow));
}

/// Cycle rejection: self/ancestor/unknown reparents fail with no mutation,
/// while legal moves (including a no-op re-apply) succeed.
#[test]
fn reparent_rejects_cycles_and_unknown_without_mutation() {
    let mut graph = WindowGraph::new();
    let a = graph.create(WindowKind::Normal, None).unwrap();
    let b = graph.create(WindowKind::Normal, Some(a)).unwrap();
    let c = graph.create(WindowKind::Normal, Some(b)).unwrap();
    let before = graph.clone();

    assert_eq!(graph.reparent(a, Some(a)), Err(WindowError::Cycle));
    assert_eq!(graph.reparent(a, Some(c)), Err(WindowError::Cycle));
    assert_eq!(
        graph.reparent(b, Some(WindowId(999))),
        Err(WindowError::UnknownParent)
    );
    assert_eq!(
        graph.reparent(WindowId(999), None),
        Err(WindowError::UnknownWindow)
    );
    assert_eq!(graph.nodes, before.nodes);
    assert_eq!(graph.focused(), before.focused());

    // Moving c to a is legal; re-applying it is a no-op.
    assert_eq!(graph.reparent(c, Some(a)), Ok(()));
    assert!(graph.get(c).unwrap().is_child_of(a));
    assert_eq!(graph.reparent(c, Some(a)), Ok(()));
    assert!(graph.get(c).unwrap().is_child_of(a));
    assert_eq!(graph.reparent(c, None), Ok(()));
    assert!(graph.get(c).unwrap().is_root());
}

/// Focus consistency: a re-parent that would block the current focus repairs
/// it to a live, unblocked window instead of leaving focus on a blocked one.
#[test]
fn reparent_repairs_focus_so_it_is_never_left_blocked() {
    let mut graph = WindowGraph::new();
    let root = graph.create(WindowKind::Normal, None).unwrap();
    let editor = graph.create(WindowKind::Normal, Some(root)).unwrap();
    graph.focus(editor).unwrap();
    let other_root = graph.create(WindowKind::Normal, None).unwrap();
    // Modal owned by an unrelated root: it grabs focus but does not block
    // the editor in root's subtree.
    let modal = graph.create(WindowKind::Modal, Some(other_root)).unwrap();
    assert_eq!(graph.focused(), Some(modal));
    assert_eq!(graph.focus(editor), Ok(()));
    assert!(!graph.is_blocked(editor));

    // Moving the modal under root now blocks the editor, which had focus.
    graph.reparent(modal, Some(root)).unwrap();
    assert!(graph.is_blocked(editor));
    assert_eq!(graph.focused(), Some(modal));
    assert_eq!(graph.focus(editor), Err(WindowError::FocusBlocked));

    // Moving it back unblocks the editor and focus can return there.
    graph.reparent(modal, Some(other_root)).unwrap();
    assert!(!graph.is_blocked(editor));
    assert_eq!(graph.focus(editor), Ok(()));
}

#[test]
fn newer_stacked_modal_keeps_its_whole_subtree_focusable() {
    let mut graph = WindowGraph::new();
    let root = graph.create(WindowKind::Normal, None).unwrap();
    let older_modal = graph.create(WindowKind::Modal, Some(root)).unwrap();
    let newer_modal = graph.create(WindowKind::Modal, Some(root)).unwrap();
    let child = graph.create(WindowKind::Normal, Some(newer_modal)).unwrap();

    assert!(!graph.is_blocked(newer_modal));
    assert!(
        !graph.is_blocked(child),
        "the older sibling modal must not block the newer modal's subtree"
    );
    assert_eq!(graph.focus(child), Ok(()));
    assert!(graph.is_blocked(older_modal));
}
