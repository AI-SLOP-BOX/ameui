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

use cosmic_text::{
    Affinity, Attrs, Buffer, Color as TextColor, Cursor, Ellipsize, EllipsizeHeightLimit, Family,
    FontSystem, Metrics, Scroll, Shaping, SwashCache, Wrap,
};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;
use vello::{
    Scene,
    kurbo::{Affine, Rect, RoundedRect},
    peniko::{Color, Fill, ImageBrush, ImageData},
};

#[cfg(test)]
use vello::peniko::{Blob, ImageAlphaType, ImageFormat};

#[cfg(target_os = "macos")]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Hiragino Sans";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Noto Sans CJK JP";

pub const UI_FONT_FAMILY: &str = DEFAULT_UI_FONT_FAMILY;

/// Picks the best available Japanese-capable sans-serif family from a `fontdb::Database`:
/// macOS prefers Hiragino Sans; all other platforms search Noto Sans first.
pub(crate) fn resolve_ui_font_family_in_usvg(
    db: &resvg::usvg::fontdb::Database,
) -> &'static str {
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &["Hiragino Sans", "Hiragino Kaku Gothic ProN", "Noto Sans CJK JP", "Noto Sans"];
    #[cfg(not(target_os = "macos"))]
    let candidates: &[&str] = &["Noto Sans CJK JP", "Noto Sans JP", "Noto Sans", "Yu Gothic UI"];

    for candidate in candidates {
        if db.faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(candidate))
        }) {
            return candidate;
        }
    }
    DEFAULT_UI_FONT_FAMILY
}

pub(crate) fn resolve_ui_font_family_in_cosmic(
    db: &cosmic_text::fontdb::Database,
) -> &'static str {
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &["Hiragino Sans", "Hiragino Kaku Gothic ProN", "Noto Sans CJK JP", "Noto Sans"];
    #[cfg(not(target_os = "macos"))]
    let candidates: &[&str] = &["Noto Sans CJK JP", "Noto Sans JP", "Noto Sans", "Yu Gothic UI"];

    for candidate in candidates {
        if db.faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(candidate))
        }) {
            return candidate;
        }
    }
    DEFAULT_UI_FONT_FAMILY
}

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
fn finite_scroll_offset(offset: f32, max_offset: f32) -> f32 { if offset.is_finite() { offset.clamp(0.0, max_offset.max(0.0)) } else { 0.0 } }
fn elastic_overscroll(displacement: f32, viewport_extent: f32) -> f32 { overscroll::rubber_band_offset(displacement, viewport_extent, overscroll::RUBBER_BAND_RESISTANCE) }
fn text_measurement_entry_bytes(key: &(String, u32, u32)) -> usize { key.0.len().saturating_add(std::mem::size_of::<(f32, f32)>()) }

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

fn markdown_plain_text(spans: &[TextSpan]) -> String { spans.iter().map(|span| span.text.as_str()).collect() }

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
mod state_types;
pub use state_types::*;
#[path = "widgets/backdrop_blur.rs"]
pub(crate) mod backdrop_blur;
#[path = "widgets/bounds.rs"]
pub(crate) mod bounds;
#[path = "widgets/magnify_spring.rs"]
mod magnify_spring;
#[path = "widgets/magnetic.rs"]
pub(crate) mod magnetic;
#[path = "widgets/table_reorder.rs"]
pub(crate) mod table_reorder;
#[path = "widgets/thumbnail_cancel.rs"]
pub(crate) mod thumbnail_cancel;
/// Innermost named cursor under `(x, y)`; later matches win in reverse order.
pub(crate) fn named_cursor_at(cursor_bounds: &[CursorBounds], x: f32, y: f32) -> Option<String> {
    cursor_bounds
        .iter()
        .rev()
        .find(|bounds| {
            x >= bounds.x
                && x < bounds.x + bounds.width
                && y >= bounds.y
                && y < bounds.y + bounds.height
        })
        .map(|bounds| bounds.name.clone())
}
pub(crate) use bounds::*;
#[path = "widgets/accessibility.rs"]
pub(super) mod accessibility;
#[path = "widgets/hover.rs"]
pub(crate) mod hover;
#[path = "widgets/interaction_helpers.rs"]
pub(crate) mod interaction_helpers;
pub(crate) use interaction_helpers::*;
#[path = "widgets/virtual_and_assets.rs"]
pub(crate) mod virtual_and_assets;
pub(crate) use virtual_and_assets::*;
#[path = "widgets/text_helpers.rs"]
pub(super) mod text_helpers;
use text_helpers::*;
#[path = "widgets/control_interactions.rs"]
pub(crate) mod control_interactions;
#[path = "widgets/drag_drop.rs"]
pub(crate) mod drag_drop;
#[path = "widgets/draw_pipeline.rs"]
pub(crate) mod draw_pipeline;
pub use draw_pipeline::{effect_dispatch, media_dispatch};
#[path = "widgets/focus.rs"]
pub(crate) mod focus;
#[path = "widgets/hit_index.rs"]
pub(crate) mod hit_index;
pub(crate) use hit_index::*;
#[path = "widgets/hit_test.rs"]
pub(super) mod hit_test;
use hit_test::*;
#[path = "widgets/cache.rs"]
pub(crate) mod cache;
#[path = "widgets/init.rs"]
pub(crate) mod init;
#[path = "widgets/target_queries.rs"]
pub(crate) mod target_queries;
pub(crate) use init::*;
#[path = "widgets/timeline_interaction.rs"]
pub(crate) mod timeline_interaction;
pub(crate) use cache::*;
// REQ-442 pure baseline/tabular math (tests consume the helpers).
#[path = "widgets/animated_number.rs"]
pub(crate) mod animated_number;
#[path = "widgets/animation_sampling.rs"]
pub(crate) mod animation_sampling;
#[path = "widgets/audio_meter.rs"]
pub(crate) mod audio_meter;
#[path = "widgets/baseline.rs"]
pub(crate) mod baseline;
#[path = "widgets/caret_motion.rs"]
pub(crate) mod caret_motion;
#[path = "widgets/eyedropper.rs"]
pub(crate) mod eyedropper;
#[path = "widgets/hero_driver.rs"]
pub(crate) mod hero_driver;
#[path = "widgets/inspector_helpers.rs"]
pub(crate) mod inspector_helpers;
#[path = "widgets/layout_motion.rs"]
pub(crate) mod layout_motion;
#[path = "widgets/magnetic_snap.rs"]
pub(crate) mod magnetic_snap;
#[path = "widgets/marquee.rs"]
pub(crate) mod marquee;
// REQ-443 renderer adapter: applies the pure alpha-mask profile to a recorded
// RGBA8 scene buffer. Registration only; owned slice is render/mask_apply.rs.
#[path = "widgets/render/mask_apply.rs"]
pub(crate) mod mask_apply;
#[path = "widgets/micro_interaction.rs"]
pub(crate) mod micro_interaction;
// REQ-451 pure overscroll/snap math (tests consume the helpers).
#[path = "widgets/overscroll.rs"]
pub(crate) mod overscroll;
#[path = "widgets/pane_ops.rs"]
pub(crate) mod pane_ops;
#[path = "widgets/pie_menu.rs"]
pub(crate) mod pie_menu;
// REQ-436 pure anchored-popover morph math (tests consume the helpers).
#[path = "widgets/popover_motion.rs"]
pub(crate) mod popover_motion;
#[path = "widgets/presence.rs"]
pub(crate) mod presence;
#[path = "widgets/quality.rs"]
pub(crate) mod quality;
#[path = "widgets/scroll_progress.rs"]
pub(crate) mod scroll_progress;
#[path = "widgets/scroll_sync.rs"]
pub(crate) mod scroll_sync;
#[path = "widgets/spring_interrupt.rs"]
pub(crate) mod spring_interrupt;
// REQ-429 pure appearance/stagger math (tests consume the helpers).
#[path = "widgets/stagger.rs"]
pub(crate) mod stagger;
// REQ-445: renderer-side matched-geometry glide for a `.ame` Tabs indicator.
#[path = "widgets/tab_indicator.rs"]
pub(crate) mod tab_indicator;
#[path = "widgets/toast_overlay.rs"]
pub(crate) mod toast_overlay;
// REQ-446: renderer-wide tooltip warmup plus viewport edge-flip placement.
#[path = "widgets/tooltip.rs"]
pub(crate) mod tooltip;
#[path = "widgets/zoom_lod.rs"]
pub(crate) mod zoom_lod;
pub(crate) use inspector_helpers::*;
pub(crate) use render::text_leaf::is_table_cell_paint_centered;
#[path = "widgets/bidi.rs"]
mod bidi;
#[path = "widgets/inspector_overlay.rs"]
pub(crate) mod inspector_overlay;
#[path = "widgets/menu.rs"]
mod menu;
#[path = "widgets/render.rs"]
mod render;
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
#[path = "widgets/render/knob.rs"]
pub mod knob_render;
#[path = "widgets/knob_interaction.rs"]
pub mod knob_interaction;
// Persistent drag state + scene transform for `.transformable(...)` markers.
#[path = "widgets/transform_drag.rs"]
pub(crate) mod transform_drag;
/// Filer result-row paint adapter (pill, icon, text tiers, chip, hint) with Vello.
#[path = "widgets/render/filer_row.rs"]
pub mod filer_row;
#[path = "widgets/text_edit.rs"]
mod text_edit;

/// Shapes text with cosmic-text and paints built-in widgets with Vello.
pub struct WidgetRenderer {
    theme: Theme,
    /// GPU decoration pass for real frames (CPU loop is the fallback).
    gpu_text_decoration: Option<Arc<crate::core::text_decoration_gpu::GpuDecorationHook>>,
    font_family: Option<String>,
    font_profile: Option<crate::font::FontProfile>,
    max_content_width: Option<f32>,
    font_system: FontSystem,
    swash_cache: SwashCache,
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
    overlay_dismiss_bounds: Vec<OverlayDismissBounds>,
    gesture_surface_bounds: Vec<GestureSurfaceBounds>,
    backdrop_blur_bounds: Vec<BackdropBlurBounds>,
    backdrop_blur_images: std::collections::HashMap<ViewId, vello::peniko::ImageData>,
    backdrop_skip_pass: bool,
    /// Live-draw presentation override; `None` keeps frames unchanged.
    active_paint_override: Option<anim_paint::PaintOverride>,
    pending_overlay_dismiss: Option<crate::view::NodePath>,
    // Keep one focus checkpoint per visible modal so nested dialogs return
    // focus to their parent, then eventually to the control behind the stack.
    modal_focus_returns: Vec<(crate::view::NodePath, Option<ModalFocusTarget>)>,
    painted_modal_paths: Vec<crate::view::NodePath>,
    slider_bounds: Vec<SliderBounds>,
    /// Persistent `.transformable(...)` state, keyed by marker identity.
    transform_markers: HashMap<crate::view::NodePath, transform_drag::TransformMarkerState>,
    /// Pointer gesture currently captured by a transform handle (if any).
    active_transform_drag: Option<transform_drag::TransformDragState>,
    color_picker_bounds: Vec<ColorPickerBounds>,
    accordion_expanded: HashMap<crate::view::NodePath, bool>,
    stepper_bounds: Vec<StepperBounds>,
    timeline_bounds: Vec<TimelineBounds>,
    active_timeline: Option<(crate::view::NodePath, TimelineDragMode)>,
    last_timeline_press: Option<(Instant, f64, f64, crate::view::NodePath)>,
    date_picker_bounds: Vec<DatePickerBounds>,
    accordion_bounds: Vec<AccordionBounds>,
    pagination_bounds: Vec<PaginationBounds>,
    select_bounds: Vec<SelectBounds>,
    context_menu_bounds: Vec<ContextMenuBounds>,
    palette_bounds: Vec<CommandPaletteBounds>,
    font_picker_bounds: Vec<FontPickerBounds>,
    gradient_picker_bounds: Vec<GradientPickerBounds>,
    active_gradient_drag: Option<(crate::view::NodePath, usize)>,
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
    canvas_bounds: Vec<(String, crate::app::CanvasBounds)>,
    /// Recorded host scenes per canvas slot, replayed while clean.
    canvas_scene_cache: HashMap<String, (crate::app::CanvasBounds, vello::Scene)>,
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
    active_table_column_drag: Option<(ViewId, u32, f64, f32)>,
    split_pane_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    opacity_tweens: HashMap<crate::view::NodePath, OpacityTween>,
    scale_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    frame_tweens: HashMap<crate::view::NodePath, FrameTween>,
    layout_motion_tweens: HashMap<crate::view::NodePath, layout_motion::LayoutMotionTween>,
    /// Eased tab indicators keyed by lowered button identity (REQ-445).
    tab_indicator_motions: HashMap<String, tab_indicator::TabIndicatorMotion>,
    /// Vanished-node layout tweens with a grace horizon (REQ-358).
    vanished_motion_tweens:
        HashMap<crate::view::NodePath, ([f32; 4], layout_motion::LayoutMotionTween, Instant)>,
    previous_layout_bounds: HashMap<crate::view::NodePath, [f32; 4]>,
    layout_motion_enabled: bool,
    drag_source_bounds: Vec<DragSourceBounds>,
    drop_target_bounds: Vec<DropTargetBounds>,
    external_file_drag: Option<ExternalFileDrag>,
    keyboard_drag: Option<KeyboardDrag>,
    open_select: Option<crate::view::NodePath>,
    open_context_menu: Option<OpenContextMenu>,
    select_menu_scroll: usize,
    text_field_bounds: Vec<TextFieldBounds>,
    focus_order: Vec<FocusTarget>,
    scroll_bounds: Vec<ScrollBounds>,
    /// `SyncScroll` groups resolved from the painted tree this frame.
    sync_groups: Vec<scroll_sync::SyncGroup>,
    pending_virtual_navigation: Option<(i32, KeyModifiers, crate::platform::DesktopPlatform)>,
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
    pub(crate) focused_canvas_item: Option<(String, usize)>,
    pub(crate) canvas_item_a11y_targets: HashMap<accesskit::NodeId, (String, usize)>,
    pub(crate) host_text_undo_enabled: bool,
    pub(crate) pending_text_undo_requests: Vec<(ViewId, crate::app::TextEditUndoAction)>,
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
    /// REQ-526: cooperative cancellation handles for queued decode jobs.
    asset_decode_tokens: HashMap<AssetRenderKey, crate::widgets::DecodeCancellation>,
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
    /// Recursion depth guard against pathological trees; incremented in paint_node
    paint_depth: u32,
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

/// Renders `scene` (physical pixels, pre-scaled by the caller) into an
/// offscreen Rgba8 target and returns the pixels straight out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_scene_offscreen(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    engine: &mut crate::core::engine::Engine,
    scene: &vello::Scene,
    width: u32,
    height: u32,
    background: vello::peniko::Color,
) -> Result<image::RgbaImage, String> {
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("ame-ui backdrop blur capture"),
        size: vello::wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8Unorm,
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING | vello::wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
    engine
        .render_to_texture(device, queue, scene, &view, width, height, background)
        .map_err(|error| format!("capture render failed: {error}"))?;
    Ok(image::RgbaImage::from_raw(
        width,
        height,
        read_snapshot_texture_to_vec(device, queue, &texture, width, height)?,
    )
    .ok_or_else(|| "readback pixel shape mismatch".to_owned())?)
}

/// Copies a texture into a CPU-accessible buffer and returns tightly packed RGBA bytes.
fn read_snapshot_texture_to_vec(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    use vello::wgpu::{self};
    let row_bytes = width * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ame-ui backdrop blur readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("ame-ui backdrop blur copy"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|error| format!("capture poll failed: {error}"))?;
    receiver
        .recv()
        .map_err(|error| format!("capture message failed: {error}"))?
        .map_err(|error| format!("capture map failed: {error}"))?;
    let data = slice
        .get_mapped_range()
        .map_err(|error| format!("capture map failed: {error}"))?;
    let mut out = Vec::with_capacity(row_bytes as usize * height as usize);
    for row in 0..height as usize {
        let start = row * padded as usize;
        let src = &data[start..start + row_bytes as usize];
        out.extend_from_slice(src);
    }
    drop(data);
    buffer.unmap();
    Ok(out)
}
