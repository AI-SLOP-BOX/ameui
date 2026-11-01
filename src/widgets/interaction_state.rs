//! Transient hit-test and interaction bounds collected for a rendered frame.

use super::*;

#[derive(Clone)]
pub(super) struct ButtonBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) hovered: State<bool>,
    pub(super) pressed: State<bool>,
    pub(super) disabled: bool,
    pub(super) tooltip: Option<String>,
    pub(super) selection_group: Option<String>,
    pub(super) selection_key: Option<String>,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct TooltipBounds {
    pub(super) identity: crate::view::NodePath,
    pub(super) text: String,
    pub(super) delay_ms: u32,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct CursorRegionBounds {
    pub(super) cursor: crate::view::CursorShape,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct ToastBounds {
    pub(super) identity: crate::view::NodePath,
    pub(super) message: String,
    pub(super) is_error: bool,
}

#[derive(Clone)]
pub(super) struct ActiveToast {
    pub(super) status: String,
    pub(super) expires_at: Instant,
}

#[derive(Clone)]
pub(super) struct GlobalToast {
    pub(super) message: String,
    pub(super) is_error: bool,
    pub(super) expires_at: Instant,
}

#[derive(Clone)]
pub(super) struct TooltipHover {
    pub(super) identity: crate::view::NodePath,
    pub(super) since: Instant,
    pub(super) delay: std::time::Duration,
}

#[derive(Clone)]
pub(super) struct FocusScopeBounds {
    pub(super) identity: crate::view::NodePath,
    pub(super) trap: bool,
}

#[derive(Clone)]
pub(super) struct OverlayDismissBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) content_x: f32,
    pub(super) content_y: f32,
    pub(super) content_width: f32,
    pub(super) content_height: f32,
    pub(super) modal: bool,
    pub(super) escape_dismiss: bool,
}

#[derive(Clone)]
pub(super) struct FocusTarget {
    #[cfg_attr(not(feature = "accessibility"), allow(dead_code))]
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) is_text_field: bool,
    pub(super) is_slider: bool,
    pub(super) is_split_pane: bool,
    pub(super) is_drag_source: bool,
}

#[derive(Clone)]
pub(super) struct SliderBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) value: f32,
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) step: Option<f32>,
    pub(super) disabled: bool,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SliderTrackGeometry {
    pub(super) frame_width: f32,
    pub(super) start: f32,
    pub(super) length: f32,
}

impl SliderTrackGeometry {
    pub(super) fn new(x: f32, width: f32) -> Self {
        let x = if x.is_finite() { x } else { 0.0 };
        let frame_width = if width.is_finite() {
            width.max(32.0)
        } else {
            32.0
        };
        Self {
            frame_width,
            start: x + 8.0,
            length: (frame_width - 16.0).max(1.0),
        }
    }

    pub(super) fn fraction_at(self, x: f64) -> Option<f32> {
        x.is_finite()
            .then(|| ((x as f32 - self.start) / self.length).clamp(0.0, 1.0))
    }

    pub(super) fn position_at(self, fraction: f32) -> f32 {
        self.start + self.length * fraction.clamp(0.0, 1.0)
    }
}

#[derive(Clone)]
pub(super) struct SelectBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) selected: String,
    pub(super) options: Vec<crate::view::SelectOption>,
    pub(super) disabled: bool,
    pub(super) searchable: bool,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
    pub(super) menu_y: f32,
    pub(super) menu_start: usize,
    pub(super) visible_count: usize,
    pub(super) visible_option_indices: Vec<usize>,
    pub(super) search_height: f32,
}

#[derive(Clone)]
pub(super) struct ContextMenuBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) items: Vec<crate::view::ContextMenuItem>,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct SelectionBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) group: String,
    pub(super) key: String,
    pub(super) exclusive: bool,
    pub(super) disabled: bool,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct CardBounds {
    pub(super) identity: crate::view::NodePath,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct OpenContextMenu {
    pub(super) identity: crate::view::NodePath,
    pub(super) anchor_x: f32,
    pub(super) anchor_y: f32,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) selected: usize,
    pub(super) submenu_path: Vec<usize>,
    pub(super) menu_starts: Vec<usize>,
    pub(super) panels: Vec<ContextMenuPanelBounds>,
}

#[derive(Clone)]
pub(super) struct ContextMenuPanelBounds {
    pub(super) path: Vec<usize>,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) start_index: usize,
    pub(super) visible_rows: usize,
}

#[derive(Clone)]
#[cfg(feature = "accessibility")]
pub(crate) struct ContextMenuAccessibilityTarget {
    pub(crate) wrapper_id: ViewId,
    pub(crate) path: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WidgetPointerCapture {
    Slider,
    SplitPane,
    Scrollbar,
    TableColumn,
}

#[derive(Clone)]
pub(super) struct TableColumnResizeBounds {
    pub(super) table: crate::view::NodePath,
    pub(super) column: u32,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct SplitPaneBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) axis: crate::view::StackAxis,
    pub(super) ratio: f32,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) min_first: f32,
    pub(super) min_second: f32,
    pub(super) clips: Vec<ClipBounds>,
}

impl SplitPaneBounds {
    pub(super) fn ratio_limits(&self) -> (f32, f32) {
        let extent = if self.axis == crate::view::StackAxis::Horizontal {
            self.width
        } else {
            self.height
        };
        if !extent.is_finite() || extent <= 0.0 {
            return (0.05, 0.95);
        }
        let min_first = self.min_first.max(0.0);
        let min_second = self.min_second.max(0.0);
        if min_first + min_second > extent {
            // Both hard minima cannot fit. Retain the framework's percentage
            // bounds; the layout engine will preserve the child constraints.
            return (0.05, 0.95);
        }
        let minimum = (min_first / extent).max(0.05);
        let maximum = (1.0 - min_second / extent).min(0.95);
        if minimum <= maximum {
            (minimum, maximum)
        } else {
            // Explicit pixel minima can conflict with the generic 5–95% ratio
            // range even when they fit the pane. Preserve the valid ratio
            // range rather than producing an invalid clamp interval.
            (0.05, 0.95)
        }
    }

    pub(super) fn clamp_ratio(&self, ratio: f32) -> f32 {
        let (minimum, maximum) = self.ratio_limits();
        if ratio.is_finite() {
            ratio.clamp(minimum, maximum)
        } else {
            self.ratio.clamp(minimum, maximum)
        }
    }
}

#[derive(Clone)]
pub(super) struct DragSourceBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) action_id: String,
    pub(super) payload: String,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct DropTargetBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) action_id: String,
    pub(super) accepts: Vec<crate::view::DropAccept>,
    pub(super) preview: crate::view::DropPreview,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
    pub(super) scroll_identity: Option<crate::view::NodePath>,
}

#[derive(Clone)]
pub(super) struct HoverActionBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) enter_action_id: Option<String>,
    pub(super) exit_action_id: Option<String>,
    pub(super) exit_delay_ms: u32,
    pub(super) hover_group_id: Option<String>,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct ActiveHoverAction {
    pub(super) id: ViewId,
    pub(super) exit_action_id: Option<String>,
    pub(super) exit_delay: std::time::Duration,
    pub(super) hover_group_id: Option<String>,
    pub(super) exit_deadline: Option<Instant>,
}

#[derive(Clone)]
pub(super) struct FocusActionBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) enter_action_id: Option<String>,
    pub(super) exit_action_id: Option<String>,
}

#[derive(Clone)]
pub(super) struct MarkdownLinkBounds {
    pub(super) id: ViewId,
    pub(super) target: String,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) clips: Vec<ClipBounds>,
}

pub(super) struct PendingPointerDrag {
    pub(super) source_id: ViewId,
    pub(super) action_id: String,
    pub(super) payload: String,
    pub(super) source_width: f32,
    pub(super) source_height: f32,
    pub(super) start_x: f64,
    pub(super) start_y: f64,
    pub(super) current_x: f64,
    pub(super) current_y: f64,
    pub(super) active: bool,
    pub(super) suspended: bool,
}

pub(super) struct ExternalFileDrag {
    pub(super) path: String,
    pub(super) x: f64,
    pub(super) y: f64,
}

pub(super) struct ExternalInternalDrag {
    pub(super) payload: String,
    pub(super) x: f64,
    pub(super) y: f64,
}

pub(super) struct KeyboardDrag {
    pub(super) source: DragSourceBounds,
    pub(super) target_identity: crate::view::NodePath,
    pub(super) scroll_identity: Option<crate::view::NodePath>,
    pub(super) position: crate::event::DropPosition,
}

#[derive(Clone, Copy)]
pub(super) struct ClipBounds {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}
