use super::*;

/// One row slot in a selection group: the rendered node id, its identity, and
/// the group key + row key used for chain dispatch.
pub(crate) type SelectionKeyboardTarget = (ViewId, crate::view::NodePath, String, String);

#[path = "focus/part01.rs"]
mod part01;
#[path = "focus/part02.rs"]
mod part02;
#[path = "focus/type_ahead.rs"]
mod type_ahead;

impl WidgetRenderer {
    /// Unified focus identity across all interactive widget families.
    pub(crate) fn focused_identity_path(&self) -> Option<&crate::view::NodePath> {
        self.focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .or(self.focused_pagination.as_ref())
    }

    /// Node id of a focused compact `DragValue` scrub box, if any. The box is
    /// lowered to a TextField, so identity alone cannot distinguish it from an
    /// ordinary field — the scrub spec on the slider hit target does.
    pub fn focused_compact_drag_value_id(&self) -> Option<crate::view::ViewId> {
        let path = self.focused_identity_path()?;
        self.slider_bounds
            .iter()
            .find(|bounds| bounds.identity == *path && bounds.scrub.is_some())
            .map(|bounds| bounds.id)
    }
}

pub use part01::FocusStateSnapshot;
