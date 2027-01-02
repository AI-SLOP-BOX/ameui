use super::*;

#[derive(Clone)]
pub(crate) struct FontPickerBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) selected: String,
    pub(crate) families: Vec<String>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct CommandPaletteBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) commands: Vec<crate::view::CommandEntry>,
    pub(crate) autofocus: bool,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) ime_cursor_rect: Option<(f32, f32, f32, f32)>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct ContextMenuBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) items: Vec<crate::view::ContextMenuItem>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct SelectionBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) group: String,
    pub(crate) key: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct TableCellBounds {
    pub(crate) identity: crate::view::NodePath,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

#[derive(Clone)]
pub(crate) struct ContextMenuFrame {
    pub(crate) items: Vec<crate::view::ContextMenuItem>,
    pub(crate) height: f32,
    pub(crate) selected: usize,
    pub(crate) start_index: usize,
}

#[derive(Clone)]
pub(crate) struct OpenContextMenu {
    pub(crate) identity: crate::view::NodePath,
    pub(crate) target_id: ViewId,
    pub(crate) items: Vec<crate::view::ContextMenuItem>,
    pub(crate) parent_stack: Vec<ContextMenuFrame>,
    pub(crate) anchor_x: f32,
    pub(crate) anchor_y: f32,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) selected: usize,
    pub(crate) start_index: usize,
}

#[derive(Clone)]
pub(crate) struct SplitPaneBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) axis: crate::view::StackAxis,
    pub(crate) ratio: f32,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

/// One header-cell slot whose right edge is draggable to resize the column underneath it.
#[derive(Clone)]
pub(crate) struct TableColumnResizeBounds {
    pub(crate) id: ViewId,
    pub(crate) column: u32,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct DragSourceBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) action_id: String,
    pub(crate) payload: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

/// `(was_drag, accepted drop, released payload even when rejected)`.
pub(crate) type DragRelease = (
    bool,
    Option<(ViewId, String, String, crate::event::DropPosition)>,
    Option<String>,
);

pub(crate) struct DropTargetBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) action_id: String,
    pub(crate) accepts: Vec<crate::view::DropAccept>,
    pub(crate) preview: crate::view::DropPreview,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) scroll_identity: Option<crate::view::NodePath>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

/// Bounds of a `BackdropBlur` panel in a capture pass; the caller renders
/// the scene to an offscreen target, blurs the captured pixels over this
/// rect, and registers them on the renderer for the paint pass.
#[derive(Clone)]
pub(crate) struct BackdropBlurBounds {
    pub(crate) id: ViewId,
    pub(crate) radius: u32,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// Bounds of a `GestureSurface` node; over the surface, OS pinch/pan gestures
/// write their deltas directly into the declared `.ame` Float bindings.
#[derive(Clone)]
pub(crate) struct GestureSurfaceBounds {
    pub(crate) id: ViewId,
    pub(crate) pinch_binding: Option<String>,
    pub(crate) pan_x_binding: Option<String>,
    pub(crate) pan_y_binding: Option<String>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

pub(crate) struct ExternalFileDrag {
    pub(crate) path: String,
    pub(crate) x: f64,
    pub(crate) y: f64,
}

pub(crate) struct KeyboardDrag {
    pub(crate) source: DragSourceBounds,
    pub(crate) target_identity: crate::view::NodePath,
    pub(crate) scroll_identity: Option<crate::view::NodePath>,
    pub(crate) position: crate::event::DropPosition,
}

#[derive(Clone, Copy)]
pub(crate) struct ClipBounds {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct InspectorNodeBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) kind: &'static str,
    pub(crate) label: String,
    pub(crate) layout: Option<String>,
    pub(crate) accessibility: Option<String>,
    pub(crate) depth: usize,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    /// Axis-aligned painted bounds after presentation transforms such as
    /// scale; equal to the layout box when no ancestor transform applies.
    pub(crate) paint_x: f32,
    pub(crate) paint_y: f32,
    pub(crate) paint_width: f32,
    pub(crate) paint_height: f32,
    pub(crate) clip_x: f32,
    pub(crate) clip_y: f32,
    pub(crate) clip_width: f32,
    pub(crate) clip_height: f32,
    pub(crate) is_clipped: bool,
    pub(crate) clips: Vec<ClipBounds>,
}

#[derive(Clone, Copy)]
pub(crate) struct InspectorPanelBounds {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) rows_y: f32,
    pub(crate) row_height: f32,
    pub(crate) visible_rows: usize,
}
