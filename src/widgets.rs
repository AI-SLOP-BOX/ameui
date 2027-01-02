//! Initial renderer for the built-in declarative widgets.
use crate::wasm_time::Instant;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
};
pub const DEFAULT_CARD_HOVER_STRENGTH: f32 = 0.0;
// wasm32 browser host disables the threaded asset-decode pool, so `Mutex` is
// only referenced by native builds (REQ-385).
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Mutex;

use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;
use vello::{
    Scene,
    kurbo::{Affine, Rect, RoundedRect},
    peniko::{Color, Fill, ImageBrush, ImageData},
};

#[cfg(test)]
use vello::peniko::{Blob, ImageAlphaType, ImageFormat};

#[path = "widgets/text/font_and_text.rs"]
mod font_and_text;
pub use font_and_text::*;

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
#[path = "widgets/state/state_types.rs"]
mod state_types;
pub use state_types::*;
#[path = "widgets/draw/backdrop_blur.rs"]
pub(crate) mod backdrop_blur;
#[path = "widgets/interaction/bounds.rs"]
pub(crate) mod bounds;
#[path = "widgets/animation/control_motion.rs"]
pub(crate) mod control_motion;
#[path = "widgets/interaction/interaction_polish.rs"]
pub(crate) mod interaction_polish;
#[path = "widgets/animation/magnetic.rs"]
pub(crate) mod magnetic;
#[path = "widgets/animation/magnify_spring.rs"]
mod magnify_spring;
#[path = "widgets/draw/optical_typography.rs"]
pub(crate) mod optical_typography;
#[path = "widgets/animation/overlay_transitions.rs"]
pub(crate) mod overlay_transitions;
#[path = "widgets/interaction/table_reorder.rs"]
pub(crate) mod table_reorder;
#[path = "widgets/interaction/thumbnail_cancel.rs"]
pub(crate) mod thumbnail_cancel;
/// Innermost named cursor under `(x, y)`; later matches win in reverse order.
pub(crate) fn named_cursor_at(cursor_bounds: &[CursorBounds], x: f32, y: f32) -> Option<String> {
    cursor_bounds
        .iter()
        .rev()
        .find(|bounds| {
            let (local_x, local_y) =
                hit_test::paint_local_point(bounds.paint_transform, f64::from(x), f64::from(y));
            local_x >= f64::from(bounds.x)
                && local_x < f64::from(bounds.x + bounds.width)
                && local_y >= f64::from(bounds.y)
                && local_y < f64::from(bounds.y + bounds.height)
        })
        .map(|bounds| bounds.name.clone())
}
pub(crate) use bounds::*;
#[path = "widgets/a11y/accessibility.rs"]
pub(super) mod accessibility;
#[path = "widgets/interaction/hover.rs"]
pub(crate) mod hover;
#[path = "widgets/interaction/interaction_helpers.rs"]
pub(crate) mod interaction_helpers;
pub(crate) use interaction_helpers::*;
#[doc(hidden)]
pub use interaction_helpers::{palette_command_accessible_name, palette_visible_layout};
#[path = "widgets/state/virtual_and_assets.rs"]
pub(crate) mod virtual_and_assets;
pub(crate) use virtual_and_assets::*;
#[path = "widgets/text/text_helpers.rs"]
pub(super) mod text_helpers;
use text_helpers::*;
#[path = "widgets/overlays/bottom_sheet.rs"]
pub(crate) mod bottom_sheet;
#[path = "widgets/control_interactions.rs"]
pub(crate) mod control_interactions;
#[path = "widgets/overlays/deck_switcher.rs"]
pub(crate) mod deck_switcher;
#[path = "widgets/interaction/drag_drop.rs"]
pub(crate) mod drag_drop;
#[path = "widgets/draw/draw_pipeline.rs"]
pub(crate) mod draw_pipeline;
pub use draw_pipeline::{effect_dispatch, media_dispatch};
#[path = "widgets/focus.rs"]
pub(crate) mod focus;
pub use focus::FocusStateSnapshot;
#[path = "widgets/interaction/hit_index.rs"]
pub(crate) mod hit_index;
pub(crate) use hit_index::*;
#[path = "widgets/interaction/hit_test.rs"]
pub(super) mod hit_test;
use hit_test::*;
#[path = "widgets/state/cache.rs"]
pub(crate) mod cache;
#[path = "widgets/init.rs"]
pub(crate) mod init;
#[path = "widgets/state/target_queries.rs"]
pub(crate) mod target_queries;
pub(crate) use init::*;
pub use target_queries::ScrollContainerSnapshot;
#[path = "widgets/timeline/timeline_interaction.rs"]
pub(crate) mod timeline_interaction;
#[path = "widgets/timeline/timeline_marker_range.rs"]
mod timeline_marker_range;
pub(crate) use cache::*;
// REQ-442 pure baseline/tabular math (tests consume the helpers).
#[path = "widgets/animation/animated_number.rs"]
pub(crate) mod animated_number;
#[path = "widgets/animation/animation_sampling.rs"]
pub(crate) mod animation_sampling;
#[path = "widgets/media/audio_meter.rs"]
pub(crate) mod audio_meter;
#[path = "widgets/draw/baseline.rs"]
pub(crate) mod baseline;
#[path = "widgets/text/caret_motion.rs"]
pub(crate) mod caret_motion;
#[path = "widgets/overlays/eyedropper.rs"]
pub(crate) mod eyedropper;
#[path = "widgets/animation/feel.rs"]
pub(crate) mod feel;
#[path = "widgets/animation/hero_driver.rs"]
pub(crate) mod hero_driver;
#[path = "widgets/inspector/inspector_helpers.rs"]
pub(crate) mod inspector_helpers;
#[path = "widgets/animation/layout_motion.rs"]
pub(crate) mod layout_motion;
#[path = "widgets/animation/magnetic_snap.rs"]
pub(crate) mod magnetic_snap;
#[path = "widgets/interaction/marquee.rs"]
pub(crate) mod marquee;
#[path = "widgets/animation/property_transitions.rs"]
pub(crate) mod property_transitions;
// REQ-443 renderer adapter: applies the pure alpha-mask profile to a recorded
// RGBA8 scene buffer. Registration only; owned slice is render/mask_apply.rs.
#[path = "widgets/render/mask_apply.rs"]
pub(crate) mod mask_apply;
#[path = "widgets/animation/micro_interaction.rs"]
pub(crate) mod micro_interaction;
// REQ-451 pure overscroll/snap math (tests consume the helpers).
#[path = "widgets/interaction/overscroll.rs"]
pub(crate) mod overscroll;
#[path = "widgets/interaction/pane_ops.rs"]
pub(crate) mod pane_ops;
#[path = "widgets/overlays/pie_menu.rs"]
pub(crate) mod pie_menu;
// REQ-436 pure anchored-popover morph math (tests consume the helpers).
#[path = "widgets/animation/popover_motion.rs"]
pub(crate) mod popover_motion;
#[path = "widgets/animation/presence.rs"]
pub(crate) mod presence;
#[path = "widgets/draw/quality.rs"]
pub(crate) mod quality;
#[path = "widgets/interaction/scroll_progress.rs"]
pub(crate) mod scroll_progress;
#[path = "widgets/interaction/scroll_sync.rs"]
pub(crate) mod scroll_sync;
#[path = "widgets/animation/spring_interrupt.rs"]
pub(crate) mod spring_interrupt;
// REQ-429 pure appearance/stagger math (tests consume the helpers).
#[path = "widgets/animation/stagger.rs"]
pub(crate) mod stagger;
// REQ-445: renderer-side matched-geometry glide for a `.ame` Tabs indicator.
#[path = "widgets/animation/tab_indicator.rs"]
pub(crate) mod tab_indicator;
#[path = "widgets/toast_overlay.rs"]
pub(crate) mod toast_overlay;
// REQ-446: renderer-wide tooltip warmup plus viewport edge-flip placement.
#[path = "widgets/overlays/tooltip.rs"]
pub(crate) mod tooltip;
#[path = "widgets/draw/zoom_lod.rs"]
pub(crate) mod zoom_lod;
pub(crate) use inspector_helpers::*;
pub(crate) use render::text_leaf::is_table_cell_paint_centered;
#[path = "widgets/text/bidi.rs"]
mod bidi;
#[path = "widgets/inspector_overlay.rs"]
pub(crate) mod inspector_overlay;
#[path = "widgets/menu.rs"]
mod menu;
#[path = "widgets/render.rs"]
mod render;
#[cfg(test)]
pub(crate) use render::TextDrawRequest;
// REQ-432 / REQ-552: headless Vello paint adapters (path morph, GPU effects).
#[path = "widgets/render/gpu_effect_paint.rs"]
pub mod gpu_effect_paint;
// REQ-364 paint side: recorded RGBA8 backdrop -> liquid_glass refraction ->
// Vello ImageBrush, with a plain-blur control for the offscreen pixel pin.
#[path = "widgets/render/glass_paint.rs"]
pub mod glass_paint;
#[path = "widgets/render/path_morph_paint.rs"]
pub mod path_morph_paint;
// REQ-562: Vello adapter composing squircle / alpha-mask / inner-shadow /
// path-morph-trim into one `ShapeEffects` spec, plus a pure `.ame` declaration
// model. Registered here so the headless pixel pin can rasterize frames offscreen.
#[path = "widgets/render/shape_effects_paint.rs"]
pub mod shape_effects_paint;
// REQ-554: render-side bridge from a `fluid_reflow` plan to the paint-only Y
// delta of a text cluster. Public so the headless measurement pin can sample
// the same helper the paint path uses.
#[path = "widgets/render/reflow_paint.rs"]
pub mod reflow_paint;
// Caller-clocked animation values -> a paint-only Y/alpha subtree override.
// Public so headless pins can sample the same helper the renderer uses.
#[path = "widgets/render/anim_paint.rs"]
pub mod anim_paint;
// REQ-578: real rotary knob — public Vello paint adapter + pure drag/key/focus
// model, both consumed by the headless measurement pin.
#[path = "widgets/interaction/knob_interaction.rs"]
pub mod knob_interaction;
#[path = "widgets/render/pie_menu.rs"]
mod pie_menu_paint;
#[path = "widgets/render/knob.rs"]
pub mod knob_render;
// Persistent drag state + scene transform for `.transformable(...)` markers.
/// Filer result-row paint adapter (pill, icon, text tiers, chip, hint) with Vello.
#[path = "widgets/render/filer_row.rs"]
pub mod filer_row;
#[path = "widgets/text_edit.rs"]
mod text_edit;
#[path = "widgets/interaction/transform_drag.rs"]
pub(crate) mod transform_drag;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DynamicCanvasTooltip {
    pub(crate) canvas_id: String,
    pub(crate) text: String,
    pub(crate) rect: [f32; 4],
    pub(crate) identity: crate::view::NodePath,
}

/// Shapes text with Parley and paints built-in widgets with Vello.
/// Per-frame Repaint Boundary & `push_layer` isolation counters.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RepaintBoundaryStats {
    pub boundary_hits: usize,
    pub boundary_misses: usize,
    pub opacity_isolated_replays: usize,
    pub render_pass_boundaries: usize,
    pub scene_cache_entries: usize,
    pub scene_cache_bytes: usize,
    pub scene_cache_evictions: usize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FocusedCaretOverlay {
    pub(crate) clip_rect: vello::kurbo::Rect,
    pub(crate) caret_rect: vello::kurbo::Rect,
    pub(crate) color: vello::peniko::Color,
    pub(crate) transform: vello::kurbo::Affine,
}

pub struct WidgetRenderer {
    theme: Theme,
    /// GPU decoration pass for real frames (CPU loop is the fallback).
    gpu_text_decoration: Option<Arc<crate::core::text_decoration_gpu::GpuDecorationHook>>,
    gpu_shader_hook: Option<Arc<crate::core::shader_effect_gpu::GpuShaderHook>>,
    font_family: Option<String>,
    font_profile: Option<crate::font::FontProfile>,
    max_content_width: Option<f32>,
    scale_cx: swash::scale::ScaleContext,
    /// REQ-709: one Vello `FontData` blob per shaped face, kept across frames.
    /// Without this the GPU glyph path copied the whole font file for every
    /// text node on every frame.
    gpu_glyph_cache: render::gpu_glyph::GpuGlyphCache,
    /// REQ-709: paint plain text as vector outlines instead of a CPU coverage
    /// raster. Off by default so headless pins keep their byte-for-byte raster
    /// and `text_raster_rgba()` stays populated; native hosts opt in.
    gpu_glyph_text: bool,
    parley_font_cx: parley::FontContext,
    parley_layout_cx: parley::LayoutContext<[u8; 4]>,
    button_bounds: Vec<ButtonBounds>,
    card_bounds: Vec<CardBounds>,
    concentric_parents: Vec<(f32, f32)>,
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
    pub(crate) canvas_paint_transforms: Vec<vello::kurbo::Affine>,
    slider_hit_index: RectHitIndex,
    slider_identity_index: IdentityIndex,
    date_picker_hit_index: RectHitIndex,
    stepper_hit_index: RectHitIndex,
    pagination_hit_index: RectHitIndex,
    pagination_identity_index: IdentityIndex,
    color_picker_hit_index: RectHitIndex,
    color_picker_identity_index: IdentityIndex,
    select_hit_index: RectHitIndex,
    select_identity_index: IdentityIndex,
    selection_hit_index: RectHitIndex,
    hovered_button_identities: HashSet<crate::view::NodePath>,
    hovered_card: Option<crate::view::NodePath>,
    hover_action_bounds: Vec<HoverActionBounds>,
    pub(crate) cursor_bounds: Vec<CursorBounds>,
    active_hover_actions: HashMap<crate::view::NodePath, ActiveHoverAction>,
    pending_hover_actions: Vec<(ViewId, String)>,
    card_hover_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    control_hover_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    control_press_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    control_value_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    hovered_rating_values: HashMap<crate::view::NodePath, u8>,
    rating_drag_group: Option<crate::view::NodePath>,
    rating_drag_value: Option<u8>,
    /// Shift-held slider scrub sensitivity.
    slider_fine_scrub: bool,
    drag_value_state: crate::widgets::control_interactions::CompactScrubState,
    leading_icon_by_identity: HashMap<crate::view::NodePath, String>,
    machines: crate::interaction_fsm::InteractionMachines,
    /// Tooltip warmup state.
    tooltip_warmup: Option<tooltip::TooltipWarmup>,
    painted_tooltip_rect_value: Option<[f32; 4]>,
    dynamic_canvas_tooltip: Option<DynamicCanvasTooltip>,
    overlay_dismiss_bounds: Vec<OverlayDismissBounds>,
    gesture_surface_bounds: Vec<GestureSurfaceBounds>,
    backdrop_blur_bounds: Vec<BackdropBlurBounds>,
    backdrop_blur_images: std::collections::HashMap<ViewId, vello::peniko::ImageData>,
    liquid_glass_backdrops: std::collections::HashMap<crate::view::NodePath, (Vec<u8>, u32, u32)>,
    glass_swell_springs: std::collections::HashMap<
        crate::view::NodePath,
        (crate::liquid_glass::GlassLensSpring, Instant),
    >,
    backdrop_skip_pass: bool,
    /// Live-draw presentation override; `None` keeps frames unchanged.
    active_paint_override: Option<anim_paint::PaintOverride>,
    /// Automatic per-text fluid-reflow paint plan and normalized time.
    text_reflow: Option<(crate::fluid_reflow::ReflowPlan, f32)>,
    pending_overlay_dismiss: Option<crate::view::NodePath>,
    // Keep one focus checkpoint per visible modal so nested dialogs return
    // focus to their parent, then eventually to the control behind the stack.
    modal_focus_returns: Vec<(crate::view::NodePath, Option<ModalFocusTarget>)>,
    painted_modal_paths: Vec<crate::view::NodePath>,
    slider_bounds: Vec<SliderBounds>,
    knob_specs: HashMap<crate::view::NodePath, crate::widgets::knob_interaction::KnobSpec>,
    active_knob: Option<(
        crate::view::NodePath,
        crate::widgets::knob_interaction::KnobInteraction,
    )>,
    pie_menu_bounds: Vec<pie_menu::PieMenuBounds>,
    active_pie_menu: Option<pie_menu::ActivePieMenu>,
    /// Persistent `.transformable(...)` state, keyed by marker identity.
    transform_markers: HashMap<crate::view::NodePath, transform_drag::TransformMarkerState>,
    /// Pointer gesture currently captured by a transform handle (if any).
    active_transform_drag: Option<transform_drag::TransformDragState>,
    color_picker_bounds: Vec<ColorPickerBounds>,
    accordion_expanded: HashMap<crate::view::NodePath, bool>,
    accordion_prop_expanded: HashMap<crate::view::NodePath, bool>,
    stepper_bounds: Vec<StepperBounds>,
    timeline_bounds: Vec<TimelineBounds>,
    active_timeline: Option<(crate::view::NodePath, TimelineDragMode)>,
    deck_switcher_states: HashMap<crate::view::NodePath, crate::deck_switcher::DeckState>,
    deck_switcher_bounds: Vec<deck_switcher::DeckSwitcherBounds>,
    deck_source_indices: HashMap<crate::view::NodePath, Vec<usize>>,
    deck_source_counts: HashMap<crate::view::NodePath, usize>,
    deck_animation_clock: HashMap<crate::view::NodePath, Instant>,
    active_deck_drag: Option<crate::view::NodePath>,
    auto_hide_target: f32,
    auto_hide_progress: f32,
    auto_hide_last_tick: Option<Instant>,
    bottom_sheet_states: HashMap<crate::view::NodePath, crate::bottom_sheet::BottomSheetState>,
    bottom_sheet_bounds: Vec<bottom_sheet::BottomSheetPanelBounds>,
    bottom_sheet_ticks: HashMap<crate::view::NodePath, Instant>,
    active_bottom_sheet: Option<(crate::view::NodePath, f64, f64)>,
    bottom_sheet_pointer_samples: Vec<(Instant, f64, f64)>,
    deck_pointer_samples: Vec<(Instant, f64, f64)>,
    last_timeline_press: Option<(Instant, f64, f64, crate::view::NodePath)>,
    date_picker_bounds: Vec<DatePickerBounds>,
    date_picker_bound_months: HashMap<crate::view::NodePath, (i32, u32)>,
    accordion_bounds: Vec<AccordionBounds>,
    pagination_bounds: Vec<PaginationBounds>,
    select_bounds: Vec<SelectBounds>,
    context_menu_bounds: Vec<ContextMenuBounds>,
    palette_bounds: Vec<CommandPaletteBounds>,
    font_picker_bounds: Vec<FontPickerBounds>,
    gradient_picker_bounds: Vec<GradientPickerBounds>,
    active_gradient_drag: Option<(crate::view::NodePath, usize)>,
    gradient_selected_stop: HashMap<crate::view::NodePath, usize>,
    curve_selected_point: HashMap<crate::view::NodePath, usize>,
    curve_editor_bounds: Vec<CurveEditorBounds>,
    /// Curve-editor easing preset buttons (`menu::click_curve_preset`).
    curve_preset_bounds: Vec<CurvePresetBounds>,
    /// Active curve point drag index.
    active_curve_drag: Option<(crate::view::NodePath, usize)>,
    /// Cached font family names.
    font_picker_cache: Option<Vec<String>>,
    /// Searchable-select query + highlighted row and inline IME (REQ-393).
    select_search_query: String,
    select_search_preedit: String,
    select_menu_cursor: usize,
    /// Palette whose query row owns keyboard input.
    active_palette: Option<crate::view::NodePath>,
    palette_preedit: String,
    /// Measured variable-height virtual-list row heights.
    virtual_row_heights: HashMap<(crate::view::NodePath, usize), f32>,
    virtual_item_widths: HashMap<(crate::view::NodePath, usize), f32>,
    /// Content signature per mounted virtual-list child, keyed by list and
    /// child identity. Window shifts keep prior row measurements; only a row
    /// whose own content changed loses its cached height.
    virtual_measure_signatures: HashMap<crate::view::NodePath, HashMap<crate::view::NodePath, u64>>,
    canvas_bounds: Vec<(String, crate::app::CanvasBounds)>,
    native_surfaces: Vec<NativeSurfaceRecord>,
    /// Recorded host scenes per canvas slot, replayed while clean.
    canvas_scene_cache: HashMap<String, (crate::app::CanvasBounds, vello::Scene)>,
    canvas_revision_cache: HashMap<String, u64>,
    canvas_frame_dirty_cache: HashMap<String, bool>,
    canvas_scenes_reused: usize,
    selection_bounds: Vec<SelectionBounds>,
    /// REQ-503: live row-reorder drag state.
    row_reorder: Option<crate::widgets::table_reorder::RowReorderDrag>,
    table_cell_bounds: Vec<TableCellBounds>,
    table_virtual_list_paths: HashSet<crate::view::NodePath>,
    table_cell_paths: HashSet<crate::view::NodePath>,
    /// Row height for each table-cell text identity, used to centre painted
    /// ink inside a fixed-height row without touching layout boxes.
    table_cell_row_heights: HashMap<crate::view::NodePath, f32>,
    table_column_resize_bounds: Vec<TableColumnResizeBounds>,
    split_pane_bounds: Vec<SplitPaneBounds>,
    active_split_pane: Option<crate::view::NodePath>,
    split_pane_drag_origin: Option<(crate::view::NodePath, f32)>,
    /// SplitPane divider drag samples for flick velocity (REQ-356).
    split_pane_flick_samples: Vec<(Instant, f32)>,
    /// Last SplitPane flick velocity for the next spring tween.
    split_pane_flick_velocity: Option<f32>,
    /// Trailing pointer positions for release-speed estimation (REQ-259).
    drag_release_samples: Vec<(Instant, (f64, f64))>,
    /// Pointer-drag source identity (REQ-259 release stretch target).
    drag_release_source: Option<crate::view::NodePath>,
    /// Bounded pseudo-stretch from the last pointer drag (REQ-259).
    drag_release_stretch: Option<(crate::view::NodePath, Instant, f32)>,
    active_table_column_drag: Option<(ViewId, u32, f64, f32, vello::kurbo::Affine)>,
    split_pane_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    opacity_tweens: HashMap<crate::view::NodePath, OpacityTween>,
    scale_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    frame_tweens: HashMap<crate::view::NodePath, FrameTween>,
    layout_motion_tweens: HashMap<crate::view::NodePath, layout_motion::LayoutMotionTween>,
    /// Eased tab indicators keyed by lowered button identity (REQ-445).
    select_popover_opened_at: Option<(crate::view::NodePath, crate::wasm_time::Instant)>,
    context_popover_opened_at: Option<(crate::view::NodePath, crate::wasm_time::Instant)>,
    overlay_transition_states: HashMap<
        crate::view::NodePath,
        (
            overlay_transitions::OverlayTransitionState,
            crate::wasm_time::Instant,
        ),
    >,
    button_state_motions: HashMap<
        crate::view::NodePath,
        (control_motion::ButtonStateMotion, crate::wasm_time::Instant),
    >,
    /// Whether the primary pointer is currently down, used by tactile
    /// `.press_scale` / `.ripple` / `.drag_inertia` wrappers.
    tactile_pointer_down: bool,
    /// Spring state per `.press_scale` wrapper.
    tactile_press:
        HashMap<crate::view::NodePath, (crate::tactile::TapSpring, crate::wasm_time::Instant)>,
    /// Active ripple per `.ripple` wrapper: `(started, x, y, was_down)`.
    tactile_ripples: HashMap<crate::view::NodePath, (crate::wasm_time::Instant, f32, f32, bool)>,
    /// Drag springs per `.drag_inertia` wrapper: `(x, y, last_tick, origin)`.
    tactile_drags: HashMap<
        crate::view::NodePath,
        (
            crate::tactile::DragInertia,
            crate::tactile::DragInertia,
            crate::wasm_time::Instant,
            Option<(f64, f64)>,
        ),
    >,
    switch_thumb_motions: HashMap<
        crate::view::NodePath,
        (control_motion::SwitchThumbMotion, crate::wasm_time::Instant),
    >,
    tab_indicator_motions:
        HashMap<Vec<crate::view::NodePathSegment>, tab_indicator::TabIndicatorMotion>,
    /// Vanished-node layout tweens with a grace horizon (REQ-358).
    vanished_motion_tweens:
        HashMap<crate::view::NodePath, ([f32; 4], layout_motion::LayoutMotionTween, Instant)>,
    previous_layout_bounds: HashMap<crate::view::NodePath, [f32; 4]>,
    last_dirty_region: crate::dirty_region::DirtyRegion,
    dirty_region_skipped_nodes: usize,
    last_frame_reused_scene: bool,
    adaptive_quality: quality::AdaptiveQuality,
    a11y_last_announced: HashMap<ViewId, crate::a11y_bridge::A11yNode>,
    a11y_announcements: Vec<(ViewId, crate::a11y_bridge::Announcement)>,
    layout_motion_enabled: bool,
    drag_source_bounds: Vec<DragSourceBounds>,
    drop_target_bounds: Vec<DropTargetBounds>,
    external_file_drag: Option<ExternalFileDrag>,
    keyboard_drag: Option<KeyboardDrag>,
    open_select: Option<crate::view::NodePath>,
    open_context_menu: Option<OpenContextMenu>,
    select_menu_scroll: usize,
    text_field_bounds: Vec<TextFieldBounds>,
    autofocused_fields: HashSet<crate::view::NodePath>,
    autofocused_palettes: HashSet<crate::view::NodePath>,
    focus_order: Vec<FocusTarget>,
    /// Pending `.snap_to_children` spec while painting the wrapped scroll view (#3172).
    pending_scroll_snap: Vec<(f32, crate::feel_modifiers::SnapAlignment)>,
    /// Pending `.scroll_fling` tuning while painting the wrapped scroll view (#3173).
    pending_scroll_fling: Vec<(f32, f32)>,
    /// Resolved scroll-snap point sets keyed by scroll node identity (#3172).
    scroll_snap_specs: HashMap<crate::view::NodePath, feel::ScrollSnapSpec>,
    scroll_fling_specs: HashMap<crate::view::NodePath, feel::ScrollFlingSpec>,
    /// Threshold configured by `.snap_to_others` (#3179).
    magnetic_snap_threshold: Option<f32>,
    /// Whether a `.marquee` surface has been painted (#3180).
    marquee_enabled: bool,
    /// Nudge specs keyed by wrapper identity (#3177).
    nudge_specs: HashMap<crate::view::NodePath, crate::nudge::NudgeSpec>,
    /// `.caret_motion_duration` stack while painting (#3182).
    caret_motion_duration_stack: Vec<u64>,
    /// Last evaluated `.scroll_driven` value per wrapper identity (#3184).
    driven_scroll_values: HashMap<crate::view::NodePath, f32>,
    /// Per-wrapper start timestamp for `.stagger` entrances (REQ-429).
    feel_stagger_started: HashMap<crate::view::NodePath, Instant>,
    /// Per-wrapper start timestamp for `.text_stagger` reveals (REQ-438).
    feel_text_stagger_started: HashMap<crate::view::NodePath, Instant>,
    /// Active per-character stagger while painting a `.text_stagger` subtree.
    active_text_stagger: Option<feel::TextStaggerRun>,
    /// Last per-child eased progress recorded by `.stagger` (REQ-429).
    last_stagger_progress: Vec<f32>,
    /// Characters revealed by the last `.text_stagger` text paint (REQ-438).
    last_text_stagger_revealed: usize,
    /// Text painted by the last `.rolling_number` frame (REQ-438).
    last_rolling_number_text: Option<String>,
    /// Per-wrapper start timestamp for `.rolling_number` rolls (REQ-438).
    rolling_number_started: HashMap<crate::view::NodePath, Instant>,
    /// Virtual-list item context while painting a virtual row (REQ-526).
    virtual_item_base: Option<(crate::view::NodePath, usize)>,
    current_virtual_item: Option<(crate::view::NodePath, usize)>,
    /// Virtual-list ownership of in-flight thumbnail decodes (REQ-526).
    asset_decode_virtual_owners: HashMap<AssetRenderKey, (crate::view::NodePath, usize)>,
    /// Alignment guides from the last magnetic snap (#3179).
    active_snap_guides: Vec<(f32, f32, f32, f32)>,
    /// Active marquee drag rectangle in window coordinates (#3180).
    marquee_drag: Option<((f64, f64), (f64, f64))>,
    scroll_bounds: Vec<ScrollBounds>,
    /// Captured inner-to-outer scroll identities for the active touch drag.
    active_touch_scroll_text_area: Option<crate::view::NodePath>,
    active_touch_scroll_chain: Option<Vec<crate::view::NodePath>>,
    /// `SyncScroll` groups resolved from the painted tree this frame.
    sync_groups: Vec<scroll_sync::SyncGroup>,
    pending_sync_offsets: HashMap<crate::view::NodePath, (f32, f32, bool)>,
    active_clips: Vec<ClipBounds>,
    inspector_enabled: bool,
    accessibility_enabled: bool,
    inspector_nodes: Vec<InspectorNodeBounds>,
    inspector_pointer: Option<(f32, f32)>,
    /// Presentation transform applied to painted output.
    paint_transform: Affine,
    /// Wall-clock cost of the last full frame's stages, for benchmarks.
    last_frame_stages: FrameStages,
    /// Last logical pointer position (None when outside the window).
    pointer_position: Option<(f64, f64)>,
    /// Last hover update sample `(x, y, instant)` used to derive pointer
    /// velocity for directional hover intent (#3175).
    hover_pointer_sample: Option<(f64, f64, Instant)>,
    /// Distance in px the pointer must travel before a pending drag
    /// activates (#3176). Defaults to the historical 5.0px mouse threshold.
    drag_activation_threshold: f64,
    inspector_hovered: Option<crate::view::NodePath>,
    inspector_selected: Option<crate::view::NodePath>,
    inspector_scroll: usize,
    inspector_panel: Option<InspectorPanelBounds>,
    inspector_visible_rows: Vec<crate::view::NodePath>,
    active_scroll_paths: Vec<crate::view::NodePath>,
    scale_factor: f32,
    /// REQ-363: auto-driver state for shared-element hero flights. Diffs the
    /// marker geometry of consecutive painted frames and advances lifts.
    hero_driver: hero_driver::HeroDriverState,
    /// REQ-463: current declarative zoom scale consulted by ZoomLOD branches.
    zoom_lod_scale: f32,
    /// ZoomLOD node identities whose detail branch was hidden on the last
    /// full paint; hit-test queries skip buttons under these paths.
    zoom_lod_hidden_details: Vec<crate::view::NodePath>,
    viewport_insets: crate::view::EdgeInsets,
    followup_redraw_requested: bool,
    text_wrap_width: f32,
    text_measurements: HashMap<TextMeasureKey, (f32, f32)>,
    text_measurement_order: VecDeque<TextMeasureKey>,
    text_measurement_cache_bytes: usize,
    text_buffers: HashMap<(String, u32), ParleyTextCacheEntry>,
    text_buffer_recency: HashMap<(String, u32), u64>,
    text_buffer_evict_heap: std::collections::BinaryHeap<std::cmp::Reverse<(u64, (String, u32))>>,
    text_buffer_clock: u64,
    text_images: HashMap<TextImageKey, ImageData>,
    text_image_cache_bytes: usize,
    text_image_recency: HashMap<TextImageKey, u64>,
    text_image_clock: u64,
    focused_text_field: Option<crate::view::NodePath>,
    caret_visible: bool,
    /// Dedicated active-edit overlay scene (IME preedit) kept out of `cached_scene` / parent `SceneCache`.
    active_text_overlay_scene: vello::Scene,
    /// Focused caret rect + clip kept separate from `cached_scene` so 500ms blink never invalidates caches.
    last_focused_caret_overlay: Option<FocusedCaretOverlay>,
    /// Effective clip rect (intersected with ancestor ScrollView/clip layers) for `active_text_overlay_scene`.
    active_text_overlay_clip_rect: Option<vello::kurbo::Rect>,
    /// Overlay/modal scrim rects painted *after* the focused text field in Z-order.
    active_text_covering_rects: Vec<vello::kurbo::Rect>,
    focused_button: Option<crate::view::NodePath>,
    focused_slider: Option<crate::view::NodePath>,
    pub(crate) focused_canvas_item: Option<(String, usize)>,
    pub(crate) canvas_item_a11y_targets: HashMap<accesskit::NodeId, (String, usize)>,
    pub(crate) host_text_undo_enabled: bool,
    pub(crate) pending_text_undo_requests: Vec<(ViewId, crate::app::TextEditUndoAction)>,
    pub(crate) pending_text_edit_records: Vec<crate::app::TextEditUndoRecord>,
    #[allow(dead_code)] // Reserved for post-1.0 RTL layout direction wiring.
    pub(crate) text_direction: crate::rtl_layout::TextDirection,
    focused_timeline: Option<crate::view::NodePath>,
    focused_split_pane: Option<crate::view::NodePath>,
    focused_drag_source: Option<crate::view::NodePath>,
    /// Identity of the focused Pagination row (←/→ steps the page), if any.
    focused_pagination: Option<crate::view::NodePath>,
    /// REQ-526 prefix buffer for type-ahead selection in the focused group.
    type_ahead: crate::type_ahead::TypeAhead,
    active_slider: Option<crate::view::NodePath>,
    slider_scrub: crate::gesture_scrub::ScrubState, // REQ-435: 1:1 pointer->progress for slider drags
    slider_drag_origin: Option<(crate::view::NodePath, f32)>,
    /// REQ-462: per-control undo sessions; a drag's samples commit one step.
    slider_undo: HashMap<u64, crate::undo_coalesce::DragUndoSession<f32>>,
    active_color_picker: Option<(crate::view::NodePath, ColorPickerRegion)>,
    layout_nodes: HashMap<ViewId, taffy::NodeId>,
    /// REQ-442: corrective paint-time Y shift for text leaves inside a
    /// baseline-aligned row, rebuilt alongside the layout tree.
    baseline_offsets: HashMap<ViewId, f32>,
    retained_layout_nodes: HashMap<crate::view::NodePath, (taffy::NodeId, u64)>,
    /// Bumped once per full create walk so stale retained nodes can be
    /// pruned without a second per-node HashSet insert.
    layout_walk_generation: u64,
    virtual_ranges: HashMap<crate::view::NodePath, std::ops::Range<usize>>,
    last_virtual_ranges: HashMap<crate::view::NodePath, std::ops::Range<usize>>,
    requested_virtual_ranges: HashMap<String, std::ops::Range<usize>>,
    virtual_content_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    virtual_grid_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    virtual_leading_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    virtual_trailing_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    layout_tree: LayoutTree,
    layout_tree_valid: bool,
    layout_shell: Option<taffy::NodeId>,
    layout_root: Option<taffy::NodeId>,
    cached_scene: Scene,
    scene_cache_valid: bool,
    prologue_cache_valid: bool,
    tree_generation: u64,
    tree_metadata_valid: bool,
    tree_has_canvas: bool,
    tree_has_virtual_lists: bool,
    tree_has_accordions: bool,
    cached_declarative_effects: Vec<effect_dispatch::NodeEffect>,
    cached_declarative_media: Vec<media_dispatch::NodeMedia>,
    last_painted_tree: Option<ViewTree>,
    last_painted_viewport: Option<Viewport>,
    /// Exit/presence retention state (REQ-357 phase 1); None when not enabled.
    presence_enabled: bool,
    presence_records: Vec<crate::widgets::presence::PresenceRecord>,
    /// REQ-357 phase 2: re-entered nodes fading back in, keyed by NodePath.
    reentry_records: HashMap<crate::view::NodePath, crate::widgets::presence::ReentryRecord>,
    /// Built-in overlay toasts proposed via `AmeEvent::ToastProposed` and
    /// delivered to the window pump; drawn by `WidgetRenderer::draw_toast_overlay`.
    global_toasts: Vec<crate::widgets::toast_overlay::ToastVisual>,
    /// In-memory inbox of notifications this window painted (newest last).
    notification_history:
        std::collections::VecDeque<crate::widgets::toast_overlay::NotificationInboxEntry>,
    notification_next_id: u64,
    notification_center_open: bool,
    notification_toggle_bounds: Option<[f32; 4]>,
    notification_clear_all_bounds: Option<[f32; 4]>,
    notification_dismiss_bounds: Vec<[f32; 4]>,
    notification_dismiss_ids: Vec<u64>,
    notification_retry_bounds: Vec<([f32; 4], String)>,
    notification_cancel_bounds: Vec<([f32; 4], String)>,
    notification_chip_bounds: Vec<([f32; 4], u8)>,
    notification_panel_focus: Option<usize>,
    notification_panel_focusables: Vec<crate::widgets::toast_overlay::NotificationFocusItem>,
    notification_tone_filter: u8,
    notification_ack_all_bounds: Option<[f32; 4]>,
    last_painted_scale_bits: Option<u32>,
    last_painted_theme: Option<Theme>,
    /// Shared design-token source resolved onto the theme before paint.
    design_tokens: Option<std::rc::Rc<std::cell::RefCell<crate::design_tokens::TokenSet>>>,
    /// Per-node paint-property transitions (non-opacity) sampled each frame.
    property_transitions: HashMap<
        (
            crate::view::NodePath,
            crate::design_tokens::TransitionProperty,
        ),
        property_transitions::PropertyTransitionSlot,
    >,
    svg_rasterizer: SvgRasterizer,
    image_decoder: ImageDecoder,
    active_animated_images: bool,
    active_time_animations: std::cell::Cell<bool>,
    painted_effect_media_bounds:
        HashMap<crate::view::NodePath, (vello::kurbo::Rect, Vec<ClipBounds>, vello::kurbo::Affine)>,
    requested_assets: HashSet<AssetKey>,
    pending_asset_requests: Vec<AssetKey>,
    asset_decode_sender: Sender<(AssetRenderKey, Result<ImageData, String>)>,
    asset_decode_receiver: Receiver<(AssetRenderKey, Result<ImageData, String>)>,
    asset_decode_pool: AssetDecodePool,
    asset_images: HashMap<AssetRenderKey, ImageData>,
    asset_image_order: VecDeque<AssetRenderKey>,
    asset_image_bytes: usize,
    asset_decode_in_flight: HashSet<AssetRenderKey>,
    /// REQ-526: cooperative cancellation handles for queued decode jobs.
    asset_decode_tokens: HashMap<AssetRenderKey, crate::widgets::DecodeCancellation>,
    asset_decode_failures: HashSet<AssetRenderKey>,
    cacheable_scene_paths: HashSet<crate::view::NodePath>,
    active_asset_keys: Arc<HashSet<AssetKey>>,
    node_scene_cache: HashMap<crate::view::NodePath, NodeSceneCacheEntry>,
    node_scene_clock: u64,
    scene_cache_epoch: u64,
    #[cfg(test)]
    retained_scene_hits: usize,
    asset_only_invalidation: bool,
    preserve_interaction_metadata: bool,
    /// Recursion depth guard against pathological trees; incremented in paint_node
    paint_depth: u32,
    active_scrollbar: Option<ActiveScrollbarDrag>,
    last_scroll_event: Option<Instant>,
    scroll_axis_lock: Option<ScrollAxisLock>,
    last_drag_autoscroll_tick: Option<Instant>,
    last_animation_tick: Option<Instant>,
    /// Spatial targets and spring-smoothed values for `View::Magnify`.
    magnify_targets: HashMap<crate::view::NodePath, f32>,
    magnify_state: HashMap<crate::view::NodePath, crate::motion::spring::SpringState>,
    // An injected clock keeps animations and delayed tooltip display
    // deterministic in headless scenarios; native rendering uses wall time.
    animation_time_override: Option<Instant>,
    reduced_motion: bool,
    /// Center glyph ink (not the advance box) in `draw_text` labels.
    center_text_ink: bool,
    high_contrast: bool,
    full_bleed: bool,
    scroll_physics: crate::platform::ScrollPhysics,
    selection_anchors: HashMap<String, String>,
    scroll_anchors: HashMap<crate::view::NodePath, (crate::caret_scroll::ScrollAnchor, f32)>,
    retained_tree: crate::retained_tree::RetainedTree,
    current_paint_retained_node: Option<crate::retained_tree::RetainedNodeId>,
    pipeline_guard: crate::retained_tree::FramePipelineGuard,
    last_reconcile_stats: crate::retained_tree::ReconcileStats,
    repaint_boundary_stats: RepaintBoundaryStats,
}

impl WidgetRenderer {
    /// Advances the Safari-style scroll auto-hide transition toward its target.
    pub(crate) fn advance_auto_hide_animation(&mut self) {
        let now = self.animation_now();
        let dt = self
            .auto_hide_last_tick
            .map(|last| now.saturating_duration_since(last).as_secs_f32())
            .unwrap_or(0.0)
            .clamp(0.0, 0.1);
        self.auto_hide_last_tick = Some(now);
        if self.reduced_motion {
            self.auto_hide_progress = self.auto_hide_target;
            return;
        }
        if dt <= 0.0 {
            return;
        }
        let delta = self.auto_hide_target - self.auto_hide_progress;
        let step = dt / 0.18;
        if delta.abs() <= step {
            self.auto_hide_progress = self.auto_hide_target;
        } else {
            self.auto_hide_progress += delta.signum() * step;
        }
    }
}

/// Process-wide animation epoch for continuously spinning icons.
pub(crate) fn spin_epoch() -> Instant {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// Observable state of one opaque app-owned image asset in the widget renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetRenderStatus {
    Requested,
    Loading,
    Ready,
    Failed,
}

#[cfg(test)]
#[path = "widgets/tests.rs"]
mod tests;

/// Whether the tree contains at least one `BackdropBlur` panel anywhere
/// (cheap iterative walk; panels are skipped whole in the capture pass).
pub(crate) fn tree_contains_backdrop_blur(tree: &crate::view::ViewTree) -> bool {
    fn walk(node: &crate::view::ViewNode) -> bool {
        matches!(&node.kind, crate::view::ViewKind::BackdropBlur { .. })
            || node.children.iter().any(walk)
    }
    walk(&tree.root)
}

#[path = "widgets/draw/offscreen_readback.rs"]
mod offscreen_readback;
pub use offscreen_readback::{render_canvas_offscreen, render_scene_offscreen, save_png_rgba};
#[path = "widgets/state/dirty_tracking.rs"]
mod dirty_tracking;
#[path = "widgets/interaction/scrollbar_interaction.rs"]
mod scrollbar_interaction;
#[path = "widgets/overlays/time_picker.rs"]
pub mod time_picker;
