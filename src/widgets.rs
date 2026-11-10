//! Initial renderer for the built-in declarative widgets.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    time::Instant,
};

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Cursor, Ellipsize, EllipsizeHeightLimit, Family, FontSystem,
    Metrics, Scroll, Shaping, Style as TextStyle, SwashCache, UnderlineStyle, Weight, Wrap,
};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;
use vello::{
    Scene,
    kurbo::{Affine, Rect, RoundedRect},
    peniko::{Blob, Color, Fill, ImageAlphaType, ImageBrush, ImageData, ImageFormat},
};

#[cfg(target_os = "macos")]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Hiragino Sans";
#[cfg(target_os = "windows")]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Yu Gothic UI";
#[cfg(target_os = "linux")]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Noto Sans CJK JP";
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub const DEFAULT_UI_FONT_FAMILY: &str = "sans-serif";

pub const UI_FONT_FAMILY: &str = DEFAULT_UI_FONT_FAMILY;

/// Returns Cosmic-Text attributes for the system default UI font family.
pub fn ui_font_attrs() -> Attrs<'static> {
    Attrs::new().family(Family::Name(DEFAULT_UI_FONT_FAMILY))
}

pub(crate) fn ui_font_attrs_with(custom_font: Option<&str>) -> Attrs<'_> {
    if let Some(font) = custom_font {
        Attrs::new().family(Family::Name(font))
    } else {
        Attrs::new().family(Family::Name(DEFAULT_UI_FONT_FAMILY))
    }
}

use crate::{
    app::Viewport,
    asset::{AssetData, AssetKey, AssetMime, AssetStore},
    event::KeyModifiers,
    image::ImageDecoder,
    layout::{FlexStyle, LayoutSize, LayoutTree, length},
    state::{State, StateContext, ViewStateStore},
    svg::SvgRasterizer,
    theme::Theme,
    view::{
        BadgeTone, ButtonSize, ButtonTone, StackAxis, TextRole, TextSpan, TextSpanStyle,
        TextWeight, ViewId, ViewKind, ViewNode, ViewTree,
    },
};

fn finite_scroll_offset(offset: f32, max_offset: f32) -> f32 {
    if offset.is_finite() {
        offset.clamp(0.0, max_offset.max(0.0))
    } else {
        0.0
    }
}

fn elastic_overscroll(displacement: f32, viewport_extent: f32) -> f32 {
    if !displacement.is_finite() || !viewport_extent.is_finite() || viewport_extent <= 0.0 {
        return 0.0;
    }
    let limit = (viewport_extent * 0.28).clamp(24.0, 120.0);
    limit * (displacement / limit).tanh()
}

fn text_measurement_entry_bytes(key: &(String, u32, u32)) -> usize {
    key.0
        .len()
        .saturating_add(std::mem::size_of::<(f32, f32)>())
}

#[derive(Clone)]
struct ButtonBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    hovered: State<bool>,
    pressed: State<bool>,
    disabled: bool,
    tooltip: Option<String>,
    selection_group: Option<String>,
    selection_key: Option<String>,
    action_id: Option<String>,
    action_value: Option<String>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

#[derive(Clone)]
struct CardBounds {
    identity: crate::view::NodePath,
    hover_duration_ms: u32,
    hover_easing: crate::view::Easing,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

/// A subtree whose pointer enter/exit drives named actions.
struct HoverActionBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    enter_action_id: Option<String>,
    exit_action_id: Option<String>,
    exit_delay_ms: u32,
    hover_group_id: Option<String>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

/// Runtime state for one currently hovered hover-action target.
#[derive(Clone)]
struct ActiveHoverAction {
    id: ViewId,
    exit_action_id: Option<String>,
    exit_delay: std::time::Duration,
    hover_group_id: Option<String>,
    exit_deadline: Option<Instant>,
}

/// Uniform-grid candidate index for pointer interactions. It narrows repeated
/// hover/press checks to buttons intersecting the pointer's 128px cell while
/// preserving the original tree order for overlapping targets.
#[derive(Default)]
struct ButtonHitIndex {
    cells: HashMap<(i32, i32), Vec<usize>>,
    oversized: Vec<usize>,
    by_identity: HashMap<crate::view::NodePath, usize>,
    by_id: HashMap<ViewId, usize>,
    indexed_len: Option<usize>,
}

/// Reusable uniform-grid index for non-button pointer targets. Bounds are
/// rebuilt only when the target count changes or the active frame invalidates
/// the index, so pointer moves do not allocate a temporary rectangle array.
#[derive(Default)]
struct RectHitIndex {
    cells: HashMap<(i32, i32), Vec<usize>>,
    oversized: Vec<usize>,
    indexed_len: Option<usize>,
}

/// Maps stable interaction identities back to current-frame metadata. Text
/// input, captured drags, and focus lookups can all hit this on event hot paths.
#[derive(Default)]
struct IdentityIndex {
    indices: HashMap<crate::view::NodePath, usize>,
    last_indices: HashMap<crate::view::NodePath, usize>,
    indexed_len: Option<usize>,
}

impl IdentityIndex {
    fn invalidate(&mut self) {
        self.indices.clear();
        self.last_indices.clear();
        self.indexed_len = None;
    }

    fn index_of(
        &mut self,
        len: usize,
        mut identity_at: impl FnMut(usize) -> crate::view::NodePath,
        identity: &crate::view::NodePath,
    ) -> Option<usize> {
        if self.indexed_len != Some(len) {
            self.indices.clear();
            self.last_indices.clear();
            for index in 0..len {
                // Keep the same first-match rule as the former linear scans.
                let identity = identity_at(index);
                self.indices.entry(identity.clone()).or_insert(index);
                self.last_indices.insert(identity, index);
            }
            self.indexed_len = Some(len);
        }
        self.indices.get(identity).copied()
    }

    fn last_index_of(
        &mut self,
        len: usize,
        identity_at: impl FnMut(usize) -> crate::view::NodePath,
        identity: &crate::view::NodePath,
    ) -> Option<usize> {
        self.index_of(len, identity_at, identity)?;
        self.last_indices.get(identity).copied()
    }
}

impl RectHitIndex {
    fn invalidate(&mut self) {
        self.indexed_len = None;
        self.cells.clear();
        self.oversized.clear();
    }

    fn candidates(
        &mut self,
        len: usize,
        mut rect_at: impl FnMut(usize) -> [f32; 4],
        x: f64,
        y: f64,
    ) -> Vec<usize> {
        if self.indexed_len != Some(len) {
            self.cells.clear();
            self.oversized.clear();
            for index in 0..len {
                let [left, top, width, height] = rect_at(index);
                let right = left + width;
                let bottom = top + height;
                if ![left, top, right, bottom].into_iter().all(f32::is_finite)
                    || width <= 0.0
                    || height <= 0.0
                {
                    continue;
                }
                let min_x = (left / ButtonHitIndex::CELL_SIZE).floor() as i32;
                let min_y = (top / ButtonHitIndex::CELL_SIZE).floor() as i32;
                let max_x = (right / ButtonHitIndex::CELL_SIZE).floor() as i32;
                let max_y = (bottom / ButtonHitIndex::CELL_SIZE).floor() as i32;
                let columns = i64::from(max_x) - i64::from(min_x) + 1;
                let rows = i64::from(max_y) - i64::from(min_y) + 1;
                if columns <= 0
                    || rows <= 0
                    || columns.saturating_mul(rows) > ButtonHitIndex::MAX_CELLS_PER_BUTTON
                {
                    self.oversized.push(index);
                    continue;
                }
                for cell_y in min_y..=max_y {
                    for cell_x in min_x..=max_x {
                        self.cells.entry((cell_x, cell_y)).or_default().push(index);
                    }
                }
            }
            self.indexed_len = Some(len);
        }
        if !x.is_finite() || !y.is_finite() {
            return Vec::new();
        }
        let cell = (
            (x / f64::from(ButtonHitIndex::CELL_SIZE)).floor() as i32,
            (y / f64::from(ButtonHitIndex::CELL_SIZE)).floor() as i32,
        );
        let mut candidates = self.cells.get(&cell).cloned().unwrap_or_default();
        candidates.extend(self.oversized.iter().copied());
        candidates.sort_unstable();
        candidates.dedup();
        candidates
    }
}

impl ButtonHitIndex {
    const CELL_SIZE: f32 = 128.0;
    const MAX_CELLS_PER_BUTTON: i64 = 64;

    fn invalidate(&mut self) {
        self.indexed_len = None;
        self.cells.clear();
        self.oversized.clear();
        self.by_identity.clear();
        self.by_id.clear();
    }

    fn ensure(&mut self, bounds: &[ButtonBounds]) {
        if self.indexed_len == Some(bounds.len()) {
            return;
        }
        self.cells.clear();
        self.oversized.clear();
        self.by_identity.clear();
        self.by_id.clear();
        for (index, button) in bounds.iter().enumerate() {
            self.by_identity.insert(button.identity.clone(), index);
            // Match the previous `iter().find()` behavior if malformed input
            // ever supplies duplicate IDs: the first registered button wins.
            self.by_id.entry(button.id).or_insert(index);
            let right = button.x + button.width;
            let bottom = button.y + button.height;
            if ![button.x, button.y, right, bottom]
                .into_iter()
                .all(f32::is_finite)
                || button.width <= 0.0
                || button.height <= 0.0
            {
                continue;
            }
            let min_x = (button.x / Self::CELL_SIZE).floor() as i32;
            let min_y = (button.y / Self::CELL_SIZE).floor() as i32;
            let max_x = (right / Self::CELL_SIZE).floor() as i32;
            let max_y = (bottom / Self::CELL_SIZE).floor() as i32;
            let columns = i64::from(max_x) - i64::from(min_x) + 1;
            let rows = i64::from(max_y) - i64::from(min_y) + 1;
            if columns <= 0
                || rows <= 0
                || columns.saturating_mul(rows) > Self::MAX_CELLS_PER_BUTTON
            {
                // Giant controls are rare; keep them in a short fallback list
                // instead of expanding them into thousands of grid entries.
                self.oversized.push(index);
                continue;
            }
            for cell_y in min_y..=max_y {
                for cell_x in min_x..=max_x {
                    self.cells.entry((cell_x, cell_y)).or_default().push(index);
                }
            }
        }
        self.indexed_len = Some(bounds.len());
    }

    fn candidates(&mut self, bounds: &[ButtonBounds], x: f64, y: f64) -> Vec<usize> {
        self.ensure(bounds);
        if !x.is_finite() || !y.is_finite() {
            return Vec::new();
        }
        let cell = (
            (x / f64::from(Self::CELL_SIZE)).floor() as i32,
            (y / f64::from(Self::CELL_SIZE)).floor() as i32,
        );
        let mut candidates = self.cells.get(&cell).cloned().unwrap_or_default();
        candidates.extend(self.oversized.iter().copied());
        candidates.sort_unstable();
        candidates.dedup();
        candidates
    }

    fn index_of(
        &mut self,
        bounds: &[ButtonBounds],
        identity: &crate::view::NodePath,
    ) -> Option<usize> {
        self.ensure(bounds);
        self.by_identity.get(identity).copied()
    }

    fn index_for_id(&mut self, bounds: &[ButtonBounds], id: ViewId) -> Option<usize> {
        self.ensure(bounds);
        self.by_id.get(&id).copied()
    }
}

#[derive(Clone)]
struct OverlayDismissBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    content_x: f32,
    content_y: f32,
    content_width: f32,
    content_height: f32,
}

#[derive(Clone)]
struct FocusTarget {
    id: ViewId,
    identity: crate::view::NodePath,
    is_text_field: bool,
    is_slider: bool,
    is_timeline: bool,
    is_split_pane: bool,
    is_drag_source: bool,
}

#[derive(Clone)]
struct ModalFocusTarget {
    identity: crate::view::NodePath,
    is_text_field: bool,
    is_slider: bool,
    is_timeline: bool,
    is_split_pane: bool,
    is_drag_source: bool,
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
        NAMES[(self.month as usize).min(11)]
    }

    /// Weekday index (0=Monday … 6=Sunday) of this month's first day.
    pub fn first_weekday_index(&self) -> u32 {
        // Zeller-ish: Sakamoto's algorithm, Monday-based.
        let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let mut year = self.year;
        if self.month < 3 {
            year -= 1;
        }
        let weekday_sunday_zero =
            (year + year / 4 - year / 100 + year / 400 + t[(self.month - 1) as usize])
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
enum ColorPickerRegion {
    SaturationValue,
    Hue,
}

/// Interaction geometry for a date picker: header nav buttons and the day
/// grid in logical coordinates.
#[derive(Clone)]
struct DatePickerBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    displayed: State<DisplayedMonth>,
    origin_x: f32,
    header_y: f32,
    header_height: f32,
    grid_y: f32,
    cell: f32,
    first_weekday: u32,
    days: u32,
    clips: Vec<ClipBounds>,
}

/// Outcome of dragging a timeline (scrubbing playhead, panning offset, moving markers, or resizing regions).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimelineDragUpdate {
    pub id: ViewId,
    pub scrub_time: Option<f64>,
    pub navigation: Option<(f32, f64)>,
    pub marker_move: Option<(usize, f64)>,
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
enum TimelineDragMode {
    Scrub,
    Pan {
        start_x: f64,
        start_offset: f64,
    },
    MoveMarker {
        marker_index: usize,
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
struct TimelineBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    playhead: f64,
    duration: f64,
    zoom: Option<f32>,
    offset: Option<f64>,
    header_indent: f32,
    axis: crate::view::TimelineTimeAxis,
    markers: Vec<crate::view::TimelineMarkerSpec>,
    loop_region: Option<(f64, f64)>,
    selection: Option<(f64, f64)>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    ruler_height: f32,
    disabled: bool,
    clips: Vec<ClipBounds>,
}

struct PaginationBounds {
    id: ViewId,
    page: i64,
    total_pages: i64,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

/// Interaction geometry for an accordion section header.
#[derive(Clone)]
struct AccordionBounds {
    identity: crate::view::NodePath,
    x: f32,
    y: f32,
    width: f32,
    header_height: f32,
    hovered: crate::state::State<bool>,
    clips: Vec<ClipBounds>,
}

/// Interaction geometry for a numeric stepper's −/+ buttons.
struct StepperBounds {
    id: ViewId,
    value: f32,
    step: f32,
    min: f32,
    max: f32,
    disabled: bool,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

/// Interaction geometry for a color picker: the saturation/value field and
/// the hue bar in logical coordinates.
#[derive(Clone)]
struct ColorPickerBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    color: String,
    area_x: f32,
    area_y: f32,
    area_width: f32,
    area_height: f32,
    hue_x: f32,
    hue_y: f32,
    hue_width: f32,
    clips: Vec<ClipBounds>,
}

#[derive(Clone)]
struct SliderBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    value: f32,
    min: f32,
    max: f32,
    disabled: bool,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

#[derive(Clone)]
struct SelectBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    selected: String,
    options: Vec<crate::view::SelectOption>,
    disabled: bool,
    searchable: bool,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
    menu_y: f32,
    menu_start: usize,
    visible_count: usize,
    /// Option indices in current menu order (search-filtered when the
    /// control is searchable and the query is non-empty).
    menu_filtered: Vec<usize>,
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
    options
        .iter()
        .enumerate()
        .filter(|(_, option)| option.label.to_lowercase().contains(&query))
        .map(|(index, _)| index)
        .collect()
}

#[derive(Clone)]
struct FontPickerBounds {
    id: ViewId,
    selected: String,
    families: Vec<String>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

#[derive(Clone)]
struct CommandPaletteBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    commands: Vec<crate::view::CommandEntry>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

#[derive(Clone)]
struct ContextMenuBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    items: Vec<crate::view::ContextMenuItem>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

#[derive(Clone)]
struct SelectionBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    group: String,
    key: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

#[derive(Clone)]
struct TableCellBounds {
    identity: crate::view::NodePath,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[derive(Clone)]
struct OpenContextMenu {
    identity: crate::view::NodePath,
    anchor_x: f32,
    anchor_y: f32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    selected: usize,
    start_index: usize,
}

#[derive(Clone)]
struct SplitPaneBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    axis: crate::view::StackAxis,
    ratio: f32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

#[derive(Clone)]
struct DragSourceBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    action_id: String,
    payload: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

/// `(was_drag, accepted drop, released payload even when rejected)`.
type DragRelease = (
    bool,
    Option<(ViewId, String, String, crate::event::DropPosition)>,
    Option<String>,
);

struct DropTargetBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    action_id: String,
    accepts: Vec<crate::view::DropAccept>,
    preview: crate::view::DropPreview,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
    scroll_identity: Option<crate::view::NodePath>,
}

struct PendingPointerDrag {
    source_id: ViewId,
    action_id: String,
    payload: String,
    source_width: f32,
    source_height: f32,
    start_x: f64,
    start_y: f64,
    current_x: f64,
    current_y: f64,
    active: bool,
}

struct ExternalFileDrag {
    path: String,
    x: f64,
    y: f64,
}

struct KeyboardDrag {
    source: DragSourceBounds,
    target_identity: crate::view::NodePath,
    scroll_identity: Option<crate::view::NodePath>,
    position: crate::event::DropPosition,
}

#[derive(Clone, Copy)]
struct ClipBounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[derive(Clone)]
struct InspectorNodeBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    kind: &'static str,
    label: String,
    layout: Option<String>,
    accessibility: Option<String>,
    depth: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    /// Axis-aligned painted bounds after presentation transforms such as
    /// scale; equal to the layout box when no ancestor transform applies.
    paint_x: f32,
    paint_y: f32,
    paint_width: f32,
    paint_height: f32,
    clip_x: f32,
    clip_y: f32,
    clip_width: f32,
    clip_height: f32,
    is_clipped: bool,
    clips: Vec<ClipBounds>,
}

#[derive(Clone, Copy)]
struct InspectorPanelBounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    rows_y: f32,
    row_height: f32,
    visible_rows: usize,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct TextImageKey {
    text: String,
    font_size: u32,
    width: u32,
    height: u32,
    color: [u8; 4],
    wrap: u8,
    scroll_line: usize,
    scroll_vertical: u32,
    scroll_horizontal: u32,
}

fn markdown_plain_text(spans: &[TextSpan]) -> String {
    spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<String>()
}

fn script_bucket(script: Script, japanese_context: bool) -> Option<crate::font::FontScript> {
    use crate::font::FontScript;
    Some(match script {
        Script::Latin => FontScript::Latin,
        Script::Hiragana | Script::Katakana => FontScript::Japanese,
        Script::Han => {
            if japanese_context {
                FontScript::Japanese
            } else {
                FontScript::Chinese
            }
        }
        Script::Hangul => FontScript::Korean,
        Script::Arabic => FontScript::Arabic,
        Script::Hebrew => FontScript::Hebrew,
        Script::Cyrillic => FontScript::Cyrillic,
        Script::Greek => FontScript::Greek,
        Script::Devanagari => FontScript::Devanagari,
        Script::Thai => FontScript::Thai,
        Script::Common | Script::Inherited | Script::Unknown => return None,
        _ => return None,
    })
}

pub(super) fn font_profile_spans(
    spans: &[TextSpan],
    profile: &crate::font::FontProfile,
) -> Vec<TextSpan> {
    // Han is shared by Japanese and Chinese; kana in the same text run is a
    // deterministic signal that the run should use its Japanese Han face.
    let japanese_context = spans
        .iter()
        .flat_map(|span| span.text.chars())
        .any(|ch| matches!(ch.script(), Script::Hiragana | Script::Katakana));
    let mut output = Vec::new();
    for span in spans {
        let mut previous_key: Option<(Option<String>, u16)> = None;
        let mut run = String::new();
        let mut last_script = None;
        let flush =
            |run: &mut String, key: &Option<(Option<String>, u16)>, output: &mut Vec<TextSpan>| {
                if run.is_empty() {
                    return;
                }
                let Some((family, scale)) = key.as_ref() else {
                    return;
                };
                let mut styled = span.clone();
                styled.text = std::mem::take(run);
                styled.font_family.clone_from(family);
                styled.font_scale_per_mille = (*scale != 1000).then_some(*scale);
                output.push(styled);
            };
        for ch in span.text.chars() {
            let bucket = script_bucket(ch.script(), japanese_context).or(last_script);
            if let Some(strong) = script_bucket(ch.script(), japanese_context) {
                last_script = Some(strong);
            }
            let face = bucket.and_then(|script| profile.scripts.get(&script));
            let key = if span.font_family.is_some() {
                (
                    span.font_family.clone(),
                    span.font_scale_per_mille.unwrap_or(1000),
                )
            } else if let Some(face) = face {
                (Some(face.family.clone()), face.height_per_mille)
            } else {
                (None, span.font_scale_per_mille.unwrap_or(1000))
            };
            if previous_key.as_ref() != Some(&key) {
                flush(&mut run, &previous_key, &mut output);
                previous_key = Some(key);
            }
            run.push(ch);
        }
        flush(&mut run, &previous_key, &mut output);
    }
    output
}

fn markdown_cache_signature(spans: &[TextSpan]) -> String {
    // Keep the text-only fast path limited to runs whose shaping metrics are
    // entirely the platform default; explicit family/spacing must key caches.
    if spans.iter().all(|span| {
        span.style == TextSpanStyle::Plain
            && span.role.is_none()
            && span.target.is_none()
            && span.letter_spacing.is_none()
            && span.font_family.is_none()
    }) {
        markdown_plain_text(spans)
    } else {
        format!(
            "markdown:{}",
            serde_json::to_string(spans).unwrap_or_else(|_| markdown_plain_text(spans))
        )
    }
}

#[derive(Clone, Default, PartialEq)]
struct TextEditorState {
    observed_value: String,
    cursor: usize,
    anchor: usize,
    preedit: String,
    preedit_cursor: Option<(usize, usize)>,
    horizontal_scroll: f32,
    vertical_scroll: f32,
    preferred_x: Option<f32>,
    undo: Vec<TextEditSnapshot>,
    redo: Vec<TextEditSnapshot>,
    last_insert: Option<Instant>,
    last_insert_cursor: Option<usize>,
    password_revealed: bool,
    block_selection: Option<Vec<std::ops::Range<usize>>>,
    block_selection_anchor: Option<(f64, f64)>,
}

#[derive(Clone, PartialEq)]
struct TextEditSnapshot {
    value: String,
    cursor: usize,
    anchor: usize,
}

const TEXT_EDIT_HISTORY_LIMIT: usize = 100;
const TEXT_EDIT_HISTORY_BYTE_LIMIT: usize = 1024 * 1024;
const TEXT_EDIT_GROUP_INTERVAL: std::time::Duration = std::time::Duration::from_millis(750);

impl TextEditorState {
    fn synchronize_controlled_value(&mut self, value: &str) {
        if self.observed_value == value {
            return;
        }

        // A controlled value changed outside this editor (for example, when a
        // document is selected or a form is reset). Old undo entries and IME
        // composition belong to the previous value and must not leak across.
        self.observed_value = value.to_owned();
        self.cursor = value.len();
        self.anchor = self.cursor;
        self.preedit.clear();
        self.preedit_cursor = None;
        self.horizontal_scroll = 0.0;
        self.vertical_scroll = 0.0;
        self.preferred_x = None;
        self.undo.clear();
        self.redo.clear();
        self.last_insert = None;
        self.last_insert_cursor = None;
        self.password_revealed = false;
        self.block_selection = None;
        self.block_selection_anchor = None;
    }
}

fn push_text_history(history: &mut Vec<TextEditSnapshot>, snapshot: TextEditSnapshot) {
    if snapshot.value.len() > TEXT_EDIT_HISTORY_BYTE_LIMIT {
        return;
    }
    history.push(snapshot);
    while history.len() > TEXT_EDIT_HISTORY_LIMIT
        || history.iter().map(|entry| entry.value.len()).sum::<usize>()
            > TEXT_EDIT_HISTORY_BYTE_LIMIT
    {
        history.remove(0);
    }
}

#[derive(Clone)]
struct TextFieldBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    value: String,
    multiline: bool,
    editable: bool,
    password: bool,
    allow_reveal: bool,
    font_size: f32,
    editor: State<TextEditorState>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

#[derive(Clone)]
struct ScrollBounds {
    identity: crate::view::NodePath,
    motion: State<ScrollMotion>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    max_offset: f32,
    horizontal: bool,
    clips: Vec<ClipBounds>,
}

#[derive(Clone, Copy)]
struct ScrollAxisLock {
    horizontal: bool,
    last_event: Instant,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct ScrollMotion {
    offset: f32,
    velocity: f32,
    /// Elastic visual displacement beyond the logical scroll range.
    overscroll: f32,
    spring_velocity: f32,
    overscroll_held: bool,
    last_max_offset: f32,
    last_command: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct AssetRenderKey {
    asset: AssetKey,
    width: u32,
    height: u32,
    fit: crate::view::ImageFit,
}

type AssetDecodeJob = Box<dyn FnOnce() + Send + 'static>;

struct AssetDecodePool {
    sender: Sender<AssetDecodeJob>,
}

impl AssetDecodePool {
    fn new(worker_count: usize) -> Self {
        let (sender, receiver) = mpsc::channel::<AssetDecodeJob>();
        let receiver = Arc::new(Mutex::new(receiver));
        for _ in 0..worker_count.max(1) {
            let receiver = Arc::clone(&receiver);
            std::thread::spawn(move || {
                loop {
                    let job = match receiver.lock() {
                        Ok(receiver) => receiver.recv(),
                        Err(_) => return,
                    };
                    match job {
                        Ok(job) => job(),
                        Err(_) => return,
                    }
                }
            });
        }
        Self { sender }
    }

    fn submit(&self, job: AssetDecodeJob) -> Result<(), ()> {
        self.sender.send(job).map_err(|_| ())
    }
}

struct NodeSceneCacheEntry {
    node: ViewNode,
    parent_origin: (u32, u32),
    layout_location: (u32, u32),
    size: (u32, u32),
    theme: Theme,
    scale_bits: u32,
    scene: Scene,
}

struct SplitPaneTween {
    target: f32,
    from: f32,
    started: Instant,
    duration: std::time::Duration,
    easing: crate::view::Easing,
}

type OpacityTween = SplitPaneTween;

/// Wall-clock cost of the last frame's pipeline stages.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameStages {
    pub nodes_ms: f64,
    pub layout_ms: f64,
    pub paint_ms: f64,
}

/// Animated width/height targets for `Frame` views; `None` keeps that axis
/// content-sized.
struct FrameTween {
    target: [Option<f32>; 2],
    from: [Option<f32>; 2],
    started: Instant,
    duration: std::time::Duration,
    easing: crate::view::Easing,
}

impl FrameTween {
    fn sample(&self, now: Instant) -> [Option<f32>; 2] {
        let progress = (now.duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = match self.easing {
            crate::view::Easing::Linear => progress,
            crate::view::Easing::EaseIn => progress * progress,
            crate::view::Easing::EaseOut => 1.0 - (1.0 - progress) * (1.0 - progress),
            crate::view::Easing::EaseInOut => {
                if progress < 0.5 {
                    2.0 * progress * progress
                } else {
                    1.0 - (-2.0 * progress + 2.0).powi(2) / 2.0
                }
            }
            crate::view::Easing::EaseInOutCubic => {
                if progress < 0.5 {
                    4.0 * progress.powi(3)
                } else {
                    1.0 - (-2.0 * progress + 2.0).powi(3) / 2.0
                }
            }
            crate::view::Easing::EaseOutCubic => 1.0 - (1.0 - progress).powi(3),
            crate::view::Easing::EaseOutBack => {
                let overshoot = 1.70158;
                1.0 + (overshoot + 1.0) * (progress - 1.0).powi(3)
                    + overshoot * (progress - 1.0).powi(2)
            }
        };
        std::array::from_fn(|index| match (self.from[index], self.target[index]) {
            (Some(from), Some(target)) => Some(from + (target - from) * eased),
            (_, target) => target,
        })
    }
}

impl SplitPaneTween {
    fn sample(&self, now: Instant) -> f32 {
        let progress = (now.duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = match self.easing {
            crate::view::Easing::Linear => progress,
            crate::view::Easing::EaseIn => progress * progress,
            crate::view::Easing::EaseOut => 1.0 - (1.0 - progress) * (1.0 - progress),
            crate::view::Easing::EaseInOut => {
                if progress < 0.5 {
                    2.0 * progress * progress
                } else {
                    1.0 - (-2.0 * progress + 2.0).powi(2) / 2.0
                }
            }
            crate::view::Easing::EaseInOutCubic => {
                if progress < 0.5 {
                    4.0 * progress.powi(3)
                } else {
                    1.0 - (-2.0 * progress + 2.0).powi(3) / 2.0
                }
            }
            crate::view::Easing::EaseOutCubic => 1.0 - (1.0 - progress).powi(3),
            crate::view::Easing::EaseOutBack => {
                let overshoot = 1.70158;
                1.0 + (overshoot + 1.0) * (progress - 1.0).powi(3)
                    + overshoot * (progress - 1.0).powi(2)
            }
        };
        self.from + (self.target - self.from) * eased
    }
}

#[path = "widgets/menu.rs"]
mod menu;
#[path = "widgets/render.rs"]
mod render;
#[path = "widgets/text_edit.rs"]
mod text_edit;

/// Shapes text with cosmic-text and paints the first built-in widgets with Vello.
pub struct WidgetRenderer {
    theme: Theme,
    font_family: Option<String>,
    font_profile: Option<crate::font::FontProfile>,
    max_content_width: Option<f32>,
    font_system: FontSystem,
    swash_cache: SwashCache,
    parley_font_cx: parley::FontContext,
    parley_layout_cx: parley::LayoutContext<[u8; 4]>,
    button_bounds: Vec<ButtonBounds>,
    card_bounds: Vec<CardBounds>,
    button_hit_index: ButtonHitIndex,
    text_field_hit_index: RectHitIndex,
    scroll_hit_index: RectHitIndex,
    overlay_hit_index: RectHitIndex,
    split_pane_hit_index: RectHitIndex,
    split_pane_identity_index: IdentityIndex,
    scroll_identity_index: IdentityIndex,
    drag_source_hit_index: RectHitIndex,
    drag_source_identity_index: IdentityIndex,
    drop_target_hit_index: RectHitIndex,
    drop_target_identity_index: IdentityIndex,
    text_field_identity_index: IdentityIndex,
    inspector_hit_index: RectHitIndex,
    canvas_hit_index: RectHitIndex,
    canvas_by_id: HashMap<String, usize>,
    slider_hit_index: RectHitIndex,
    slider_identity_index: IdentityIndex,
    date_picker_hit_index: RectHitIndex,
    stepper_hit_index: RectHitIndex,
    pagination_hit_index: RectHitIndex,
    color_picker_hit_index: RectHitIndex,
    color_picker_identity_index: IdentityIndex,
    select_hit_index: RectHitIndex,
    select_identity_index: IdentityIndex,
    selection_hit_index: RectHitIndex,
    hovered_button_identities: HashSet<crate::view::NodePath>,
    hovered_card: Option<crate::view::NodePath>,
    hover_action_bounds: Vec<HoverActionBounds>,
    active_hover_actions: HashMap<crate::view::NodePath, ActiveHoverAction>,
    pending_hover_actions: Vec<(ViewId, String)>,
    card_hover_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    hovered_rating_values: HashMap<crate::view::NodePath, u8>,
    rating_drag_group: Option<crate::view::NodePath>,
    rating_drag_value: Option<u8>,
    tooltip_hover_since: Option<(crate::view::NodePath, Instant)>,
    visible_tooltip: Option<crate::view::NodePath>,
    overlay_dismiss_bounds: Vec<OverlayDismissBounds>,
    pending_overlay_dismiss: Option<crate::view::NodePath>,
    // Keep one focus checkpoint per visible modal so nested dialogs return
    // focus to their parent, then eventually to the control behind the stack.
    modal_focus_returns: Vec<(crate::view::NodePath, Option<ModalFocusTarget>)>,
    painted_modal_paths: Vec<crate::view::NodePath>,
    slider_bounds: Vec<SliderBounds>,
    color_picker_bounds: Vec<ColorPickerBounds>,
    accordion_expanded: HashMap<crate::view::NodePath, bool>,
    stepper_bounds: Vec<StepperBounds>,
    timeline_bounds: Vec<TimelineBounds>,
    active_timeline: Option<(crate::view::NodePath, TimelineDragMode)>,
    /// Last primary press on a timeline `(at, x, y, identity)` for
    /// double-click marker add/delete detection (500ms / 4px window).
    last_timeline_press: Option<(Instant, f64, f64, crate::view::NodePath)>,
    date_picker_bounds: Vec<DatePickerBounds>,
    accordion_bounds: Vec<AccordionBounds>,
    pagination_bounds: Vec<PaginationBounds>,
    select_bounds: Vec<SelectBounds>,
    context_menu_bounds: Vec<ContextMenuBounds>,
    palette_bounds: Vec<CommandPaletteBounds>,
    font_picker_bounds: Vec<FontPickerBounds>,
    gradient_picker_bounds: Vec<GradientPickerBounds>,
    /// The active gradient drag: the stop index being moved.
    active_gradient_drag: Option<(crate::view::NodePath, usize)>,
    curve_editor_bounds: Vec<CurveEditorBounds>,
    /// The active curve point drag: the point index being moved.
    active_curve_drag: Option<(crate::view::NodePath, usize)>,
    /// Cached font family names; invalidated when fonts are loaded.
    font_picker_cache: Option<Vec<String>>,
    /// Query typed into an open searchable select menu, plus the
    /// highlighted row within its filtered list.
    select_search_query: String,
    select_menu_cursor: usize,
    /// The palette whose query row owns keyboard input.
    active_palette: Option<crate::view::NodePath>,
    palette_preedit: String,
    /// Measured variable-height virtual-list row heights keyed by
    /// `(list identity, global row index)`; unmeasured rows use the estimate.
    virtual_row_heights: HashMap<(crate::view::NodePath, usize), f32>,
    canvas_bounds: Vec<(String, crate::app::CanvasBounds)>,
    /// Recorded host scenes per canvas slot, keyed by canvas ID, replayed
    /// while the slot is clean and its geometry is unchanged.
    canvas_scene_cache: HashMap<String, (crate::app::CanvasBounds, vello::Scene)>,
    canvas_scenes_reused: usize,
    selection_bounds: Vec<SelectionBounds>,
    table_cell_bounds: Vec<TableCellBounds>,
    table_virtual_list_paths: HashSet<crate::view::NodePath>,
    table_cell_paths: HashSet<crate::view::NodePath>,
    split_pane_bounds: Vec<SplitPaneBounds>,
    active_split_pane: Option<crate::view::NodePath>,
    split_pane_drag_origin: Option<(crate::view::NodePath, f32)>,
    split_pane_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    opacity_tweens: HashMap<crate::view::NodePath, OpacityTween>,
    scale_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    frame_tweens: HashMap<crate::view::NodePath, FrameTween>,
    drag_source_bounds: Vec<DragSourceBounds>,
    drop_target_bounds: Vec<DropTargetBounds>,
    pending_pointer_drag: Option<PendingPointerDrag>,
    external_file_drag: Option<ExternalFileDrag>,
    keyboard_drag: Option<KeyboardDrag>,
    open_select: Option<crate::view::NodePath>,
    open_context_menu: Option<OpenContextMenu>,
    select_menu_scroll: usize,
    text_field_bounds: Vec<TextFieldBounds>,
    focus_order: Vec<FocusTarget>,
    scroll_bounds: Vec<ScrollBounds>,
    pending_virtual_navigation: Option<(i32, KeyModifiers, crate::platform::DesktopPlatform)>,
    active_clips: Vec<ClipBounds>,
    inspector_enabled: bool,
    accessibility_enabled: bool,
    inspector_nodes: Vec<InspectorNodeBounds>,
    inspector_pointer: Option<(f32, f32)>,
    /// Presentation transform currently applied to painted output. Recording
    /// paths multiply node corners with this to capture visual bounds.
    paint_transform: Affine,
    /// Wall-clock cost of the last full frame's stages, for benchmarks.
    last_frame_stages: FrameStages,
    /// Last known logical pointer position for pointer-reactive effects such
    /// as pointer lighting; `None` whenever the pointer leaves the window.
    pointer_position: Option<(f64, f64)>,
    inspector_hovered: Option<crate::view::NodePath>,
    inspector_selected: Option<crate::view::NodePath>,
    inspector_scroll: usize,
    inspector_panel: Option<InspectorPanelBounds>,
    inspector_visible_rows: Vec<crate::view::NodePath>,
    active_scroll_paths: Vec<crate::view::NodePath>,
    scale_factor: f32,
    viewport_insets: crate::view::EdgeInsets,
    followup_redraw_requested: bool,
    text_wrap_width: f32,
    text_measurements: HashMap<(String, u32, u32), (f32, f32)>,
    text_measurement_order: VecDeque<(String, u32, u32)>,
    text_measurement_cache_bytes: usize,
    text_buffers: HashMap<(String, u32), Buffer>,
    text_buffer_recency: HashMap<(String, u32), u64>,
    text_buffer_clock: u64,
    text_images: HashMap<TextImageKey, ImageData>,
    text_image_cache_bytes: usize,
    text_image_recency: HashMap<TextImageKey, u64>,
    text_image_clock: u64,
    focused_text_field: Option<crate::view::NodePath>,
    caret_visible: bool,
    focused_button: Option<crate::view::NodePath>,
    focused_slider: Option<crate::view::NodePath>,
    focused_timeline: Option<crate::view::NodePath>,
    focused_split_pane: Option<crate::view::NodePath>,
    focused_drag_source: Option<crate::view::NodePath>,
    pressed_button: Option<crate::view::NodePath>,
    active_slider: Option<crate::view::NodePath>,
    slider_drag_origin: Option<(crate::view::NodePath, f32)>,
    active_color_picker: Option<(crate::view::NodePath, ColorPickerRegion)>,
    keyboard_pressed_button: Option<crate::view::NodePath>,
    layout_nodes: HashMap<ViewId, taffy::NodeId>,
    retained_layout_nodes: HashMap<crate::view::NodePath, (taffy::NodeId, u64)>,
    /// Bumped once per full create walk so stale retained nodes can be
    /// pruned without a second per-node HashSet insert.
    layout_walk_generation: u64,
    virtual_ranges: HashMap<crate::view::NodePath, std::ops::Range<usize>>,
    last_virtual_ranges: HashMap<crate::view::NodePath, std::ops::Range<usize>>,
    requested_virtual_ranges: HashMap<String, std::ops::Range<usize>>,
    virtual_content_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    virtual_leading_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    virtual_trailing_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    layout_tree: LayoutTree,
    layout_tree_valid: bool,
    layout_shell: Option<taffy::NodeId>,
    layout_root: Option<taffy::NodeId>,
    cached_scene: Scene,
    scene_cache_valid: bool,
    last_painted_tree: Option<ViewTree>,
    last_painted_viewport: Option<Viewport>,
    last_painted_scale_bits: Option<u32>,
    last_painted_theme: Option<Theme>,
    svg_rasterizer: SvgRasterizer,
    image_decoder: ImageDecoder,
    active_animated_images: bool,
    requested_assets: HashSet<AssetKey>,
    pending_asset_requests: Vec<AssetKey>,
    asset_decode_sender: Sender<(AssetRenderKey, Result<ImageData, String>)>,
    asset_decode_receiver: Receiver<(AssetRenderKey, Result<ImageData, String>)>,
    asset_decode_pool: AssetDecodePool,
    asset_images: HashMap<AssetRenderKey, ImageData>,
    asset_image_order: VecDeque<AssetRenderKey>,
    asset_image_bytes: usize,
    asset_decode_in_flight: HashSet<AssetRenderKey>,
    asset_decode_failures: HashSet<AssetRenderKey>,
    cacheable_scene_paths: HashSet<crate::view::NodePath>,
    active_asset_keys: Arc<HashSet<AssetKey>>,
    node_scene_cache: HashMap<crate::view::NodePath, NodeSceneCacheEntry>,
    node_scene_recency: HashMap<crate::view::NodePath, u64>,
    node_scene_clock: u64,
    #[cfg(test)]
    retained_scene_hits: usize,
    asset_only_invalidation: bool,
    preserve_interaction_metadata: bool,
    last_scroll_event: Option<Instant>,
    scroll_axis_lock: Option<ScrollAxisLock>,
    last_drag_autoscroll_tick: Option<Instant>,
    last_animation_tick: Option<Instant>,
    // An injected clock keeps animations and delayed tooltip display
    // deterministic in headless scenarios; native rendering uses wall time.
    animation_time_override: Option<Instant>,
    full_bleed: bool,
    scroll_physics: crate::platform::ScrollPhysics,
    selection_anchors: HashMap<String, String>,
}

/// Observable state of one opaque app-owned image asset in the widget renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetRenderStatus {
    Requested,
    Loading,
    Ready,
    Failed,
}

impl Default for WidgetRenderer {
    fn default() -> Self {
        let (asset_decode_sender, asset_decode_receiver) = mpsc::channel();
        let asset_decode_pool = AssetDecodePool::new(4);
        Self {
            theme: Theme::default(),
            font_family: None,
            font_profile: None,
            max_content_width: Some(1240.0),
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            parley_font_cx: parley::FontContext::default(),
            parley_layout_cx: parley::LayoutContext::new(),
            button_bounds: Vec::new(),
            card_bounds: Vec::new(),
            button_hit_index: ButtonHitIndex::default(),
            text_field_hit_index: RectHitIndex::default(),
            scroll_hit_index: RectHitIndex::default(),
            overlay_hit_index: RectHitIndex::default(),
            split_pane_hit_index: RectHitIndex::default(),
            split_pane_identity_index: IdentityIndex::default(),
            scroll_identity_index: IdentityIndex::default(),
            drag_source_hit_index: RectHitIndex::default(),
            drag_source_identity_index: IdentityIndex::default(),
            drop_target_hit_index: RectHitIndex::default(),
            drop_target_identity_index: IdentityIndex::default(),
            text_field_identity_index: IdentityIndex::default(),
            inspector_hit_index: RectHitIndex::default(),
            canvas_hit_index: RectHitIndex::default(),
            canvas_by_id: HashMap::new(),
            slider_hit_index: RectHitIndex::default(),
            slider_identity_index: IdentityIndex::default(),
            date_picker_hit_index: RectHitIndex::default(),
            stepper_hit_index: RectHitIndex::default(),
            pagination_hit_index: RectHitIndex::default(),
            color_picker_hit_index: RectHitIndex::default(),
            color_picker_identity_index: IdentityIndex::default(),
            select_hit_index: RectHitIndex::default(),
            select_identity_index: IdentityIndex::default(),
            selection_hit_index: RectHitIndex::default(),
            hovered_button_identities: HashSet::new(),
            hovered_card: None,
            hover_action_bounds: Vec::new(),
            active_hover_actions: HashMap::new(),
            pending_hover_actions: Vec::new(),
            card_hover_tweens: HashMap::new(),
            hovered_rating_values: HashMap::new(),
            rating_drag_group: None,
            rating_drag_value: None,
            tooltip_hover_since: None,
            visible_tooltip: None,
            overlay_dismiss_bounds: Vec::new(),
            pending_overlay_dismiss: None,
            modal_focus_returns: Vec::new(),
            painted_modal_paths: Vec::new(),
            slider_bounds: Vec::new(),
            color_picker_bounds: Vec::new(),
            accordion_expanded: HashMap::new(),
            stepper_bounds: Vec::new(),
            timeline_bounds: Vec::new(),
            active_timeline: None,
            last_timeline_press: None,
            date_picker_bounds: Vec::new(),
            accordion_bounds: Vec::new(),
            pagination_bounds: Vec::new(),
            select_bounds: Vec::new(),
            context_menu_bounds: Vec::new(),
            palette_bounds: Vec::new(),
            font_picker_bounds: Vec::new(),
            gradient_picker_bounds: Vec::new(),
            active_gradient_drag: None,
            curve_editor_bounds: Vec::new(),
            active_curve_drag: None,
            font_picker_cache: None,
            select_search_query: String::new(),
            select_menu_cursor: 0,
            active_palette: None,
            palette_preedit: String::new(),
            virtual_row_heights: HashMap::new(),
            canvas_bounds: Vec::new(),
            canvas_scene_cache: HashMap::new(),
            canvas_scenes_reused: 0,
            selection_bounds: Vec::new(),
            table_cell_bounds: Vec::new(),
            table_virtual_list_paths: HashSet::new(),
            table_cell_paths: HashSet::new(),
            split_pane_bounds: Vec::new(),
            active_split_pane: None,
            split_pane_drag_origin: None,
            split_pane_tweens: HashMap::new(),
            opacity_tweens: HashMap::new(),
            scale_tweens: HashMap::new(),
            frame_tweens: HashMap::new(),
            drag_source_bounds: Vec::new(),
            drop_target_bounds: Vec::new(),
            pending_pointer_drag: None,
            external_file_drag: None,
            keyboard_drag: None,
            open_select: None,
            open_context_menu: None,
            select_menu_scroll: 0,
            text_field_bounds: Vec::new(),
            focus_order: Vec::new(),
            scroll_bounds: Vec::new(),
            pending_virtual_navigation: None,
            active_clips: Vec::new(),
            inspector_enabled: false,
            accessibility_enabled: false,
            inspector_nodes: Vec::new(),
            inspector_pointer: None,
            paint_transform: Affine::IDENTITY,
            last_frame_stages: FrameStages::default(),
            pointer_position: None,
            inspector_hovered: None,
            inspector_selected: None,
            inspector_scroll: 0,
            inspector_panel: None,
            inspector_visible_rows: Vec::new(),
            active_scroll_paths: Vec::new(),
            scale_factor: 1.0,
            viewport_insets: crate::view::EdgeInsets::default(),
            followup_redraw_requested: false,
            text_wrap_width: 1.0,
            text_measurements: HashMap::new(),
            text_measurement_order: VecDeque::new(),
            text_measurement_cache_bytes: 0,
            text_buffers: HashMap::new(),
            text_buffer_recency: HashMap::new(),
            text_buffer_clock: 0,
            text_images: HashMap::new(),
            text_image_cache_bytes: 0,
            text_image_recency: HashMap::new(),
            text_image_clock: 0,
            focused_text_field: None,
            caret_visible: true,
            focused_button: None,
            focused_slider: None,
            focused_timeline: None,
            focused_split_pane: None,
            focused_drag_source: None,
            pressed_button: None,
            active_slider: None,
            slider_drag_origin: None,
            active_color_picker: None,
            keyboard_pressed_button: None,
            layout_nodes: HashMap::new(),
            retained_layout_nodes: HashMap::new(),
            layout_walk_generation: 0,
            virtual_ranges: HashMap::new(),
            last_virtual_ranges: HashMap::new(),
            requested_virtual_ranges: HashMap::new(),
            virtual_content_nodes: HashMap::new(),
            virtual_leading_nodes: HashMap::new(),
            virtual_trailing_nodes: HashMap::new(),
            layout_tree: LayoutTree::new(),
            layout_tree_valid: true,
            layout_shell: None,
            layout_root: None,
            cached_scene: Scene::new(),
            scene_cache_valid: false,
            last_painted_tree: None,
            last_painted_viewport: None,
            last_painted_scale_bits: None,
            last_painted_theme: None,
            svg_rasterizer: SvgRasterizer::default(),
            image_decoder: ImageDecoder::default(),
            active_animated_images: false,
            requested_assets: HashSet::new(),
            pending_asset_requests: Vec::new(),
            asset_decode_sender,
            asset_decode_receiver,
            asset_decode_pool,
            asset_images: HashMap::new(),
            asset_image_order: VecDeque::new(),
            asset_image_bytes: 0,
            asset_decode_in_flight: HashSet::new(),
            asset_decode_failures: HashSet::new(),
            cacheable_scene_paths: HashSet::new(),
            active_asset_keys: Arc::new(HashSet::new()),
            node_scene_cache: HashMap::new(),
            node_scene_recency: HashMap::new(),
            node_scene_clock: 0,
            #[cfg(test)]
            retained_scene_hits: 0,
            asset_only_invalidation: false,
            preserve_interaction_metadata: false,
            last_scroll_event: None,
            scroll_axis_lock: None,
            last_drag_autoscroll_tick: None,
            last_animation_tick: None,
            animation_time_override: None,
            full_bleed: false,
            scroll_physics: crate::platform::ScrollPhysics::current().normalized(),
            selection_anchors: HashMap::new(),
        }
    }
}

/// Upper bound on cached canvas scenes so hostile trees cannot balloon memory.
const MAX_CACHED_CANVAS_SCENES: usize = 64;

/// A canvas dispatch that never draws and always reports dirty, used by the
/// no-canvas entry point.
struct NoCanvasDispatch;

impl crate::app::CanvasSlotDispatch for NoCanvasDispatch {
    fn draw(&mut self, _: &str, _: &mut vello::Scene, _: crate::app::CanvasBounds) {}
}

impl WidgetRenderer {
    pub(crate) fn set_animation_time_override(&mut self, now: Option<Instant>) {
        self.animation_time_override = now;
    }

    fn animation_now(&self) -> Instant {
        self.animation_time_override.unwrap_or_else(Instant::now)
    }

    /// Deterministic progress of an active retained-widget animation for the
    /// given identity, used by headless measurement reports.
    pub(crate) fn animation_progress(
        &self,
        identity: &crate::view::NodePath,
        now: Instant,
    ) -> Option<crate::testing::AnimationProgress> {
        fn describe(
            property: &'static str,
            tween: &SplitPaneTween,
            now: Instant,
        ) -> Option<crate::testing::AnimationProgress> {
            if tween.from == tween.target {
                return None;
            }
            let elapsed = now.saturating_duration_since(tween.started);
            if elapsed >= tween.duration {
                return None;
            }
            let time_fraction = elapsed.as_secs_f32() / tween.duration.as_secs_f32();
            Some(crate::testing::AnimationProgress {
                property,
                elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
                duration_ms: u64::try_from(tween.duration.as_millis()).unwrap_or(u64::MAX),
                time_fraction,
                eased_fraction: tween.sample(now),
                easing: tween.easing,
            })
        }

        self.split_pane_tweens
            .get(identity)
            .and_then(|tween| describe("split_pane", tween, now))
            .or_else(|| {
                self.opacity_tweens
                    .get(identity)
                    .and_then(|tween| describe("opacity", tween, now))
            })
            .or_else(|| {
                self.scale_tweens
                    .get(identity)
                    .and_then(|tween| describe("scale", tween, now))
            })
            .or_else(|| {
                self.frame_tweens.get(identity).and_then(|tween| {
                    if tween.from == tween.target {
                        return None;
                    }
                    let elapsed = now.saturating_duration_since(tween.started);
                    if elapsed >= tween.duration {
                        return None;
                    }
                    let time_fraction = elapsed.as_secs_f32() / tween.duration.as_secs_f32();
                    Some(crate::testing::AnimationProgress {
                        property: "size",
                        elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
                        duration_ms: u64::try_from(tween.duration.as_millis()).unwrap_or(u64::MAX),
                        time_fraction,
                        eased_fraction: crate::testing::AnimationProgress::default_eased(
                            tween.easing,
                            time_fraction,
                        )
                        .eased_fraction,
                        easing: tween.easing,
                    })
                })
            })
            .or_else(|| {
                self.card_hover_tweens
                    .get(identity)
                    .and_then(|tween| describe("hover", tween, now))
            })
    }

    fn retarget_card_hover(&mut self, identity: &crate::view::NodePath, target: f32) {
        let (duration_ms, easing) = self
            .card_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .map_or((140, crate::view::Easing::EaseOut), |bounds| {
                (bounds.hover_duration_ms, bounds.hover_easing)
            });
        let now = self.animation_now();
        let from = self
            .card_hover_tweens
            .get(identity)
            .map_or(if target > 0.0 { 0.0 } else { 1.0 }, |tween| {
                tween.sample(now)
            });
        if (from - target).abs() < f32::EPSILON {
            self.card_hover_tweens.remove(identity);
            return;
        }
        self.card_hover_tweens.insert(
            identity.clone(),
            SplitPaneTween {
                target,
                from,
                started: now,
                duration: std::time::Duration::from_millis(u64::from(duration_ms)),
                easing,
            },
        );
    }

    fn sample_card_hover(&mut self, identity: &crate::view::NodePath) -> f32 {
        let target = if self.hovered_card.as_ref() == Some(identity) {
            1.0
        } else {
            0.0
        };
        let now = self.animation_now();
        let Some(tween) = self.card_hover_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.card_hover_tweens.remove(identity);
            target
        } else {
            tween.sample(now).clamp(0.0, 1.0)
        }
    }

    pub(crate) fn has_active_animations(&self) -> bool {
        self.active_animated_images
            || self
                .split_pane_tweens
                .values()
                .chain(self.opacity_tweens.values())
                .chain(self.scale_tweens.values())
                .chain(self.card_hover_tweens.values())
                .any(|tween| tween.from != tween.target)
            || self
                .frame_tweens
                .values()
                .any(|tween| tween.from != tween.target)
    }

    fn sample_opacity(
        &mut self,
        identity: &crate::view::NodePath,
        target: f32,
        animation: Option<crate::view::AnimationSpec>,
    ) -> f32 {
        let Some(animation) = animation else {
            self.opacity_tweens.remove(identity);
            return target;
        };
        let now = self.animation_now();
        if self
            .opacity_tweens
            .get(identity)
            .is_some_and(|tween| tween.target.to_bits() != target.to_bits())
        {
            let from = self
                .opacity_tweens
                .get(identity)
                .map_or(target, |tween| tween.sample(now));
            self.opacity_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    easing: animation.easing,
                },
            );
        } else if !self.opacity_tweens.contains_key(identity) {
            self.opacity_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from: target,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    easing: animation.easing,
                },
            );
        }
        let Some(tween) = self.opacity_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.opacity_tweens.remove(identity);
            target
        } else {
            tween.sample(now)
        }
    }

    /// Samples animated `Frame` width/height toward the declared targets.
    fn sample_frame(
        &mut self,
        identity: &crate::view::NodePath,
        target: [Option<f32>; 2],
        animation: Option<crate::view::AnimationSpec>,
    ) -> [Option<f32>; 2] {
        let Some(animation) = animation else {
            self.frame_tweens.remove(identity);
            return target;
        };
        let now = self.animation_now();
        if self
            .frame_tweens
            .get(identity)
            .is_some_and(|tween| tween.target != target)
        {
            let from = self
                .frame_tweens
                .get(identity)
                .map_or(target, |tween| tween.sample(now));
            self.frame_tweens.insert(
                identity.clone(),
                FrameTween {
                    target,
                    from,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    easing: animation.easing,
                },
            );
        } else if !self.frame_tweens.contains_key(identity) {
            self.frame_tweens.insert(
                identity.clone(),
                FrameTween {
                    target,
                    from: target,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    easing: animation.easing,
                },
            );
        }
        let Some(tween) = self.frame_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            if tween.from != tween.target
                && let Some(tween) = self.frame_tweens.get_mut(identity)
            {
                tween.from = tween.target;
            }
            target
        } else {
            tween.sample(now)
        }
    }

    fn sample_scale(
        &mut self,
        identity: &crate::view::NodePath,
        target: f32,
        animation: Option<crate::view::AnimationSpec>,
    ) -> f32 {
        let Some(animation) = animation else {
            self.scale_tweens.remove(identity);
            return target;
        };
        let now = self.animation_now();
        if self
            .scale_tweens
            .get(identity)
            .is_some_and(|tween| tween.target.to_bits() != target.to_bits())
        {
            let from = self
                .scale_tweens
                .get(identity)
                .map_or(target, |tween| tween.sample(now));
            self.scale_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    easing: animation.easing,
                },
            );
        } else if !self.scale_tweens.contains_key(identity) {
            self.scale_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from: target,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    easing: animation.easing,
                },
            );
        }
        let Some(tween) = self.scale_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.scale_tweens.remove(identity);
            target
        } else {
            tween.sample(now)
        }
    }

    fn sample_split_pane_ratio(
        &mut self,
        identity: &crate::view::NodePath,
        target: f32,
        animation: Option<crate::view::AnimationSpec>,
    ) -> f32 {
        let Some(animation) = animation else {
            self.split_pane_tweens.remove(identity);
            return target;
        };
        if self.active_split_pane.as_ref() == Some(identity) {
            self.split_pane_tweens.remove(identity);
            return target;
        }

        let now = self.animation_now();
        if self
            .split_pane_tweens
            .get(identity)
            .is_some_and(|tween| tween.target.to_bits() != target.to_bits())
        {
            let from = self
                .split_pane_tweens
                .get(identity)
                .map_or(target, |tween| tween.sample(now));
            self.split_pane_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    easing: animation.easing,
                },
            );
        } else if !self.split_pane_tweens.contains_key(identity) {
            self.split_pane_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from: target,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    easing: animation.easing,
                },
            );
        }

        let Some(tween) = self.split_pane_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.split_pane_tweens.remove(identity);
            target
        } else {
            tween.sample(now)
        }
    }

    pub fn set_full_bleed(&mut self, full_bleed: bool) {
        if self.full_bleed != full_bleed {
            self.full_bleed = full_bleed;
            // The mode changes available layout bounds and paint origin; a
            // retained layout from the previous mode would preserve stale
            // offsets until some unrelated resize or tree change occurs.
            self.layout_tree_valid = false;
            self.invalidate_paint_cache();
        }
    }

    pub(crate) fn set_viewport_insets(&mut self, insets: crate::view::EdgeInsets) {
        let insets = crate::view::EdgeInsets {
            top: insets.top.min(32768),
            right: insets.right.min(32768),
            bottom: insets.bottom.min(32768),
            left: insets.left.min(32768),
        };
        if self.viewport_insets != insets {
            self.viewport_insets = insets;
            self.last_painted_viewport = None;
            self.invalidate_paint_cache();
        }
    }

    pub(crate) fn take_followup_redraw_request(&mut self) -> bool {
        std::mem::take(&mut self.followup_redraw_requested)
    }

    pub(crate) fn cursor_icon_at(&mut self, x: f64, y: f64) -> winit::window::CursorIcon {
        if let Some(identity) = &self.active_split_pane
            && let Some(index) = self.split_pane_identity_index.index_of(
                self.split_pane_bounds.len(),
                |index| self.split_pane_bounds[index].identity.clone(),
                identity,
            )
            && let Some(bounds) = self.split_pane_bounds.get(index)
        {
            return if bounds.axis == crate::view::StackAxis::Horizontal {
                winit::window::CursorIcon::EwResize
            } else {
                winit::window::CursorIcon::NsResize
            };
        }
        if self.active_slider.is_some() {
            return winit::window::CursorIcon::EwResize;
        }
        if self.pointer_drag_active() {
            return winit::window::CursorIcon::Grabbing;
        }
        let split = self
            .split_pane_hit_index
            .candidates(
                self.split_pane_bounds.len(),
                |index| {
                    let bounds = &self.split_pane_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.split_pane_bounds.get(index))
            .find(|bounds| split_divider_contains(bounds, x, y));
        if let Some(bounds) = split {
            return if bounds.axis == crate::view::StackAxis::Horizontal {
                winit::window::CursorIcon::EwResize
            } else {
                winit::window::CursorIcon::NsResize
            };
        }
        let text_field_hovered = self
            .text_field_hit_index
            .candidates(
                self.text_field_bounds.len(),
                |index| {
                    let bounds = &self.text_field_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.text_field_bounds.get(index))
            .any(|bounds| bounds.editable && contains_field(bounds, x, y));
        if text_field_hovered {
            return winit::window::CursorIcon::Text;
        }
        let button_hovered = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .filter_map(|index| self.button_bounds.get(index))
            .any(|bounds| !bounds.disabled && contains(bounds, x, y));
        let select_hovered = self
            .select_hit_index
            .candidates(
                self.select_bounds.len(),
                |index| {
                    let bounds = &self.select_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.select_bounds.get(index))
            .any(|bounds| !bounds.disabled && contains_select(bounds, x, y));
        if button_hovered || select_hovered {
            return winit::window::CursorIcon::Pointer;
        }
        winit::window::CursorIcon::Default
    }

    /// Return the topmost visible canvas slot under a logical pointer position.
    /// The mutable borrow allows lazy construction of the current-layout index.
    pub fn canvas_at(&mut self, x: f64, y: f64) -> Option<(&str, crate::app::CanvasBounds)> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let index = self
            .canvas_hit_index
            .candidates(
                self.canvas_bounds.len(),
                |index| {
                    let (_, bounds) = &self.canvas_bounds[index];
                    [
                        bounds.clip_x,
                        bounds.clip_y,
                        bounds.clip_width,
                        bounds.clip_height,
                    ]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.canvas_bounds.get(*index).is_some_and(|(_, bounds)| {
                    x >= f64::from(bounds.clip_x)
                        && y >= f64::from(bounds.clip_y)
                        && x < f64::from(bounds.clip_x + bounds.clip_width)
                        && y < f64::from(bounds.clip_y + bounds.clip_height)
                })
            })?;
        self.canvas_bounds
            .get(index)
            .map(|(id, bounds)| (id.as_str(), *bounds))
    }

    /// Find current rendered bounds for a captured canvas identifier.
    pub fn canvas_bounds(&self, canvas_id: &str) -> Option<crate::app::CanvasBounds> {
        let index = *self.canvas_by_id.get(canvas_id)?;
        self.canvas_bounds.get(index).map(|(_, bounds)| *bounds)
    }

    pub(crate) fn set_accessibility_enabled(&mut self, enabled: bool) {
        if self.accessibility_enabled != enabled {
            self.accessibility_enabled = enabled;
            self.inspector_nodes.clear();
            self.inspector_hit_index.invalidate();
            self.invalidate_paint_cache();
        }
    }

    /// Returns a view node's local logical-pixel rectangle from the most
    /// recent layout. Coordinates are relative to the node's parent.
    #[doc(hidden)]
    pub fn layout_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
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
    #[doc(hidden)]
    pub(crate) fn layout_origin(&self) -> Option<[f32; 2]> {
        let shell = self.layout_tree.layout(self.layout_shell?).ok()?;
        Some([shell.location.x, shell.location.y + 28.0])
    }

    pub(crate) fn accessibility_node_center(&self, id: ViewId) -> Option<(f64, f64)> {
        self.inspector_nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| {
                let (x, y, width, height) = if node.is_clipped {
                    (node.clip_x, node.clip_y, node.clip_width, node.clip_height)
                } else {
                    (node.x, node.y, node.width, node.height)
                };
                (f64::from(x + width / 2.0), f64::from(y + height / 2.0))
            })
    }

    /// Clip diagnostics for every node recorded while accessibility capture
    /// was enabled: `(node, layout bounds, visible bounds after clips)`.
    #[doc(hidden)]
    pub fn accessibility_clip_diagnostics(&self) -> Vec<(ViewId, [f32; 4], [f32; 4])> {
        self.inspector_nodes
            .iter()
            .filter(|node| node.is_clipped)
            .map(|node| {
                (
                    node.id,
                    [node.x, node.y, node.width, node.height],
                    [node.clip_x, node.clip_y, node.clip_width, node.clip_height],
                )
            })
            .collect()
    }

    /// Axis-aligned painted bounds after presentation transforms, recorded
    /// while accessibility capture was enabled.
    #[doc(hidden)]
    pub fn measured_visual_bounds(&self) -> Vec<(ViewId, [f32; 4])> {
        self.inspector_nodes
            .iter()
            .map(|node| {
                (
                    node.id,
                    [
                        node.paint_x,
                        node.paint_y,
                        node.paint_width,
                        node.paint_height,
                    ],
                )
            })
            .collect()
    }

    /// Painted bounds and accessibility labels recorded while accessibility
    /// capture was enabled.
    #[doc(hidden)]
    pub fn measured_paint_nodes(&self) -> Vec<(ViewId, [f32; 4], String)> {
        self.inspector_nodes
            .iter()
            .map(|node| {
                (
                    node.id,
                    [node.x, node.y, node.width, node.height],
                    node.label.clone(),
                )
            })
            .collect()
    }

    pub(crate) fn cache_metrics(&self) -> crate::app::CacheMetrics {
        let (raster_entries, raster_bytes) = self.image_decoder.cache_stats();
        let (svg_entries, svg_bytes) = self.svg_rasterizer.cache_stats();
        crate::app::CacheMetrics {
            text_bytes: self
                .text_measurement_cache_bytes
                .saturating_add(self.text_image_cache_bytes),
            image_bytes: raster_bytes.saturating_add(svg_bytes),
            asset_bytes: self.asset_image_bytes,
            entries: self
                .text_measurements
                .len()
                .saturating_add(self.text_images.len())
                .saturating_add(raster_entries)
                .saturating_add(svg_entries)
                .saturating_add(self.asset_images.len()),
            scene_entries: self.node_scene_cache.len(),
            text_buffers: self.text_buffers.len(),
        }
    }

    pub(crate) fn accessibility_tree_update(
        &self,
        tree: &ViewTree,
        window_title: &str,
        canvas_items: &HashMap<String, Vec<crate::app::CanvasAccessibilityItem>>,
    ) -> accesskit::TreeUpdate {
        let bounds = self
            .inspector_nodes
            .iter()
            .map(|node| (node.id, node))
            .collect::<HashMap<_, _>>();
        let mut root = accesskit::Node::new(accesskit::Role::Window);
        root.set_label(window_title.to_owned());
        root.set_children(vec![accesskit_id(tree.root.id)]);
        let mut nodes = vec![(accesskit::NodeId(0), root)];
        append_accessibility_nodes(
            &tree.root,
            self.scale_factor,
            &bounds,
            canvas_items,
            &self.canvas_bounds,
            &mut nodes,
        );
        let focused_identity = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref());
        let focus = focused_identity
            .and_then(|identity| {
                self.focus_order
                    .iter()
                    .find(|target| &target.identity == identity)
            })
            .map_or(accesskit::NodeId(0), |target| accesskit_id(target.id));
        accesskit::TreeUpdate {
            nodes,
            tree: Some(accesskit::Tree::new(accesskit::NodeId(0))),
            focus,
        }
    }

    pub(crate) fn set_layout_inspector_enabled(&mut self, enabled: bool) {
        if self.inspector_enabled != enabled {
            self.inspector_enabled = enabled;
            self.inspector_nodes.clear();
            self.inspector_hit_index.invalidate();
            self.inspector_hovered = None;
            self.inspector_selected = None;
            self.inspector_panel = None;
            self.inspector_visible_rows.clear();
            self.invalidate_paint_cache();
        }
    }

    pub(crate) fn update_inspector_pointer(&mut self, x: f32, y: f32) -> bool {
        self.inspector_pointer = Some((x, y));
        self.refresh_inspector_hover()
    }

    pub(crate) fn clear_inspector_pointer(&mut self) -> bool {
        self.inspector_pointer = None;
        self.inspector_hovered.take().is_some()
    }

    pub(crate) fn select_inspector_at(&mut self, x: f32, y: f32) -> bool {
        let Some(panel) = self.inspector_panel else {
            return false;
        };
        if x < panel.x || y < panel.y || x >= panel.x + panel.width || y >= panel.y + panel.height {
            return false;
        }
        if y >= panel.rows_y {
            let row = ((y - panel.rows_y) / panel.row_height) as usize;
            if let Some(identity) = self.inspector_visible_rows.get(row) {
                self.inspector_selected = Some(identity.clone());
            }
        }
        true
    }

    pub(crate) fn move_inspector_selection(&mut self, direction: i32) -> bool {
        if !self.inspector_enabled || self.inspector_nodes.is_empty() || direction == 0 {
            return false;
        }
        let current = self
            .inspector_selected
            .as_ref()
            .or(self.inspector_hovered.as_ref())
            .and_then(|identity| {
                self.inspector_nodes
                    .iter()
                    .position(|node| &node.identity == identity)
            });
        let next = match (current, direction.signum()) {
            (Some(index), 1) => index.saturating_add(1).min(self.inspector_nodes.len() - 1),
            (Some(index), -1) => index.saturating_sub(1),
            (None, 1) => 0,
            (None, -1) => self.inspector_nodes.len() - 1,
            _ => return false,
        };
        self.inspector_selected = Some(self.inspector_nodes[next].identity.clone());
        if let Some(panel) = self.inspector_panel {
            let visible_rows = panel.visible_rows.max(1);
            if next < self.inspector_scroll {
                self.inspector_scroll = next;
            } else if next >= self.inspector_scroll.saturating_add(visible_rows) {
                self.inspector_scroll = next + 1 - visible_rows;
            }
        }
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn clear_inspector_selection(&mut self) -> bool {
        if self.inspector_selected.take().is_none() {
            return false;
        }
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn scroll_inspector_at(&mut self, x: f32, y: f32, delta_y: f64) -> bool {
        let Some(panel) = self.inspector_panel else {
            return false;
        };
        if x < panel.x
            || y < panel.y
            || x >= panel.x + panel.width
            || y >= panel.y + panel.height
            || self.inspector_nodes.len() <= panel.visible_rows
        {
            return false;
        }
        let max_scroll = self
            .inspector_nodes
            .len()
            .saturating_sub(panel.visible_rows);
        let next = if delta_y < 0.0 {
            self.inspector_scroll.saturating_add(3).min(max_scroll)
        } else if delta_y > 0.0 {
            self.inspector_scroll.saturating_sub(3)
        } else {
            self.inspector_scroll
        };
        if next == self.inspector_scroll {
            return true;
        }
        self.inspector_scroll = next;
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn draw_layout_inspector_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        theme: &Theme,
    ) {
        if !self.inspector_enabled {
            return;
        }
        self.refresh_inspector_hover();
        let selected_identity = self
            .inspector_selected
            .clone()
            .or_else(|| self.inspector_hovered.clone());
        for node in &self.inspector_nodes {
            if node.width <= 0.0 || node.height <= 0.0 {
                continue;
            }
            let rect = Rect::new(
                f64::from(node.x),
                f64::from(node.y),
                f64::from(node.x + node.width),
                f64::from(node.y + node.height),
            );
            let selected = selected_identity.as_ref() == Some(&node.identity);
            for clip in &node.clips {
                let clip_rect = Rect::new(
                    f64::from(clip.x),
                    f64::from(clip.y),
                    f64::from(clip.x + clip.width),
                    f64::from(clip.y + clip.height),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
            }
            if selected {
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(255, 135, 50, 24),
                    None,
                    &rect,
                );
            }
            scene.stroke(
                &vello::kurbo::Stroke::new(if selected { 2.0 } else { 0.75 }),
                Affine::IDENTITY,
                if selected {
                    theme.accent
                } else {
                    Color::from_rgba8(92, 170, 255, 92)
                },
                None,
                &rect,
            );
            for _ in &node.clips {
                scene.pop_layer();
            }
            if selected && node.is_clipped && node.clip_width > 0.0 && node.clip_height > 0.0 {
                let clip_rect = Rect::new(
                    f64::from(node.clip_x),
                    f64::from(node.clip_y),
                    f64::from(node.clip_x + node.clip_width),
                    f64::from(node.clip_y + node.clip_height),
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.25),
                    Affine::IDENTITY,
                    Color::from_rgba8(86, 218, 192, 230),
                    None,
                    &clip_rect,
                );
            }
        }

        let panel_width = 250.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let panel_height = (viewport.height as f32 - 108.0).clamp(120.0, 420.0);
        let panel_bounds = InspectorPanelBounds {
            x: viewport.width as f32 - panel_width - 12.0,
            y: 88.0,
            width: panel_width,
            height: panel_height,
            rows_y: 124.0,
            row_height: 22.0,
            visible_rows: ((panel_height - 44.0) / 22.0).floor().max(1.0) as usize,
        };
        let panel = RoundedRect::new(
            f64::from(panel_bounds.x),
            f64::from(panel_bounds.y),
            f64::from(panel_bounds.x + panel_bounds.width),
            f64::from(panel_bounds.y + panel_bounds.height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(15, 19, 23, 242),
            None,
            &panel,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgba8(77, 88, 98, 245),
            None,
            &panel,
        );
        self.draw_text_with_scroll(
            scene,
            &format!("VIEW TREE  ·  {} nodes", self.inspector_nodes.len()),
            panel_bounds.x + 12.0,
            panel_bounds.y + 10.0,
            panel_bounds.width - 24.0,
            18.0,
            11.0,
            Color::from_rgb8(238, 242, 246),
            Wrap::None,
            Scroll::default(),
        );
        let max_scroll = self
            .inspector_nodes
            .len()
            .saturating_sub(panel_bounds.visible_rows);
        self.inspector_scroll = self.inspector_scroll.min(max_scroll);
        self.inspector_visible_rows.clear();
        let start = self.inspector_scroll;
        let end = start
            .saturating_add(panel_bounds.visible_rows)
            .min(self.inspector_nodes.len());
        let visible_nodes = self.inspector_nodes[start..end].to_vec();
        for (row, node) in visible_nodes.iter().enumerate() {
            let row_y = panel_bounds.rows_y + row as f32 * panel_bounds.row_height;
            let is_selected = selected_identity.as_ref() == Some(&node.identity);
            if is_selected {
                let row_rect = RoundedRect::new(
                    f64::from(panel_bounds.x + 5.0),
                    f64::from(row_y),
                    f64::from(panel_bounds.x + panel_bounds.width - 5.0),
                    f64::from(row_y + panel_bounds.row_height),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(255, 135, 50, 74),
                    None,
                    &row_rect,
                );
            }
            let indent = "  ".repeat(node.depth.min(8));
            let label = format!("{indent}{}  {}", node.kind, node.label);
            self.draw_text_with_scroll(
                scene,
                &label,
                panel_bounds.x + 12.0,
                row_y + 3.0,
                panel_bounds.width - 24.0,
                16.0,
                10.0,
                if is_selected {
                    Color::from_rgb8(255, 176, 116)
                } else {
                    Color::from_rgb8(196, 204, 212)
                },
                Wrap::None,
                Scroll::default(),
            );
            self.inspector_visible_rows.push(node.identity.clone());
        }
        self.inspector_panel = Some(panel_bounds);

        let Some(selected) = selected_identity
            .as_ref()
            .and_then(|identity| {
                self.inspector_nodes
                    .iter()
                    .find(|node| &node.identity == identity)
            })
            .cloned()
        else {
            return;
        };
        let width = 330.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = (viewport.height as f32 - 24.0).clamp(120.0, 168.0);
        let x = 12.0;
        let y = (viewport.height as f32 - height - 12.0).max(12.0);
        let panel = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(15, 19, 23, 242),
            None,
            &panel,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.accent,
            None,
            &panel,
        );
        let details = format!("{}  ·  {}", selected.kind, selected.label);
        let geometry = format!(
            "x {:.1}  y {:.1}  w {:.1}  h {:.1}  depth {}",
            selected.x, selected.y, selected.width, selected.height, selected.depth
        );
        let path = format!("{:?}", selected.identity);
        let layout = selected.layout.as_deref().unwrap_or("layout  ·  intrinsic");
        self.draw_text_with_scroll(
            scene,
            &details,
            x + 11.0,
            y + 8.0,
            width - 22.0,
            18.0,
            12.0,
            Color::from_rgb8(245, 247, 250),
            Wrap::None,
            Scroll::default(),
        );
        self.draw_text_with_scroll(
            scene,
            &geometry,
            x + 11.0,
            y + 30.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        self.draw_text_with_scroll(
            scene,
            layout,
            x + 11.0,
            y + 52.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        let clip = format!(
            "clip  ·  x {:.1}  y {:.1}  w {:.1}  h {:.1}{}",
            selected.clip_x,
            selected.clip_y,
            selected.clip_width,
            selected.clip_height,
            if selected.is_clipped {
                "  ·  clipped"
            } else {
                ""
            }
        );
        self.draw_text_with_scroll(
            scene,
            &clip,
            x + 11.0,
            y + 74.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        self.draw_text_with_scroll(
            scene,
            &path,
            x + 11.0,
            y + 96.0,
            width - 22.0,
            18.0,
            10.0,
            Color::from_rgb8(173, 183, 194),
            Wrap::None,
            Scroll::default(),
        );
        if let Some(accessibility) = &selected.accessibility {
            self.draw_text_with_scroll(
                scene,
                accessibility,
                x + 11.0,
                y + 118.0,
                width - 22.0,
                18.0,
                10.0,
                Color::from_rgb8(255, 176, 116),
                Wrap::None,
                Scroll::default(),
            );
        }
    }

    fn refresh_inspector_hover(&mut self) -> bool {
        if !self.inspector_enabled {
            return false;
        }
        let next = self.inspector_pointer.and_then(|(x, y)| {
            if let Some(panel) = self.inspector_panel
                && x >= panel.x
                && y >= panel.rows_y
                && x < panel.x + panel.width
                && y < panel.y + panel.height
            {
                let row = ((y - panel.rows_y) / panel.row_height) as usize;
                if let Some(identity) = self.inspector_visible_rows.get(row) {
                    return Some(identity.clone());
                }
            }
            let candidates = self.inspector_hit_index.candidates(
                self.inspector_nodes.len(),
                |index| {
                    let node = &self.inspector_nodes[index];
                    [node.x, node.y, node.width, node.height]
                },
                f64::from(x),
                f64::from(y),
            );
            // Keep the original node order so equal-area overlap ties still
            // resolve to the last node, matching the pre-index inspector.
            let mut best: Option<(&InspectorNodeBounds, f32)> = None;
            for node in candidates
                .into_iter()
                .filter_map(|index| self.inspector_nodes.get(index))
            {
                let inside = x >= node.x
                    && y >= node.y
                    && x < node.x + node.width
                    && y < node.y + node.height
                    && node.clips.iter().all(|clip| {
                        x >= clip.x
                            && y >= clip.y
                            && x < clip.x + clip.width
                            && y < clip.y + clip.height
                    });
                if inside {
                    let area = node.width * node.height;
                    if best.is_none_or(|(_, best_area)| area <= best_area) {
                        best = Some((node, area));
                    }
                }
            }
            best.map(|(node, _)| node.identity.clone())
        });
        if next == self.inspector_hovered {
            false
        } else {
            self.inspector_hovered = next;
            true
        }
    }

    pub(crate) fn draw_frame_metrics_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        metrics: crate::app::FrameMetrics,
        theme: &Theme,
    ) {
        let width = 360.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = 130.0_f32;
        let x = (viewport.width as f32 - width - 12.0).max(12.0);
        let y = 12.0;
        let outer = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(15, 19, 23, 238),
            None,
            &outer,
        );
        let border = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgba8(77, 88, 98, 245),
            None,
            &border,
        );

        let title = if metrics.frame_index == 0 {
            "AME UI  ·  FRAME METRICS".to_owned()
        } else {
            format!(
                "AME UI  ·  {:.0} FPS  ·  {:.1} ms",
                metrics.frames_per_second, metrics.frame_interval_ms
            )
        };
        let timings = format!(
            "TREE {:.1}  UI {:.1}  CANVAS {:.1}  GPU CPU {:.1} ms",
            metrics.tree_build_ms,
            metrics.ui_record_ms,
            metrics.canvas_record_ms,
            metrics.gpu_submit_ms
        );
        let status = if metrics.frame_index == 0 {
            "Waiting for next frame".to_owned()
        } else {
            format!(
                "{} nodes  ·  {}",
                metrics.node_count,
                if metrics.slow_frame {
                    "SLOW FRAME"
                } else {
                    "OK"
                }
            )
        };
        let cache_payload = format!(
            "CACHE  TEXT {:.1}  ·  IMAGE {:.1}  ·  ASSET {:.1} MiB",
            metrics.cache.text_bytes as f64 / (1024.0 * 1024.0),
            metrics.cache.image_bytes as f64 / (1024.0 * 1024.0),
            metrics.cache.asset_bytes as f64 / (1024.0 * 1024.0),
        );
        let cache_entries = format!(
            "{} entries  ·  {} scenes  ·  {} text buffers",
            metrics.cache.entries, metrics.cache.scene_entries, metrics.cache.text_buffers
        );
        let canvas_usage = format!(
            "CANVAS  {} texture draws  ·  {:.2} MiB referenced  ·  {} scene reused  ·  {} tree",
            metrics.canvas_texture_draws,
            metrics.canvas_texture_bytes_referenced as f64 / (1024.0 * 1024.0),
            metrics.canvas_scenes_reused,
            if metrics.reused_view_tree {
                "reused"
            } else {
                "built"
            }
        );
        let text_x = x + 12.0;
        let text_width = (width - 24.0).max(1.0);
        let primary_text = Color::from_rgb8(238, 242, 246);
        let secondary_text = Color::from_rgb8(173, 183, 194);
        for (line, text, color) in [
            (y + 7.0, title, primary_text),
            (y + 25.0, timings, secondary_text),
            (
                y + 43.0,
                status,
                if metrics.slow_frame {
                    theme.accent
                } else {
                    secondary_text
                },
            ),
            (y + 62.0, canvas_usage, secondary_text),
            (y + 81.0, cache_payload, secondary_text),
            (y + 100.0, cache_entries, secondary_text),
        ] {
            self.draw_text_with_scroll(
                scene,
                &text,
                text_x,
                line,
                text_width,
                16.0,
                11.0,
                color,
                Wrap::None,
                Scroll::default(),
            );
        }
    }

    pub(crate) fn draw_development_error_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        message: &str,
    ) {
        if message.is_empty() || viewport.width < 40 || viewport.height < 40 {
            return;
        }

        // Keep compiler diagnostics bounded so generated errors cannot trigger
        // unbounded text shaping in the preview renderer.
        let mut visible_message = message.chars().take(1200).collect::<String>();
        if message.chars().count() > 1200 {
            visible_message.push('…');
        }
        let width = 620.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = 132.0_f32.min(viewport.height.saturating_sub(24) as f32);
        let x = 12.0;
        let y = (viewport.height as f32 - height - 12.0).max(12.0);
        let panel = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(49, 20, 23, 246),
            None,
            &panel,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgb8(226, 83, 89),
            None,
            &panel,
        );
        self.draw_text_with_scroll(
            scene,
            "PREVIEW RELOAD FAILED · showing last valid UI",
            x + 12.0,
            y + 9.0,
            width - 24.0,
            20.0,
            13.0,
            Color::from_rgb8(255, 202, 203),
            Wrap::None,
            Scroll::default(),
        );
        let text_clip = Rect::new(
            f64::from(x + 8.0),
            f64::from(y + 32.0),
            f64::from(x + width - 8.0),
            f64::from(y + height - 8.0),
        );
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &text_clip);
        self.draw_text_with_scroll(
            scene,
            &visible_message,
            x + 12.0,
            y + 34.0,
            width - 24.0,
            height - 44.0,
            12.0,
            Color::from_rgb8(245, 237, 237),
            Wrap::WordOrGlyph,
            Scroll::default(),
        );
        scene.pop_layer();
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// Set the app's scroll feel. Values are bounded to safe runtime ranges.
    pub fn set_scroll_physics(&mut self, physics: crate::platform::ScrollPhysics) {
        self.scroll_physics = physics.normalized();
    }

    /// Set the centered content width cap. `None` lets desktop workspaces use
    /// every available logical pixel in the native window.
    pub fn set_max_content_width(&mut self, max_width: Option<f32>) {
        self.max_content_width = max_width.filter(|width| width.is_finite() && *width > 0.0);
    }

    /// Set a custom font family for built-in widgets. Passing `None` restores the system default.
    pub fn set_font_family(&mut self, font_family: Option<impl Into<String>>) {
        let new_font = font_family.map(Into::into);
        if self.font_family != new_font {
            self.font_family = new_font;
            self.text_measurements.clear();
            self.text_measurement_order.clear();
            self.text_measurement_cache_bytes = 0;
            self.text_buffers.clear();
            self.text_images.clear();
            self.text_image_cache_bytes = 0;
            self.invalidate_paint_cache();
        }
    }

    /// Set script-specific family and visual height rules for text shaping.
    pub fn set_font_profile(&mut self, profile: Option<&crate::font::FontProfile>) {
        let profile = profile.cloned();
        if self.font_profile != profile {
            self.font_profile = profile;
            self.text_measurements.clear();
            self.text_measurement_order.clear();
            self.text_measurement_cache_bytes = 0;
            self.text_buffers.clear();
            self.text_images.clear();
            self.text_image_cache_bytes = 0;
            self.invalidate_paint_cache();
        }
    }

    /// Register an app-owned TTF/OTF file in this renderer's font database.
    /// Layout and raster caches are cleared because the new face can change
    /// both glyph selection and measured text dimensions.
    pub fn load_font_data(&mut self, data: &[u8]) -> Result<usize, String> {
        if data.is_empty() {
            return Err("font data is empty".to_owned());
        }
        let before = self.font_system.db().faces().count();
        self.font_system.db_mut().load_font_data(data.to_vec());
        let font_infos = self
            .parley_font_cx
            .collection
            .register_fonts(data.to_vec().into(), None);
        let loaded = self.font_system.db().faces().count().saturating_sub(before);
        if loaded == 0 && font_infos.is_empty() {
            return Err("font data contains no readable font faces".to_owned());
        }
        self.text_measurements.clear();
        self.text_measurement_order.clear();
        self.text_measurement_cache_bytes = 0;
        self.text_buffers.clear();
        self.text_buffer_recency.clear();
        self.text_images.clear();
        self.text_image_recency.clear();
        self.text_image_cache_bytes = 0;
        self.invalidate_paint_cache();
        Ok(loaded)
    }

    /// Returns the text attributes using the configured font family.
    pub fn font_attrs(&self) -> Attrs<'_> {
        ui_font_attrs_with(self.font_family.as_deref())
    }

    /// Invalidates the retained widget display list after input or state changes.
    pub fn invalidate_paint_cache(&mut self) {
        self.scene_cache_valid = false;
        self.asset_only_invalidation = false;
    }

    /// Invalidates the render path for one changed image while preserving
    /// unrelated leaf scenes and the existing hit/focus metadata.
    pub fn invalidate_asset(&mut self, asset: &AssetKey) {
        let Some(tree) = self.last_painted_tree.as_ref() else {
            return;
        };
        let mut dirty_paths = HashSet::new();
        collect_matching_asset_paths(&tree.root, asset, &mut Vec::new(), &mut dirty_paths);
        if dirty_paths.is_empty() {
            return;
        }
        self.node_scene_cache
            .retain(|path, _| !dirty_paths.contains(path));
        self.node_scene_recency
            .retain(|path, _| !dirty_paths.contains(path));
        self.scene_cache_valid = false;
        self.asset_only_invalidation = true;
    }

    fn retain_text_caches_for_tree(&mut self, tree: &ViewTree) {
        fn collect(
            node: &ViewNode,
            ranges: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
            active: &mut HashSet<String>,
        ) {
            match &node.kind {
                ViewKind::Text(text)
                | ViewKind::SelectableText(text)
                | ViewKind::Title(text)
                | ViewKind::Caption(text)
                | ViewKind::TextSized { text, .. }
                | ViewKind::TextWeighted { text, .. } => {
                    active.insert(text.clone());
                }
                ViewKind::Markdown { spans } => {
                    active.insert(markdown_plain_text(spans));
                    active.insert(markdown_cache_signature(spans));
                }
                ViewKind::Button { label, .. } | ViewKind::Checkbox { label, .. } => {
                    active.insert(label.clone());
                }
                ViewKind::Select { options, .. } => {
                    active.extend(options.iter().map(|option| option.label.clone()));
                }
                ViewKind::TextField {
                    value, placeholder, ..
                }
                | ViewKind::TextArea {
                    value, placeholder, ..
                } => {
                    active.insert(value.clone());
                    active.insert(placeholder.clone());
                }
                _ => {}
            }
            if matches!(node.kind, ViewKind::VirtualList { .. }) {
                let range = ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..node.children.len().min(1));
                for child in &node.children[range] {
                    collect(child, ranges, active);
                }
            } else {
                for child in &node.children {
                    collect(child, ranges, active);
                }
            }
        }

        let mut active = HashSet::new();
        collect(&tree.root, &self.virtual_ranges, &mut active);
        self.text_buffers
            .retain(|(text, _), _| active.contains(text) || text.starts_with("markdown:"));
        self.text_buffer_recency
            .retain(|key, _| self.text_buffers.contains_key(key));
        self.text_measurements
            .retain(|(text, _, _), _| active.contains(text));
        self.text_measurement_order
            .retain(|key| self.text_measurements.contains_key(key));
        self.text_measurement_cache_bytes = self
            .text_measurements
            .keys()
            .map(text_measurement_entry_bytes)
            .sum();
    }

    fn touch_text_buffer(&mut self, key: &(String, u32)) {
        const TEXT_BUFFER_CACHE_CAPACITY: usize = 1024;
        if !self.text_buffers.contains_key(key)
            && self.text_buffers.len() >= TEXT_BUFFER_CACHE_CAPACITY
            && let Some(oldest) = self
                .text_buffer_recency
                .iter()
                .min_by_key(|(_, used_at)| *used_at)
                .map(|(key, _)| key.clone())
        {
            self.text_buffers.remove(&oldest);
            self.text_buffer_recency.remove(&oldest);
        }
        self.text_buffer_clock = self.text_buffer_clock.wrapping_add(1);
        self.text_buffer_recency
            .insert(key.clone(), self.text_buffer_clock);
    }

    fn cache_text_measurement(&mut self, key: (String, u32, u32), measured: (f32, f32)) {
        const TEXT_MEASUREMENT_CACHE_LIMIT_BYTES: usize = 8 * 1024 * 1024;
        let entry_bytes = text_measurement_entry_bytes(&key);
        if entry_bytes > TEXT_MEASUREMENT_CACHE_LIMIT_BYTES {
            return;
        }

        let replacing_bytes = self
            .text_measurements
            .get_key_value(&key)
            .map(|(existing, _)| text_measurement_entry_bytes(existing))
            .unwrap_or(0);
        let mut target_bytes = self
            .text_measurement_cache_bytes
            .saturating_sub(replacing_bytes)
            .saturating_add(entry_bytes);
        let mut replaced_key_was_queued = false;
        while target_bytes > TEXT_MEASUREMENT_CACHE_LIMIT_BYTES {
            let Some(oldest) = self.text_measurement_order.pop_front() else {
                break;
            };
            if oldest == key {
                replaced_key_was_queued = true;
                continue;
            }
            if let Some((removed, _)) = self.text_measurements.remove_entry(&oldest) {
                let removed_bytes = text_measurement_entry_bytes(&removed);
                target_bytes = target_bytes.saturating_sub(removed_bytes);
                self.text_measurement_cache_bytes = self
                    .text_measurement_cache_bytes
                    .saturating_sub(removed_bytes);
            }
        }

        if replacing_bytes == 0 || replaced_key_was_queued {
            self.text_measurement_order.push_back(key.clone());
        }
        self.text_measurement_cache_bytes = self
            .text_measurement_cache_bytes
            .saturating_sub(replacing_bytes)
            .saturating_add(entry_bytes);
        self.text_measurements.insert(key, measured);
    }

    /// Layout and paint the current view tree into the frame's Vello scene.
    pub fn draw(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
    ) -> Result<(), String> {
        self.draw_with_layout_reuse(scene, tree, viewport, states, theme, scale_factor, false)
    }

    /// Draws a new scene while reusing the retained Taffy result when geometry is unchanged.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_layout_reuse(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        reuse_layout: bool,
    ) -> Result<(), String> {
        let context = StateContext::default();
        self.draw_with_assets(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            reuse_layout,
            &AssetStore::default(),
            &context,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_assets(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        reuse_layout: bool,
        assets: &AssetStore,
        state_context: &StateContext,
    ) -> Result<(), String> {
        let mut no_canvas = NoCanvasDispatch;
        self.draw_with_assets_and_canvas(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            reuse_layout,
            assets,
            state_context,
            &mut no_canvas,
        )
    }

    /// Reads (initializing if needed) a timeline's node-scoped navigation
    /// state, keeping the zoom inside its bounds and the pan offset inside
    /// the scrollable extent.
    pub(crate) fn timeline_navigation(
        &mut self,
        states: &mut ViewStateStore,
        identity: &crate::view::NodePath,
        duration: f64,
        width: f32,
        declared_zoom: Option<f32>,
        declared_offset: Option<f64>,
    ) -> crate::view::TimelineNavigation {
        let motion = states
            .state_for(identity, crate::view::TimelineNavigation::default())
            .map_err(|_| ())
            .unwrap_or_else(|_| unreachable!("state_for only fails on poisoned state"));
        let current = motion.get();
        // If declared_zoom is Some, it is controlled: use it directly.
        // Otherwise use the stored zoom, falling back to DEFAULT_TIMELINE_ZOOM.
        let zoom = if let Some(decl) = declared_zoom {
            if decl.is_finite() && decl >= 0.1 {
                decl.clamp(0.1, 20_000.0)
            } else {
                crate::view::DEFAULT_TIMELINE_ZOOM
            }
        } else if current.zoom.is_finite() && current.zoom >= 0.1 {
            current.zoom
        } else {
            crate::view::DEFAULT_TIMELINE_ZOOM
        };
        let visible = f64::from(width) / f64::from(zoom);
        let max_offset = (duration - visible).max(0.0);
        let offset = if let Some(decl) = declared_offset {
            decl.clamp(0.0, max_offset)
        } else if current.offset.is_finite() {
            current.offset.clamp(0.0, max_offset)
        } else {
            0.0
        };
        let next = crate::view::TimelineNavigation { zoom, offset };
        if next != current {
            motion.set(next);
        }
        next
    }

    /// Starts a timeline drag at the pointer: the ruler scrubs the playhead
    /// (returning the initial time), marker flags and region boundary handles
    /// start edit drags, painted region bands in the track area start move
    /// drags, and the remaining track area starts a pan. Double-clicking the
    /// ruler's empty tick area requests a marker add; double-clicking an
    /// existing marker flag requests its deletion (neither starts a drag).
    pub fn begin_timeline_drag(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        y: f64,
    ) -> Option<TimelinePressOutcome> {
        let target = self
            .timeline_bounds
            .iter()
            .rev()
            .find(|bounds| {
                !bounds.disabled
                    && contains_timeline(bounds, x, y)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })?
            .clone();
        let now = Instant::now();
        let is_double_click =
            self.last_timeline_press
                .as_ref()
                .is_some_and(|(at, px, py, identity)| {
                    *identity == target.identity
                        && now.saturating_duration_since(*at)
                            <= std::time::Duration::from_millis(500)
                        && (x - px) * (x - px) + (y - py) * (y - py) <= 16.0
                });
        self.last_timeline_press = Some((now, x, y, target.identity.clone()));
        if y < f64::from(target.y + target.ruler_height) {
            let navigation = self.timeline_navigation(
                states,
                &target.identity,
                target.duration,
                target.width - target.header_indent,
                target.zoom,
                target.offset,
            );
            let time_to_x = |t: f64| -> f64 {
                f64::from(target.x + target.header_indent)
                    + (t - navigation.offset) * f64::from(navigation.zoom)
            };

            // Hit test markers first (flag box: marker_x - 4px to marker_x + 40px)
            let mut hit_marker: Option<usize> = None;
            for (index, marker) in target.markers.iter().enumerate().rev() {
                let mx = time_to_x(marker.time);
                if x >= mx - 4.0 && x <= mx + 40.0 {
                    hit_marker = Some(index);
                    break;
                }
            }
            if let Some(marker_index) = hit_marker {
                if is_double_click {
                    self.last_timeline_press = None;
                    return Some(TimelinePressOutcome::MarkerDelete {
                        id: target.id,
                        index: marker_index,
                    });
                }
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::MoveMarker { marker_index },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }

            // Hit test loop region boundary handles (start / end edges +- 5px).
            // The band interior stays scrubbable in the ruler; dragging the
            // painted band in the track area moves the whole region instead.
            if let Some((l_start, l_end)) = target.loop_region {
                let lx1 = time_to_x(l_start);
                let lx2 = time_to_x(l_end);
                if (x - lx1).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeLoopStart { current_end: l_end },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                } else if (x - lx2).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeLoopEnd {
                            current_start: l_start,
                        },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                }
            }

            // Hit test selection range handles (start / end edges +- 5px)
            if let Some((s_start, s_end)) = target.selection {
                let sx1 = time_to_x(s_start);
                let sx2 = time_to_x(s_end);
                if (x - sx1).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeSelectionStart { current_end: s_end },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                } else if (x - sx2).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeSelectionEnd {
                            current_start: s_start,
                        },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                }
            }

            if is_double_click {
                self.last_timeline_press = None;
                let time = self.timeline_time_at(states, &target, x);
                return Some(TimelinePressOutcome::MarkerAdd {
                    id: target.id,
                    time,
                });
            }
            self.active_timeline = Some((target.identity.clone(), TimelineDragMode::Scrub));
            let time = self.timeline_scrub_to(states, &target, x)?;
            Some(TimelinePressOutcome::Drag {
                id: target.id,
                scrub_time: Some(time),
            })
        } else {
            let navigation = self.timeline_navigation(
                states,
                &target.identity,
                target.duration,
                target.width - target.header_indent,
                target.zoom,
                target.offset,
            );
            let time_to_x = |t: f64| -> f64 {
                f64::from(target.x + target.header_indent)
                    + (t - navigation.offset) * f64::from(navigation.zoom)
            };
            let time_at_x = |x: f64| -> f64 {
                navigation.offset
                    + (x - f64::from(target.x + target.header_indent)) / f64::from(navigation.zoom)
            };
            // The painted bands own their edges and interior in the track
            // area; dragging outside any region pans the view.
            if let Some((l_start, l_end)) = target.loop_region {
                let lx1 = time_to_x(l_start);
                let lx2 = time_to_x(l_end);
                if (x - lx1).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeLoopStart { current_end: l_end },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                } else if (x - lx2).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeLoopEnd {
                            current_start: l_start,
                        },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                }
            }
            if let Some((s_start, s_end)) = target.selection {
                let sx1 = time_to_x(s_start);
                let sx2 = time_to_x(s_end);
                if (x - sx1).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeSelectionStart { current_end: s_end },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                } else if (x - sx2).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeSelectionEnd {
                            current_start: s_start,
                        },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                }
            }
            // Selection is painted above the loop band, so its interior wins
            // the hit test where the two overlap.
            if let Some((s_start, s_end)) = target.selection
                && x > time_to_x(s_start) + 5.0
                && x < time_to_x(s_end) - 5.0
            {
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::MoveSelection {
                        selection_length: s_end - s_start,
                        offset_to_start: time_at_x(x) - s_start,
                    },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }
            if let Some((l_start, l_end)) = target.loop_region
                && x > time_to_x(l_start) + 5.0
                && x < time_to_x(l_end) - 5.0
            {
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::MoveLoop {
                        loop_length: l_end - l_start,
                        offset_to_start: time_at_x(x) - l_start,
                    },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }
            self.active_timeline = Some((
                target.identity.clone(),
                TimelineDragMode::Pan {
                    start_x: x,
                    start_offset: navigation.offset,
                },
            ));
            Some(TimelinePressOutcome::Drag {
                id: target.id,
                scrub_time: None,
            })
        }
    }

    /// Continues the active timeline drag. Scrubbing reports the new playhead
    /// time, panning updates the offset, and marker/region drags report edit
    /// events, all through `TimelineDragUpdate`.
    pub fn update_timeline_drag(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        _y: f64,
    ) -> Option<TimelineDragUpdate> {
        let (identity, mode) = match self.active_timeline.as_ref() {
            Some((identity, mode)) => (identity.clone(), mode.clone()),
            None => return None,
        };
        let index = self
            .timeline_bounds
            .iter()
            .position(|bounds| bounds.identity == identity)?;
        let target = self.timeline_bounds[index].clone();
        match mode {
            TimelineDragMode::Scrub => {
                let time = self.timeline_scrub_to(states, &target, x)?;
                Some(TimelineDragUpdate {
                    id: target.id,
                    scrub_time: Some(time),
                    navigation: None,
                    marker_move: None,
                    loop_change: None,
                    selection_change: None,
                })
            }
            TimelineDragMode::Pan {
                start_x,
                start_offset,
            } => {
                let navigation = self.timeline_navigation(
                    states,
                    &target.identity,
                    target.duration,
                    target.width - target.header_indent,
                    target.zoom,
                    target.offset,
                );
                let visible =
                    f64::from(target.width - target.header_indent) / f64::from(navigation.zoom);
                let max_offset = (target.duration - visible).max(0.0);
                let next = (start_offset - (x - start_x) / f64::from(navigation.zoom))
                    .clamp(0.0, max_offset);
                let changed = (next - navigation.offset).abs() > 1e-9;
                if changed {
                    if let Ok(motion) = states
                        .state_for(&target.identity, crate::view::TimelineNavigation::default())
                        .map_err(|error| error.to_string())
                    {
                        motion.set(crate::view::TimelineNavigation {
                            zoom: navigation.zoom,
                            offset: next,
                        });
                    }
                    self.invalidate_paint_cache();
                }
                Some(TimelineDragUpdate {
                    id: target.id,
                    scrub_time: None,
                    navigation: if changed {
                        Some((navigation.zoom, next))
                    } else {
                        None
                    },
                    marker_move: None,
                    loop_change: None,
                    selection_change: None,
                })
            }
            TimelineDragMode::MoveMarker { marker_index } => {
                let time = self.timeline_time_at(states, &target, x);
                let changed = target
                    .markers
                    .get(marker_index)
                    .is_some_and(|marker| (marker.time - time).abs() > 1e-9);
                if changed {
                    if let Some(bounds) = self
                        .timeline_bounds
                        .iter_mut()
                        .find(|bounds| bounds.identity == target.identity)
                        && let Some(marker) = bounds.markers.get_mut(marker_index)
                    {
                        marker.time = time;
                    }
                    self.invalidate_paint_cache();
                }
                Some(TimelineDragUpdate {
                    id: target.id,
                    scrub_time: None,
                    navigation: None,
                    marker_move: if changed {
                        Some((marker_index, time))
                    } else {
                        None
                    },
                    loop_change: None,
                    selection_change: None,
                })
            }
            TimelineDragMode::ResizeLoopStart { current_end } => {
                let time = self.timeline_time_at(states, &target, x);
                Some(self.timeline_region_drag(&target, true, (time.min(current_end), current_end)))
            }
            TimelineDragMode::ResizeLoopEnd { current_start } => {
                let time = self.timeline_time_at(states, &target, x);
                Some(self.timeline_region_drag(
                    &target,
                    true,
                    (current_start, time.max(current_start)),
                ))
            }
            TimelineDragMode::MoveLoop {
                loop_length,
                offset_to_start,
            } => {
                let time = self.timeline_time_at(states, &target, x);
                let start =
                    (time - offset_to_start).clamp(0.0, (target.duration - loop_length).max(0.0));
                Some(self.timeline_region_drag(&target, true, (start, start + loop_length)))
            }
            TimelineDragMode::ResizeSelectionStart { current_end } => {
                let time = self.timeline_time_at(states, &target, x);
                Some(self.timeline_region_drag(
                    &target,
                    false,
                    (time.min(current_end), current_end),
                ))
            }
            TimelineDragMode::ResizeSelectionEnd { current_start } => {
                let time = self.timeline_time_at(states, &target, x);
                Some(self.timeline_region_drag(
                    &target,
                    false,
                    (current_start, time.max(current_start)),
                ))
            }
            TimelineDragMode::MoveSelection {
                selection_length,
                offset_to_start,
            } => {
                let time = self.timeline_time_at(states, &target, x);
                let start = (time - offset_to_start)
                    .clamp(0.0, (target.duration - selection_length).max(0.0));
                Some(self.timeline_region_drag(&target, false, (start, start + selection_length)))
            }
        }
    }

    /// Maps a pointer x to the timeline's time domain (seconds, or beats in
    /// the beats-domain axis), clamped to `0..=duration`, without moving the
    /// playhead.
    fn timeline_time_at(
        &mut self,
        states: &mut ViewStateStore,
        target: &TimelineBounds,
        x: f64,
    ) -> f64 {
        let navigation = self.timeline_navigation(
            states,
            &target.identity,
            target.duration,
            target.width - target.header_indent,
            target.zoom,
            target.offset,
        );
        let local = (x - f64::from(target.x + target.header_indent)).max(0.0);
        (navigation.offset + local / f64::from(navigation.zoom)).min(target.duration)
    }

    /// Applies a loop/selection region drag edit to the live bounds for
    /// immediate paint feedback and reports the change once per moved value.
    fn timeline_region_drag(
        &mut self,
        target: &TimelineBounds,
        is_loop: bool,
        next: (f64, f64),
    ) -> TimelineDragUpdate {
        let current = if is_loop {
            target.loop_region
        } else {
            target.selection
        };
        let changed = match current {
            Some((start, end)) => (next.0 - start).abs() > 1e-9 || (next.1 - end).abs() > 1e-9,
            None => true,
        };
        if changed {
            if let Some(bounds) = self
                .timeline_bounds
                .iter_mut()
                .find(|bounds| bounds.identity == target.identity)
            {
                if is_loop {
                    bounds.loop_region = Some(next);
                } else {
                    bounds.selection = Some(next);
                }
            }
            self.invalidate_paint_cache();
        }
        TimelineDragUpdate {
            id: target.id,
            scrub_time: None,
            navigation: None,
            marker_move: None,
            loop_change: if is_loop && changed { Some(next) } else { None },
            selection_change: if !is_loop && changed {
                Some(next)
            } else {
                None
            },
        }
    }

    /// Ends the active timeline drag. A scrub delivers its final playhead
    /// time; pans and marker/region edits deliver `None`.
    pub fn end_timeline_drag(
        &mut self,
        _states: &mut ViewStateStore,
    ) -> Option<(ViewId, Option<f64>)> {
        let (identity, mode) = self.active_timeline.take()?;
        match mode {
            TimelineDragMode::Scrub => {}
            _ => return Some((self.timeline_id(identity)?, None)),
        }
        let index = self
            .timeline_bounds
            .iter()
            .position(|bounds| bounds.identity == identity)?;
        let target = self.timeline_bounds[index].clone();
        Some((target.id, Some(target.playhead)))
    }

    fn timeline_id(&self, identity: crate::view::NodePath) -> Option<ViewId> {
        self.timeline_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)
            .map(|bounds| bounds.id)
    }

    pub fn cancel_timeline_drag(&mut self) {
        self.active_timeline = None;
    }

    /// The focused timeline's identity path, for tests and focus checks.
    pub fn focused_timeline_identity(&self) -> Option<&crate::view::NodePath> {
        self.focused_timeline.as_ref()
    }

    /// Jumps the focused timeline's playhead to `0` (Home) or `duration` (End).
    pub fn seek_focused_timeline(
        &mut self,
        states: &mut ViewStateStore,
        to_start: bool,
    ) -> Option<(ViewId, f64)> {
        let identity = self.focused_timeline.as_ref()?.clone();
        let index = self
            .timeline_bounds
            .iter()
            .position(|bounds| bounds.identity == identity)?;
        let (id, duration, width, playhead, bounds_zoom, bounds_offset, header_indent) = {
            let bounds = self.timeline_bounds.get(index)?;
            if bounds.disabled {
                return None;
            }
            (
                bounds.id,
                bounds.duration,
                bounds.width,
                bounds.playhead,
                bounds.zoom,
                bounds.offset,
                bounds.header_indent,
            )
        };
        let target = if to_start { 0.0 } else { duration };
        if target == playhead {
            return None;
        }
        // Keep the playhead inside the visible window after the jump.
        let timeline_w = (width - header_indent).max(0.0);
        let navigation = self.timeline_navigation(
            states,
            &identity,
            duration,
            timeline_w,
            bounds_zoom,
            bounds_offset,
        );
        let visible = f64::from(timeline_w) / f64::from(navigation.zoom);
        let desired = if to_start { 0.0 } else { duration - visible };
        let clamped_offset = desired.clamp(0.0, (duration - visible).max(0.0));
        if let Ok(motion) = states
            .state_for(&identity, crate::view::TimelineNavigation::default())
            .map_err(|error| error.to_string())
        {
            motion.set(crate::view::TimelineNavigation {
                zoom: navigation.zoom,
                offset: clamped_offset,
            });
        }
        if let Some(bounds) = self.timeline_bounds.get_mut(index) {
            bounds.playhead = target;
        }
        self.invalidate_paint_cache();
        Some((id, target))
    }

    fn timeline_scrub_to(
        &mut self,
        states: &mut ViewStateStore,
        target: &TimelineBounds,
        x: f64,
    ) -> Option<f64> {
        let navigation = self.timeline_navigation(
            states,
            &target.identity,
            target.duration,
            target.width - target.header_indent,
            target.zoom,
            target.offset,
        );
        let local = (x - f64::from(target.x + target.header_indent)).max(0.0);
        let time = (navigation.offset + local / f64::from(navigation.zoom)).min(target.duration);
        if let Some(bounds) = self
            .timeline_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == target.identity)
        {
            bounds.playhead = time;
        }
        self.invalidate_paint_cache();
        Some(time)
    }

    /// Handles a wheel event over a timeline: plain scrolling pans by the
    /// delta, and a zoom modifier (Ctrl/⌘ wheel) zooms around the time under
    /// the cursor. Returns whether the timeline consumed the wheel and optional
    /// `(ViewId, zoom, offset)` navigation outcome.
    pub fn scroll_timeline_at(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        zoom_modifier: bool,
    ) -> (bool, Option<(ViewId, f32, f64)>) {
        let Some(target) = self
            .timeline_bounds
            .iter()
            .rev()
            .find(|bounds| {
                contains_timeline(bounds, x, y)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
        else {
            return (false, None);
        };
        let timeline_w = (target.width - target.header_indent).max(0.0);
        let navigation = self.timeline_navigation(
            states,
            &target.identity,
            target.duration,
            timeline_w,
            target.zoom,
            target.offset,
        );
        let visible = f64::from(timeline_w) / f64::from(navigation.zoom);
        let max_offset = (target.duration - visible).max(0.0);
        let next = if zoom_modifier {
            let anchor_local = (x - f64::from(target.x + target.header_indent)).max(0.0);
            let anchor_time = navigation.offset + anchor_local / f64::from(navigation.zoom);
            let zoom = (navigation.zoom * ((1.0 - delta_y / 400.0) as f32)).clamp(0.1, 20_000.0);
            let offset = (anchor_time - anchor_local / f64::from(zoom)).clamp(0.0, max_offset);
            crate::view::TimelineNavigation { zoom, offset }
        } else {
            let delta = if delta_x != 0.0 { delta_x } else { delta_y };
            let offset =
                (navigation.offset - delta / f64::from(navigation.zoom)).clamp(0.0, max_offset);
            crate::view::TimelineNavigation {
                zoom: navigation.zoom,
                offset,
            }
        };
        if next == navigation {
            return (false, None);
        }
        if let Ok(motion) = states
            .state_for(&target.identity, crate::view::TimelineNavigation::default())
            .map_err(|error| error.to_string())
        {
            motion.set(next);
        }
        self.invalidate_paint_cache();
        (true, Some((target.id, next.zoom, next.offset)))
    }

    /// Number of canvas slots whose cached scene was replayed in the last
    /// paint instead of re-recording the host callback.
    pub fn canvas_scene_reuse_count(&self) -> usize {
        self.canvas_scenes_reused
    }

    /// The canvas slots recorded by the last paint, as `(id, bounds)` pairs.
    pub(crate) fn canvas_slots(&self) -> &[(String, crate::app::CanvasBounds)] {
        &self.canvas_bounds
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_canvas(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        canvas_painter: impl FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) -> Result<(), String> {
        let mut dispatch = crate::app::ClosureCanvasDispatch::new(canvas_painter);
        let context = StateContext::default();
        self.draw_with_assets_and_canvas(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            false,
            &AssetStore::default(),
            &context,
            &mut dispatch,
        )
    }

    /// Layout and paint widgets while invoking the canvas dispatch at each
    /// visible Canvas slot, in tree order and under Ame's effective clip.
    /// Slots whose dispatch reports a clean scene replay the cached scene
    /// instead of calling back into the host.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_assets_and_canvas(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        mut reuse_layout: bool,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<(), String> {
        // Renderer entry points are public and can receive trees without going
        // through the app runtime. Validate changed snapshots before recursive
        // layout/paint walks; the bounded iterative comparison also protects
        // this check from malformed depth and node counts.
        let (tree_unchanged, _) = tree.compare_with_limits(self.last_painted_tree.as_ref())?;
        if !tree_unchanged {
            tree.validate()?;
        }
        if !self.layout_tree_valid {
            self.layout_tree = LayoutTree::new();
            self.layout_nodes.clear();
            self.retained_layout_nodes.clear();
            self.virtual_content_nodes.clear();
            self.virtual_leading_nodes.clear();
            self.virtual_trailing_nodes.clear();
            self.layout_shell = None;
            self.layout_root = None;
            self.layout_tree_valid = true;
            reuse_layout = false;
            self.invalidate_paint_cache();
        }
        let virtual_range_changed = self.prepare_virtual_ranges(&tree.root, states)?;
        let animation_active = self.has_active_animations();
        // Recomputed while painting the visible tree so removed/offscreen GIFs
        // stop requesting frames instead of keeping the window awake forever.
        self.active_animated_images = false;
        let reuse_layout = reuse_layout && !virtual_range_changed && !animation_active;
        if virtual_range_changed {
            self.invalidate_paint_cache();
        }
        if !tree_unchanged {
            self.active_asset_keys = Arc::new(tree.asset_keys());
        }
        let active_assets = Arc::clone(&self.active_asset_keys);
        self.asset_images
            .retain(|key, _| active_assets.contains(&key.asset));
        self.asset_image_order
            .retain(|key| active_assets.contains(&key.asset));
        self.asset_decode_failures
            .retain(|key| active_assets.contains(&key.asset));
        self.requested_assets
            .retain(|key| active_assets.contains(key));
        self.pending_asset_requests
            .retain(|key| active_assets.contains(key));
        self.asset_image_bytes = self
            .asset_images
            .keys()
            .map(|key| key.width as usize * key.height as usize * 4)
            .sum();
        while let Ok((key, result)) = self.asset_decode_receiver.try_recv() {
            self.asset_decode_in_flight.remove(&key);
            let asset_key = key.asset.clone();
            match result {
                Ok(image) if active_assets.contains(&key.asset) => {
                    self.cache_asset_image(key, image)
                }
                Ok(_) => {}
                Err(_) if active_assets.contains(&key.asset) => {
                    self.asset_decode_failures.insert(key);
                }
                Err(_) => {}
            }
            self.invalidate_asset(&asset_key);
        }
        self.theme = *theme;
        self.scale_factor = usable_scale_factor(scale_factor);
        let scale_bits = self.scale_factor.to_bits();
        let viewport_changed = self.last_painted_viewport != Some(viewport);
        let asset_only_frame = self.asset_only_invalidation
            && tree_unchanged
            && !viewport_changed
            && !virtual_range_changed
            && self.last_painted_scale_bits == Some(scale_bits)
            && self.last_painted_theme == Some(*theme);
        let has_custom_canvas = tree_contains_canvas(&tree.root);
        // Keep caches only for canvases that existed in the previous paint;
        // dropped slots must not leak their recorded scenes.
        let previous_canvas_ids: HashSet<String> = self.canvas_by_id.keys().cloned().collect();
        self.canvas_scene_cache
            .retain(|canvas_id, _| previous_canvas_ids.contains(canvas_id));
        self.canvas_scenes_reused = 0;
        self.canvas_bounds.clear();
        self.canvas_by_id.clear();
        self.canvas_hit_index.invalidate();
        if !has_custom_canvas
            && !self.inspector_enabled
            && !self.accessibility_enabled
            && self.scene_cache_valid
            && !animation_active
            && tree_unchanged
            && self.last_painted_viewport == Some(viewport)
            && self.last_painted_scale_bits == Some(scale_bits)
            && self.last_painted_theme == Some(*theme)
        {
            scene.append(&self.cached_scene, None);
            self.draw_pointer_drag_ghost(scene, viewport);
            return Ok(());
        }
        if !tree_unchanged {
            self.retain_text_caches_for_tree(tree);
        }
        let profile = std::env::var_os("AME_UI_PROFILE").is_some();
        self.prepare_accordions(&tree.root, states);
        let mut prologue_done: Option<Instant> = None;
        let profile_start = Instant::now();
        self.table_virtual_list_paths.clear();
        self.table_cell_paths.clear();
        render::collect_table_focus_paths(
            &tree.root,
            false,
            &mut self.table_virtual_list_paths,
            &mut self.table_cell_paths,
        );
        self.cacheable_scene_paths =
            collect_cacheable_scene_paths(&tree.root, &self.virtual_ranges);
        // Cell leaves register focus geometry during paint. Reusing their
        // cached scene would skip the live cell-level focus metadata.
        self.cacheable_scene_paths
            .retain(|path| !self.table_cell_paths.contains(path));
        self.node_scene_cache
            .retain(|path, _| self.cacheable_scene_paths.contains(path));
        self.node_scene_recency
            .retain(|path, _| self.cacheable_scene_paths.contains(path));
        if profile {
            prologue_done = Some(Instant::now());
        }
        self.preserve_interaction_metadata = asset_only_frame;
        self.requested_assets
            .retain(|key| active_assets.contains(key));
        let mut tail_started: Option<Instant> = None;
        if !asset_only_frame {
            self.painted_modal_paths.clear();
            self.button_bounds.clear();
            self.hover_action_bounds.clear();
            self.card_bounds.clear();
            self.button_hit_index.invalidate();
            self.text_field_hit_index.invalidate();
            self.scroll_hit_index.invalidate();
            self.scroll_identity_index.invalidate();
            self.overlay_hit_index.invalidate();
            self.split_pane_hit_index.invalidate();
            self.split_pane_identity_index.invalidate();
            self.drag_source_hit_index.invalidate();
            self.drag_source_identity_index.invalidate();
            self.drop_target_hit_index.invalidate();
            self.drop_target_identity_index.invalidate();
            self.text_field_identity_index.invalidate();
            self.slider_hit_index.invalidate();
            self.color_picker_hit_index.invalidate();
            self.color_picker_identity_index.invalidate();
            self.date_picker_hit_index.invalidate();
            self.stepper_hit_index.invalidate();
            self.pagination_hit_index.invalidate();
            self.slider_identity_index.invalidate();
            self.select_hit_index.invalidate();
            self.select_identity_index.invalidate();
            self.selection_hit_index.invalidate();
            self.overlay_dismiss_bounds.clear();
            self.slider_bounds.clear();
            self.select_bounds.clear();
            self.context_menu_bounds.clear();
            self.palette_bounds.clear();
            self.font_picker_bounds.clear();
            self.gradient_picker_bounds.clear();
            self.curve_editor_bounds.clear();
            self.selection_bounds.clear();
            self.table_cell_bounds.clear();
            self.split_pane_bounds.clear();
            self.drag_source_bounds.clear();
            self.drop_target_bounds.clear();
            self.text_field_bounds.clear();
            self.focus_order.clear();
            self.scroll_bounds.clear();
        }
        self.active_clips.clear();
        self.active_scroll_paths.clear();
        self.paint_transform = Affine::IDENTITY;
        if self.inspector_enabled || self.accessibility_enabled {
            self.inspector_nodes.clear();
            self.inspector_hit_index.invalidate();
        }
        self.layout_nodes.clear();
        let mut layout = std::mem::take(&mut self.layout_tree);
        self.layout_tree_valid = false;
        let insets = self.viewport_insets;
        let horizontal_chrome = if self.full_bleed { 0.0 } else { 48.0 };
        let top_chrome = if self.full_bleed { 0.0 } else { 28.0 };
        let available_width =
            (viewport.width as f32 - insets.left as f32 - insets.right as f32 - horizontal_chrome)
                .max(1.0);
        let content_width = self
            .max_content_width
            .map_or(available_width, |max_width| available_width.min(max_width));
        let wrap_chrome = if self.full_bleed { 0.0 } else { 48.0 };
        self.text_wrap_width = (content_width - wrap_chrome).max(1.0);
        let content = if reuse_layout {
            self.map_retained_layout_nodes(&tree.root)?;
            if viewport_changed {
                self.refresh_text_measurements(&mut layout, &tree.root)?;
            }
            None
        } else {
            self.layout_walk_generation += 1;
            Some(self.create_layout_node(&mut layout, &tree.root)?)
        };
        let content = content
            .or_else(|| self.layout_nodes.get(&tree.root.id).copied())
            .ok_or("missing retained root layout node")?;
        let profile_nodes = Instant::now();
        // Built-in window chrome reserves 28 logical pixels above app content.
        // Give the layout tree the true client height so root scroll views can
        // shrink to the visible viewport instead of trapping their scroll range
        // behind the window edge.
        let content_height =
            (viewport.height as f32 - insets.top as f32 - insets.bottom as f32 - top_chrome)
                .max(1.0);
        let shell = layout.upsert(
            self.layout_shell,
            FlexStyle {
                flex_direction: taffy::FlexDirection::Column,
                size: LayoutSize {
                    width: length(content_width),
                    height: length(content_height),
                },
                align_items: taffy::AlignItems::STRETCH,
                justify_content: taffy::JustifyContent::FLEX_START,
                ..Default::default()
            },
            &[content],
        )?;
        self.layout_shell = Some(shell);
        let root = layout.upsert(
            self.layout_root,
            FlexStyle {
                flex_direction: taffy::FlexDirection::Column,
                size: LayoutSize {
                    width: length(viewport.width as f32),
                    height: length(viewport.height as f32),
                },
                align_items: taffy::AlignItems::CENTER,
                justify_content: taffy::JustifyContent::FLEX_START,
                padding: taffy::geometry::Rect {
                    top: taffy::style::LengthPercentage::length(insets.top as f32),
                    right: taffy::style::LengthPercentage::length(insets.right as f32),
                    bottom: taffy::style::LengthPercentage::length(insets.bottom as f32),
                    left: taffy::style::LengthPercentage::length(insets.left as f32),
                },
                ..Default::default()
            },
            &[shell],
        )?;
        self.layout_root = Some(root);
        if !reuse_layout || viewport_changed {
            layout.compute(root, viewport.width as f32, viewport.height as f32)?;
            // Responsive branches are selected from their parent-constrained
            // width, which is only known after the first layout pass.
            for _ in 0..3 {
                if !self.finalize_responsive_branches(&tree.root, &mut layout)? {
                    break;
                }
                layout.compute(root, viewport.width as f32, viewport.height as f32)?;
            }
        }
        if (!reuse_layout || viewport_changed)
            && self.remeasure_constrained_text(&mut layout, &tree.root)?
        {
            layout.compute(root, viewport.width as f32, viewport.height as f32)?;
        }
        let profile_layout = Instant::now();
        let shell_box = layout.layout(shell)?;
        let mut widget_scene = Scene::new();
        let top_offset = if self.full_bleed { 0.0 } else { 28.0 };
        self.paint_node(
            &mut widget_scene,
            &layout,
            &tree.root,
            states,
            theme,
            assets,
            state_context,
            shell_box.location.x,
            shell_box.location.y + top_offset,
            canvas,
        )?;
        self.draw_open_select_menu(
            &mut widget_scene,
            theme,
            viewport.height as f32 - top_offset,
        );
        self.draw_open_context_menu(
            &mut widget_scene,
            theme,
            viewport.width as f32,
            viewport.height as f32 - top_offset,
        );
        // A palette removed from the current tree releases keyboard focus so
        // typing never edits a query whose panel is gone.
        if let Some(identity) = &self.active_palette
            && !self
                .palette_bounds
                .iter()
                .any(|bounds| &bounds.identity == identity)
        {
            self.active_palette = None;
            self.palette_preedit.clear();
        }
        let profile_paint = Instant::now();
        if !reuse_layout {
            let generation = self.layout_walk_generation;
            let removed_paths: Vec<_> = self
                .retained_layout_nodes
                .iter()
                .filter(|(_, (_, stamp))| *stamp != generation)
                .map(|(path, _)| path.clone())
                .collect();
            for path in removed_paths {
                if let Some((node, _)) = self.retained_layout_nodes.remove(&path) {
                    layout.remove(node)?;
                }
            }
            let removed_virtual_lists: Vec<_> = self
                .virtual_content_nodes
                .keys()
                .filter(|path| !self.virtual_ranges.contains_key(*path))
                .cloned()
                .collect();
            for path in removed_virtual_lists {
                if let Some(node) = self.virtual_content_nodes.remove(&path) {
                    layout.remove(node)?;
                }
                if let Some(node) = self.virtual_leading_nodes.remove(&path) {
                    layout.remove(node)?;
                }
                if let Some(node) = self.virtual_trailing_nodes.remove(&path) {
                    layout.remove(node)?;
                }
            }
        }
        self.layout_tree = layout;
        self.layout_tree_valid = true;
        let painted_cards = self
            .card_bounds
            .iter()
            .map(|bounds| bounds.identity.clone())
            .collect::<HashSet<_>>();
        self.card_hover_tweens
            .retain(|identity, _| painted_cards.contains(identity));
        if self
            .hovered_card
            .as_ref()
            .is_some_and(|identity| !painted_cards.contains(identity))
        {
            self.hovered_card = None;
        }
        // Hover-action targets that disappeared from the painted tree keep
        // their exit deadline so a delayed exit action still fires once.
        let painted_hover_actions = self
            .hover_action_bounds
            .iter()
            .map(|bounds| bounds.identity.clone())
            .collect::<HashSet<_>>();
        self.active_hover_actions
            .retain(|identity, _| painted_hover_actions.contains(identity));
        if profile {
            tail_started = Some(Instant::now());
        }
        scene.append(&widget_scene, None);
        self.draw_pointer_drag_ghost(scene, viewport);
        self.cached_scene = widget_scene;
        self.scene_cache_valid = true;
        self.last_painted_tree = Some(tree.clone());
        self.last_painted_viewport = Some(viewport);
        self.last_painted_scale_bits = Some(scale_bits);
        self.last_painted_theme = Some(*theme);
        self.preserve_interaction_metadata = false;
        self.asset_only_invalidation = false;
        self.last_frame_stages = FrameStages {
            nodes_ms: profile_nodes.duration_since(profile_start).as_secs_f64() * 1000.0,
            layout_ms: profile_layout.duration_since(profile_nodes).as_secs_f64() * 1000.0,
            paint_ms: profile_paint.duration_since(profile_layout).as_secs_f64() * 1000.0,
        };
        if profile {
            if let Some(done) = prologue_done {
                eprintln!(
                    "stage prologue(pre-walks): {:.2}ms",
                    done.duration_since(profile_start).as_secs_f64() * 1000.0
                );
            }
            if let Some(started) = tail_started {
                eprintln!(
                    "stage tail(hit-index/scene-commit): {:.2}ms",
                    profile_paint.duration_since(started).as_secs_f64() * 1000.0
                );
            }
            eprintln!(
                "ame-ui frame {:?} nodes={:.2}ms layout={:.2}ms paint={:.2}ms",
                viewport,
                self.last_frame_stages.nodes_ms,
                self.last_frame_stages.layout_ms,
                self.last_frame_stages.paint_ms,
            );
        }
        // A modal disappearing removes its interaction tree before focus
        // metadata is validated. Restore the nearest still-mounted checkpoint
        // first, so a nested modal returns to its parent instead of losing the
        // original background focus target.
        if self
            .modal_focus_returns
            .iter()
            .any(|(identity, _)| !self.painted_modal_paths.contains(identity))
        {
            let mut restore_target = None;
            self.modal_focus_returns.retain(|(identity, target)| {
                if self.painted_modal_paths.contains(identity) {
                    return true;
                }
                if let Some(target) = target
                    && self
                        .focus_order
                        .iter()
                        .any(|visible| visible.identity == target.identity)
                {
                    // If several layers disappear at once, the last usable
                    // checkpoint is the deepest one whose owner still exists.
                    restore_target = Some(target.clone());
                }
                false
            });
            if let Some(target) = restore_target {
                self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
                self.focused_button = (!target.is_text_field
                    && !target.is_slider
                    && !target.is_timeline
                    && !target.is_split_pane
                    && !target.is_drag_source)
                    .then(|| target.identity.clone());
                self.focused_slider = target.is_slider.then(|| target.identity.clone());
                self.focused_timeline = target.is_timeline.then(|| target.identity.clone());
                self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
                self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
                self.caret_visible = true;
                self.invalidate_paint_cache();
                self.followup_redraw_requested = true;
            }
        }
        if self.focused_text_field.as_ref().is_some_and(|path| {
            !self
                .text_field_bounds
                .iter()
                .any(|field| &field.identity == path)
        }) {
            self.focused_text_field = None;
        }
        if viewport_changed
            && let Some(identity) = self.focused_text_field.clone()
            && self.ensure_focus_visible(&identity)
        {
            // The just-recorded scene used the old scroll offset. Ask the
            // window loop for one frame with the newly visible editor.
            self.followup_redraw_requested = true;
        }
        if self.focused_button.as_ref().is_some_and(|path| {
            !self
                .button_bounds
                .iter()
                .any(|button| &button.identity == path && !button.disabled)
                && !self
                    .select_bounds
                    .iter()
                    .any(|select| &select.identity == path && !select.disabled)
                // SelectionItem focus geometry is tracked separately from
                // ordinary buttons and dropdown Select controls.
                && !self
                    .selection_bounds
                    .iter()
                    .any(|selection| &selection.identity == path)
        }) {
            self.focused_button = None;
        }
        if self.focused_slider.as_ref().is_some_and(|path| {
            !self
                .slider_bounds
                .iter()
                .any(|slider| &slider.identity == path && !slider.disabled)
        }) {
            self.focused_slider = None;
        }
        if self.focused_timeline.as_ref().is_some_and(|path| {
            !self
                .timeline_bounds
                .iter()
                .any(|timeline| &timeline.identity == path && !timeline.disabled)
        }) {
            self.focused_timeline = None;
        }
        if self.focused_split_pane.as_ref().is_some_and(|path| {
            !self
                .split_pane_bounds
                .iter()
                .any(|split| &split.identity == path)
        }) {
            self.focused_split_pane = None;
        }
        if self.focused_drag_source.as_ref().is_some_and(|path| {
            !self
                .drag_source_bounds
                .iter()
                .any(|source| &source.identity == path && drag_source_visible(source))
        }) {
            self.focused_drag_source = None;
        }
        Ok(())
    }

    fn prepare_virtual_ranges(
        &mut self,
        root: &ViewNode,
        states: &mut ViewStateStore,
    ) -> Result<bool, String> {
        fn collect(
            node: &ViewNode,
            states: &mut ViewStateStore,
            ranges: &mut HashMap<crate::view::NodePath, std::ops::Range<usize>>,
            requested: &mut HashMap<String, std::ops::Range<usize>>,
            heights: &HashMap<(crate::view::NodePath, usize), f32>,
        ) -> Result<(), String> {
            if let ViewKind::VirtualList {
                height,
                row_height,
                overscan,
                total_count,
                start_index,
                source_id,
                grid,
                variable_height,
                ..
            } = &node.kind
            {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                // Grid virtualization wraps items into resolved columns, so the
                // scroll extent is rows-of-grid × estimated item height.
                let columns = grid.as_ref().map_or(1, |spec| {
                    crate::layout::AdaptiveGridMetrics::resolve(
                        1200.0,
                        spec.min_item_width,
                        spec.max_item_width,
                        spec.max_columns,
                        spec.spacing,
                        1,
                    )
                    .map_or(1, |metrics| metrics.columns)
                });
                let content_height =
                    (*total_count as f32 / columns.max(1) as f32).ceil() * *row_height as f32;
                let max_offset = (content_height - *height as f32).max(0.0);
                let offset = finite_scroll_offset(motion.get().offset, max_offset);
                let row_height = *row_height as f32;
                if *variable_height && grid.is_none() {
                    // Variable-height rows: measured heights refine the extent,
                    // unmeasured rows use the declared estimate.
                    let height_at = |index: usize| -> f32 {
                        heights
                            .get(&(node.identity.clone(), index))
                            .copied()
                            .unwrap_or(row_height)
                    };
                    let mut content_height = 0.0_f32;
                    for index in 0..*total_count {
                        content_height += height_at(index);
                    }
                    let max_offset = (content_height - *height as f32).max(0.0);
                    let offset = finite_scroll_offset(motion.get().offset, max_offset);
                    let viewport_bottom = offset + *height as f32;
                    let mut global_start = None;
                    let mut global_end = *total_count;
                    let mut prefix = 0.0_f32;
                    for index in 0..*total_count {
                        let row_height_at = height_at(index);
                        if global_start.is_none() && prefix + row_height_at > offset {
                            global_start = Some(index);
                        }
                        if global_start.is_some() && prefix >= viewport_bottom {
                            global_end = index;
                            break;
                        }
                        prefix += row_height_at;
                    }
                    let global_start = global_start.unwrap_or_else(|| global_end.saturating_sub(1));
                    let global_start = global_start.min(*total_count);
                    let global_end = global_end.max(global_start + 1).min(*total_count);
                    let global_start = global_start.saturating_sub(*overscan as usize);
                    let global_end = global_end
                        .saturating_add(*overscan as usize)
                        .min(*total_count);
                    if let Some(source_id) = source_id {
                        requested.insert(source_id.clone(), global_start..global_end);
                    }
                    let local_start = global_start
                        .saturating_sub(*start_index)
                        .min(node.children.len());
                    let local_end = global_end
                        .saturating_sub(*start_index)
                        .min(node.children.len());
                    ranges.insert(node.identity.clone(), local_start.min(local_end)..local_end);
                    let visible = ranges
                        .get(&node.identity)
                        .cloned()
                        .unwrap_or(0..node.children.len().min(1));
                    for child in &node.children[visible] {
                        collect(child, states, ranges, requested, heights)?;
                    }
                    return Ok(());
                }
                if grid.is_some() {
                    // One scroll row holds `columns` items: convert grid rows
                    // to item indices before slicing the window.
                    let first_row = (offset / row_height).floor() as usize;
                    let end_row = ((offset + *height as f32) / row_height).ceil() as usize;
                    let first_item = first_row.saturating_mul(columns.max(1));
                    let end_item = end_row.saturating_mul(columns.max(1)).max(first_item + 1);
                    let global_start = first_item
                        .saturating_sub(*overscan as usize)
                        .min(*total_count);
                    let global_end = end_item
                        .saturating_add(*overscan as usize)
                        .min(*total_count)
                        .max(global_start);
                    if let Some(source_id) = source_id {
                        requested.insert(source_id.clone(), global_start..global_end);
                    }
                    let local_start = global_start
                        .saturating_sub(*start_index)
                        .min(node.children.len());
                    let local_end = global_end
                        .saturating_sub(*start_index)
                        .min(node.children.len());
                    ranges.insert(node.identity.clone(), local_start.min(local_end)..local_end);
                    let visible = ranges
                        .get(&node.identity)
                        .cloned()
                        .unwrap_or(0..node.children.len().min(1));
                    for child in &node.children[visible] {
                        collect(child, states, ranges, requested, heights)?;
                    }
                    return Ok(());
                }
                let first = (offset / row_height).floor() as usize;
                let end = ((offset + *height as f32) / row_height).ceil() as usize;
                let global_start = first.saturating_sub(*overscan as usize).min(*total_count);
                let global_end = end.saturating_add(*overscan as usize).min(*total_count);
                if let Some(source_id) = source_id {
                    requested.insert(source_id.clone(), global_start..global_end);
                }
                let local_start = global_start
                    .saturating_sub(*start_index)
                    .min(node.children.len());
                let local_end = global_end
                    .saturating_sub(*start_index)
                    .min(node.children.len());
                ranges.insert(node.identity.clone(), local_start.min(local_end)..local_end);
                let visible = ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..node.children.len().min(1));
                for child in &node.children[visible] {
                    collect(child, states, ranges, requested, heights)?;
                }
                return Ok(());
            }
            for child in &node.children {
                collect(child, states, ranges, requested, heights)?;
            }
            Ok(())
        }

        let mut ranges = HashMap::new();
        let mut requested = HashMap::new();
        collect(
            root,
            states,
            &mut ranges,
            &mut requested,
            &self.virtual_row_heights,
        )?;
        let changed = ranges != self.last_virtual_ranges;
        self.virtual_ranges = ranges.clone();
        self.last_virtual_ranges = ranges;
        self.requested_virtual_ranges = requested;
        Ok(changed)
    }

    /// Recomputes the ranges needed for the current scroll offsets. The app
    /// runtime consumes these before producing the next tree snapshot.
    pub fn requested_virtual_list_ranges(
        &mut self,
        states: &mut ViewStateStore,
    ) -> Result<HashMap<String, std::ops::Range<usize>>, String> {
        if let Some(tree) = self.last_painted_tree.clone() {
            self.prepare_virtual_ranges(&tree.root, states)?;
        }
        Ok(self.requested_virtual_ranges.clone())
    }

    pub fn take_asset_requests(&mut self) -> Vec<AssetKey> {
        std::mem::take(&mut self.pending_asset_requests)
    }

    /// Reports whether a referenced asset is waiting for its host, decoding,
    /// ready for painting, or failed to decode.
    pub fn asset_render_status(&self, asset: &AssetKey) -> AssetRenderStatus {
        if self.asset_images.keys().any(|key| &key.asset == asset) {
            AssetRenderStatus::Ready
        } else if self
            .asset_decode_failures
            .iter()
            .any(|key| &key.asset == asset)
        {
            AssetRenderStatus::Failed
        } else if self
            .asset_decode_in_flight
            .iter()
            .any(|key| &key.asset == asset)
        {
            AssetRenderStatus::Loading
        } else {
            AssetRenderStatus::Requested
        }
    }

    fn cache_asset_image(&mut self, key: AssetRenderKey, image: ImageData) {
        const MAX_ASSET_CACHE_BYTES: usize = 64 * 1024 * 1024;
        const MAX_ASSET_CACHE_ENTRIES: usize = 24;
        let bytes = (key.width as usize)
            .saturating_mul(key.height as usize)
            .saturating_mul(4);
        if bytes > MAX_ASSET_CACHE_BYTES {
            return;
        }
        if self.asset_images.contains_key(&key) {
            self.asset_image_order.retain(|existing| existing != &key);
            self.asset_image_order.push_back(key);
            return;
        }
        while self.asset_images.len() >= MAX_ASSET_CACHE_ENTRIES
            || self.asset_image_bytes.saturating_add(bytes) > MAX_ASSET_CACHE_BYTES
        {
            let Some(oldest) = self.asset_image_order.pop_front() else {
                break;
            };
            if self.asset_images.remove(&oldest).is_some() {
                self.asset_image_bytes = self
                    .asset_image_bytes
                    .saturating_sub(oldest.width as usize * oldest.height as usize * 4);
            }
        }
        self.asset_image_bytes = self.asset_image_bytes.saturating_add(bytes);
        self.asset_image_order.push_back(key.clone());
        self.asset_images.insert(key, image);
    }

    pub fn set_focus_at(&mut self, x: f64, y: f64) -> bool {
        self.keyboard_drag = None;
        let next = self
            .text_field_hit_index
            .candidates(
                self.text_field_bounds.len(),
                |index| {
                    let field = &self.text_field_bounds[index];
                    [field.x, field.y, field.width, field.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.text_field_bounds.get(index))
            .find(|field| contains_field(field, x, y))
            .map(|field| field.identity.clone());
        let button_index = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.button_bounds
                    .get(*index)
                    .is_some_and(|button| !button.disabled && contains(button, x, y))
            });
        let button = button_index.and_then(|index| self.button_bounds.get(index));
        let next_button = button.map(|button| button.identity.clone());
        let select_index = self
            .select_hit_index
            .candidates(
                self.select_bounds.len(),
                |index| {
                    let select = &self.select_bounds[index];
                    [select.x, select.y, select.width, select.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.select_bounds.get(*index).is_some_and(|select| {
                    !select.disabled
                        && x >= f64::from(select.x)
                        && y >= f64::from(select.y)
                        && x < f64::from(select.x + select.width)
                        && y < f64::from(select.y + select.height)
                        && select.clips.iter().all(|clip| contains_clip(clip, x, y))
                })
            });
        let select = select_index.and_then(|index| self.select_bounds.get(index));
        let next_button = next_button.or_else(|| select.map(|select| select.identity.clone()));
        let next_slider = self
            .slider_hit_index
            .candidates(
                self.slider_bounds.len(),
                |index| {
                    let slider = &self.slider_bounds[index];
                    [slider.x, slider.y, slider.width, slider.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.slider_bounds.get(index))
            .find(|slider| !slider.disabled && contains_slider(slider, x, y))
            .map(|slider| slider.identity.clone());
        let next_timeline = self
            .timeline_bounds
            .iter()
            .rev()
            .find(|bounds| {
                !bounds.disabled
                    && contains_timeline(bounds, x, y)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .map(|bounds| bounds.identity.clone());
        let next_split_pane = self
            .split_pane_hit_index
            .candidates(
                self.split_pane_bounds.len(),
                |index| {
                    let split = &self.split_pane_bounds[index];
                    [split.x, split.y, split.width, split.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.split_pane_bounds.get(index))
            .find(|split| split_divider_contains(split, x, y))
            .map(|split| split.identity.clone());
        let next_drag_source = self
            .drag_source_hit_index
            .candidates(
                self.drag_source_bounds.len(),
                |index| {
                    let source = &self.drag_source_bounds[index];
                    [source.x, source.y, source.width, source.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.drag_source_bounds.get(index))
            .find(|source| contains_drag_source(source, x, y))
            .map(|source| source.identity.clone());
        let changed = self.focused_text_field != next
            || self.focused_button != next_button
            || self.focused_slider != next_slider
            || self.focused_timeline != next_timeline
            || self.focused_split_pane != next_split_pane
            || self.focused_drag_source != next_drag_source;
        self.focused_text_field = next;
        if changed && self.focused_text_field.is_some() {
            self.caret_visible = true;
        }
        self.focused_button = next_button;
        self.focused_slider = next_slider;
        self.focused_timeline = next_timeline;
        self.focused_split_pane = next_split_pane;
        self.focused_drag_source = next_drag_source;
        if let Some(field) = self
            .focused_text_field
            .as_ref()
            .and_then(|path| {
                self.text_field_bounds
                    .iter()
                    .find(|field| &field.identity == path)
            })
            .cloned()
        {
            let nearest = self.cursor_index_at(&field, x, y);
            field.editor.update(|editor| {
                editor.cursor = nearest;
                editor.anchor = nearest;
                editor.preferred_x = None;
                editor.preedit.clear();
                editor.last_insert = None;
                editor.last_insert_cursor = None;
            });
        }
        changed
    }

    /// Moves focus through the visible buttons and text fields in tree order.
    pub fn move_focus(&mut self, reverse: bool) -> bool {
        if self.focus_order.is_empty() {
            return false;
        }
        let current = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref());
        let index = current.and_then(|identity| {
            self.focus_order
                .iter()
                .position(|item| &item.identity == identity)
        });
        let next = match (index, reverse) {
            (Some(0), true) => self.focus_order.len() - 1,
            (Some(index), true) => index - 1,
            (Some(index), false) => (index + 1) % self.focus_order.len(),
            (None, true) => self.focus_order.len() - 1,
            (None, false) => 0,
        };
        let target = self.focus_order[next].clone();
        self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
        self.focused_button = (!target.is_text_field
            && !target.is_slider
            && !target.is_timeline
            && !target.is_split_pane
            && !target.is_drag_source)
            .then(|| target.identity.clone());
        self.focused_slider = target.is_slider.then(|| target.identity.clone());
        self.focused_timeline = target.is_timeline.then(|| target.identity.clone());
        self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
        self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
        if target.is_text_field
            && let Some(field) = self
                .text_field_bounds
                .iter()
                .find(|field| field.identity == target.identity)
        {
            let end = field.value.len();
            field.editor.update(|editor| {
                editor.cursor = end;
                editor.anchor = end;
                editor.preedit.clear();
                editor.last_insert = None;
                editor.last_insert_cursor = None;
            });
        }
        self.ensure_focus_visible(&target.identity);
        true
    }

    fn focus_bounds_for(&self, identity: &crate::view::NodePath) -> Option<[f32; 4]> {
        self.button_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            .or_else(|| {
                self.text_field_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.select_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.selection_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.table_cell_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.slider_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.split_pane_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
            .or_else(|| {
                self.drag_source_bounds
                    .iter()
                    .find(|bounds| &bounds.identity == identity)
                    .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            })
    }

    /// Moves focus spatially; virtualized Table cells participate as individual targets.
    pub fn move_focus_direction(&mut self, dx: i32, dy: i32) -> bool {
        let current = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .cloned();
        let Some(current) = current else {
            return false;
        };
        let Some([x, y, width, height]) = self.focus_bounds_for(&current) else {
            return false;
        };
        let origin = (x + width * 0.5, y + height * 0.5);
        let mut best: Option<(f32, FocusTarget)> = None;
        for target in &self.focus_order {
            if target.identity == current {
                continue;
            }
            let Some([tx, ty, tw, th]) = self.focus_bounds_for(&target.identity) else {
                continue;
            };
            let offset_x = tx + tw * 0.5 - origin.0;
            let offset_y = ty + th * 0.5 - origin.1;
            let primary = offset_x * dx as f32 + offset_y * dy as f32;
            if !primary.is_finite() || primary <= 0.5 {
                continue;
            }
            let cross = (offset_x * dy as f32 - offset_y * dx as f32).abs();
            let score = primary + cross * 2.0;
            if best
                .as_ref()
                .is_none_or(|(best_score, _)| score < *best_score)
            {
                best = Some((score, target.clone()));
            }
        }
        let Some((_, target)) = best else {
            return false;
        };
        self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
        self.focused_button = (!target.is_text_field
            && !target.is_slider
            && !target.is_timeline
            && !target.is_split_pane
            && !target.is_drag_source)
            .then(|| target.identity.clone());
        self.focused_slider = target.is_slider.then(|| target.identity.clone());
        self.focused_timeline = target.is_timeline.then(|| target.identity.clone());
        self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
        self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
        self.ensure_focus_visible(&target.identity);
        self.invalidate_paint_cache();
        true
    }

    /// Moves keyboard focus between visible items in the same selection group.
    /// This gives Tree rows and selectable Table rows predictable Up/Down
    /// behavior while leaving text editing and dropdown navigation untouched.
    pub fn move_focused_selection(
        &mut self,
        direction: i32,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        if direction == 0 {
            return None;
        }
        let current_identity = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())?
            .clone();
        let current_group = self
            .selection_bounds
            .iter()
            .find(|bounds| bounds.identity == current_identity)
            .map(|bounds| bounds.group.clone())
            .or_else(|| {
                self.button_bounds
                    .iter()
                    .find(|bounds| bounds.identity == current_identity)
                    .and_then(|bounds| bounds.selection_group.clone())
            })?;
        let targets = self
            .focus_order
            .iter()
            .filter_map(|target| {
                if let Some(bounds) = self
                    .selection_bounds
                    .iter()
                    .find(|bounds| bounds.identity == target.identity)
                {
                    return Some((
                        bounds.id,
                        bounds.identity.clone(),
                        bounds.group.clone(),
                        bounds.key.clone(),
                    ));
                }
                let bounds = self
                    .button_bounds
                    .iter()
                    .find(|bounds| bounds.identity == target.identity)?;
                Some((
                    bounds.id,
                    bounds.identity.clone(),
                    bounds.selection_group.clone()?,
                    bounds.selection_key.clone()?,
                ))
            })
            .filter(|(_, _, group, _)| group == &current_group)
            .collect::<Vec<_>>();
        let index = targets
            .iter()
            .position(|(_, identity, _, _)| identity == &current_identity)?;
        let next_index = if direction < 0 {
            index.checked_sub(1)?
        } else {
            index.checked_add(1).filter(|next| *next < targets.len())?
        };
        let (id, identity, group, key) = targets.get(next_index)?.clone();
        self.focused_text_field = None;
        self.focused_button = Some(identity.clone());
        self.focused_slider = None;
        self.focused_timeline = None;
        self.focused_split_pane = None;
        self.focused_drag_source = None;
        self.ensure_focus_visible(&identity);
        self.invalidate_paint_cache();
        self.selection_action_for_data(id, group, key, modifiers, platform)
    }

    /// Scrolls the next virtualized selection row into the mounted range when
    /// the current keyboard move reaches the edge of the rows currently built.
    /// Once the redraw materializes that row, the pending move is replayed
    /// through normal focus and host-selection paths.
    pub(crate) fn scroll_focused_virtual_neighbor(
        &mut self,
        direction: i32,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> bool {
        if direction == 0 {
            return false;
        }
        let Some(identity) = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
            .or(self.focused_timeline.as_ref())
            .or(self.focused_split_pane.as_ref())
            .or(self.focused_drag_source.as_ref())
            .cloned()
        else {
            return false;
        };
        let Some(tree) = self.last_painted_tree.as_ref() else {
            return false;
        };

        fn find_virtual_list(
            node: &ViewNode,
            target: &crate::view::NodePath,
        ) -> Option<(String, crate::view::NodePath, usize, usize, u32, u32)> {
            if let ViewKind::VirtualList {
                height,
                row_height,
                start_index,
                total_count,
                source_id: Some(source_id),
                ..
            } = &node.kind
            {
                for (local_index, child) in node.children.iter().enumerate() {
                    if contains_identity(child, target) {
                        return Some((
                            source_id.clone(),
                            node.identity.clone(),
                            start_index + local_index,
                            *total_count,
                            *row_height,
                            *height,
                        ));
                    }
                }
            }
            node.children
                .iter()
                .find_map(|child| find_virtual_list(child, target))
        }

        fn contains_identity(node: &ViewNode, target: &crate::view::NodePath) -> bool {
            &node.identity == target
                || node
                    .children
                    .iter()
                    .any(|child| contains_identity(child, target))
        }

        let Some((_source_id, list_identity, current_index, total_count, row_height, _height)) =
            find_virtual_list(&tree.root, &identity)
        else {
            return false;
        };
        let Some(target_index) = (if direction < 0 {
            current_index.checked_sub(1)
        } else {
            current_index
                .checked_add(1)
                .filter(|index| *index < total_count)
        }) else {
            return false;
        };
        let Some(bounds) = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| bounds.identity == list_identity && !bounds.horizontal)
        else {
            return false;
        };
        let target_start = target_index as f32 * row_height as f32;
        let visible_end = bounds.motion.get().offset + bounds.height;
        let next_offset = if target_start < bounds.motion.get().offset {
            target_start
        } else if target_start + row_height as f32 > visible_end {
            target_start + row_height as f32 - bounds.height
        } else {
            return false;
        }
        .clamp(0.0, bounds.max_offset.max(0.0));
        let motion = bounds.motion.get();
        if motion.offset == next_offset {
            return false;
        }
        bounds.motion.set(ScrollMotion {
            offset: next_offset,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            ..motion
        });
        self.pending_virtual_navigation = Some((direction.signum(), modifiers, platform));
        true
    }

    pub(crate) fn take_pending_virtual_navigation(
        &mut self,
    ) -> Option<(i32, KeyModifiers, crate::platform::DesktopPlatform)> {
        self.pending_virtual_navigation.take()
    }

    pub(crate) fn focus_accessibility_node(&mut self, id: ViewId) -> bool {
        let Some(target) = self
            .focus_order
            .iter()
            .find(|target| target.id == id)
            .cloned()
        else {
            return false;
        };
        self.focused_text_field = target.is_text_field.then(|| target.identity.clone());
        self.focused_button = (!target.is_text_field
            && !target.is_slider
            && !target.is_timeline
            && !target.is_split_pane
            && !target.is_drag_source)
            .then(|| target.identity.clone());
        self.focused_slider = target.is_slider.then(|| target.identity.clone());
        self.focused_timeline = target.is_timeline.then(|| target.identity.clone());
        self.focused_split_pane = target.is_split_pane.then(|| target.identity.clone());
        self.focused_drag_source = target.is_drag_source.then(|| target.identity.clone());
        if target.is_text_field
            && let Some(field) = self
                .text_field_bounds
                .iter()
                .find(|field| field.identity == target.identity)
        {
            let end = field.value.len();
            field.editor.update(|editor| {
                editor.cursor = end;
                editor.anchor = end;
                editor.preedit.clear();
                editor.last_insert = None;
                editor.last_insert_cursor = None;
            });
        }
        self.ensure_focus_visible(&target.identity);
        true
    }

    /// Earliest pending delayed hover exit, if any.
    pub fn hover_exit_deadline(&self) -> Option<Instant> {
        self.active_hover_actions
            .values()
            .filter_map(|active| active.exit_deadline)
            .min()
    }

    /// Takes queued hover enter/exit actions as `(target, action_id)` pairs.
    pub fn take_hover_actions(&mut self) -> Vec<(ViewId, String)> {
        std::mem::take(&mut self.pending_hover_actions)
    }

    /// Fires exit actions whose delay elapsed. Returns whether any state
    /// changed so the host can redraw and dispatch the queued actions.
    pub fn activate_hover_exits_if_due(&mut self, now: Instant) -> bool {
        let mut due = self
            .active_hover_actions
            .iter()
            .filter_map(|(identity, active)| {
                active
                    .exit_deadline
                    .is_some_and(|deadline| deadline <= now)
                    .then_some((identity.clone(), active.id.0))
            })
            .collect::<Vec<_>>();
        due.sort_by_key(|(_, id)| std::cmp::Reverse(*id));
        let mut changed = false;
        let mut exited_groups = std::collections::HashSet::new();
        for (identity, _) in due {
            let Some(active) = self.active_hover_actions.get(&identity).cloned() else {
                continue;
            };
            if active.hover_group_id.as_ref().is_some_and(|group| {
                self.active_hover_actions.values().any(|member| {
                    member.hover_group_id.as_ref() == Some(group) && member.exit_deadline.is_none()
                })
            }) {
                continue;
            }
            let first_group_exit = active
                .hover_group_id
                .as_ref()
                .is_none_or(|group| exited_groups.insert(group.clone()));
            if let Some(group) = &active.hover_group_id {
                self.active_hover_actions
                    .retain(|_, member| member.hover_group_id.as_ref() != Some(group));
            } else {
                self.active_hover_actions.remove(&identity);
            }
            if first_group_exit && let Some(action_id) = active.exit_action_id {
                self.pending_hover_actions.push((active.id, action_id));
            }
            changed = true;
        }
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }

    /// Ends every hover-driven state as if the pointer left the window,
    /// firing delayed exits immediately.
    pub fn clear_hover_immediately(&mut self) {
        let now = self.animation_now();
        for active in self.active_hover_actions.values_mut() {
            active.exit_deadline = Some(now);
        }
        self.hovered_card = None;
        self.hovered_rating_values.clear();
        self.visible_tooltip = None;
        self.pointer_position = None;
    }

    /// Updates persistent hover state using a structural node identity.
    pub fn update_hover(&mut self, x: f64, y: f64) -> bool {
        let mut changed = false;
        if self.pointer_position != Some((x, y)) {
            self.pointer_position = Some((x, y));
            changed = true;
        }
        // Hover-action targets: enter fires immediately, exit honors its
        // optional delay and stays open while any group member is hovered.
        let hovered_actions = self
            .hover_action_bounds
            .iter()
            .filter(|bounds| contains_hover_action(bounds, x, y))
            .map(|bounds| {
                (
                    bounds.identity.clone(),
                    (
                        bounds.id,
                        bounds.exit_action_id.clone(),
                        bounds.exit_delay_ms,
                        bounds.hover_group_id.clone(),
                    ),
                )
            })
            .collect::<HashMap<_, _>>();
        let hovered_groups = hovered_actions
            .values()
            .filter_map(|(_, _, _, group)| group.clone())
            .collect::<std::collections::HashSet<_>>();
        let exited = self
            .active_hover_actions
            .keys()
            .filter(|identity| !hovered_actions.contains_key(*identity))
            .cloned()
            .collect::<Vec<_>>();
        let mut exited = exited;
        exited.sort_by_key(|identity| {
            std::cmp::Reverse(
                self.active_hover_actions
                    .get(identity)
                    .map_or(0, |active| active.id.0),
            )
        });
        let now = self.animation_now();
        let mut exited_groups = std::collections::HashSet::new();
        for identity in exited {
            let Some(active) = self.active_hover_actions.get_mut(&identity) else {
                continue;
            };
            let group_is_hovered = active
                .hover_group_id
                .as_ref()
                .is_some_and(|group| hovered_groups.contains(group));
            if group_is_hovered {
                active.exit_deadline = None;
            } else if active.exit_delay.is_zero() {
                if let Some(active) = self.active_hover_actions.remove(&identity) {
                    let first_group_exit = active
                        .hover_group_id
                        .as_ref()
                        .is_none_or(|group| exited_groups.insert(group.clone()));
                    if first_group_exit && let Some(action_id) = active.exit_action_id {
                        self.pending_hover_actions.push((active.id, action_id));
                    }
                }
            } else if active.exit_deadline.is_none() {
                active.exit_deadline = Some(now + active.exit_delay);
            }
            changed = true;
        }
        for identity in hovered_actions.keys() {
            // Re-entering the same hover target before its delayed exit is due
            // cancels that queued exit instead of firing a stale action.
            if let Some(active) = self.active_hover_actions.get_mut(identity)
                && active.exit_deadline.take().is_some()
            {
                changed = true;
            }
        }
        for bounds in &self.hover_action_bounds {
            if contains_hover_action(bounds, x, y)
                && !self.active_hover_actions.contains_key(&bounds.identity)
            {
                let group_already_active = bounds.hover_group_id.as_ref().is_some_and(|group| {
                    self.active_hover_actions.values().any(|active| {
                        active.hover_group_id.as_ref() == Some(group)
                            && active.exit_deadline.is_none()
                    })
                });
                if !group_already_active && let Some(action_id) = &bounds.enter_action_id {
                    self.pending_hover_actions
                        .push((bounds.id, action_id.clone()));
                }
                self.active_hover_actions.insert(
                    bounds.identity.clone(),
                    ActiveHoverAction {
                        id: bounds.id,
                        exit_action_id: bounds.exit_action_id.clone(),
                        exit_delay: std::time::Duration::from_millis(u64::from(
                            bounds.exit_delay_ms,
                        )),
                        hover_group_id: bounds.hover_group_id.clone(),
                        exit_deadline: None,
                    },
                );
                changed = true;
            }
        }
        let next_card = self
            .card_bounds
            .iter()
            .rev()
            .find(|bounds| contains_card(bounds, x, y))
            .map(|bounds| bounds.identity.clone());
        if next_card != self.hovered_card {
            if let Some(previous) = self.hovered_card.clone() {
                self.retarget_card_hover(&previous, 0.0);
            }
            if let Some(current) = next_card.as_ref() {
                self.retarget_card_hover(current, 1.0);
            }
            self.hovered_card = next_card;
            changed = true;
        }
        let hovered_indices = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .filter(|index| {
                self.button_bounds
                    .get(*index)
                    .is_some_and(|bounds| !bounds.disabled && contains(bounds, x, y))
            })
            .collect::<Vec<_>>();
        let mut next_rating_values = HashMap::new();
        for index in &hovered_indices {
            let Some(bounds) = self.button_bounds.get(*index) else {
                continue;
            };
            let Some((rating, _)) = bounds.tooltip.as_deref().and_then(parse_rating_tooltip) else {
                continue;
            };
            // The tooltip carries the one-based star number, keeping transient
            // hover preview separate from the app-owned committed value.
            let mut group = bounds.identity.clone();
            group.segments.pop();
            next_rating_values.insert(group, rating);
        }
        if next_rating_values != self.hovered_rating_values {
            self.hovered_rating_values = next_rating_values;
            changed = true;
        }
        let tooltip_target = hovered_indices.iter().find_map(|index| {
            self.button_bounds
                .get(*index)
                .filter(|bounds| bounds.tooltip.is_some())
                .map(|bounds| bounds.identity.clone())
        });
        if tooltip_target.as_ref() != self.tooltip_hover_since.as_ref().map(|(path, _)| path) {
            let now = self.animation_now();
            self.tooltip_hover_since = tooltip_target.map(|path| (path, now));
            self.visible_tooltip = None;
            changed = true;
        }
        let next_hovered = hovered_indices
            .iter()
            .filter_map(|index| self.button_bounds.get(*index))
            .map(|bounds| bounds.identity.clone())
            .collect::<HashSet<_>>();
        let previous_hovered =
            std::mem::replace(&mut self.hovered_button_identities, next_hovered.clone());
        for identity in previous_hovered.difference(&next_hovered) {
            if let Some(index) = self.button_hit_index.by_identity.get(identity)
                && let Some(bounds) = self.button_bounds.get(*index)
                && bounds.hovered.get()
            {
                bounds.hovered.set(false);
                changed = true;
            }
        }
        for identity in next_hovered.difference(&previous_hovered) {
            if let Some(index) = self.button_hit_index.by_identity.get(identity)
                && let Some(bounds) = self.button_bounds.get(*index)
                && !bounds.hovered.get()
            {
                bounds.hovered.set(true);
                changed = true;
            }
        }
        if let Some(path) = self.pressed_button.as_ref()
            && let Some(index) = self.button_hit_index.by_identity.get(path)
            && let Some(bounds) = self.button_bounds.get(*index)
        {
            let pressed = !bounds.disabled && contains(bounds, x, y);
            if bounds.pressed.get() != pressed {
                bounds.pressed.set(pressed);
                changed = true;
            }
        }
        if let Some(open) = &mut self.open_context_menu
            && x >= f64::from(open.x)
            && x < f64::from(open.x + open.width)
            && y >= f64::from(open.y + 6.0)
            && y < f64::from(open.y + open.height - 6.0)
        {
            let index = open.start_index + ((y as f32 - open.y - 6.0) / 32.0).floor() as usize;
            let available = self
                .context_menu_bounds
                .iter()
                .find(|bounds| bounds.identity == open.identity)
                .and_then(|bounds| bounds.items.get(index))
                .is_some_and(|item| !item.disabled);
            if available && open.selected != index {
                open.selected = index;
                changed = true;
            }
        }
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }

    pub fn begin_rating_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self.button_bounds.iter().find(|bounds| {
            !bounds.disabled
                && contains(bounds, x, y)
                && bounds
                    .tooltip
                    .as_deref()
                    .and_then(parse_rating_tooltip)
                    .is_some()
        }) else {
            return false;
        };
        let Some((rating, _)) = bounds.tooltip.as_deref().and_then(parse_rating_tooltip) else {
            return false;
        };
        self.rating_drag_group = Some(rating_group_for_path(&bounds.identity));
        self.rating_drag_value = Some(rating);
        true
    }

    pub fn update_rating_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String, String)> {
        let group = self.rating_drag_group.as_ref()?;
        let bounds = self.button_bounds.iter().find(|bounds| {
            !bounds.disabled
                && contains(bounds, x, y)
                && rating_group_for_path(&bounds.identity) == *group
                && bounds
                    .tooltip
                    .as_deref()
                    .and_then(parse_rating_tooltip)
                    .is_some()
        })?;
        let (rating, _) = bounds.tooltip.as_deref().and_then(parse_rating_tooltip)?;
        if self.rating_drag_value == Some(rating) {
            return None;
        }
        let id = bounds.id;
        let action_id = bounds.action_id.clone()?;
        let value = bounds.action_value.clone()?;
        self.rating_drag_value = Some(rating);
        Some((id, action_id, value))
    }

    pub fn end_rating_drag(&mut self) {
        self.rating_drag_group = None;
        self.rating_drag_value = None;
    }

    pub(crate) fn tooltip_deadline(&self) -> Option<Instant> {
        if self.visible_tooltip.is_some() {
            None
        } else {
            self.tooltip_hover_since
                .as_ref()
                .map(|(_, since)| *since + std::time::Duration::from_millis(500))
        }
    }

    pub(crate) fn activate_tooltip_if_due(&mut self, now: Instant) -> bool {
        let Some((path, since)) = self.tooltip_hover_since.as_ref() else {
            return false;
        };
        if now.duration_since(*since) < std::time::Duration::from_millis(500) {
            return false;
        }
        self.visible_tooltip = Some(path.clone());
        true
    }

    /// Begins a pointer press and returns its button target, if any.
    pub fn begin_button_press(&mut self, x: f64, y: f64) -> Option<ViewId> {
        self.cancel_button_press();
        let index = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.button_bounds
                    .get(*index)
                    .is_some_and(|bounds| !bounds.disabled && contains(bounds, x, y))
            })?;
        let bounds = self.button_bounds.get(index)?;
        bounds.pressed.set(true);
        self.pressed_button = Some(bounds.identity.clone());
        Some(bounds.id)
    }

    pub fn begin_overlay_dismiss(&mut self, x: f64, y: f64) {
        self.pending_overlay_dismiss = self
            .overlay_hit_index
            .candidates(
                self.overlay_dismiss_bounds.len(),
                |index| {
                    let bounds = &self.overlay_dismiss_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.overlay_dismiss_bounds.get(index))
            .find(|bounds| {
                contains_overlay(bounds, x, y)
                    && !(x >= f64::from(bounds.content_x)
                        && x <= f64::from(bounds.content_x + bounds.content_width)
                        && y >= f64::from(bounds.content_y)
                        && y <= f64::from(bounds.content_y + bounds.content_height))
            })
            .map(|bounds| bounds.identity.clone());
    }

    pub fn end_overlay_dismiss(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let identity = self.pending_overlay_dismiss.take()?;
        self.overlay_dismiss_bounds
            .iter()
            .rev()
            .find(|bounds| {
                bounds.identity == identity
                    && contains_overlay(bounds, x, y)
                    && !(x >= f64::from(bounds.content_x)
                        && x <= f64::from(bounds.content_x + bounds.content_width)
                        && y >= f64::from(bounds.content_y)
                        && y <= f64::from(bounds.content_y + bounds.content_height))
            })
            .map(|bounds| bounds.id)
    }

    pub fn active_overlay_dismiss_target(&self) -> Option<ViewId> {
        self.overlay_dismiss_bounds.last().map(|bounds| bounds.id)
    }

    /// Ends the current pointer press; only returns a button if released inside it.
    pub fn end_button_press(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let path = self.pressed_button.take()?;
        let index = self.button_hit_index.index_of(&self.button_bounds, &path)?;
        let bounds = self.button_bounds.get(index)?;
        let activate = !bounds.disabled && contains(bounds, x, y);
        bounds.pressed.set(false);
        if activate {
            return Some(bounds.id);
        }

        // Rating is composed from regular buttons. If a pointer starts on one
        // star and ends on another in the same rating row, commit the star at
        // the release point instead of treating the gesture as a cancelled click.
        if !is_rating_button(bounds) {
            return None;
        }
        let mut rating_group = bounds.identity.clone();
        rating_group.segments.pop();
        self.button_hit_index
            .candidates(&self.button_bounds, x, y)
            .iter()
            .rev()
            .filter_map(|index| self.button_bounds.get(*index))
            .find(|candidate| {
                !candidate.disabled
                    && candidate.identity != path
                    && is_rating_button(candidate)
                    && candidate.identity.segments.len() == rating_group.segments.len() + 1
                    && candidate
                        .identity
                        .segments
                        .starts_with(&rating_group.segments)
                    && contains(candidate, x, y)
            })
            .map(|candidate| candidate.id)
    }

    pub fn cancel_button_press(&mut self) -> bool {
        let Some(path) = self.pressed_button.take() else {
            return false;
        };
        if let Some(index) = self.button_hit_index.index_of(&self.button_bounds, &path)
            && let Some(bounds) = self.button_bounds.get(index)
        {
            bounds.pressed.set(false);
        }
        true
    }

    /// Shows the focused button's pressed appearance while Enter or Space is held.
    pub fn press_focused_button(&mut self) -> bool {
        let Some(path) = self.focused_button.as_ref() else {
            return false;
        };
        // Focus traversal already records a stable identity; resolve it through
        // the frame's index so keyboard activation does not rescan every button.
        let Some(index) = self.button_hit_index.index_of(&self.button_bounds, path) else {
            return false;
        };
        let Some(bounds) = self
            .button_bounds
            .get(index)
            .filter(|bounds| !bounds.disabled)
        else {
            return false;
        };
        bounds.pressed.set(true);
        self.keyboard_pressed_button = Some(path.clone());
        true
    }

    /// Clears the pressed appearance when the activating key is released.
    pub fn release_focused_button(&mut self) -> bool {
        let Some(path) = self.keyboard_pressed_button.take() else {
            return false;
        };
        if let Some(index) = self.button_hit_index.index_of(&self.button_bounds, &path)
            && let Some(bounds) = self.button_bounds.get(index)
        {
            bounds.pressed.set(false);
        }
        true
    }

    pub fn clear_hover(&mut self) -> bool {
        self.pointer_position = None;
        let mut changed = self.cancel_button_press();
        if let Some(previous) = self.hovered_card.take() {
            self.retarget_card_hover(&previous, 0.0);
            changed = true;
        }
        changed |= !self.hovered_rating_values.is_empty();
        self.hovered_rating_values.clear();
        changed |= self.tooltip_hover_since.take().is_some();
        changed |= self.visible_tooltip.take().is_some();
        self.button_hit_index.ensure(&self.button_bounds);
        for identity in std::mem::take(&mut self.hovered_button_identities) {
            if let Some(index) = self.button_hit_index.by_identity.get(&identity)
                && let Some(bounds) = self.button_bounds.get(*index)
                && bounds.hovered.get()
            {
                bounds.hovered.set(false);
                changed = true;
            }
        }
        changed
    }

    /// Begins dragging the topmost enabled slider under the pointer.
    pub fn begin_slider_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let target_index = self
            .slider_hit_index
            .candidates(
                self.slider_bounds.len(),
                |index| {
                    let bounds = &self.slider_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.slider_bounds
                    .get(*index)
                    .is_some_and(|bounds| !bounds.disabled && contains_slider(bounds, x, y))
            })?;
        let target = self.slider_bounds.get(target_index)?.clone();
        self.active_slider = Some(target.identity.clone());
        self.slider_drag_origin = Some((target.identity, target.value));
        self.update_slider_drag(x, y)
    }

    /// Updates the captured slider even after the pointer leaves its bounds.
    /// Begins a color picker drag at the hovered region (field or hue bar).
    /// Handles a pointer-down on pagination's ◀/▶ buttons and returns the
    /// new page value.
    pub fn click_pagination(&mut self, x: f64, y: f64) -> Option<(ViewId, i64)> {
        let target_index = self
            .pagination_hit_index
            .candidates(
                self.pagination_bounds.len(),
                |index| {
                    let bounds = &self.pagination_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.pagination_bounds
                    .get(*index)
                    .is_some_and(|bounds| contains_pagination(bounds, x, y))
            })?;
        let bounds = self.pagination_bounds.get(target_index)?;
        let button = 32.0f64;
        let direction: i64 = if x - f64::from(bounds.x) < button {
            -1
        } else if f64::from(bounds.x + bounds.width) - x < button {
            1
        } else {
            return None;
        };
        let next = (bounds.page + direction).clamp(1, bounds.total_pages.max(1));
        if next == bounds.page {
            return None;
        }
        Some((bounds.id, next))
    }

    /// Handles a pointer-down on an accordion header: toggles the
    /// node-scoped expanded state. Returns whether the section was hit.
    pub fn click_accordion(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self
            .accordion_bounds
            .iter()
            .rev()
            .find(|bounds| {
                x >= f64::from(bounds.x)
                    && y >= f64::from(bounds.y)
                    && x < f64::from(bounds.x + bounds.width)
                    && y < f64::from(bounds.y + bounds.header_height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
        else {
            return false;
        };
        bounds.hovered.update(|expanded| *expanded = !*expanded);
        self.accordion_expanded
            .insert(bounds.identity, bounds.hovered.get());
        true
    }

    /// Handles a pointer-down on a stepper's −/+ buttons and returns the
    /// adjusted value.
    /// Reads each accordion's node-scoped expanded state before layout so
    /// the layout pass can show or hide bodies.
    pub fn prepare_accordions(
        &mut self,
        node: &crate::view::ViewNode,
        states: &mut ViewStateStore,
    ) {
        fn collect(
            node: &crate::view::ViewNode,
            target: &mut WidgetRenderer,
            states: &mut ViewStateStore,
        ) {
            if let crate::view::ViewKind::Accordion { expanded, .. } = &node.kind
                && let Ok(state) = states.state_for(&node.identity, *expanded)
            {
                target
                    .accordion_expanded
                    .insert(node.identity.clone(), state.get());
            }
            for child in &node.children {
                collect(child, target, states);
            }
        }
        collect(node, self, states);
    }

    pub fn click_stepper(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let target_index = self
            .stepper_hit_index
            .candidates(
                self.stepper_bounds.len(),
                |index| {
                    let bounds = &self.stepper_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.stepper_bounds
                    .get(*index)
                    .is_some_and(|bounds| !bounds.disabled && contains_stepper(bounds, x, y))
            })?;
        let bounds = self.stepper_bounds.get_mut(target_index)?;
        let button_width = 28.0f64;
        let direction = if x - f64::from(bounds.x) < button_width {
            -1.0
        } else if f64::from(bounds.x + bounds.width) - x < button_width {
            1.0
        } else {
            return None;
        };
        let next = (bounds.value + direction * bounds.step).clamp(bounds.min, bounds.max);
        if next == bounds.value {
            return None;
        }
        bounds.value = next;
        Some((bounds.id, next))
    }

    /// Handles a pointer-down on a date picker: nav buttons shift the
    /// displayed month (local repaint only); a day cell reports the picked
    /// date as `(id, "YYYY-MM-DD")`.
    /// Shifts a date picker's displayed month (node-scoped navigation state).
    pub fn shift_displayed_month(&mut self, identity: &crate::view::NodePath, direction: i32) {
        if let Some(bounds) = self
            .date_picker_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .cloned()
        {
            bounds
                .displayed
                .update(|displayed| *displayed = displayed.shifted(direction));
        }
    }

    pub fn click_date_picker(&mut self, x: f64, y: f64) -> DatePickOutcome {
        let target_index = self
            .date_picker_hit_index
            .candidates(
                self.date_picker_bounds.len(),
                |index| {
                    let bounds = &self.date_picker_bounds[index];
                    [
                        bounds.origin_x,
                        bounds.header_y,
                        7.0 * bounds.cell,
                        24.0 + 6.0 * 30.0,
                    ]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.date_picker_bounds.get(*index).is_some_and(|bounds| {
                    x >= f64::from(bounds.origin_x)
                        && y >= f64::from(bounds.header_y)
                        && x < f64::from(bounds.origin_x + 7.0 * bounds.cell)
                        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
                })
            });
        let Some(target_index) = target_index else {
            return DatePickOutcome::Missed;
        };
        let Some(bounds) = self.date_picker_bounds.get(target_index).cloned() else {
            return DatePickOutcome::Missed;
        };
        let in_header = y < f64::from(bounds.header_y + bounds.header_height);
        if in_header {
            let direction = if x < f64::from(bounds.origin_x + 24.0) {
                -1
            } else if x >= f64::from(bounds.origin_x + 7.0 * bounds.cell - 24.0) {
                1
            } else {
                return DatePickOutcome::Repaint;
            };
            return DatePickOutcome::Navigate {
                identity: bounds.identity.clone(),
                direction,
            };
        }
        if y < f64::from(bounds.grid_y + 22.0) {
            return DatePickOutcome::Repaint;
        }
        let column = ((x - f64::from(bounds.origin_x)) / f64::from(bounds.cell)).floor();
        let row = ((y - f64::from(bounds.grid_y + 22.0)) / 30.0).floor();
        if column < 0.0 || column >= 7.0 || row < 0.0 || row >= 6.0 {
            return DatePickOutcome::Repaint;
        }
        let slot = row as u32 * 7 + column as u32;
        if slot < bounds.first_weekday {
            return DatePickOutcome::Repaint;
        }
        let day = slot - bounds.first_weekday + 1;
        if day > bounds.days {
            return DatePickOutcome::Repaint;
        }
        let displayed = bounds.displayed.get();
        DatePickOutcome::Picked {
            id: bounds.id,
            date: crate::view::iso_date(displayed.year, displayed.month, day),
        }
    }

    pub fn begin_color_picker_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let target_index = self
            .color_picker_hit_index
            .candidates(
                self.color_picker_bounds.len(),
                |index| {
                    let bounds = &self.color_picker_bounds[index];
                    [
                        bounds.area_x,
                        bounds.area_y,
                        bounds.area_width,
                        bounds.area_height,
                    ]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.color_picker_bounds.get(*index).is_some_and(|bounds| {
                    x >= f64::from(bounds.area_x)
                        && y >= f64::from(bounds.area_y)
                        && x < f64::from(bounds.area_x + bounds.area_width)
                        && y < f64::from(bounds.hue_y + 20.0)
                        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
                })
            })?;
        let bounds = self.color_picker_bounds.get(target_index)?.clone();
        let region = if y < f64::from(bounds.hue_y) {
            ColorPickerRegion::SaturationValue
        } else {
            ColorPickerRegion::Hue
        };
        self.active_color_picker = Some((bounds.identity.clone(), region));
        self.color_picker_value_at(&bounds, region, x, y)
    }

    /// Updates the captured color picker drag; keeps tracking after the
    /// pointer leaves the bounds, like sliders do.
    pub fn update_color_picker_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let (identity, region) = self.active_color_picker.as_ref()?.clone();
        let index = self.color_picker_identity_index.index_of(
            self.color_picker_bounds.len(),
            |index| self.color_picker_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.color_picker_bounds.get(index)?.clone();
        self.color_picker_value_at(&bounds, region, x, y)
    }

    pub fn active_color_picker(&mut self) -> Option<(ViewId, String)> {
        let (identity, _region) = self.active_color_picker.as_ref()?;
        let index = self.color_picker_identity_index.last_index_of(
            self.color_picker_bounds.len(),
            |index| self.color_picker_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self.color_picker_bounds.get(index)?;
        Some((bounds.id, bounds.color.clone()))
    }

    /// Ends the drag, returning the final `(id, color)` when it changed.
    pub fn end_color_picker_drag(&mut self, x: f64, y: f64) -> (bool, ViewId, String) {
        let (changed, id, color) = match self.update_color_picker_drag(x, y) {
            Some((id, color)) => (true, id, color),
            None => match self.active_color_picker() {
                Some((id, color)) => (false, id, color),
                None => (false, ViewId(u64::MAX), String::new()),
            },
        };
        self.active_color_picker = None;
        (changed, id, color)
    }

    fn color_picker_value_at(
        &self,
        bounds: &ColorPickerBounds,
        region: ColorPickerRegion,
        x: f64,
        y: f64,
    ) -> Option<(ViewId, String)> {
        let mut rgb = crate::view::hex_to_rgb(&bounds.color)?;
        let (hue, saturation, value) = render::rgb_to_hsv(rgb);
        match region {
            ColorPickerRegion::SaturationValue => {
                let saturation =
                    ((x as f32 - bounds.area_x) / bounds.area_width.max(1.0)).clamp(0.0, 1.0);
                let picked_value = 1.0
                    - ((y as f32 - bounds.area_y) / bounds.area_height.max(1.0)).clamp(0.0, 1.0);
                rgb = render::hsv_to_rgb(hue, saturation, picked_value);
            }
            ColorPickerRegion::Hue => {
                let hue =
                    ((x as f32 - bounds.hue_x) / bounds.hue_width.max(1.0)).clamp(0.0, 1.0) * 360.0;
                rgb = render::hsv_to_rgb(hue, saturation, value);
            }
        }
        Some((bounds.id, crate::view::rgb_to_hex(rgb)))
    }

    pub fn update_slider_drag(&mut self, x: f64, _y: f64) -> Option<(ViewId, f32)> {
        let identity = self.active_slider.as_ref()?;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self
            .slider_bounds
            .get_mut(index)
            .filter(|bounds| !bounds.disabled)?;
        let usable_width = (bounds.width - 16.0).max(1.0);
        let fraction = ((x as f32 - bounds.x - 8.0) / usable_width).clamp(0.0, 1.0);
        let value = bounds.min + (bounds.max - bounds.min) * fraction;
        if (value - bounds.value).abs() <= f32::EPSILON * bounds.max.abs().max(1.0) {
            return None;
        }
        bounds.value = value;
        Some((bounds.id, value))
    }

    pub fn adjust_focused_split_pane(
        &mut self,
        direction: f32,
        coarse: bool,
    ) -> Option<(ViewId, f32)> {
        let identity = self.focused_split_pane.as_ref()?;
        let index = self.split_pane_identity_index.index_of(
            self.split_pane_bounds.len(),
            |index| self.split_pane_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self.split_pane_bounds.get_mut(index)?;
        let step = if coarse { 0.1 } else { 0.01 };
        let ratio = (bounds.ratio + step * direction.signum()).clamp(0.05, 0.95);
        if ratio == bounds.ratio {
            return None;
        }
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    /// Ends the active slider drag and returns its `(ViewId, final value)` so
    /// the runtime can deliver one release/commit notification per gesture.
    /// Also fires on cancellation paths; the value is the slider's current one.
    pub fn end_slider_drag(&mut self) -> Option<(ViewId, f32)> {
        let identity = self.active_slider.take()?;
        self.slider_drag_origin = None;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.slider_bounds.get(index)?;
        Some((bounds.id, bounds.value))
    }

    pub fn cancel_slider_drag(&mut self) -> Option<(ViewId, f32)> {
        let (identity, value) = self.slider_drag_origin.take()?;
        self.active_slider = None;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.slider_bounds.get_mut(index)?;
        bounds.value = value;
        Some((bounds.id, value))
    }

    pub fn begin_split_pane_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let target = self
            .split_pane_hit_index
            .candidates(
                self.split_pane_bounds.len(),
                |index| {
                    let bounds = &self.split_pane_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.split_pane_bounds.get(index))
            .find(|bounds| split_divider_contains(bounds, x, y))?
            .clone();
        self.active_split_pane = Some(target.identity.clone());
        self.split_pane_drag_origin = Some((target.identity, target.ratio));
        self.update_split_pane_drag(x, y)
    }

    pub fn update_split_pane_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let identity = self.active_split_pane.as_ref()?;
        let index = self.split_pane_identity_index.index_of(
            self.split_pane_bounds.len(),
            |index| self.split_pane_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self.split_pane_bounds.get_mut(index)?;
        let span = if bounds.axis == crate::view::StackAxis::Horizontal {
            bounds.width
        } else {
            bounds.height
        };
        if !span.is_finite() || span <= 0.0 {
            return None;
        }
        let coordinate = if bounds.axis == crate::view::StackAxis::Horizontal {
            x as f32 - bounds.x
        } else {
            y as f32 - bounds.y
        };
        let ratio = (coordinate / span).clamp(0.05, 0.95);
        if (ratio - bounds.ratio).abs() < 0.0005 {
            return None;
        }
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    pub fn end_split_pane_drag(&mut self) -> bool {
        let active = self.active_split_pane.take().is_some();
        self.split_pane_drag_origin = None;
        active
    }

    pub fn cancel_split_pane_drag(&mut self) -> Option<(ViewId, f32)> {
        let (identity, ratio) = self.split_pane_drag_origin.take()?;
        self.active_split_pane = None;
        let index = self.split_pane_identity_index.index_of(
            self.split_pane_bounds.len(),
            |index| self.split_pane_bounds[index].identity.clone(),
            &identity,
        )?;
        let bounds = self.split_pane_bounds.get_mut(index)?;
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    pub fn begin_pointer_drag(&mut self, x: f64, y: f64) -> bool {
        self.keyboard_drag = None;
        let source_index = self
            .drag_source_hit_index
            .candidates(
                self.drag_source_bounds.len(),
                |index| {
                    let bounds = &self.drag_source_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.drag_source_bounds
                    .get(*index)
                    .is_some_and(|bounds| contains_drag_source(bounds, x, y))
            });
        let source = source_index.and_then(|index| self.drag_source_bounds.get(index));
        self.pending_pointer_drag = source.map(|source| PendingPointerDrag {
            source_id: source.id,
            action_id: source.action_id.clone(),
            payload: source.payload.clone(),
            source_width: source.width,
            source_height: source.height,
            start_x: x,
            start_y: y,
            current_x: x,
            current_y: y,
            active: false,
        });
        self.last_drag_autoscroll_tick = None;
        self.pending_pointer_drag.is_some()
    }

    pub fn update_external_file_drag(&mut self, path: String, x: f64, y: f64) {
        self.external_file_drag = Some(ExternalFileDrag { path, x, y });
        self.invalidate_paint_cache();
    }

    pub fn move_external_file_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(drag) = self.external_file_drag.as_mut() else {
            return false;
        };
        if drag.x == x && drag.y == y {
            return false;
        }
        drag.x = x;
        drag.y = y;
        self.invalidate_paint_cache();
        true
    }

    pub fn clear_external_file_drag(&mut self) -> bool {
        if self.external_file_drag.take().is_none() {
            return false;
        }
        self.invalidate_paint_cache();
        true
    }

    pub fn external_drop_target_at(
        &mut self,
        x: f64,
        y: f64,
        path: &str,
    ) -> Option<(ViewId, String, crate::event::DropPosition)> {
        let target_index = self
            .drop_target_hit_index
            .candidates(
                self.drop_target_bounds.len(),
                |index| {
                    let bounds = &self.drop_target_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.drop_target_bounds.get(*index).is_some_and(|target| {
                    drop_target_accepts_file(&target.accepts, path)
                        && contains_drop_target(target, x, y)
                })
            })?;
        let target = self.drop_target_bounds.get(target_index)?;
        Some((
            target.id,
            target.action_id.clone(),
            drop_position(target, y),
        ))
    }

    /// Returns the source action once the pointer crosses a small drag threshold.
    pub fn update_pointer_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String, String)> {
        let pending = self.pending_pointer_drag.as_mut()?;
        pending.current_x = x;
        pending.current_y = y;
        if pending.active {
            return None;
        }
        let distance = (x - pending.start_x).hypot(y - pending.start_y);
        if !distance.is_finite() || distance < 5.0 {
            return None;
        }
        pending.active = true;
        self.last_drag_autoscroll_tick = Some(Instant::now());
        Some((
            pending.source_id,
            pending.action_id.clone(),
            pending.payload.clone(),
        ))
    }

    /// Ends a drag and returns the hovered target's action and source payload.
    pub fn end_pointer_drag(&mut self, x: f64, y: f64) -> DragRelease {
        let (was_drag, drop_action, released_payload) = self.end_pointer_drag_inner(x, y);
        (was_drag, drop_action, released_payload)
    }

    fn end_pointer_drag_inner(&mut self, x: f64, y: f64) -> DragRelease {
        let Some(pending) = self.pending_pointer_drag.take() else {
            return (false, None, None);
        };
        self.last_drag_autoscroll_tick = None;
        if !pending.active {
            return (false, None, Some(pending.payload));
        }
        let target_index = self
            .drop_target_hit_index
            .candidates(
                self.drop_target_bounds.len(),
                |index| {
                    let bounds = &self.drop_target_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.drop_target_bounds
                    .get(*index)
                    .is_some_and(|bounds| contains_drop_target(bounds, x, y))
            });
        let target = target_index.and_then(|index| {
            self.drop_target_bounds
                .get(index)
                .filter(|target| drop_target_accepts_internal(&target.accepts, &pending.payload))
        });
        let payload = pending.payload;
        (
            true,
            target.map(|target| {
                (
                    target.id,
                    target.action_id.clone(),
                    payload.clone(),
                    drop_position_for_rect(
                        target.preview,
                        [target.x, target.y, target.width, target.height],
                        x,
                        y,
                    ),
                )
            }),
            Some(payload),
        )
    }

    pub fn cancel_pointer_drag(&mut self) -> bool {
        let cancelled = self.pending_pointer_drag.take().is_some();
        self.last_drag_autoscroll_tick = None;
        cancelled
    }

    pub fn pointer_drag_active(&self) -> bool {
        self.pending_pointer_drag
            .as_ref()
            .is_some_and(|pending| pending.active)
    }

    /// Resolve the focused drag source through the lazy frame identity index.
    pub fn focused_drag_source_id(&mut self) -> Option<ViewId> {
        let identity = self.focused_drag_source.as_ref()?;
        let index = self.drag_source_identity_index.index_of(
            self.drag_source_bounds.len(),
            |index| self.drag_source_bounds[index].identity.clone(),
            identity,
        )?;
        self.drag_source_bounds.get(index).map(|source| source.id)
    }

    pub fn keyboard_drag_active(&self) -> bool {
        self.keyboard_drag.is_some()
    }

    /// Picks up the focused source and returns its normal drag-start action.
    pub fn begin_keyboard_drag(&mut self) -> Option<(ViewId, String, String)> {
        if self.keyboard_drag.is_some() {
            return None;
        }
        let identity = self.focused_drag_source.as_ref()?;
        let source_index = self.drag_source_identity_index.index_of(
            self.drag_source_bounds.len(),
            |index| self.drag_source_bounds[index].identity.clone(),
            identity,
        )?;
        let source = self
            .drag_source_bounds
            .get(source_index)
            .filter(|source| drag_source_visible(source))?
            .clone();
        let target = self
            .drop_target_bounds
            .iter()
            .find(|target| {
                drop_target_visible(target)
                    && source
                        .identity
                        .segments
                        .starts_with(&target.identity.segments)
            })
            .or_else(|| {
                self.drop_target_bounds
                    .iter()
                    .find(|target| drop_target_visible(target))
            })?;
        self.keyboard_drag = Some(KeyboardDrag {
            source: source.clone(),
            target_identity: target.identity.clone(),
            scroll_identity: target.scroll_identity.clone(),
            position: crate::event::DropPosition::Inside,
        });
        Some((source.id, source.action_id, source.payload))
    }

    /// Moves the keyboard drop target through visible targets, scrolling a
    /// containing vertical viewport when navigation reaches its visible edge.
    pub fn move_keyboard_drag(&mut self, direction: i32) -> bool {
        if direction == 0 {
            return false;
        }
        let Some((target_identity, scroll_identity)) = self
            .keyboard_drag
            .as_ref()
            .map(|drag| (drag.target_identity.clone(), drag.scroll_identity.clone()))
        else {
            return false;
        };
        let visible_targets = self
            .drop_target_bounds
            .iter()
            .filter(|target| {
                drop_target_visible(target) && target.scroll_identity == scroll_identity
            })
            .collect::<Vec<_>>();
        if visible_targets.is_empty() {
            return false;
        }
        let Some(index) = visible_targets
            .iter()
            .position(|target| target.identity == target_identity)
        else {
            // A virtualized row can disappear from the materialized window
            // after scrolling. Re-anchor the keyboard drag at the new visible
            // edge so the following key press continues through the list.
            let edge = if direction > 0 {
                visible_targets.first()
            } else {
                visible_targets.last()
            };
            let Some(edge) = edge else {
                return false;
            };
            let Some(drag) = self.keyboard_drag.as_mut() else {
                return false;
            };
            drag.target_identity = edge.identity.clone();
            drag.position = if direction < 0 {
                crate::event::DropPosition::Before
            } else {
                crate::event::DropPosition::After
            };
            self.invalidate_paint_cache();
            return true;
        };
        let next = if direction < 0 {
            index.checked_sub(1)
        } else {
            index
                .checked_add(1)
                .filter(|next| *next < visible_targets.len())
        };
        let Some(next) = next else {
            let current = visible_targets[index];
            let center_x = current.x + current.width * 0.5;
            let center_y = current.y + current.height * 0.5;
            let scroll_index = scroll_identity.as_ref().and_then(|identity| {
                self.scroll_identity_index.last_index_of(
                    self.scroll_bounds.len(),
                    |index| self.scroll_bounds[index].identity.clone(),
                    identity,
                )
            });
            if let Some(scroll) = scroll_index
                .and_then(|index| self.scroll_bounds.get(index))
                .filter(|bounds| {
                    !bounds.horizontal
                        && center_x >= bounds.x
                        && center_x <= bounds.x + bounds.width
                        && center_y >= bounds.y
                        && center_y <= bounds.y + bounds.height
                        && bounds.clips.iter().all(|clip| {
                            center_x >= clip.x
                                && center_x <= clip.x + clip.width
                                && center_y >= clip.y
                                && center_y <= clip.y + clip.height
                        })
                })
            {
                let motion = scroll.motion.get();
                let step = (current.height.max(24.0) * 1.25).clamp(24.0, 80.0);
                let offset = finite_scroll_offset(
                    motion.offset + step * direction.signum() as f32,
                    scroll.max_offset,
                );
                if offset != motion.offset {
                    scroll.motion.set(ScrollMotion {
                        offset,
                        velocity: 0.0,
                        ..scroll.motion.get()
                    });
                    self.invalidate_paint_cache();
                    return true;
                }
            }

            // At a real scroll boundary, continue in visual tree order into
            // the adjacent target. This lets keyboard users leave one list
            // and enter another without dropping and picking up again.
            let all_visible_targets = self
                .drop_target_bounds
                .iter()
                .filter(|target| drop_target_visible(target))
                .collect::<Vec<_>>();
            let Some(global_index) = all_visible_targets
                .iter()
                .position(|target| target.identity == target_identity)
            else {
                return false;
            };
            let adjacent = if direction < 0 {
                global_index.checked_sub(1)
            } else {
                global_index
                    .checked_add(1)
                    .filter(|next| *next < all_visible_targets.len())
            };
            let Some(adjacent) = adjacent else {
                return false;
            };
            let target = all_visible_targets[adjacent];
            let Some(drag) = self.keyboard_drag.as_mut() else {
                return false;
            };
            drag.target_identity = target.identity.clone();
            drag.scroll_identity = target.scroll_identity.clone();
            drag.position = if direction < 0 {
                crate::event::DropPosition::Before
            } else {
                crate::event::DropPosition::After
            };
            self.invalidate_paint_cache();
            return true;
        };
        let Some(drag) = self.keyboard_drag.as_mut() else {
            return false;
        };
        drag.target_identity = visible_targets[next].identity.clone();
        drag.position = if direction < 0 {
            crate::event::DropPosition::Before
        } else {
            crate::event::DropPosition::After
        };
        true
    }

    pub fn finish_keyboard_drag(
        &mut self,
    ) -> Option<(ViewId, String, String, crate::event::DropPosition)> {
        let drag = self.keyboard_drag.take()?;
        let target_index = self.drop_target_identity_index.index_of(
            self.drop_target_bounds.len(),
            |index| self.drop_target_bounds[index].identity.clone(),
            &drag.target_identity,
        )?;
        let target = self.drop_target_bounds.get(target_index)?;
        Some((
            target.id,
            target.action_id.clone(),
            drag.source.payload,
            drag.position,
        ))
    }

    pub fn cancel_keyboard_drag(&mut self) -> bool {
        self.keyboard_drag.take().is_some()
    }

    fn keyboard_drop_position(
        &self,
        identity: &crate::view::NodePath,
    ) -> Option<crate::event::DropPosition> {
        let drag = self.keyboard_drag.as_ref()?;
        (drag.target_identity == *identity).then_some(drag.position)
    }

    /// Steps the focused timeline's playhead by one ruler subdivision in the
    /// given direction (a whole major tick when `coarse`) and clamps to
    /// `0..=duration`. Returns the new time.
    pub fn adjust_focused_timeline(
        &mut self,
        states: &mut ViewStateStore,
        direction: f64,
        coarse: bool,
    ) -> Option<(ViewId, f64)> {
        let identity = self.focused_timeline.as_ref()?.clone();
        let index = self
            .timeline_bounds
            .iter()
            .position(|bounds| bounds.identity == identity)?;
        let (id, duration, width, playhead, bounds_zoom, bounds_offset, header_indent, bounds_axis) = {
            let bounds = self.timeline_bounds.get(index)?;
            if bounds.disabled {
                return None;
            }
            (
                bounds.id,
                bounds.duration,
                bounds.width,
                bounds.playhead,
                bounds.zoom,
                bounds.offset,
                bounds.header_indent,
                bounds.axis,
            )
        };
        let timeline_w = (width - header_indent).max(0.0);
        let navigation = self.timeline_navigation(
            states,
            &identity,
            duration,
            timeline_w,
            bounds_zoom,
            bounds_offset,
        );
        // One keyboard step is one rendered ruler subdivision, or a whole major
        // bar/tick with the coarse modifier.
        let (_, min_major_px) = self.timeline_ruler_metrics();
        let (major, minor) = match bounds_axis {
            crate::view::TimelineTimeAxis::Beats {
                bpm,
                numerator,
                denominator,
            } => {
                let sec_per_beat = 60.0 / bpm.max(1.0);
                let sec_per_measure =
                    sec_per_beat * (numerator as f64) * (4.0 / denominator as f64);
                let px_per_measure = sec_per_measure * f64::from(navigation.zoom);
                let measures_step = if px_per_measure >= min_major_px {
                    1.0
                } else {
                    (min_major_px / px_per_measure.max(1.0)).ceil()
                };
                let major_step = sec_per_measure * measures_step;
                let beat_step = if px_per_measure >= min_major_px * 2.0 {
                    sec_per_beat
                } else {
                    major_step
                };
                (major_step, beat_step)
            }
            crate::view::TimelineTimeAxis::BeatsDomain {
                numerator,
                denominator,
            } => timeline_beat_domain_steps(navigation.zoom, min_major_px, numerator, denominator),
            crate::view::TimelineTimeAxis::Seconds => {
                let step = timeline_major_tick_step(navigation.zoom, min_major_px);
                (step, step / 5.0)
            }
        };
        let step = if coarse { major } else { minor };
        let next = (playhead + direction.signum() * step).clamp(0.0, duration);
        if next == playhead {
            return None;
        }
        // Keep the playhead inside the visible window: scroll minimally when
        // a step crosses an edge, leaving the offset alone otherwise.
        let visible = f64::from(timeline_w) / f64::from(navigation.zoom);
        let max_offset = (duration - visible).max(0.0);
        let offset = if next < navigation.offset {
            next
        } else if next > navigation.offset + visible {
            next - visible
        } else {
            navigation.offset
        }
        .clamp(0.0, max_offset);
        if offset != navigation.offset
            && let Ok(motion) = states
                .state_for(&identity, crate::view::TimelineNavigation::default())
                .map_err(|error| error.to_string())
        {
            motion.set(crate::view::TimelineNavigation {
                zoom: navigation.zoom,
                offset,
            });
        }
        if let Some(bounds) = self.timeline_bounds.get_mut(index) {
            bounds.playhead = next;
        }
        self.invalidate_paint_cache();
        Some((id, next))
    }

    pub fn adjust_focused_slider(&mut self, direction: f32, coarse: bool) -> Option<(ViewId, f32)> {
        let identity = self.focused_slider.as_ref()?;
        let index = self.slider_identity_index.index_of(
            self.slider_bounds.len(),
            |index| self.slider_bounds[index].identity.clone(),
            identity,
        )?;
        let bounds = self
            .slider_bounds
            .get_mut(index)
            .filter(|bounds| !bounds.disabled)?;
        let step = (bounds.max - bounds.min) * if coarse { 0.1 } else { 0.01 };
        let value = (bounds.value + step * direction.signum()).clamp(bounds.min, bounds.max);
        if value == bounds.value {
            return None;
        }
        bounds.value = value;
        Some((bounds.id, value))
    }

    /// Returns the topmost button containing a point in logical pixels.
    /// The mutable borrow is needed because the first query after a rendered
    /// layout lazily prepares the spatial index.
    pub fn button_at(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let index = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.button_bounds
                    .get(*index)
                    .is_some_and(|bounds| !bounds.disabled && contains(bounds, x, y))
            })?;
        self.button_bounds.get(index).map(|bounds| bounds.id)
    }

    /// Returns a button's logical-pixel rectangle from the most recent layout.
    pub fn button_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.button_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
    }

    /// Returns the focused built-in button and its logical-pixel rectangle.
    /// Returns focused button geometry using the lazy identity index.
    /// A mutable borrow is needed when this frame has not built the index yet.
    pub fn focused_button_bounds(&mut self) -> Option<(ViewId, [f32; 4])> {
        let identity = self.focused_button.as_ref()?;
        let index = self
            .button_hit_index
            .index_of(&self.button_bounds, identity)?;
        let bounds = self.button_bounds.get(index)?;
        Some((bounds.id, [bounds.x, bounds.y, bounds.width, bounds.height]))
    }

    /// Builds a portable selection intent for a selectable button at a point.
    pub fn selection_action_at(
        &mut self,
        x: f64,
        y: f64,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let selection_index = self
            .selection_hit_index
            .candidates(
                self.selection_bounds.len(),
                |index| {
                    let bounds = &self.selection_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .find(|index| {
                self.selection_bounds
                    .get(*index)
                    .is_some_and(|bounds| contains_selection(bounds, x, y))
            });
        if let Some(bounds) = selection_index.and_then(|index| self.selection_bounds.get(index)) {
            let id = bounds.id;
            let group = bounds.group.clone();
            let key = bounds.key.clone();
            return self.selection_action_for_data(id, group, key, modifiers, platform);
        }
        let id = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .filter_map(|index| self.button_bounds.get(index))
            .find(|bounds| {
                !bounds.disabled
                    && bounds.selection_group.is_some()
                    && bounds.selection_key.is_some()
                    && contains(bounds, x, y)
            })?
            .id;
        self.selection_action_for(id, modifiers, platform)
    }

    pub fn selection_action_for(
        &mut self,
        id: ViewId,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let index = self
            .button_hit_index
            .index_for_id(&self.button_bounds, id)?;
        let bounds = self.button_bounds.get(index)?;
        if bounds.disabled || bounds.selection_group.is_none() {
            return None;
        }
        let group = bounds.selection_group.clone()?;
        let key = bounds.selection_key.clone()?;
        self.selection_action_for_data(id, group, key, modifiers, platform)
    }

    fn selection_action_for_data(
        &mut self,
        id: ViewId,
        group: String,
        key: String,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let (mode, anchor_key) = if modifiers.shift {
            (
                crate::event::SelectionMode::Extend,
                self.selection_anchors
                    .get(&group)
                    .cloned()
                    .or_else(|| Some(key.clone())),
            )
        } else if platform.is_primary_modifier(modifiers) {
            self.selection_anchors.insert(group.clone(), key.clone());
            (crate::event::SelectionMode::Toggle, None)
        } else {
            self.selection_anchors.insert(group.clone(), key.clone());
            (crate::event::SelectionMode::Replace, None)
        };
        Some((
            id,
            crate::event::ActionValue::Selection {
                group,
                key,
                mode,
                anchor_key,
            },
        ))
    }

    /// Returns a slider's logical-pixel rectangle from the latest layout.
    /// A color picker's bounds in logical coordinates: `[x, y, width, height]`.
    pub fn color_picker_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.color_picker_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| {
                [
                    bounds.area_x,
                    bounds.area_y,
                    bounds.area_width,
                    bounds.area_height,
                ]
            })
    }

    pub fn slider_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.slider_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
    }
}

fn contains_timeline(bounds: &TimelineBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
}

/// Ranks commands against a query. Empty queries list recently activated
/// commands first (most recent first, skipping ids no longer present), then
/// the rest in declaration order. Scoring prefers prefix matches, then
/// substrings, then in-order subsequence (fuzzy) matches; matches inside the
/// hint rank last.
pub(crate) fn palette_filter(
    commands: &[crate::view::CommandEntry],
    query: &str,
    recent: &[String],
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        let mut ranked: Vec<usize> = Vec::with_capacity(commands.len());
        for id in recent {
            if let Some(index) = commands.iter().position(|command| command.id == *id)
                && !ranked.contains(&index)
            {
                ranked.push(index);
            }
        }
        let rest: Vec<usize> = (0..commands.len())
            .filter(|index| !ranked.contains(index))
            .collect();
        ranked.extend(rest);
        return ranked;
    }
    let mut scored: Vec<(f64, usize)> = commands
        .iter()
        .enumerate()
        .filter_map(|(index, command)| {
            let label = command.label.to_lowercase();
            let score = if let Some(position) = label.find(&query) {
                if position == 0 {
                    0.0
                } else {
                    1.0 + position as f64 * 0.01
                }
            } else if crate::widgets::is_ordered_subsequence(&query, &label) {
                2.0
            } else {
                let hint = command
                    .hint
                    .as_deref()
                    .map_or(String::new(), |hint| format!(" {}", hint.to_lowercase()));
                if hint.contains(&query) {
                    3.0
                } else {
                    return None;
                }
            };
            Some((score, index))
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

/// Interpolates the gradient's color at position `t` (0..=1) across its
/// sorted stops; outside positions clamp to the end stops.
pub(crate) fn gradient_color_at(stops: &[crate::view::GradientStop], t: f64) -> Color {
    if stops.is_empty() {
        return Color::from_rgba8(128, 128, 128, 255);
    }
    let position = (t * 100.0) as f32;
    let mut left = &stops[0];
    let mut right = &stops[stops.len() - 1];
    for window in stops.windows(2) {
        if position >= window[0].position && position <= window[1].position {
            left = &window[0];
            right = &window[1];
            break;
        }
    }
    let lerp = |a: u8, b: u8| -> u8 {
        if right.position <= left.position {
            b
        } else {
            let span = right.position - left.position;
            let offset = (position - left.position).clamp(0.0, span);
            (a as f32 + (b as f32 - a as f32) * (offset / span)).round() as u8
        }
    };
    let old = crate::view::hex_to_rgb(&left.color).unwrap_or([128, 128, 128]);
    let new = crate::view::hex_to_rgb(&right.color).unwrap_or([128, 128, 128]);
    Color::from_rgba8(
        lerp(old[0], new[0]),
        lerp(old[1], new[1]),
        lerp(old[2], new[2]),
        255,
    )
}

/// The gradient picker's fixed height: preview track plus handle lane.
pub(crate) const GRADIENT_PICKER_HEIGHT: f32 = 56.0;
/// Curve editor default and minimum canvas heights in logical pixels.
pub(crate) const CURVE_EDITOR_DEFAULT_HEIGHT: f32 = 160.0;
pub(crate) const CURVE_EDITOR_MIN_HEIGHT: f32 = 96.0;
/// Interaction geometry for a curve editor slot.
#[derive(Clone)]
struct CurveEditorBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    points: Vec<crate::view::CurvePoint>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}
/// Interaction geometry for a gradient picker slot.
#[derive(Clone)]
struct GradientPickerBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    angle: u16,
    stops: Vec<crate::view::GradientStop>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
}

/// Layout constants for the font picker rows.
pub(crate) const FONT_PICKER_ROW_HEIGHT: f32 = 44.0;
pub(crate) const FONT_PICKER_MAX_ROWS: usize = 10;

/// Lists the available font family names from the runtime font system,
/// deduplicated case-insensitively, alphabetically sorted, and capped so a
/// pathological system font set cannot explode the tree.
pub(crate) fn font_picker_families(font_system: &FontSystem) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut families = Vec::new();
    for face in font_system.db().faces() {
        for (family, _) in &face.families {
            let key = family.to_lowercase();
            if seen.insert(key) {
                families.push(family.clone());
            }
        }
        if families.len() >= 256 {
            break;
        }
    }
    families.sort_by_key(|family| family.to_lowercase());
    families
}

/// Layout constants for the command palette panel.
pub(crate) const PALETTE_QUERY_ROW_HEIGHT: f32 = 44.0;
pub(crate) const PALETTE_ROW_HEIGHT: f32 = 32.0;
pub(crate) const PALETTE_MAX_ROWS: usize = 8;
/// The number of recently activated command ids a palette remembers.
pub(crate) const PALETTE_RECENT_LIMIT: usize = 32;

/// Returns whether every character of `needle` appears in `haystack` in
/// order (a fuzzy subsequence match used by command palette filtering).
pub(crate) fn is_ordered_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = haystack.chars();
    needle
        .chars()
        .all(|expected| chars.by_ref().any(|actual| actual == expected))
}

/// The default command palette height: query row, eight result rows, padding.
pub(crate) fn palette_default_height() -> f32 {
    PALETTE_QUERY_ROW_HEIGHT + PALETTE_ROW_HEIGHT * PALETTE_MAX_ROWS as f32 + 12.0
}

/// The smallest sensible command palette height: query row plus one result row.
pub(crate) fn palette_min_height() -> f32 {
    PALETTE_QUERY_ROW_HEIGHT + PALETTE_ROW_HEIGHT + 12.0
}

pub(crate) fn timeline_major_tick_step(zoom: f32, min_major_px: f64) -> f64 {
    const TICK_STEPS: [f64; 15] = [
        0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 300.0, 900.0, 1800.0,
    ];
    TICK_STEPS
        .iter()
        .copied()
        .find(|step| *step * f64::from(zoom) >= min_major_px)
        .unwrap_or(3600.0)
}

/// Major/minor tick steps in beats for the pure beats-domain axis: majors are
/// whole measures (or N measures when zoomed out), minors subdivide down to
/// half/quarter beats when zoomed in. Tempo-independent by construction; one
/// beat is one quarter note, so a measure spans `numerator * 4 / denominator`
/// beats (e.g. 3 beats in 6/8), matching the seconds-based `Beats` axis.
pub(crate) fn timeline_beat_domain_steps(
    zoom: f32,
    min_major_px: f64,
    numerator: u32,
    denominator: u32,
) -> (f64, f64) {
    let beats_per_measure = f64::from(numerator.max(1)) * (4.0 / f64::from(denominator.max(1)));
    let px_per_measure = beats_per_measure * f64::from(zoom);
    let measures_step = if px_per_measure >= min_major_px {
        1.0
    } else {
        (min_major_px / px_per_measure.max(1.0)).ceil()
    };
    let major = beats_per_measure * measures_step;
    let mut minor = major;
    for step in [1.0, 0.5, 0.25] {
        if step < minor && step * f64::from(zoom) >= min_major_px * 0.5 {
            minor = step;
        }
    }
    (major, minor)
}

fn paint_asset_placeholder(
    scene: &mut Scene,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    theme: &Theme,
) {
    let rect = RoundedRect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + width),
        f64::from(y + height),
        6.0,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        theme.secondary_button,
        None,
        &rect,
    );
}

fn inspector_kind_name(kind: &crate::view::ViewKind) -> &'static str {
    use crate::view::ViewKind;
    match kind {
        ViewKind::Canvas { .. } => "Canvas",
        ViewKind::Timeline { .. } => "Timeline",
        ViewKind::Offset { .. } => "Offset",
        ViewKind::HoverAction { .. } => "HoverAction",
        ViewKind::AdaptiveGrid { .. } => "AdaptiveGrid",
        ViewKind::Material { .. } => "Material",
        ViewKind::PointerLighting { .. } => "PointerLighting",
        ViewKind::DragSource { .. } => "DragSource",
        ViewKind::DropTarget { .. } => "DropTarget",
        ViewKind::ContextMenu { .. } => "ContextMenu",
        ViewKind::VStack => "VStack",
        ViewKind::HStack => "HStack",
        ViewKind::Stack { .. } => "Stack",
        ViewKind::AlignedStack { .. } => "Stack",
        ViewKind::Wrap { .. } => "Wrap",
        ViewKind::ZStack => "ZStack",
        ViewKind::Positioned { .. } => "Positioned",
        ViewKind::SplitPane { .. } => "SplitPane",
        ViewKind::Opacity { .. } => "Opacity",
        ViewKind::Scale { .. } => "Scale",
        ViewKind::Grid { .. } => "Grid",
        ViewKind::Responsive { .. } => "Responsive",
        ViewKind::GridSpan { .. } => "GridSpan",
        ViewKind::VirtualList { .. } => "VirtualList",
        ViewKind::Center => "Center",
        ViewKind::Overlay { .. } => "Overlay",
        ViewKind::Card | ViewKind::CardStyled { .. } => "Card",
        ViewKind::Spacer => "Spacer",
        ViewKind::ScrollView { .. } => "ScrollView",
        ViewKind::HorizontalScrollView { .. } => "HorizontalScrollView",
        ViewKind::SyncScroll { .. } => "SyncScroll",
        ViewKind::Frame { .. } => "Frame",
        ViewKind::RelativeFrame { .. } => "RelativeFrame",
        ViewKind::Grow { .. } => "Grow",
        ViewKind::Aligned { .. } => "Aligned",
        ViewKind::MaxWidth { .. } => "MaxWidth",
        ViewKind::LayoutLimits { .. } => "LayoutLimits",
        ViewKind::Padding { .. } => "Padding",
        ViewKind::ForEach => "ForEach",
        ViewKind::Conditional { .. } => "Conditional",
        ViewKind::Text(_) => "Text",
        ViewKind::SelectableText(_) => "SelectableText",
        ViewKind::Markdown { .. } => "Markdown",
        ViewKind::Title(_) => "Title",
        ViewKind::Caption(_) => "Caption",
        ViewKind::TextSized { .. } | ViewKind::TextWeighted { .. } => "Text",
        ViewKind::ProgressBar { .. } => "ProgressBar",
        ViewKind::Slider { .. } => "Slider",
        ViewKind::Stepper { .. } => "Stepper",
        ViewKind::Accordion { .. } => "Accordion",
        ViewKind::Pagination { .. } => "Pagination",
        ViewKind::Badge { .. } => "Badge",
        ViewKind::DatePicker { .. } => "DatePicker",
        ViewKind::ColorPicker { .. } => "ColorPicker",
        ViewKind::Select { .. } => "Select",
        ViewKind::CommandPalette { .. } => "CommandPalette",
        ViewKind::Diff { .. } => "Diff",
        ViewKind::FontPicker { .. } => "FontPicker",
        ViewKind::GradientPicker { .. } => "GradientPicker",
        ViewKind::CurveEditor { .. } => "CurveEditor",
        ViewKind::Svg { .. } => "Svg",
        ViewKind::Image { .. } => "Image",
        ViewKind::AssetImage { .. } => "AssetImage",
        ViewKind::Button { .. } => "Button",
        ViewKind::SelectionItem { .. } => "SelectionItem",
        ViewKind::Checkbox { .. } => "Checkbox",
        ViewKind::TextField { .. } => "TextField",
        ViewKind::TextArea { .. } => "TextArea",
        ViewKind::TableColumnTrack { .. } => "TableColumnTrack",
    }
}

fn tree_contains_canvas(node: &ViewNode) -> bool {
    matches!(node.kind, ViewKind::Canvas { .. }) || node.children.iter().any(tree_contains_canvas)
}

fn inspector_node_label(node: &crate::view::ViewNode) -> String {
    let markdown_label = match &node.kind {
        crate::view::ViewKind::Markdown { spans } => Some(markdown_plain_text(spans)),
        _ => None,
    };
    let value = node
        .accessibility
        .as_ref()
        .and_then(|properties| properties.name.as_deref())
        .or(match &node.kind {
            crate::view::ViewKind::Text(value)
            | crate::view::ViewKind::SelectableText(value)
            | crate::view::ViewKind::Title(value)
            | crate::view::ViewKind::Caption(value) => Some(value.as_str()),
            crate::view::ViewKind::TextSized { text, .. }
            | crate::view::ViewKind::TextWeighted { text, .. } => Some(text.as_str()),
            crate::view::ViewKind::Button { label, .. }
            | crate::view::ViewKind::Checkbox { label, .. } => Some(label.as_str()),
            crate::view::ViewKind::TextField { placeholder, .. }
            | crate::view::ViewKind::TextArea { placeholder, .. } => Some(placeholder.as_str()),
            crate::view::ViewKind::Select { selected, .. } => Some(selected.as_str()),
            crate::view::ViewKind::SelectionItem { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .or(markdown_label.as_deref())
        .unwrap_or_else(|| inspector_kind_name(&node.kind));
    let mut label = value.chars().take(48).collect::<String>();
    if value.chars().count() > 48 {
        label.push('…');
    }
    label
}

fn accesskit_id(id: ViewId) -> accesskit::NodeId {
    accesskit::NodeId(id.0.saturating_add(1))
}

fn parse_rating_tooltip(text: &str) -> Option<(u8, u8)> {
    let remainder = text.strip_prefix("Rate ")?;
    let (rating, remainder) = remainder.split_once(" of ")?;
    let (maximum, _) = remainder.split_once(" stars")?;
    Some((rating.parse().ok()?, maximum.parse().ok()?))
}

fn rating_group_for_path(path: &crate::view::NodePath) -> crate::view::NodePath {
    let mut group = path.clone();
    group.segments.pop();
    group
}

fn password_reveal_accesskit_id(id: ViewId) -> accesskit::NodeId {
    // Reserve the high-bit namespace for synthetic controls so they cannot
    // collide with ViewIds emitted by the declarative tree.
    accesskit::NodeId((1_u64 << 63) | id.0.saturating_add(1))
}

#[allow(clippy::too_many_arguments)]
fn append_accessibility_nodes(
    view: &crate::view::ViewNode,
    scale: f32,
    bounds: &HashMap<ViewId, &InspectorNodeBounds>,
    canvas_items: &HashMap<String, Vec<crate::app::CanvasAccessibilityItem>>,
    canvas_slots: &[(String, crate::app::CanvasBounds)],
    output: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
) {
    use crate::view::{AccessibilityRole, ViewKind};
    use accesskit::{Action, Node, Rect, Role, Toggled};

    let declared_role = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.role);
    let role = declared_role.map_or_else(
        || match &view.kind {
            ViewKind::Text(_)
            | ViewKind::SelectableText(_)
            | ViewKind::Title(_)
            | ViewKind::Caption(_)
            | ViewKind::TextSized { .. }
            | ViewKind::TextWeighted { .. }
            | ViewKind::Markdown { .. } => Role::Label,
            ViewKind::Button { .. } => Role::Button,
            ViewKind::Checkbox { .. } => Role::CheckBox,
            ViewKind::TextField { password: true, .. } => Role::PasswordInput,
            ViewKind::TextField { .. } => Role::TextInput,
            ViewKind::TextArea { .. } => Role::MultilineTextInput,
            ViewKind::Slider { .. } | ViewKind::Stepper { .. } => Role::Slider,
            ViewKind::ColorPicker { .. } => Role::Slider,
            ViewKind::Select { .. } => Role::ComboBox,
            ViewKind::ProgressBar { .. } => Role::ProgressIndicator,
            ViewKind::Svg { .. } | ViewKind::Image { .. } | ViewKind::AssetImage { .. } => {
                Role::Image
            }
            _ => Role::GenericContainer,
        },
        |role| match role {
            AccessibilityRole::Group => Role::GenericContainer,
            AccessibilityRole::Heading => Role::Heading,
            AccessibilityRole::Button => Role::Button,
            AccessibilityRole::Checkbox => Role::CheckBox,
            AccessibilityRole::TextField => Role::TextInput,
            AccessibilityRole::TextArea => Role::MultilineTextInput,
            AccessibilityRole::Slider => Role::Slider,
            AccessibilityRole::Select => Role::ComboBox,
            AccessibilityRole::Image => Role::Image,
            AccessibilityRole::Status => Role::Status,
        },
    );
    let mut node = Node::new(role);
    let position = bounds.get(&view.id).copied();
    let logical_rect = position.map_or((0.0, 0.0, 0.0, 0.0), |position| {
        if position.is_clipped {
            (
                position.clip_x,
                position.clip_y,
                position.clip_width,
                position.clip_height,
            )
        } else {
            (position.x, position.y, position.width, position.height)
        }
    });
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (x, y, width, height) = logical_rect;
    let physical = |value: f32| {
        let value = value * scale;
        if value.is_finite() {
            f64::from(value)
        } else {
            0.0
        }
    };
    node.set_bounds(Rect {
        x0: physical(x),
        y0: physical(y),
        x1: physical(x + width),
        y1: physical(y + height),
    });
    let mut child_ids = view
        .children
        .iter()
        .map(|child| accesskit_id(child.id))
        .collect::<Vec<_>>();
    if matches!(
        view.kind,
        ViewKind::TextField {
            allow_reveal: true,
            ..
        }
    ) {
        child_ids.push(password_reveal_accesskit_id(view.id));
    }
    // Host-declared canvas content: one labeled region per item, offset by
    // the slot's on-screen position so screen readers can navigate canvas
    // content even though pixels are not views.
    if let ViewKind::Canvas { canvas_id } = &view.kind
        && let Some(items) = canvas_items.get(canvas_id)
        && let Some((_, slot)) = canvas_slots.iter().find(|(id, _)| id == canvas_id)
    {
        let slot_scale = f64::from(slot.scale_factor.max(1.0));
        for item in items {
            let mut item_node = Node::new(match item.role {
                crate::app::CanvasItemRole::Button => Role::Button,
                crate::app::CanvasItemRole::Slider => Role::Slider,
                crate::app::CanvasItemRole::CheckBox => Role::CheckBox,
                crate::app::CanvasItemRole::Image => Role::Image,
                crate::app::CanvasItemRole::Label => Role::Label,
            });
            item_node.set_label(item.label.clone());
            let x = f64::from(slot.x + item.x);
            let y = f64::from(slot.y + item.y);
            let width = f64::from(item.width.max(0.0));
            let height = f64::from(item.height.max(0.0));
            item_node.set_bounds(Rect {
                x0: x * slot_scale,
                y0: y * slot_scale,
                x1: (x + width) * slot_scale,
                y1: (y + height) * slot_scale,
            });
            if let Some(value) = &item.value {
                item_node.set_value(value.clone());
            }
            if let Some(selected) = item.selected {
                item_node.set_selected(selected);
            }
            let item_id = canvas_item_accesskit_id(view.id, output.len());
            child_ids.push(item_id);
            output.push((item_id, item_node));
        }
    }
    node.set_children(child_ids);

    let explicit_name = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.name.clone());
    let label = match &view.kind {
        ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::TextWeighted { text, .. } => Some(text.clone()),
        ViewKind::Markdown { spans } => Some(markdown_plain_text(spans)),
        ViewKind::Button { label, .. } | ViewKind::Checkbox { label, .. } => Some(label.clone()),
        ViewKind::TextField { placeholder, .. } | ViewKind::TextArea { placeholder, .. } => {
            Some(placeholder.clone())
        }
        ViewKind::Select {
            selected, options, ..
        } => options
            .iter()
            .find(|option| &option.id == selected)
            .map(|option| option.label.clone()),
        ViewKind::SelectionItem { key, .. } => Some(key.clone()),
        _ => None,
    };
    if let Some(label) = explicit_name.or(label) {
        node.set_label(label);
    }
    if let Some(description) = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.description.clone())
    {
        node.set_description(description);
    }

    match &view.kind {
        ViewKind::Button {
            disabled, selected, ..
        } => {
            if *disabled {
                node.set_disabled();
            }
            if *selected {
                node.set_selected(true);
            }
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::Checkbox {
            checked,
            indeterminate,
            disabled,
            ..
        } => {
            if *disabled {
                node.set_disabled();
            }
            node.set_toggled(if *indeterminate {
                Toggled::Mixed
            } else {
                Toggled::from(*checked)
            });
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::TextField {
            value, password, ..
        } => {
            node.set_value(if *password {
                mask_password_value(value)
            } else {
                value.clone()
            });
            node.add_action(Action::Focus);
            node.add_action(Action::SetValue);
        }
        ViewKind::TextArea { value, .. } => {
            node.set_value(value.clone());
            node.add_action(Action::Focus);
            node.add_action(Action::SetValue);
        }
        ViewKind::ColorPicker { color, action_id } => {
            node.set_value(color.as_str());
            if action_id.is_some() {
                node.add_action(Action::Focus);
            }
        }
        ViewKind::Stepper {
            value,
            step: _,
            min,
            max,
            disabled,
            ..
        } => {
            node.set_numeric_value(f64::from(*value));
            node.set_min_numeric_value(f64::from(*min));
            node.set_max_numeric_value(f64::from(*max));
            if *disabled {
                node.set_disabled();
            }
        }
        ViewKind::Slider {
            value,
            min,
            max,
            disabled,
            ..
        } => {
            node.set_numeric_value(f64::from(*value));
            node.set_min_numeric_value(f64::from(*min));
            node.set_max_numeric_value(f64::from(*max));
            if *disabled {
                node.set_disabled();
            }
            if !disabled {
                node.add_action(Action::Focus);
                node.add_action(Action::Increment);
                node.add_action(Action::Decrement);
            }
        }
        ViewKind::Select {
            selected, disabled, ..
        } => {
            node.set_value(selected.clone());
            if *disabled {
                node.set_disabled();
            }
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::SelectionItem { selected, .. } => {
            node.set_selected(*selected);
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
        }
        ViewKind::ProgressBar { value } => {
            node.set_numeric_value(f64::from(*value));
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(100.0);
        }
        _ => {}
    }

    output.push((accesskit_id(view.id), node));
    if matches!(
        view.kind,
        ViewKind::TextField {
            allow_reveal: true,
            ..
        }
    ) {
        let mut reveal = Node::new(Role::Button);
        reveal.set_label("Toggle password visibility");
        reveal.set_bounds(Rect {
            x0: physical(x + (width - 38.0).max(0.0)),
            y0: physical(y),
            x1: physical(x + width),
            y1: physical(y + height),
        });
        reveal.add_action(Action::Click);
        output.push((password_reveal_accesskit_id(view.id), reveal));
    }
    for child in &view.children {
        append_accessibility_nodes(child, scale, bounds, canvas_items, canvas_slots, output);
    }
}

/// Stable auxiliary node IDs for canvas content items, offset past the
/// password-reveal range so they never collide with real view nodes.
fn canvas_item_accesskit_id(view_id: ViewId, item_index: usize) -> accesskit::NodeId {
    accesskit::NodeId(
        (view_id.0 << 8)
            .saturating_add(0x8000_0000_0000_0000)
            .saturating_add(item_index as u64),
    )
}

fn inspector_layout_summary(kind: &crate::view::ViewKind) -> Option<String> {
    use crate::view::ViewKind;

    match kind {
        ViewKind::Stack { axis, spacing } | ViewKind::AlignedStack { axis, spacing, .. } => {
            Some(format!("{axis:?} stack  ·  spacing {spacing}"))
        }
        ViewKind::Wrap {
            item_spacing,
            line_spacing,
        } => Some(format!("wrap  ·  item {item_spacing}, line {line_spacing}")),
        ViewKind::Grid { columns, spacing } => {
            Some(format!("{columns} columns  ·  spacing {spacing}"))
        }
        ViewKind::GridSpan {
            column,
            row,
            columns,
            rows,
        } => Some(format!(
            "grid cell  ·  col {column:?} row {row:?} span {columns}×{rows}"
        )),
        ViewKind::Frame { width, height, .. } => Some(format!(
            "frame  ·  width {}  height {}",
            width.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            height.map_or_else(|| "auto".to_owned(), |value| value.to_string())
        )),
        ViewKind::RelativeFrame {
            height,
            min_height,
            max_height,
        } => Some(format!(
            "relative frame  ·  height {:.0}%  bounds {}…{}",
            height * 100.0,
            min_height.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            max_height.map_or_else(|| "auto".to_owned(), |value| value.to_string())
        )),
        ViewKind::LayoutLimits {
            min_width,
            max_width,
            min_height,
            max_height,
        } => Some(format!(
            "limits  ·  w {}…{}  h {}…{}",
            min_width.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            max_width.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            min_height.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            max_height.map_or_else(|| "auto".to_owned(), |value| value.to_string())
        )),
        ViewKind::Padding { insets } => Some(format!(
            "padding  ·  top {}  right {}  bottom {}  left {}",
            insets.top, insets.right, insets.bottom, insets.left
        )),
        ViewKind::Grow { weight } => Some(format!("grow  ·  weight {weight}")),
        ViewKind::Aligned { alignment } => Some(format!("alignment  ·  {alignment:?}")),
        ViewKind::MaxWidth { width } => Some(format!("maximum width  ·  {width}")),
        ViewKind::ScrollView { height, .. } => Some(format!("vertical scroll  ·  height {height}")),
        ViewKind::HorizontalScrollView { width, .. } => {
            Some(format!("horizontal scroll  ·  width {width}"))
        }
        ViewKind::VirtualList {
            height,
            row_height,
            total_count,
            start_index,
            ..
        } => Some(format!(
            "virtual list  ·  {total_count} rows  ·  row {start_index}  ·  row height {row_height}  ·  viewport {height}"
        )),
        ViewKind::SplitPane { axis, ratio, .. } => {
            Some(format!("split pane  ·  {axis:?}  ·  ratio {:.3}", ratio))
        }
        _ => None,
    }
}

fn paint_asset_error(scene: &mut Scene, x: f32, y: f32, width: f32, height: f32, theme: &Theme) {
    let rect = RoundedRect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + width),
        f64::from(y + height),
        6.0,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        theme.destructive_button,
        None,
        &rect,
    );
}

fn decode_asset_data(
    asset: &AssetData,
    width: u32,
    height: u32,
    fit: crate::view::ImageFit,
) -> Result<ImageData, String> {
    if asset.mime == AssetMime::Svg {
        let source = std::str::from_utf8(&asset.bytes).map_err(|error| error.to_string())?;
        return SvgRasterizer::default().rasterize(source, width, height, fit);
    }
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&asset.bytes);
    let uri = format!("data:{};base64,{encoded}", asset.mime.as_str());
    ImageDecoder::default().decode(&uri, width, height, fit)
}

fn collect_matching_asset_paths(
    node: &ViewNode,
    target: &AssetKey,
    ancestors: &mut Vec<crate::view::NodePath>,
    dirty: &mut HashSet<crate::view::NodePath>,
) {
    ancestors.push(node.identity.clone());
    if matches!(&node.kind, ViewKind::AssetImage { asset_id, revision, .. } if asset_id == &target.id && *revision == target.revision)
    {
        dirty.extend(ancestors.iter().cloned());
    }
    for child in &node.children {
        collect_matching_asset_paths(child, target, ancestors, dirty);
    }
    ancestors.pop();
}

/// Selects immutable leaves and static container branches for retained scenes.
/// Interactive and scrolling nodes are excluded because their paint depends on
/// state outside the view tree (pointer state, scroll offset, or focus).
fn collect_cacheable_scene_paths(
    node: &ViewNode,
    virtual_ranges: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
) -> HashSet<crate::view::NodePath> {
    const MAX_RETAINED_BRANCH_NODES: usize = 128;
    fn walk(
        node: &ViewNode,
        virtual_ranges: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
        paths: &mut HashSet<crate::view::NodePath>,
    ) -> Option<usize> {
        if matches!(&node.kind, ViewKind::Image { source, .. } if source.starts_with("data:image/gif;base64,"))
        {
            // A cached leaf or ancestor would freeze the first frame into the
            // retained scene; keep the whole containing branch live instead.
            return None;
        }
        if node.children.is_empty() {
            let is_cacheable = matches!(
                node.kind,
                ViewKind::Text(_)
                    | ViewKind::SelectableText(_)
                    | ViewKind::TextSized { .. }
                    | ViewKind::TextWeighted { .. }
                    | ViewKind::Title(_)
                    | ViewKind::Caption(_)
                    | ViewKind::ProgressBar { .. }
                    | ViewKind::Svg { .. }
                    | ViewKind::Image { .. }
                    | ViewKind::AssetImage { .. }
            );
            if is_cacheable {
                paths.insert(node.identity.clone());
                return Some(1);
            }
            return None;
        }

        let is_static_container = matches!(
            node.kind,
            ViewKind::VStack
                | ViewKind::HStack
                | ViewKind::Stack { .. }
                | ViewKind::AlignedStack { .. }
                | ViewKind::Wrap { .. }
                | ViewKind::Grid { .. }
                | ViewKind::Center
                | ViewKind::Card
                | ViewKind::CardStyled { .. }
                | ViewKind::Frame { .. }
                | ViewKind::RelativeFrame { .. }
                | ViewKind::Grow { .. }
                | ViewKind::Aligned { .. }
                | ViewKind::MaxWidth { .. }
                | ViewKind::LayoutLimits { .. }
                | ViewKind::Padding { .. }
                | ViewKind::ForEach
                | ViewKind::Conditional { .. }
        );
        let children = if matches!(node.kind, ViewKind::VirtualList { .. }) {
            let range = virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..node.children.len().min(1));
            &node.children[range]
        } else {
            &node.children
        };
        let mut subtree_size = 1usize;
        let mut cacheable = is_static_container;
        for child in children {
            match walk(child, virtual_ranges, paths) {
                Some(child_size) => {
                    subtree_size = subtree_size.saturating_add(child_size);
                    cacheable &= subtree_size <= MAX_RETAINED_BRANCH_NODES;
                }
                None => cacheable = false,
            }
        }
        if cacheable && !children.is_empty() {
            paths.insert(node.identity.clone());
            Some(subtree_size)
        } else {
            None
        }
    }

    let mut paths = HashSet::new();
    let _ = walk(node, virtual_ranges, &mut paths);
    paths
}

fn button_pressed_path(path: &crate::view::NodePath) -> crate::view::NodePath {
    let mut pressed_path = path.clone();
    pressed_path
        .segments
        .push(crate::view::NodePathSegment::Slot(u32::MAX));
    pressed_path
}

fn contains(bounds: &ButtonBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn drop_target_accepts_internal(accepts: &[crate::view::DropAccept], payload: &str) -> bool {
    use crate::view::DropAccept;
    accepts.is_empty()
        || accepts.contains(&DropAccept::Internal)
        || (accepts.contains(&DropAccept::DockPanel)
            && payload
                .strip_prefix("ame.dock.panel.")
                .is_some_and(|panel| !panel.is_empty()))
}

fn drop_target_accepts_file(accepts: &[crate::view::DropAccept], path: &str) -> bool {
    use crate::view::DropAccept;
    if accepts.is_empty() || accepts.contains(&DropAccept::File) {
        return true;
    }
    let extension = std::path::Path::new(path)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let category = match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg" | "heic"
        | "avif" | "ico" | "icns" => Some(DropAccept::Image),
        "mp3" | "m4a" | "aac" | "wav" | "flac" | "ogg" | "oga" | "opus" | "aiff" | "mid"
        | "midi" => Some(DropAccept::Audio),
        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "wmv" | "mpeg" | "mpg" | "3gp" => {
            Some(DropAccept::Video)
        }
        "txt" | "md" | "markdown" | "csv" | "tsv" | "json" | "xml" | "yaml" | "yml" | "toml"
        | "ini" | "log" | "ame" | "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "css" | "html"
        | "htm" | "sh" | "c" | "h" | "cpp" => Some(DropAccept::Text),
        _ => None,
    };
    category.is_some_and(|category| accepts.contains(&category))
}

fn visible_interaction_center(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: &[ClipBounds],
) -> Option<(f64, f64)> {
    let mut left = f64::from(x);
    let mut top = f64::from(y);
    let mut right = f64::from(x + width);
    let mut bottom = f64::from(y + height);
    if ![left, top, right, bottom].into_iter().all(f64::is_finite) {
        return None;
    }
    for clip in clips {
        left = left.max(f64::from(clip.x));
        top = top.max(f64::from(clip.y));
        right = right.min(f64::from(clip.x + clip.width));
        bottom = bottom.min(f64::from(clip.y + clip.height));
    }
    (right > left && bottom > top)
        .then_some((left + (right - left) * 0.5, top + (bottom - top) * 0.5))
}

fn contains_selection(bounds: &SelectionBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn contains_card(bounds: &CardBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn contains_pagination(bounds: &PaginationBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn contains_stepper(bounds: &StepperBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn contains_hover_action(bounds: &HoverActionBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn is_rating_button(bounds: &ButtonBounds) -> bool {
    let Some(tooltip) = bounds.tooltip.as_deref() else {
        return false;
    };
    let mut words = tooltip.split_whitespace();
    matches!(words.next(), Some("Rate"))
        && words.next().is_some_and(|word| word.parse::<u8>().is_ok())
        && matches!(words.next(), Some("of"))
        && words.next().is_some_and(|word| word.parse::<u8>().is_ok())
        && matches!(words.next(), Some("stars"))
}

fn contains_select(bounds: &SelectBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn contains_drag_source(bounds: &DragSourceBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn contains_drop_target(bounds: &DropTargetBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn drop_target_visible(bounds: &DropTargetBounds) -> bool {
    clipped_bounds_visible(
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        &bounds.clips,
    )
}

fn drag_source_visible(bounds: &DragSourceBounds) -> bool {
    clipped_bounds_visible(
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        &bounds.clips,
    )
}

fn clipped_bounds_visible(x: f32, y: f32, width: f32, height: f32, clips: &[ClipBounds]) -> bool {
    width > 0.0
        && height > 0.0
        && clips.iter().all(|clip| {
            x < clip.x + clip.width
                && x + width > clip.x
                && y < clip.y + clip.height
                && y + height > clip.y
        })
}

/// Dock-aware drop positioning: `Dock` previews split the target into four
/// edge zones plus a center tab zone; other previews keep the vertical
/// before/inside/after rows.
fn drop_position_for_rect(
    preview: crate::view::DropPreview,
    bounds: [f32; 4],
    x: f64,
    y: f64,
) -> crate::event::DropPosition {
    let [left, top, width, height] = bounds;
    if preview == crate::view::DropPreview::Dock {
        let width = f64::from(width);
        let height = f64::from(height);
        if !width.is_finite() || width <= 0.0 || !height.is_finite() || height <= 0.0 {
            return crate::event::DropPosition::Inside;
        }
        let fraction_x = ((x - f64::from(left)) / width).clamp(0.0, 1.0);
        let fraction_y = ((y - f64::from(top)) / height).clamp(0.0, 1.0);
        let edge_x = fraction_x.min(1.0 - fraction_x);
        let edge_y = fraction_y.min(1.0 - fraction_y);
        if edge_x <= 0.24 && edge_x <= edge_y {
            return if fraction_x < 0.5 {
                crate::event::DropPosition::Left
            } else {
                crate::event::DropPosition::Right
            };
        }
        if edge_y <= 0.24 {
            return if fraction_y < 0.5 {
                crate::event::DropPosition::Top
            } else {
                crate::event::DropPosition::Bottom
            };
        }
        return crate::event::DropPosition::Inside;
    }
    drop_position_from_y(top, height, y)
}

fn drop_position_from_y(top: f32, height: f32, y: f64) -> crate::event::DropPosition {
    let height = f64::from(height);
    if !height.is_finite() || height <= 0.0 {
        return crate::event::DropPosition::Inside;
    }
    let fraction = ((y - f64::from(top)) / height).clamp(0.0, 1.0);
    if fraction < 0.25 {
        crate::event::DropPosition::Before
    } else if fraction > 0.75 {
        crate::event::DropPosition::After
    } else {
        crate::event::DropPosition::Inside
    }
}

fn drop_position(bounds: &DropTargetBounds, y: f64) -> crate::event::DropPosition {
    // Three vertical zones work naturally for rows and remain predictable for
    // tall cards: the center means “inside”, while the edges mean insertion.
    drop_position_from_y(bounds.y, bounds.height, y)
}

fn contains_overlay(bounds: &OverlayDismissBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && x <= f64::from(bounds.x + bounds.width)
        && y >= f64::from(bounds.y)
        && y <= f64::from(bounds.y + bounds.height)
}

fn contains_context_menu_target(bounds: &ContextMenuBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn contains_slider(bounds: &SliderBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x <= f64::from(bounds.x + bounds.width)
        && y <= f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| {
            x >= f64::from(clip.x)
                && y >= f64::from(clip.y)
                && x <= f64::from(clip.x + clip.width)
                && y <= f64::from(clip.y + clip.height)
        })
}

fn split_divider_contains(bounds: &SplitPaneBounds, x: f64, y: f64) -> bool {
    let in_clip = bounds.clips.iter().all(|clip| {
        x >= f64::from(clip.x)
            && x <= f64::from(clip.x + clip.width)
            && y >= f64::from(clip.y)
            && y <= f64::from(clip.y + clip.height)
    });
    let near_divider = if bounds.axis == crate::view::StackAxis::Horizontal {
        (x as f32 - (bounds.x + bounds.width * bounds.ratio)).abs() <= 6.0
            && y as f32 >= bounds.y
            && y as f32 <= bounds.y + bounds.height
    } else {
        (y as f32 - (bounds.y + bounds.height * bounds.ratio)).abs() <= 6.0
            && x as f32 >= bounds.x
            && x as f32 <= bounds.x + bounds.width
    };
    in_clip && near_divider
}

fn contains_field(bounds: &TextFieldBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

fn contains_clip(bounds: &ClipBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
}

fn usable_scale_factor(scale_factor: f32) -> f32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

fn selection_range(editor: &TextEditorState, value: &str) -> (usize, usize) {
    let cursor = clamp_boundary(value, editor.cursor);
    let anchor = clamp_boundary(value, editor.anchor);
    (cursor.min(anchor), cursor.max(anchor))
}

fn line_at_byte(value: &str, index: usize) -> (usize, usize) {
    let index = clamp_boundary(value, index);
    let line = value[..index].bytes().filter(|byte| *byte == b'\n').count();
    let start = value[..index].rfind('\n').map_or(0, |newline| newline + 1);
    (line, start)
}

fn line_end_boundary(value: &str, index: usize) -> usize {
    let (_, start) = line_at_byte(value, index);
    start
        + value[start..]
            .find('\n')
            .unwrap_or(value.len().saturating_sub(start))
}

fn text_cursor(value: &str, index: usize) -> Cursor {
    let index = clamp_boundary(value, index);
    let (line, line_start) = line_at_byte(value, index);
    Cursor::new(line, index.saturating_sub(line_start))
}

fn vertical_line_target(value: &str, cursor: usize, down: bool) -> usize {
    let (line, line_start) = line_at_byte(value, cursor);
    let current_column = value[line_start..cursor].grapheme_indices(true).count();
    let target_line = if down {
        line.saturating_add(1)
    } else {
        line.saturating_sub(1)
    };
    let mut target_start = 0;
    for (index, segment) in value.split('\n').enumerate() {
        if index == target_line {
            let target = segment
                .grapheme_indices(true)
                .nth(current_column)
                .map_or(segment.len(), |(offset, _)| offset);
            return target_start + target;
        }
        target_start += segment.len() + 1;
    }
    cursor
}

fn clamp_boundary(value: &str, index: usize) -> usize {
    let mut index = index.min(value.len());
    while !value.is_char_boundary(index) {
        index -= 1;
    }
    if index == value.len() {
        return index;
    }
    value
        .grapheme_indices(true)
        .map(|(boundary, _)| boundary)
        .take_while(|boundary| *boundary <= index)
        .last()
        .unwrap_or(0)
}

pub(crate) fn mask_password_value(value: &str) -> String {
    // Count graphemes rather than bytes so combining marks and emoji each
    // reveal only one mask glyph and never leak their original shape.
    "•".repeat(value.graphemes(true).count())
}

fn previous_boundary(value: &str, index: usize) -> usize {
    let index = clamp_boundary(value, index);
    value[..index]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next_boundary(value: &str, index: usize) -> usize {
    let index = clamp_boundary(value, index);
    value[index..]
        .graphemes(true)
        .next()
        .map_or(value.len(), |grapheme| index + grapheme.len())
}

fn previous_word_boundary(value: &str, index: usize) -> usize {
    let mut cursor = clamp_boundary(value, index);
    while cursor > 0 {
        let previous = previous_boundary(value, cursor);
        let grapheme = &value[previous..cursor];
        if grapheme.chars().all(char::is_whitespace) || !is_word_grapheme(grapheme) {
            cursor = previous;
        } else {
            break;
        }
    }
    while cursor > 0 {
        let previous = previous_boundary(value, cursor);
        if is_word_grapheme(&value[previous..cursor]) {
            cursor = previous;
        } else {
            break;
        }
    }
    cursor
}

fn next_word_boundary(value: &str, index: usize) -> usize {
    let mut cursor = clamp_boundary(value, index);
    while cursor < value.len() {
        let next = next_boundary(value, cursor);
        if is_word_grapheme(&value[cursor..next]) {
            cursor = next;
        } else {
            break;
        }
    }
    while cursor < value.len() {
        let next = next_boundary(value, cursor);
        if !is_word_grapheme(&value[cursor..next]) {
            cursor = next;
        } else {
            break;
        }
    }
    cursor
}

fn is_word_grapheme(grapheme: &str) -> bool {
    grapheme
        .chars()
        .any(|character| character.is_alphanumeric() || character == '_')
}

fn compose_preedit(value: &str, editor: &TextEditorState) -> (String, usize) {
    let (start, end) = selection_range(editor, value);
    let cursor_offset = editor
        .preedit_cursor
        .map(|(_, end)| clamp_boundary(&editor.preedit, end))
        .unwrap_or(editor.preedit.len());
    let mut display = String::with_capacity(value.len() + editor.preedit.len());
    display.push_str(&value[..start]);
    display.push_str(&editor.preedit);
    display.push_str(&value[end..]);
    (display, start + cursor_offset)
}

fn visible_text_scroll(
    current: f32,
    caret_x: f32,
    text_width: f32,
    content_width: f32,
    keep_caret_visible: bool,
) -> f32 {
    let content_width = content_width.max(1.0);
    let maximum = (text_width - content_width).max(0.0);
    let mut scroll = current.clamp(0.0, maximum);
    if keep_caret_visible {
        if caret_x < scroll {
            scroll = caret_x;
        } else if caret_x > scroll + content_width {
            scroll = caret_x - content_width;
        }
    }
    scroll.clamp(0.0, maximum)
}

#[cfg(test)]
#[path = "widgets/tests.rs"]
mod tests;

impl WidgetRenderer {
    /// Stage timings recorded during the most recent full frame.
    pub fn last_frame_stages(&self) -> FrameStages {
        self.last_frame_stages
    }

    pub fn interactive_center(&mut self, id: ViewId) -> Option<(f64, f64)> {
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
}
