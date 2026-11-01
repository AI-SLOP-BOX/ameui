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
    Attrs, Buffer, Color as TextColor, Cursor, Family, FontSystem, Metrics, Scroll, Shaping,
    Style as TextStyle, SwashCache, UnderlineStyle, Weight, Wrap,
};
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
        ButtonSize, ButtonTone, StackAxis, TextRole, TextSpan, TextSpanStyle, TextWeight, ViewId,
        ViewKind, ViewNode, ViewTree,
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
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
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
    is_split_pane: bool,
    is_drag_source: bool,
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
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
    menu_y: f32,
    menu_start: usize,
    visible_count: usize,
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
    group: String,
    key: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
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

#[derive(Clone)]
struct DropTargetBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    action_id: String,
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

fn markdown_cache_signature(spans: &[TextSpan]) -> String {
    if spans
        .iter()
        .all(|span| span.style == TextSpanStyle::Plain && span.target.is_none())
    {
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
    max_content_width: Option<f32>,
    font_system: FontSystem,
    swash_cache: SwashCache,
    button_bounds: Vec<ButtonBounds>,
    tooltip_hover_since: Option<(crate::view::NodePath, Instant)>,
    visible_tooltip: Option<crate::view::NodePath>,
    overlay_dismiss_bounds: Vec<OverlayDismissBounds>,
    pending_overlay_dismiss: Option<crate::view::NodePath>,
    slider_bounds: Vec<SliderBounds>,
    select_bounds: Vec<SelectBounds>,
    context_menu_bounds: Vec<ContextMenuBounds>,
    canvas_bounds: Vec<(String, crate::app::CanvasBounds)>,
    selection_bounds: Vec<SelectionBounds>,
    split_pane_bounds: Vec<SplitPaneBounds>,
    active_split_pane: Option<crate::view::NodePath>,
    split_pane_drag_origin: Option<(crate::view::NodePath, f32)>,
    split_pane_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    opacity_tweens: HashMap<crate::view::NodePath, OpacityTween>,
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
    active_clips: Vec<ClipBounds>,
    inspector_enabled: bool,
    accessibility_enabled: bool,
    inspector_nodes: Vec<InspectorNodeBounds>,
    inspector_pointer: Option<(f32, f32)>,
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
    focused_split_pane: Option<crate::view::NodePath>,
    focused_drag_source: Option<crate::view::NodePath>,
    pressed_button: Option<crate::view::NodePath>,
    active_slider: Option<crate::view::NodePath>,
    slider_drag_origin: Option<(crate::view::NodePath, f32)>,
    keyboard_pressed_button: Option<crate::view::NodePath>,
    layout_nodes: HashMap<ViewId, taffy::NodeId>,
    retained_layout_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    active_layout_paths: HashSet<crate::view::NodePath>,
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
            max_content_width: Some(1240.0),
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            button_bounds: Vec::new(),
            tooltip_hover_since: None,
            visible_tooltip: None,
            overlay_dismiss_bounds: Vec::new(),
            pending_overlay_dismiss: None,
            slider_bounds: Vec::new(),
            select_bounds: Vec::new(),
            context_menu_bounds: Vec::new(),
            canvas_bounds: Vec::new(),
            selection_bounds: Vec::new(),
            split_pane_bounds: Vec::new(),
            active_split_pane: None,
            split_pane_drag_origin: None,
            split_pane_tweens: HashMap::new(),
            opacity_tweens: HashMap::new(),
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
            active_clips: Vec::new(),
            inspector_enabled: false,
            accessibility_enabled: false,
            inspector_nodes: Vec::new(),
            inspector_pointer: None,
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
            focused_split_pane: None,
            focused_drag_source: None,
            pressed_button: None,
            active_slider: None,
            slider_drag_origin: None,
            keyboard_pressed_button: None,
            layout_nodes: HashMap::new(),
            retained_layout_nodes: HashMap::new(),
            active_layout_paths: HashSet::new(),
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
            scroll_physics: crate::platform::ScrollPhysics::current().normalized(),
            selection_anchors: HashMap::new(),
        }
    }
}

impl WidgetRenderer {
    pub(crate) fn has_active_animations(&self) -> bool {
        let now = Instant::now();
        self.split_pane_tweens
            .values()
            .chain(self.opacity_tweens.values())
            .any(|tween| {
                tween.from != tween.target && now.duration_since(tween.started) < tween.duration
            })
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
        let now = Instant::now();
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

        let now = Instant::now();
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

    pub(crate) fn cursor_icon_at(&self, x: f64, y: f64) -> winit::window::CursorIcon {
        if let Some(identity) = &self.active_split_pane
            && let Some(bounds) = self
                .split_pane_bounds
                .iter()
                .find(|bounds| &bounds.identity == identity)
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
        if self
            .split_pane_bounds
            .iter()
            .rev()
            .any(|bounds| split_divider_contains(bounds, x, y))
        {
            return self
                .split_pane_bounds
                .iter()
                .rev()
                .find(|bounds| split_divider_contains(bounds, x, y))
                .map_or(winit::window::CursorIcon::Default, |bounds| {
                    if bounds.axis == crate::view::StackAxis::Horizontal {
                        winit::window::CursorIcon::EwResize
                    } else {
                        winit::window::CursorIcon::NsResize
                    }
                });
        }
        if self
            .text_field_bounds
            .iter()
            .rev()
            .any(|bounds| bounds.editable && contains_field(bounds, x, y))
        {
            return winit::window::CursorIcon::Text;
        }
        if self
            .button_bounds
            .iter()
            .rev()
            .any(|bounds| !bounds.disabled && contains(bounds, x, y))
            || self
                .select_bounds
                .iter()
                .rev()
                .any(|bounds| !bounds.disabled && contains_select(bounds, x, y))
        {
            return winit::window::CursorIcon::Pointer;
        }
        winit::window::CursorIcon::Default
    }

    /// Return the topmost visible canvas slot under a logical pointer position.
    pub fn canvas_at(&self, x: f64, y: f64) -> Option<(&str, crate::app::CanvasBounds)> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        self.canvas_bounds
            .iter()
            .rev()
            .find(|(_, bounds)| {
                x >= f64::from(bounds.clip_x)
                    && y >= f64::from(bounds.clip_y)
                    && x < f64::from(bounds.clip_x + bounds.clip_width)
                    && y < f64::from(bounds.clip_y + bounds.clip_height)
            })
            .map(|(id, bounds)| (id.as_str(), *bounds))
    }

    /// Find current rendered bounds for a captured canvas identifier.
    pub fn canvas_bounds(&self, canvas_id: &str) -> Option<crate::app::CanvasBounds> {
        self.canvas_bounds
            .iter()
            .rev()
            .find(|(id, _)| id == canvas_id)
            .map(|(_, bounds)| *bounds)
    }

    pub(crate) fn set_accessibility_enabled(&mut self, enabled: bool) {
        if self.accessibility_enabled != enabled {
            self.accessibility_enabled = enabled;
            self.inspector_nodes.clear();
            self.invalidate_paint_cache();
        }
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
        append_accessibility_nodes(&tree.root, self.scale_factor, &bounds, &mut nodes);
        let focused_identity = self
            .focused_text_field
            .as_ref()
            .or(self.focused_button.as_ref())
            .or(self.focused_slider.as_ref())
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
            let mut best: Option<(&InspectorNodeBounds, f32)> = None;
            for node in &self.inspector_nodes {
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
            "CANVAS  {} texture draws  ·  {:.2} MiB referenced  ·  {} tree",
            metrics.canvas_texture_draws,
            metrics.canvas_texture_bytes_referenced as f64 / (1024.0 * 1024.0),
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
        let mut no_canvas = |_: &str, _: &mut Scene, _: crate::app::CanvasBounds| {};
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

    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_canvas(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        mut canvas_painter: impl FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) -> Result<(), String> {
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
            &mut canvas_painter,
        )
    }

    /// Layout and paint widgets while invoking `canvas_painter` at each visible
    /// Canvas slot, in tree order and under Ame's effective clip.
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
        canvas_painter: &mut dyn FnMut(&str, &mut Scene, crate::app::CanvasBounds),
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
            self.active_layout_paths.clear();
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
        self.canvas_bounds.clear();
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
        self.cacheable_scene_paths =
            collect_cacheable_scene_paths(&tree.root, &self.virtual_ranges);
        self.node_scene_cache
            .retain(|path, _| self.cacheable_scene_paths.contains(path));
        self.node_scene_recency
            .retain(|path, _| self.cacheable_scene_paths.contains(path));
        self.preserve_interaction_metadata = asset_only_frame;
        self.requested_assets
            .retain(|key| active_assets.contains(key));
        let profile = std::env::var_os("AME_UI_PROFILE").is_some();
        let profile_start = Instant::now();
        if !asset_only_frame {
            self.button_bounds.clear();
            self.overlay_dismiss_bounds.clear();
            self.slider_bounds.clear();
            self.select_bounds.clear();
            self.context_menu_bounds.clear();
            self.selection_bounds.clear();
            self.split_pane_bounds.clear();
            self.drag_source_bounds.clear();
            self.drop_target_bounds.clear();
            self.text_field_bounds.clear();
            self.focus_order.clear();
            self.scroll_bounds.clear();
        }
        self.active_clips.clear();
        self.active_scroll_paths.clear();
        if self.inspector_enabled || self.accessibility_enabled {
            self.inspector_nodes.clear();
        }
        self.layout_nodes.clear();
        let mut layout = std::mem::take(&mut self.layout_tree);
        self.layout_tree_valid = false;
        let insets = self.viewport_insets;
        let available_width =
            (viewport.width as f32 - insets.left as f32 - insets.right as f32 - 48.0).max(1.0);
        let content_width = self
            .max_content_width
            .map_or(available_width, |max_width| available_width.min(max_width));
        self.text_wrap_width = (content_width - 48.0).max(1.0);
        let content = if reuse_layout {
            self.map_retained_layout_nodes(&tree.root)?;
            if viewport_changed {
                self.refresh_text_measurements(&mut layout, &tree.root)?;
            }
            None
        } else {
            self.active_layout_paths.clear();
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
            (viewport.height as f32 - insets.top as f32 - insets.bottom as f32 - 28.0).max(1.0);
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
        }
        if (!reuse_layout || viewport_changed)
            && self.remeasure_constrained_text(&mut layout, &tree.root)?
        {
            layout.compute(root, viewport.width as f32, viewport.height as f32)?;
        }
        let profile_layout = Instant::now();
        let shell_box = layout.layout(shell)?;
        let mut widget_scene = Scene::new();
        self.paint_node(
            &mut widget_scene,
            &layout,
            &tree.root,
            states,
            theme,
            assets,
            state_context,
            shell_box.location.x,
            shell_box.location.y + 28.0,
            canvas_painter,
        )?;
        self.draw_open_select_menu(&mut widget_scene, theme, viewport.height as f32 - 28.0);
        self.draw_open_context_menu(
            &mut widget_scene,
            theme,
            viewport.width as f32,
            viewport.height as f32 - 28.0,
        );
        let profile_paint = Instant::now();
        if !reuse_layout {
            let removed_paths: Vec<_> = self
                .retained_layout_nodes
                .keys()
                .filter(|path| !self.active_layout_paths.contains(*path))
                .cloned()
                .collect();
            for path in removed_paths {
                if let Some(node) = self.retained_layout_nodes.remove(&path) {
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
        if profile {
            eprintln!(
                "ame-ui frame {:?} nodes={:.2}ms layout={:.2}ms paint={:.2}ms",
                viewport,
                profile_nodes.duration_since(profile_start).as_secs_f64() * 1000.0,
                profile_layout.duration_since(profile_nodes).as_secs_f64() * 1000.0,
                profile_paint.duration_since(profile_layout).as_secs_f64() * 1000.0,
            );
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
        ) -> Result<(), String> {
            if let ViewKind::VirtualList {
                height,
                row_height,
                overscan,
                total_count,
                start_index,
                source_id,
            } = &node.kind
            {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let content_height = *total_count as f32 * *row_height as f32;
                let max_offset = (content_height - *height as f32).max(0.0);
                let offset = finite_scroll_offset(motion.get().offset, max_offset);
                let row_height = *row_height as f32;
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
                    collect(child, states, ranges, requested)?;
                }
                return Ok(());
            }
            for child in &node.children {
                collect(child, states, ranges, requested)?;
            }
            Ok(())
        }

        let mut ranges = HashMap::new();
        let mut requested = HashMap::new();
        collect(root, states, &mut ranges, &mut requested)?;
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
            .text_field_bounds
            .iter()
            .rev()
            .find(|field| contains_field(field, x, y))
            .map(|field| field.identity.clone());
        let button = self
            .button_bounds
            .iter()
            .rev()
            .find(|button| !button.disabled && contains(button, x, y));
        let next_button = button.map(|button| button.identity.clone());
        let select = self.select_bounds.iter().rev().find(|select| {
            !select.disabled
                && x >= f64::from(select.x)
                && y >= f64::from(select.y)
                && x < f64::from(select.x + select.width)
                && y < f64::from(select.y + select.height)
                && select.clips.iter().all(|clip| contains_clip(clip, x, y))
        });
        let next_button = next_button.or_else(|| select.map(|select| select.identity.clone()));
        let next_slider = self
            .slider_bounds
            .iter()
            .rev()
            .find(|slider| !slider.disabled && contains_slider(slider, x, y))
            .map(|slider| slider.identity.clone());
        let next_split_pane = self
            .split_pane_bounds
            .iter()
            .rev()
            .find(|split| split_divider_contains(split, x, y))
            .map(|split| split.identity.clone());
        let next_drag_source = self
            .drag_source_bounds
            .iter()
            .rev()
            .find(|source| contains_drag_source(source, x, y))
            .map(|source| source.identity.clone());
        let changed = self.focused_text_field != next
            || self.focused_button != next_button
            || self.focused_slider != next_slider
            || self.focused_split_pane != next_split_pane
            || self.focused_drag_source != next_drag_source;
        self.focused_text_field = next;
        if changed && self.focused_text_field.is_some() {
            self.caret_visible = true;
        }
        self.focused_button = next_button;
        self.focused_slider = next_slider;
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
            && !target.is_split_pane
            && !target.is_drag_source)
            .then(|| target.identity.clone());
        self.focused_slider = target.is_slider.then(|| target.identity.clone());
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
            && !target.is_split_pane
            && !target.is_drag_source)
            .then(|| target.identity.clone());
        self.focused_slider = target.is_slider.then(|| target.identity.clone());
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

    /// Updates persistent hover state using a structural node identity.
    pub fn update_hover(&mut self, x: f64, y: f64) -> bool {
        let mut changed = false;
        let tooltip_target = self
            .button_bounds
            .iter()
            .find(|bounds| !bounds.disabled && bounds.tooltip.is_some() && contains(bounds, x, y))
            .map(|bounds| bounds.identity.clone());
        if tooltip_target.as_ref() != self.tooltip_hover_since.as_ref().map(|(path, _)| path) {
            self.tooltip_hover_since = tooltip_target.map(|path| (path, Instant::now()));
            self.visible_tooltip = None;
            changed = true;
        }
        for bounds in &self.button_bounds {
            let hovered = !bounds.disabled && contains(bounds, x, y);
            if bounds.hovered.get() != hovered {
                bounds.hovered.set(hovered);
                changed = true;
            }
        }
        if let Some(path) = self.pressed_button.as_ref() {
            for bounds in &self.button_bounds {
                if &bounds.identity == path {
                    let pressed = !bounds.disabled && contains(bounds, x, y);
                    if bounds.pressed.get() != pressed {
                        bounds.pressed.set(pressed);
                        changed = true;
                    }
                }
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
        let bounds = self
            .button_bounds
            .iter()
            .rev()
            .find(|bounds| !bounds.disabled && contains(bounds, x, y))?;
        bounds.pressed.set(true);
        self.pressed_button = Some(bounds.identity.clone());
        Some(bounds.id)
    }

    pub fn begin_overlay_dismiss(&mut self, x: f64, y: f64) {
        self.pending_overlay_dismiss = self
            .overlay_dismiss_bounds
            .iter()
            .rev()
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
        let bounds = self
            .button_bounds
            .iter()
            .find(|bounds| bounds.identity == path)?;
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
        self.button_bounds
            .iter()
            .rev()
            .find(|candidate| {
                !candidate.disabled
                    && candidate.identity != path
                    && is_rating_button(candidate)
                    && candidate.identity.segments.len() == rating_group.segments.len() + 1
                    && candidate.identity.segments.starts_with(&rating_group.segments)
                    && contains(candidate, x, y)
            })
            .map(|candidate| candidate.id)
    }

    pub fn cancel_button_press(&mut self) -> bool {
        let Some(path) = self.pressed_button.take() else {
            return false;
        };
        if let Some(bounds) = self
            .button_bounds
            .iter()
            .find(|bounds| bounds.identity == path)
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
        let Some(bounds) = self
            .button_bounds
            .iter()
            .find(|bounds| &bounds.identity == path && !bounds.disabled)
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
        if let Some(bounds) = self
            .button_bounds
            .iter()
            .find(|bounds| bounds.identity == path)
        {
            bounds.pressed.set(false);
        }
        true
    }

    pub fn clear_hover(&mut self) -> bool {
        let mut changed = self.cancel_button_press();
        changed |= self.tooltip_hover_since.take().is_some();
        changed |= self.visible_tooltip.take().is_some();
        for bounds in &self.button_bounds {
            if bounds.hovered.get() {
                bounds.hovered.set(false);
                changed = true;
            }
        }
        changed
    }

    /// Begins dragging the topmost enabled slider under the pointer.
    pub fn begin_slider_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let target = self
            .slider_bounds
            .iter()
            .rev()
            .find(|bounds| !bounds.disabled && contains_slider(bounds, x, y))?
            .clone();
        self.active_slider = Some(target.identity.clone());
        self.slider_drag_origin = Some((target.identity, target.value));
        self.update_slider_drag(x, y)
    }

    /// Updates the captured slider even after the pointer leaves its bounds.
    pub fn update_slider_drag(&mut self, x: f64, _y: f64) -> Option<(ViewId, f32)> {
        let identity = self.active_slider.as_ref()?;
        let bounds = self
            .slider_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity && !bounds.disabled)?;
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
        let bounds = self
            .split_pane_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity)?;
        let step = if coarse { 0.1 } else { 0.01 };
        let ratio = (bounds.ratio + step * direction.signum()).clamp(0.05, 0.95);
        if ratio == bounds.ratio {
            return None;
        }
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    pub fn end_slider_drag(&mut self) -> bool {
        let active = self.active_slider.take().is_some();
        self.slider_drag_origin = None;
        active
    }

    pub fn cancel_slider_drag(&mut self) -> Option<(ViewId, f32)> {
        let (identity, value) = self.slider_drag_origin.take()?;
        self.active_slider = None;
        let bounds = self
            .slider_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == identity)?;
        bounds.value = value;
        Some((bounds.id, value))
    }

    pub fn begin_split_pane_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let target = self
            .split_pane_bounds
            .iter()
            .rev()
            .find(|bounds| split_divider_contains(bounds, x, y))?
            .clone();
        self.active_split_pane = Some(target.identity.clone());
        self.split_pane_drag_origin = Some((target.identity, target.ratio));
        self.update_split_pane_drag(x, y)
    }

    pub fn update_split_pane_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let identity = self.active_split_pane.as_ref()?;
        let bounds = self
            .split_pane_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity)?;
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
        let bounds = self
            .split_pane_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == identity)?;
        bounds.ratio = ratio;
        Some((bounds.id, ratio))
    }

    pub fn begin_pointer_drag(&mut self, x: f64, y: f64) -> bool {
        self.keyboard_drag = None;
        let source = self
            .drag_source_bounds
            .iter()
            .rev()
            .find(|bounds| contains_drag_source(bounds, x, y));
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
        &self,
        x: f64,
        y: f64,
    ) -> Option<(ViewId, String, crate::event::DropPosition)> {
        let target = self
            .drop_target_bounds
            .iter()
            .rev()
            .find(|target| contains_drop_target(target, x, y))?;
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
    pub fn end_pointer_drag(
        &mut self,
        x: f64,
        y: f64,
    ) -> (
        bool,
        Option<(ViewId, String, String, crate::event::DropPosition)>,
    ) {
        let Some(pending) = self.pending_pointer_drag.take() else {
            return (false, None);
        };
        self.last_drag_autoscroll_tick = None;
        if !pending.active {
            return (false, None);
        }
        let target = self
            .drop_target_bounds
            .iter()
            .rev()
            .find(|bounds| contains_drop_target(bounds, x, y));
        (
            true,
            target.map(|target| {
                (
                    target.id,
                    target.action_id.clone(),
                    pending.payload,
                    drop_position(target, y),
                )
            }),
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

    pub fn focused_drag_source_id(&self) -> Option<ViewId> {
        let identity = self.focused_drag_source.as_ref()?;
        self.drag_source_bounds
            .iter()
            .find(|source| &source.identity == identity)
            .map(|source| source.id)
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
        let source = self
            .drag_source_bounds
            .iter()
            .find(|source| &source.identity == identity && drag_source_visible(source))?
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
            if let Some(scroll) = self.scroll_bounds.iter().rev().find(|bounds| {
                Some(&bounds.identity) == scroll_identity.as_ref()
                    && !bounds.horizontal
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
            }) {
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
        let target = self
            .drop_target_bounds
            .iter()
            .find(|target| target.identity == drag.target_identity)?;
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

    pub fn adjust_focused_slider(&mut self, direction: f32, coarse: bool) -> Option<(ViewId, f32)> {
        let identity = self.focused_slider.as_ref()?;
        let bounds = self
            .slider_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity && !bounds.disabled)?;
        let step = (bounds.max - bounds.min) * if coarse { 0.1 } else { 0.01 };
        let value = (bounds.value + step * direction.signum()).clamp(bounds.min, bounds.max);
        if value == bounds.value {
            return None;
        }
        bounds.value = value;
        Some((bounds.id, value))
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

    /// Returns the focused built-in button and its logical-pixel rectangle.
    pub fn focused_button_bounds(&self) -> Option<(ViewId, [f32; 4])> {
        let identity = self.focused_button.as_ref()?;
        let bounds = self
            .button_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)?;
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
        if let Some(bounds) = self
            .selection_bounds
            .iter()
            .rev()
            .find(|bounds| contains_selection(bounds, x, y))
        {
            let id = bounds.id;
            let group = bounds.group.clone();
            let key = bounds.key.clone();
            return self.selection_action_for_data(id, group, key, modifiers, platform);
        }
        let id = self
            .button_bounds
            .iter()
            .rev()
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
        let bounds = self.button_bounds.iter().find(|bounds| {
            bounds.id == id && !bounds.disabled && bounds.selection_group.is_some()
        })?;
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
    pub fn slider_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.slider_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
    }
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
        ViewKind::Grid { .. } => "Grid",
        ViewKind::GridSpan { .. } => "GridSpan",
        ViewKind::VirtualList { .. } => "VirtualList",
        ViewKind::Center => "Center",
        ViewKind::Overlay { .. } => "Overlay",
        ViewKind::Card => "Card",
        ViewKind::Spacer => "Spacer",
        ViewKind::ScrollView { .. } => "ScrollView",
        ViewKind::HorizontalScrollView { .. } => "HorizontalScrollView",
        ViewKind::Frame { .. } => "Frame",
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
        ViewKind::Select { .. } => "Select",
        ViewKind::Svg { .. } => "Svg",
        ViewKind::Image { .. } => "Image",
        ViewKind::AssetImage { .. } => "AssetImage",
        ViewKind::Button { .. } => "Button",
        ViewKind::SelectionItem { .. } => "SelectionItem",
        ViewKind::Checkbox { .. } => "Checkbox",
        ViewKind::TextField { .. } => "TextField",
        ViewKind::TextArea { .. } => "TextArea",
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

fn append_accessibility_nodes(
    view: &crate::view::ViewNode,
    scale: f32,
    bounds: &HashMap<ViewId, &InspectorNodeBounds>,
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
            ViewKind::TextField { .. } => Role::TextInput,
            ViewKind::TextArea { .. } => Role::MultilineTextInput,
            ViewKind::Slider { .. } => Role::Slider,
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
    node.set_children(
        view.children
            .iter()
            .map(|child| accesskit_id(child.id))
            .collect::<Vec<_>>(),
    );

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
        ViewKind::TextField { value, .. } | ViewKind::TextArea { value, .. } => {
            node.set_value(value.clone());
            node.add_action(Action::Focus);
            node.add_action(Action::SetValue);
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
    for child in &view.children {
        append_accessibility_nodes(child, scale, bounds, output);
    }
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
        ViewKind::Frame { width, height } => Some(format!(
            "frame  ·  width {}  height {}",
            width.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            height.map_or_else(|| "auto".to_owned(), |value| value.to_string())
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
        ViewKind::HorizontalScrollView { width } => {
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
                | ViewKind::Frame { .. }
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

fn contains_selection(bounds: &SelectionBounds, x: f64, y: f64) -> bool {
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

fn drop_position(bounds: &DropTargetBounds, y: f64) -> crate::event::DropPosition {
    // Three vertical zones work naturally for rows and remain predictable for
    // tall cards: the center means “inside”, while the edges mean insertion.
    let height = f64::from(bounds.height);
    if !height.is_finite() || height <= 0.0 {
        return crate::event::DropPosition::Inside;
    }
    let fraction = ((y - f64::from(bounds.y)) / height).clamp(0.0, 1.0);
    if fraction < 0.25 {
        crate::event::DropPosition::Before
    } else if fraction > 0.75 {
        crate::event::DropPosition::After
    } else {
        crate::event::DropPosition::Inside
    }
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
