//! REQ-548: OS window / notification lifecycle (pure core).
//!
//! Models the host-facing state around OS windows, notifications and the tray
//! without performing any of it:
//!
//! * [`WindowManager`] owns [`WindowHandle`]s with stable, never-reused
//!   [`WindowId`]s; closing re-parents children to the closed window's parent
//!   and moves focus there. [`WindowManager::reparent`] rejects self-parenting
//!   and cycles without mutating state.
//! * [`NotificationAction`] maps to a [`TypedEvent`] — the typed app event hosts
//!   re-dispatch into the framework; the mapping is total and keeps payloads.
//! * [`NotificationPermission`] chooses the visible route. Granted OS delivery
//!   and denied in-app fallback carry the **same** typed event, so denial can
//!   neither drop the action nor panic.
//! * [`TrayState`] is a declarative icon/tooltip/menu snapshot;
//!   [`TrayState::sync`] reports which fields changed so hosts skip redundant
//!   OS calls.
//!
//! HONEST SCOPE / RESIDUAL: no real winit window, OS notification API, tray
//! handle or permission prompt. A host adapter must create real windows, present
//! [`NotificationDelivery`], feed real permission results in and push tray
//! diffs. This module performs no I/O, spawns no threads and reads no clock.

use std::collections::BTreeMap;

mod notification_delivery;
mod tray_state;
#[cfg(test)]
mod tests;

pub use notification_delivery::{
    DeliveryRoute, FallbackReason, InAppNotification, NotificationAction, NotificationDelivery,
    NotificationPermission, NotificationRequest, TypedEvent,
};
pub use tray_state::{TrayMenuItem, TrayState};

// ---------------------------------------------------------------------------
// Windows: stable ids, parent/child scope, focus and cleanup on close
// ---------------------------------------------------------------------------

/// Opaque window id; ids are never reused after close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(u64);

impl WindowId {
    /// Numeric value, for host diagnostics and menu item ids.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// A live window; `parent` is owner/modal scope (`None` = root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowHandle {
    pub id: WindowId,
    pub parent: Option<WindowId>,
}

impl WindowHandle {
    pub fn new(id: WindowId, parent: Option<WindowId>) -> Self {
        Self { id, parent }
    }

    pub fn is_root(&self) -> bool {
        self.parent.is_none()
    }

    pub fn is_child_of(&self, parent: WindowId) -> bool {
        self.parent == Some(parent)
    }
}

/// Failure reasons for window operations (failed ops never mutate state).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowError {
    /// The window id is not live.
    UnknownWindow,
    /// The requested parent id is not live.
    UnknownParent,
    /// A window cannot be its own parent or an ancestor's child.
    Cycle,
}

impl std::fmt::Display for WindowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::UnknownWindow => "unknown window",
            Self::UnknownParent => "unknown parent window",
            Self::Cycle => "window parent cycle",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for WindowError {}

/// What happened when a window closed: which surviving children were re-parented
/// and whether focus had to move.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloseReport {
    /// Children of the closed window, in ascending id order. Each now points at
    /// the closed window's parent (or is a root).
    pub reparented: Vec<WindowId>,
    /// True when the closed window owned focus; focus moved to its parent if that
    /// survived, otherwise it was cleared.
    pub focus_moved: bool,
}

/// Pure registry of live windows, their parent links and the focused window.
#[derive(Debug, Clone)]
pub struct WindowManager {
    windows: BTreeMap<WindowId, WindowHandle>,
    next_id: u64,
    focused: Option<WindowId>,
}

impl Default for WindowManager {
    fn default() -> Self {
        Self {
            windows: BTreeMap::new(),
            next_id: 1,
            focused: None,
        }
    }
}

impl WindowManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.windows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.windows.contains_key(&id)
    }

    pub fn get(&self, id: WindowId) -> Option<&WindowHandle> {
        self.windows.get(&id)
    }

    /// Live ids in ascending creation order.
    pub fn ids(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.windows.keys().copied()
    }

    pub fn focused(&self) -> Option<WindowId> {
        self.focused
    }

    /// Live children of `parent`, in ascending id order.
    pub fn children_of(&self, parent: WindowId) -> Vec<WindowId> {
        self.windows
            .values()
            .filter(|h| h.is_child_of(parent))
            .map(|h| h.id)
            .collect()
    }

    /// Create a window under `parent` (a root when `None`). Returns
    /// [`WindowError::UnknownParent`] without consuming an id when the parent is
    /// not live.
    pub fn create(&mut self, parent: Option<WindowId>) -> Result<WindowId, WindowError> {
        if let Some(p) = parent {
            if !self.contains(p) {
                return Err(WindowError::UnknownParent);
            }
        }
        let id = WindowId(self.next_id);
        self.next_id += 1;
        self.windows.insert(id, WindowHandle::new(id, parent));
        Ok(id)
    }

    /// Close a window. Surviving children are re-parented to its parent, focus
    /// moves to that parent (or clears), and the id is never reused. Returns
    /// `None` for an unknown id without changing anything.
    pub fn close(&mut self, id: WindowId) -> Option<CloseReport> {
        let (parent, children) = {
            let handle = self.windows.get(&id)?;
            (handle.parent, self.children_of(id))
        };

        for child in &children {
            if let Some(handle) = self.windows.get_mut(child) {
                handle.parent = parent;
            }
        }
        self.windows.remove(&id);

        let focus_moved = self.focused == Some(id);
        if focus_moved {
            self.focused = parent.filter(|p| self.contains(*p));
        }
        Some(CloseReport {
            reparented: children,
            focus_moved,
        })
    }

    /// Re-parent `id` under `new_parent`. Rejects unknown ids, self-parenting
    /// and cycles (moving an ancestor under its own descendant) without any
    /// mutation. Re-applying the current parent is a successful no-op.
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
            if p == id || self.is_descendant_of(id, p) {
                return Err(WindowError::Cycle);
            }
        }
        if let Some(handle) = self.windows.get_mut(&id) {
            handle.parent = new_parent;
        }
        Ok(())
    }

    /// Move focus to a live window. Focusing a closed/unknown id is rejected and
    /// leaves the current focus untouched.
    pub fn focus(&mut self, id: WindowId) -> Result<(), WindowError> {
        if !self.contains(id) {
            return Err(WindowError::UnknownWindow);
        }
        self.focused = Some(id);
        Ok(())
    }

    /// True when `candidate` sits below `ancestor` in the parent chain.
    fn is_descendant_of(&self, ancestor: WindowId, candidate: WindowId) -> bool {
        let mut cursor = Some(candidate);
        // Bounded by the number of live windows: even if a caller somehow
        // corrupted the links, this can never loop forever.
        for _ in 0..self.windows.len() {
            match cursor {
                Some(p) if p == ancestor => return true,
                Some(p) => cursor = self.windows.get(&p).and_then(|h| h.parent),
                None => return false,
            }
        }
        false
    }
}
