//! Transient-for / modal parent window ownership metadata (#953).
//!
//! Lets multi-window desktop apps declare parent/owner relationships for
//! dialogs, sheets, and tool palettes (mapping to Windows `GWLP_HWNDPARENT`,
//! X11 `WM_TRANSIENT_FOR`, Wayland `xdg_toplevel::set_parent`, and macOS
//! `addChildWindow`) while guarding against ownership cycles.

use std::collections::HashMap;

/// Presentation relationship between a secondary window and its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowOwnershipKind {
    /// Independent top-level window.
    #[default]
    Independent,
    /// Stays above its owner and minimizes with it without blocking input.
    Transient,
    /// Modal dialog or sheet bound to its owner window.
    Modal,
}

/// Ownership descriptor attached to a secondary window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowOwnership {
    /// Identifier of the parent/owner window, if any.
    pub parent: Option<u64>,
    /// Relationship kind between child and owner.
    pub kind: WindowOwnershipKind,
}

impl WindowOwnership {
    /// Independent window with no parent.
    pub const fn independent() -> Self {
        Self {
            parent: None,
            kind: WindowOwnershipKind::Independent,
        }
    }

    /// Non-modal child window (`transient_for`).
    pub const fn transient_for(parent: u64) -> Self {
        Self {
            parent: Some(parent),
            kind: WindowOwnershipKind::Transient,
        }
    }

    /// Modal child window owned by `parent`.
    pub const fn modal_for(parent: u64) -> Self {
        Self {
            parent: Some(parent),
            kind: WindowOwnershipKind::Modal,
        }
    }
}

/// Tracks parent relationships across open windows and rejects ownership cycles.
#[derive(Debug, Default, Clone)]
pub struct WindowOwnershipRegistry {
    owners: HashMap<u64, WindowOwnership>,
}

impl WindowOwnershipRegistry {
    /// Create an empty ownership registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` if assigning `parent` as the owner of `child` would form a cycle.
    pub fn would_create_cycle(&self, child: u64, parent: u64) -> bool {
        let mut cursor = Some(parent);
        let mut steps = 0usize;
        while let Some(id) = cursor {
            if id == child {
                return true;
            }
            steps += 1;
            if steps > self.owners.len() + 1 {
                return true;
            }
            cursor = self.owners.get(&id).and_then(|o| o.parent);
        }
        false
    }

    /// Registers or updates ownership for `window_id`.
    ///
    /// Returns `false` and leaves the registry unchanged if the assignment
    /// would create a self-parent or ownership cycle.
    pub fn set_ownership(&mut self, window_id: u64, ownership: WindowOwnership) -> bool {
        if let Some(parent) = ownership.parent
            && self.would_create_cycle(window_id, parent)
        {
            return false;
        }
        self.owners.insert(window_id, ownership);
        true
    }

    /// Returns the ownership record for `window_id`, if registered.
    pub fn get(&self, window_id: u64) -> Option<WindowOwnership> {
        self.owners.get(&window_id).copied()
    }

    /// Returns sorted IDs of direct child windows owned by `parent` (#953).
    #[must_use]
    pub fn children_of(&self, parent: u64) -> Vec<u64> {
        let mut children = self
            .owners
            .iter()
            .filter_map(|(&id, ownership)| (ownership.parent == Some(parent)).then_some(id))
            .collect::<Vec<_>>();
        children.sort_unstable();
        children
    }

    /// Returns sorted IDs of direct modal child windows blocking `parent` (#953).
    #[must_use]
    pub fn modal_children(&self, parent: u64) -> Vec<u64> {
        let mut children = self
            .owners
            .iter()
            .filter_map(|(&id, ownership)| {
                (ownership.parent == Some(parent) && ownership.kind == WindowOwnershipKind::Modal)
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        children.sort_unstable();
        children
    }

    /// Returns `true` if `window_id` has at least one direct modal child (#953).
    #[must_use]
    pub fn is_blocked_by_modal(&self, window_id: u64) -> bool {
        self.owners.values().any(|ownership| {
            ownership.parent == Some(window_id) && ownership.kind == WindowOwnershipKind::Modal
        })
    }

    /// Walks up `parent` links to return the top-level owner window ID for
    /// `window_id` (returning `window_id` itself when independent or if a
    /// defensive step cap is reached) (#953).
    #[must_use]
    pub fn root_owner(&self, window_id: u64) -> u64 {
        let mut current = window_id;
        let max_steps = self.owners.len() + 1;
        for _ in 0..max_steps {
            match self.owners.get(&current).and_then(|o| o.parent) {
                Some(parent) => current = parent,
                None => break,
            }
        }
        current
    }

    /// Removes `window_id` and detaches any children pointing to it.
    pub fn remove(&mut self, window_id: u64) {
        self.owners.remove(&window_id);
        for ownership in self.owners.values_mut() {
            if ownership.parent == Some(window_id) {
                *ownership = WindowOwnership::independent();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ownership_registry_rejects_cycles_and_detaches_on_remove() {
        let mut registry = WindowOwnershipRegistry::new();
        assert!(!registry.set_ownership(1, WindowOwnership::transient_for(1)));

        assert!(registry.set_ownership(2, WindowOwnership::transient_for(1)));
        assert!(registry.set_ownership(3, WindowOwnership::modal_for(2)));
        assert!(!registry.set_ownership(1, WindowOwnership::transient_for(3)));
        assert_eq!(registry.get(3), Some(WindowOwnership::modal_for(2)));

        registry.remove(2);
        assert_eq!(registry.get(2), None);
        assert_eq!(registry.get(3), Some(WindowOwnership::independent()));
    }

    #[test]
    fn ownership_registry_queries_children_modal_blocks_and_root() {
        let mut registry = WindowOwnershipRegistry::new();
        assert!(registry.set_ownership(20, WindowOwnership::transient_for(1)));
        assert!(registry.set_ownership(10, WindowOwnership::modal_for(1)));
        assert!(registry.set_ownership(30, WindowOwnership::modal_for(10)));

        assert_eq!(registry.children_of(1), vec![10, 20]);
        assert_eq!(registry.modal_children(1), vec![10]);
        assert!(registry.is_blocked_by_modal(1));
        assert!(registry.is_blocked_by_modal(10));
        assert!(!registry.is_blocked_by_modal(20));
        assert_eq!(registry.root_owner(30), 1);
        assert_eq!(registry.root_owner(1), 1);

        registry.remove(10);
        assert!(!registry.is_blocked_by_modal(1));
        assert_eq!(registry.modal_children(1), Vec::<u64>::new());
        assert_eq!(registry.root_owner(30), 30);
    }
}
