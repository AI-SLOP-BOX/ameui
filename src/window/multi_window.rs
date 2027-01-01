//! REQ-566: pure multi-window graph — create / close / re-parent / focus.
//!
//! This is the headless core behind "create and close multiple windows from
//! Rust/.ame, with parent/child, modal and focus staying consistent". It owns
//! no OS window and performs no I/O; a host drives it with its own events and
//! reads the resulting graph/focus back out.
//!
//! * [`WindowId`] is opaque, monotonic and never reused after close.
//! * [`WindowKind`] is [`Normal`](WindowKind::Normal),
//!   [`Modal`](WindowKind::Modal) or [`Popup`](WindowKind::Popup).
//! * [`WindowGraph`] holds the parent links and the focused window:
//!   - [`create`](WindowGraph::create) validates the parent, and a modal grabs
//!     focus on creation so its owner is never left blocked with focus on it;
//!   - [`close`](WindowGraph::close) is a **cascade close**: the target and its
//!     whole descendant subtree are closed together and focus moves to the
//!     nearest surviving, unblocked ancestor;
//!   - [`reparent`](WindowGraph::reparent) rejects self-parenting and cycles
//!     without any mutation, and repairs focus if the move would block it;
//!   - [`focus`](WindowGraph::focus) rejects unknown and modal-blocked windows,
//!     leaving the current focus untouched on rejection.
//!
//! A [`Modal`](WindowKind::Modal) blocks its owner's whole subtree except its
//! own subtree (so stacked modals and popups owned by the modal stay usable).
//! A root modal blocks the whole graph. Focus is therefore always either
//! cleared or on a live, unblocked window.
//!
//! The two discriminating pins are `pin_modal_blocks_owner_focus_and_restores_it_on_close`
//! and `pin_close_cascades_whole_subtree_and_moves_focus_to_ancestor`:
//! removing the modal focus guard / focus restore, or replacing the cascade
//! with a single-window close, fails them.
//!
//! HONEST SCOPE / RESIDUAL: no real winit/OS window, no `.ame` DSL declaration,
//! no event/paint wiring and no native modal sheet. This module only models the
//! graph; a host adapter must create real windows, feed focus/close events in
//! and apply the reported focus/cascade changes to its windowing backend.

use std::collections::{BTreeMap, BTreeSet};

/// Opaque window id; ids are monotonic and never reused after close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(u64);

impl WindowId {
    /// Numeric value, for host diagnostics and event payloads.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for WindowId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "window-{}", self.0)
    }
}

/// The role a window plays in its parent/child relationship.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WindowKind {
    /// A regular window (root or child); never blocks focus.
    #[default]
    Normal,
    /// Blocks its owner's subtree while it is live; grabs focus on creation.
    Modal,
    /// A transient, non-focus-stealing window (tooltips, menus, popovers).
    Popup,
}

impl WindowKind {
    pub fn is_modal(self) -> bool {
        matches!(self, Self::Modal)
    }
}

/// Failure reasons for graph operations. A failed operation never mutates the
/// graph or the focused window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowError {
    /// The window id is not live.
    UnknownWindow,
    /// The requested parent id is not live.
    UnknownParent,
    /// A window cannot be its own parent or an ancestor's child.
    Cycle,
    /// Focus was requested for a window blocked by a live modal.
    FocusBlocked,
}

impl std::fmt::Display for WindowError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::UnknownWindow => "unknown window",
            Self::UnknownParent => "unknown parent window",
            Self::Cycle => "window parent cycle",
            Self::FocusBlocked => "focus blocked by a modal window",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for WindowError {}

/// One live window node; `parent` is the owner/modal scope (`None` = root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowNode {
    pub id: WindowId,
    pub parent: Option<WindowId>,
    pub kind: WindowKind,
}

impl WindowNode {
    fn new(id: WindowId, parent: Option<WindowId>, kind: WindowKind) -> Self {
        Self { id, parent, kind }
    }

    pub fn is_root(&self) -> bool {
        self.parent.is_none()
    }

    pub fn is_child_of(&self, parent: WindowId) -> bool {
        self.parent == Some(parent)
    }

    pub fn is_modal(&self) -> bool {
        self.kind.is_modal()
    }
}

/// What happened when a window closed: the full cascade set and where focus
/// ended up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloseReport {
    /// Every window closed by the cascade, including the target, in ascending
    /// id order.
    pub closed: Vec<WindowId>,
    /// True when the closed subtree owned focus, so focus had to move.
    pub focus_moved: bool,
    /// Focus after the close. Equals the previous focus when the closed subtree
    /// did not own it; `None` when there was no surviving focus target.
    pub focus_moved_to: Option<WindowId>,
}

/// Pure registry of live windows, their parent links and the focused window.
#[derive(Debug, Clone)]
pub struct WindowGraph {
    nodes: BTreeMap<WindowId, WindowNode>,
    next_id: u64,
    focused: Option<WindowId>,
}

impl Default for WindowGraph {
    fn default() -> Self {
        Self {
            nodes: BTreeMap::new(),
            next_id: 1,
            focused: None,
        }
    }
}

impl WindowGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.nodes.contains_key(&id)
    }

    pub fn get(&self, id: WindowId) -> Option<&WindowNode> {
        self.nodes.get(&id)
    }

    /// Live ids in ascending creation order.
    pub fn ids(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.nodes.keys().copied()
    }

    pub fn focused(&self) -> Option<WindowId> {
        self.focused
    }

    /// Live children of `parent`, in ascending id order.
    pub fn children_of(&self, parent: WindowId) -> Vec<WindowId> {
        self.nodes
            .values()
            .filter(|node| node.is_child_of(parent))
            .map(|node| node.id)
            .collect()
    }

    /// `id` and all its live descendants, in ascending id order. This is the
    /// set a [`close`](Self::close) cascade removes.
    pub fn descendants_inclusive(&self, id: WindowId) -> Vec<WindowId> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![id];
        while let Some(cursor) = stack.pop() {
            if !self.contains(cursor) || !seen.insert(cursor) {
                continue;
            }
            stack.extend(self.children_of(cursor));
        }
        seen.into_iter().collect()
    }

    /// True when `id` cannot take focus because a live modal blocks it.
    ///
    /// A modal blocks its owner's subtree except its own subtree; a root modal
    /// blocks the whole graph. Unknown ids are not "blocked" (focus rejects them
    /// as [`WindowError::UnknownWindow`] first).
    pub fn is_blocked(&self, id: WindowId) -> bool {
        if !self.contains(id) {
            return false;
        }
        self.nodes.values().any(|modal| {
            if !modal.is_modal() {
                return false;
            }
            let in_owner_scope = match modal.parent {
                Some(owner) => self.is_in_subtree(id, owner),
                None => true,
            };
            let in_modal_scope = self.is_in_subtree(id, modal.id);
            if !in_owner_scope || in_modal_scope {
                return false;
            }
            let inside_newer_sibling_modal = self.nodes.values().any(|other| {
                other.is_modal()
                    && other.id != modal.id
                    && other.parent == modal.parent
                    && other.id.0 > modal.id.0
                    && self.is_in_subtree(id, other.id)
            });
            if inside_newer_sibling_modal {
                return false;
            }
            true
        })
    }

    /// Create a window under `parent` (a root when `None`). Returns
    /// [`WindowError::UnknownParent`] without consuming an id when the parent is
    /// not live. A modal grabs focus on creation (falling back to an already
    /// live topmost modal if this one is itself blocked) so its owner is never
    /// left blocked while holding focus.
    pub fn create(
        &mut self,
        kind: WindowKind,
        parent: Option<WindowId>,
    ) -> Result<WindowId, WindowError> {
        if let Some(p) = parent
            && !self.contains(p)
        {
            return Err(WindowError::UnknownParent);
        }
        let id = WindowId(self.next_id);
        self.next_id += 1;
        self.nodes.insert(id, WindowNode::new(id, parent, kind));
        if kind.is_modal() {
            self.focused = self.choose_focus(Some(id), parent);
        }
        Ok(id)
    }

    /// Close a window and its whole descendant subtree (a cascade close).
    /// Focus moves to the nearest surviving, unblocked ancestor when the closed
    /// subtree owned it; ids of closed windows are never reused. Returns `None`
    /// for an unknown id without changing anything.
    pub fn close(&mut self, id: WindowId) -> Option<CloseReport> {
        if !self.contains(id) {
            return None;
        }
        let closed = self.descendants_inclusive(id);
        let owner = self.nodes.get(&id).and_then(|node| node.parent);
        let old_focus = self.focused;
        let focus_moved = old_focus.is_some_and(|focus| closed.contains(&focus));

        for removed in &closed {
            self.nodes.remove(removed);
        }

        let preferred = if focus_moved {
            owner
        } else {
            old_focus.and_then(|focus| self.nodes.get(&focus).and_then(|node| node.parent))
        };
        self.focused = self.choose_focus(old_focus, preferred);
        Some(CloseReport {
            closed,
            focus_moved,
            focus_moved_to: self.focused,
        })
    }

    /// Re-parent `id` under `new_parent`. Rejects unknown ids, self-parenting
    /// and cycles (moving an ancestor under its own descendant) without any
    /// mutation. Re-applying the current parent is a successful no-op. If the
    /// move would block the current focus, focus is repaired to a live,
    /// unblocked window (never left blocked).
    pub fn reparent(
        &mut self,
        id: WindowId,
        new_parent: Option<WindowId>,
    ) -> Result<(), WindowError> {
        if !self.contains(id) {
            return Err(WindowError::UnknownWindow);
        }
        if let Some(p) = new_parent {
            if !self.contains(p) {
                return Err(WindowError::UnknownParent);
            }
            if self.is_in_subtree(p, id) {
                return Err(WindowError::Cycle);
            }
        }

        let old_focus = self.focused;
        if let Some(node) = self.nodes.get_mut(&id) {
            node.parent = new_parent;
        }
        let preferred =
            old_focus.and_then(|focus| self.nodes.get(&focus).and_then(|node| node.parent));
        self.focused = self.choose_focus(old_focus, preferred);
        Ok(())
    }

    /// Move focus to a live, unblocked window. Focusing a closed/unknown id or a
    /// window blocked by a modal is rejected and leaves focus untouched.
    pub fn focus(&mut self, id: WindowId) -> Result<(), WindowError> {
        if !self.contains(id) {
            return Err(WindowError::UnknownWindow);
        }
        if self.is_blocked(id) {
            return Err(WindowError::FocusBlocked);
        }
        self.focused = Some(id);
        Ok(())
    }

    /// True when `candidate` is `ancestor` itself or sits below it in the
    /// parent chain (i.e. `candidate` is inside `ancestor`'s subtree).
    fn is_in_subtree(&self, candidate: WindowId, ancestor: WindowId) -> bool {
        let mut cursor = Some(candidate);
        // Bounded by the number of live windows: even with corrupted links this
        // can never loop forever.
        for _ in 0..=self.nodes.len() {
            match cursor {
                Some(current) if current == ancestor => return true,
                Some(current) => {
                    cursor = self.nodes.get(&current).and_then(|node| node.parent);
                }
                None => return false,
            }
        }
        false
    }

    fn focus_valid(&self, id: WindowId) -> bool {
        self.contains(id) && !self.is_blocked(id)
    }

    /// Pick a focus target that is always live and unblocked: keep a still-valid
    /// focus, else walk up from a preferred ancestor, else take the newest live
    /// modal, else clear focus (a root modal being the last one closed).
    fn choose_focus(&self, old: Option<WindowId>, preferred: Option<WindowId>) -> Option<WindowId> {
        if let Some(focus) = old
            && self.focus_valid(focus)
        {
            return Some(focus);
        }
        let mut cursor = preferred;
        for _ in 0..=self.nodes.len() {
            match cursor {
                Some(ancestor) => {
                    if self.focus_valid(ancestor) {
                        return Some(ancestor);
                    }
                    cursor = self.nodes.get(&ancestor).and_then(|node| node.parent);
                }
                None => break,
            }
        }
        self.nodes
            .values()
            .filter(|node| node.is_modal() && self.focus_valid(node.id))
            .map(|node| node.id)
            .max_by_key(|id| id.get())
    }
}

#[cfg(test)]
mod tests {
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
}
