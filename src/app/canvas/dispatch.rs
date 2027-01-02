use super::*;

/// Host-integrated text undo/redo request (REQ-692).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEditUndoAction {
    Undo,
    Redo,
}

/// Commit record emitted when `App::integrates_text_edit_undo` is enabled (REQ-692).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEditUndoRecord {
    pub view_id: crate::view::ViewId,
    pub previous_value: String,
    pub new_value: String,
    pub can_merge: bool,
}

/// Adapts a plain painter closure to [`CanvasSlotDispatch`] with the default
/// always-dirty behavior, matching the pre-caching contract.
pub struct ClosureCanvasDispatch<F> {
    draw: F,
}

impl<F> ClosureCanvasDispatch<F> {
    /// Wraps a painter closure; every slot is treated as dirty.
    pub fn new(draw: F) -> Self {
        Self { draw }
    }
}

impl<F: FnMut(&str, &mut vello::Scene, CanvasBounds)> CanvasSlotDispatch
    for ClosureCanvasDispatch<F>
{
    fn draw(&mut self, canvas_id: &str, scene: &mut vello::Scene, bounds: CanvasBounds) {
        (self.draw)(canvas_id, scene, bounds)
    }
}

/// Bridge between the renderer's Canvas slots and the host application.
/// The renderer calls [`Self::scene_dirty`](Self::scene_dirty) before each
/// slot's paint and only invokes [`Self::draw`](Self::draw) for dirty slots.
pub trait CanvasSlotDispatch {
    /// Record the host's content for one canvas slot into `scene`.
    fn draw(&mut self, canvas_id: &str, scene: &mut vello::Scene, bounds: CanvasBounds);

    /// Whether the slot's scene must be re-recorded this frame. Returning
    /// `false` replays the previously recorded scene.
    fn scene_dirty(&self, canvas_id: &str) -> bool {
        let _ = canvas_id;
        true
    }

    /// Optional non-destructive scene revision (#111). When `Some(rev)`, the
    /// renderer compares `rev` against the cached revision instead of relying
    /// solely on `scene_dirty`.
    fn scene_revision(&self, canvas_id: &str) -> Option<u64> {
        let _ = canvas_id;
        None
    }

    /// Accessibility / tooltip items declared for `canvas_id`.
    fn accessibility_items(&self, canvas_id: &str) -> Vec<crate::app::CanvasAccessibilityItem> {
        let _ = canvas_id;
        Vec::new()
    }

    /// Returns any dynamic tooltip set via `CanvasContext::set_tooltip` during
    /// the last `draw` call (`Some(Some(text))` to show, `Some(None)` to clear,
    /// `None` if `set_tooltip` was not called).
    fn take_dynamic_tooltip(&mut self, canvas_id: &str) -> Option<Option<String>> {
        let _ = canvas_id;
        None
    }
}
