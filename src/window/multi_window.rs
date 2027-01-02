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

#![warn(clippy::unwrap_used)]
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
#[path = "tests/multi_window_tests.rs"]
mod tests;
