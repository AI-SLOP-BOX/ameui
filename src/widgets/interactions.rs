//! Renderer hit-testing queries and the entrypoint for interaction behavior.
//! Focus, hover, controls, selection, and drag state live in sibling modules.

use super::*;

#[path = "interactions/controls.rs"]
mod controls;
#[path = "interactions/drag.rs"]
mod drag;
#[path = "interactions/focus.rs"]
mod focus;
#[path = "interactions/hover.rs"]
mod hover;
#[path = "interactions/selection.rs"]
mod selection;

impl WidgetRenderer {
    /// Returns the target of the topmost Markdown link under a logical point.
    pub fn markdown_link_at(&self, x: f64, y: f64) -> Option<(ViewId, String)> {
        self.markdown_link_bounds
            .iter()
            .rev()
            .find(|bounds| contains_markdown_link(bounds, x, y))
            .map(|bounds| (bounds.id, bounds.target.clone()))
    }

    /// Returns the topmost button containing a point in logical pixels.
    pub fn button_at(&self, x: f64, y: f64) -> Option<ViewId> {
        self.button_bounds
            .iter()
            .rev()
            .find(|bounds| !bounds.disabled && contains(bounds, x, y))
            .map(|bounds| bounds.id)
    }

    /// Returns a button's logical-pixel rectangle from the most recent layout.
    pub fn button_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.button_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
    }

    /// Returns a selection item's rendered logical-pixel hit rectangle.
    pub fn selection_item_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.selection_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
    }

    /// Return a point safely inside the visible, topmost hit region for a
    /// button or selection item. Headless tools use this to choose among
    /// duplicate labels in inactive responsive branches and clipped lists.
    pub fn interactive_center(&self, id: ViewId) -> Option<(f64, f64)> {
        let center = if let Some(bounds) = self.selection_bounds.iter().find(|b| b.id == id) {
            visible_interaction_center(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                &bounds.clips,
            )
        } else {
            let bounds = self
                .button_bounds
                .iter()
                .find(|bounds| bounds.id == id && !bounds.disabled)?;
            visible_interaction_center(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                &bounds.clips,
            )
        }?;

        let topmost_selection = self
            .selection_bounds
            .iter()
            .rev()
            .find(|bounds| contains_selection(bounds, center.0, center.1))
            .map(|bounds| bounds.id);
        if topmost_selection == Some(id) {
            return Some(center);
        }
        if topmost_selection.is_none() && self.button_at(center.0, center.1) == Some(id) {
            return Some(center);
        }
        None
    }

    /// Returns a view node's local logical-pixel rectangle from the most
    /// recent layout. Coordinates are relative to the node's parent.
    #[doc(hidden)]
    pub fn layout_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        if self.responsive_hidden_nodes.contains(&id) {
            return None;
        }
        let layout_node = *self.layout_nodes.get(&id)?;
        let bounds = self.layout_tree.layout(layout_node).ok()?;
        Some([
            bounds.location.x,
            bounds.location.y,
            bounds.size.width,
            bounds.size.height,
        ])
    }

    /// Origin used when painting the root layout into the logical viewport.
    #[cfg(any(feature = "testing", test))]
    pub(crate) fn layout_origin(&self) -> Option<[f32; 2]> {
        let shell = self.layout_tree.layout(self.layout_shell?).ok()?;
        Some([shell.location.x, shell.location.y + 28.0])
    }

    /// Returns the focused built-in button and its logical-pixel rectangle.
    pub fn focused_button_bounds(&self) -> Option<(ViewId, [f32; 4])> {
        let identity = self.focused_button.as_ref()?;
        let bounds = self
            .button_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)?;
        Some((bounds.id, [bounds.x, bounds.y, bounds.width, bounds.height]))
    }
}
