use super::*;

#[derive(Clone)]
pub(crate) struct ButtonBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) hovered: State<bool>,
    pub(crate) pressed: State<bool>,
    /// Interaction lock (`.ame` `Button(loading:)` feeds `.loading(...)`,
    /// folded in here so every activation path gates on one flag).
    pub(crate) disabled: bool,
    pub(crate) tooltip: Option<String>,
    pub(crate) selection_group: Option<String>,
    pub(crate) selection_key: Option<String>,
    pub(crate) action_id: Option<String>,
    pub(crate) action_value: Option<String>,
    /// REQ-445: paint tone, used to identify the selected tab (primary) among
    /// the sibling buttons a `.ame` `Tabs` row lowers to.
    pub(crate) tone: ButtonTone,
    /// REQ-445: explicit selection flag for buttons that use a selection group
    /// instead of the primary tone to mark the active tab.
    pub(crate) selected: bool,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    /// Accumulated paint transform active while this button was recorded.
    /// `Affine::IDENTITY` for untransformed widgets (the overwhelmingly common
    /// case); when a parent `.scale(...)` or similar paint-time transform is
    /// active, the hit-test path inverse-maps the pointer before testing.
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct CardBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    /// Effective painted corner radius (before the 1px border inset), used by
    /// the REQ-440 concentric-radius query.
    pub(crate) radius: f32,
    pub(crate) hover_duration_ms: u32,
    pub(crate) hover_easing: crate::view::Easing,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
}

/// Hover target exposed by a `.tooltip()` marker: the identity of its real
/// `ViewKind::Tooltip` child plus the declared delay (text lives on that node).
#[derive(Clone)]
pub(crate) struct TooltipMarker {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) delay_ms: Option<u32>,
}

/// A subtree whose pointer is inside a named custom cursor region.
pub(crate) struct CursorBounds {
    pub(crate) name: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    /// Present when this cursor node is a REQ-560 tooltip marker; the hover
    /// machine uses it to time the bubble the wrapped Tooltip node paints.
    pub(crate) tooltip: Option<TooltipMarker>,
}

/// A subtree whose pointer enter/exit drives named actions.
pub(crate) struct HoverActionBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) enter_action_id: Option<String>,
    pub(crate) exit_action_id: Option<String>,
    pub(crate) exit_delay_ms: u32,
    pub(crate) hover_group_id: Option<String>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
}

/// Runtime state for one currently hovered hover-action target.
#[derive(Clone)]
pub(crate) struct ActiveHoverAction {
    pub(crate) id: ViewId,
    pub(crate) exit_action_id: Option<String>,
    pub(crate) exit_delay: std::time::Duration,
    pub(crate) hover_group_id: Option<String>,
    pub(crate) exit_deadline: Option<Instant>,
}

#[derive(Clone)]
pub(crate) struct OverlayDismissBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) content_x: f32,
    pub(crate) content_y: f32,
    pub(crate) content_width: f32,
    pub(crate) content_height: f32,
}

#[derive(Clone)]
pub(crate) struct FocusTarget {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) is_text_field: bool,
    pub(crate) is_slider: bool,
    pub(crate) is_timeline: bool,
    pub(crate) is_split_pane: bool,
    pub(crate) is_drag_source: bool,
    pub(crate) is_pagination: bool,
}

#[derive(Clone)]
pub(crate) struct ModalFocusTarget {
    pub(crate) identity: crate::view::NodePath,
    pub(crate) is_text_field: bool,
    pub(crate) is_slider: bool,
    pub(crate) is_timeline: bool,
    pub(crate) is_split_pane: bool,
    pub(crate) is_drag_source: bool,
}

/// The calendar month a date picker currently displays. Node-scoped state:
/// navigation does not touch the bound date until a day is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DisplayedMonth {
    pub year: i32,
    pub month: u32,
}

impl DisplayedMonth {
    pub fn new(year: i32, month: u32) -> Self {
        Self { year, month }
    }

    /// Moves one month in `direction` (+1 next, -1 previous) with year wraps.
    pub fn shifted(self, direction: i32) -> Self {
        let total = self.year * 12 + self.month as i32 - 1 + direction;
        Self {
            year: total.div_euclid(12),
            month: (total.rem_euclid(12) + 1) as u32,
        }
    }

    /// English month name, e.g. `January`.
    pub fn month_name(&self) -> &'static str {
        const NAMES: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let month = self.month.clamp(1, 12);
        NAMES[(month - 1) as usize]
    }

    /// Weekday index (0=Monday … 6=Sunday) of this month's first day.
    pub fn first_weekday_index(&self) -> u32 {
        // Zeller-ish: Sakamoto's algorithm, Monday-based.
        let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let month = self.month.clamp(1, 12);
        let mut year = self.year;
        if month < 3 {
            year -= 1;
        }
        let weekday_sunday_zero =
            (year + year / 4 - year / 100 + year / 400 + t[(month - 1) as usize] + 1)
                .rem_euclid(7);
        // Convert Sunday-first to Monday-first.
        ((weekday_sunday_zero + 6) % 7) as u32
    }
}

/// Outcome of a pointer-down on a date picker.
pub use menu::PalettePointerOutcome;

pub enum DatePickOutcome {
    Missed,
    /// Local repaint only (for example, a click on the header label).
    Repaint,
    /// Shift the displayed month by `direction` months.
    Navigate {
        identity: crate::view::NodePath,
        direction: i32,
    },
    /// A day was chosen; the payload is the full `YYYY-MM-DD` date.
    Picked {
        id: ViewId,
        date: String,
    },
}

/// Which part of a color picker the pointer is dragging.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ColorPickerRegion {
    SaturationValue,
    Hue,
}

/// Interaction geometry for a date picker: header nav buttons and the day
/// grid in logical coordinates.
#[derive(Clone)]
pub(crate) struct DatePickerBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) displayed: State<DisplayedMonth>,
    pub(crate) origin_x: f32,
    pub(crate) header_y: f32,
    pub(crate) header_height: f32,
    pub(crate) grid_y: f32,
    pub(crate) cell: f32,
    pub(crate) first_weekday: u32,
    pub(crate) days: u32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

/// Outcome of dragging a timeline (scrubbing playhead, panning offset, moving markers, or resizing regions).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimelineDragUpdate {
    pub id: ViewId,
    pub scrub_time: Option<f64>,
    pub navigation: Option<(f32, f64)>,
    pub marker_move: Option<(usize, f64)>,
    pub marker_range_change: Option<(usize, f64, f64)>,
    pub loop_change: Option<(f64, f64)>,
    pub selection_change: Option<(f64, f64)>,
}

/// Outcome of pressing a timeline: a drag started (with an optional initial
/// scrub time), or a double-click marker edit that does not start a drag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimelinePressOutcome {
    /// A drag started; `scrub_time` is set when the press also scrubbed the
    /// playhead.
    Drag { id: ViewId, scrub_time: Option<f64> },
    /// Double-click on the ruler's empty tick area: request a new marker at
    /// `time` (axis units). The host owns the marker list.
    MarkerAdd { id: ViewId, time: f64 },
    /// Double-click on an existing marker flag: request removal of the marker
    /// at `index`. The host owns the marker list.
    MarkerDelete { id: ViewId, index: usize },
}

/// Drag interaction mode for a timeline: scrubbing playhead, panning view,
/// dragging a marker flag, or resizing/moving a loop/selection region.
#[derive(Clone)]
pub(crate) enum TimelineDragMode {
    Scrub,
    Pan {
        start_x: f64,
        start_offset: f64,
    },
    MoveMarker {
        marker_index: usize,
    },
    ResizeMarkerEnd {
        marker_index: usize,
        start_time: f64,
    },
    ResizeLoopStart {
        current_end: f64,
    },
    ResizeLoopEnd {
        current_start: f64,
    },
    MoveLoop {
        loop_length: f64,
        offset_to_start: f64,
    },
    CreateLoop {
        anchor_time: f64,
    },
    ResizeSelectionStart {
        current_end: f64,
    },
    ResizeSelectionEnd {
        current_start: f64,
    },
    MoveSelection {
        selection_length: f64,
        offset_to_start: f64,
    },
}

/// Interaction and layout geometry for a timeline slot.
#[derive(Clone)]
pub(crate) struct TimelineBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) playhead: f64,
    pub(crate) duration: f64,
    pub(crate) zoom: Option<f32>,
    pub(crate) offset: Option<f64>,
    pub(crate) header_indent: f32,
    pub(crate) axis: crate::view::TimelineTimeAxis,
    pub(crate) markers: Vec<crate::view::TimelineMarkerSpec>,
    pub(crate) loop_region: Option<(f64, f64)>,
    pub(crate) loop_gesture_band: bool,
    pub(crate) selection: Option<(f64, f64)>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) ruler_height: f32,
    pub(crate) disabled: bool,
    pub(crate) clips: Vec<ClipBounds>,
}

pub(crate) struct PaginationBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) page: i64,
    pub(crate) total_pages: i64,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

/// Interaction geometry for an accordion section header.
#[derive(Clone)]
pub(crate) struct AccordionBounds {
    pub(crate) identity: crate::view::NodePath,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) header_height: f32,
    pub(crate) hovered: crate::state::State<bool>,
    pub(crate) clips: Vec<ClipBounds>,
    /// Accumulated paint transform active at recording time (see
    /// `ButtonBounds::paint_transform`).
    pub(crate) paint_transform: vello::kurbo::Affine,
}

/// Interaction geometry for a numeric stepper's −/+ buttons.
pub(crate) struct StepperBounds {
    pub(crate) id: ViewId,
    pub(crate) value: f32,
    pub(crate) step: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) disabled: bool,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

/// Interaction geometry for a color picker: the saturation/value field and
/// the hue bar in logical coordinates.
#[derive(Clone)]
pub(crate) struct ColorPickerBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) color: String,
    pub(crate) area_x: f32,
    pub(crate) area_y: f32,
    pub(crate) area_width: f32,
    pub(crate) area_height: f32,
    pub(crate) hue_x: f32,
    pub(crate) hue_y: f32,
    pub(crate) hue_width: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct SliderBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) value: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) disabled: bool,
    /// REQ-542: `Some` marks a compact DragValue's numeric scrub box.
    pub(crate) scrub: Option<crate::view::DragValueScrub>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct SelectBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) selected: String,
    pub(crate) options: Vec<crate::view::SelectOption>,
    pub(crate) disabled: bool,
    pub(crate) searchable: bool,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    /// Accumulated paint transform active at recording time. Inverse-mapped
    /// for hit decisions; the menu cell math is raw.
    pub(crate) paint_transform: vello::kurbo::Affine,
    pub(crate) menu_x: f32,
    pub(crate) menu_y: f32,
    pub(crate) menu_width: f32,
    pub(crate) menu_scale: f32,
    pub(crate) menu_start: usize,
    pub(crate) visible_count: usize,
    /// Option indices in current menu order (search-filtered when the
    /// control is searchable and the query is non-empty).
    pub(crate) menu_filtered: Vec<usize>,
    pub(crate) search_ime_cursor_rect: Option<(f32, f32, f32, f32)>,
}

/// Ranks select options against a search query: case-insensitive substring
/// on the label. An empty query keeps declaration order.
pub(crate) fn select_filtered_indices(
    options: &[crate::view::SelectOption],
    query: &str,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (0..options.len()).collect();
    }
    // Same ranking shape as the command palette: exact case-insensitive
    // substring matches first (prefix hit beats substring hit), then
    // fuzzy ordered-subsequence matches. Deterministic, stable on ties.
    let mut scored: Vec<(f64, usize)> = options
        .iter()
        .enumerate()
        .filter_map(|(index, option)| {
            let label = option.label.to_lowercase();
            if let Some(position) = label.find(&query) {
                if position == 0 {
                    Some((0.0, index))
                } else {
                    Some((1.0 + position as f64 * 0.01, index))
                }
            } else if crate::widgets::is_ordered_subsequence(&query, &label) {
                Some((2.0, index))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by(|(score_a, index_a), (score_b, index_b)| {
        score_a
            .partial_cmp(score_b)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(index_a.cmp(index_b))
    });
    scored.into_iter().map(|(_, index)| index).collect()
}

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
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) ime_cursor_rect: Option<(f32, f32, f32, f32)>,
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
pub(crate) struct OpenContextMenu {
    pub(crate) identity: crate::view::NodePath,
    pub(crate) target_id: ViewId,
    pub(crate) items: Vec<crate::view::ContextMenuItem>,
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

#[cfg(test)]
mod tests {
    use super::DisplayedMonth;

    #[test]
    fn displayed_month_names_map_one_based_months_accurately() {
        let expected = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        for (index, name) in expected.iter().enumerate() {
            let month = DisplayedMonth::new(2026, (index + 1) as u32);
            assert_eq!(month.month_name(), *name);
        }
        assert_eq!(DisplayedMonth::default().month_name(), "January");
        assert_eq!(DisplayedMonth::new(2026, 99).month_name(), "December");
        assert!(DisplayedMonth::default().first_weekday_index() < 7);
        assert_eq!(DisplayedMonth::new(2026, 12).first_weekday_index(), 1); // 2026-12-01 is Tuesday
    }
}
