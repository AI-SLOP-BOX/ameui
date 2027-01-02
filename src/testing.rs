//! Headless helpers for exercising native Rust views without opening a window.
//!
//! This is an interaction-test foundation, not a replacement for platform
//! input tests: it currently lays out a view tree and routes synthetic button,
//! text, focus, and slider interactions through the same widget hit-testing
//! and action registry used by the window runtime. Pointer movement can also
//! drive hover visuals without opening a native window.

use crate::wasm_time::Instant;
use std::sync::Arc;
use std::time::Duration;

use crate::view::View;
use crate::{
    app::{App, Viewport},
    asset::AssetStore,
    state::{StateContext, ViewStateStore},
    view::{ActionRegistry, ViewBuildError, ViewId, ViewTree},
    widgets::WidgetRenderer,
};

/// Tiny host for rendering a reusable `View` outside its production app.
/// Component galleries can provide fixtures through this factory and reuse
/// [`UiTestHarness`] for layout inspection, interaction, and snapshots.
pub struct ViewPreviewApp<F> {
    make_view: F,
}

impl<F: FnMut() -> crate::view::View> App for ViewPreviewApp<F> {
    fn view(&mut self) -> crate::view::View {
        (self.make_view)()
    }
}

impl<F: FnMut() -> crate::view::View> UiTestHarness<ViewPreviewApp<F>> {
    /// Create a standalone preview harness for one reusable component or view.
    pub fn from_view_factory(
        make_view: F,
        viewport: Viewport,
        scale_factor: f32,
    ) -> Result<Self, UiTestError> {
        Self::new_with_scale_factor(ViewPreviewApp { make_view }, viewport, scale_factor)
    }
}

/// A rendered, windowless view that can receive synthetic pointer presses.
pub struct UiTestHarness<A: App> {
    app: A,
    viewport: Viewport,
    /// Device pixel ratio used for snapshots and physical-pixel metrics.
    scale_factor: f32,
    /// Optional headless override for maximum logical content width.
    content_max_width_override: Option<Option<f32>>,
    /// Render snapshots with a fully transparent canvas (REQ-559).
    transparent_background: bool,
    /// The Arc behind `tree`, kept to skip revalidation of unchanged trees.
    shared_tree: Option<Arc<ViewTree>>,
    renderer: WidgetRenderer,
    state_context: StateContext,
    state: ViewStateStore,
    tree: ViewTree,
    actions: ActionRegistry,
    last_focused_text: Option<crate::view::NodePath>,
    hovered_canvas: Option<String>,
    animation_time: Instant,
    /// Headless window-focus latch for measuring focus-loss behavior;
    /// the native runtime owns the real latch.
    window_focused: bool,
    /// Number of key events the harness delivered to `App::on_event`; lets
    /// headless CLI assertions prove focus returned to the app after Escape.
    app_key_event_count: u64,
    /// Latest pending debounced text change per node id: (expiry, value).
    text_change_debounces: std::collections::HashMap<ViewId, (Instant, String)>,
    /// GPU-rendered snapshot reused by `capture_snapshot_with_assets` when no
    /// rebuild has happened between captures; covers the `amec measure`
    /// "unchanged static viewport" case and avoids a full GPU round trip.
    snapshot_cache: Option<SnapshotCacheEntry>,
    snapshot_cache_hits: u64,
    snapshot_renders: u64,
    gpu_pipeline: Option<HarnessGpuPipeline>,
}

struct SnapshotCacheEntry {
    image: image::RgbaImage,
    viewport: Viewport,
    scale_factor: f32,
}

struct HarnessGpuPipeline {
    context: vello::util::RenderContext,
    device_id: usize,
    engine: crate::core::engine::Engine,
    #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
    decoration_hook: std::sync::Arc<crate::core::text_decoration_gpu::GpuDecorationHook>,
    #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
    shader_hook: std::sync::Arc<crate::core::shader_effect_gpu::GpuShaderHook>,
    offscreen_target: Option<OffscreenTarget>,
}

struct OffscreenTarget {
    width: u32,
    height: u32,
    texture: vello::wgpu::Texture,
    view: vello::wgpu::TextureView,
}

/// Full pointer event specification for injecting one canvas pointer phase
/// (`down` / `move` / `up`, plus hover phases) with explicit button, click
/// count, modifiers, pressure, and coalesced stylus samples.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasPointerInput {
    pub phase: crate::app::CanvasPointerPhase,
    pub x: f64,
    pub y: f64,
    pub button: Option<crate::event::PointerButton>,
    pub click_count: u32,
    pub modifiers: crate::event::KeyModifiers,
    pub pressure: Option<f32>,
    pub coalesced_samples: Vec<crate::app::CanvasPointerSample>,
    pub pointer_id: Option<u64>,
    pub tilt: Option<[f32; 2]>,
    /// Explicit pointer kind; `None` infers `Stylus` from a pressure report and
    /// `Mouse` otherwise for backwards compatibility.
    pub kind: Option<crate::app::CanvasPointerKind>,
    pub delta_x: f64,
    pub delta_y: f64,
    pub space_pressed: bool,
    pub locked: bool,
}

impl CanvasPointerInput {
    /// Mouse input with no extra sensor fields (the historical event shape).
    pub fn mouse(
        phase: crate::app::CanvasPointerPhase,
        x: f64,
        y: f64,
        modifiers: crate::event::KeyModifiers,
    ) -> Self {
        Self {
            phase,
            x,
            y,
            button: None,
            click_count: 1,
            modifiers,
            pressure: None,
            coalesced_samples: Vec::new(),
            pointer_id: None,
            tilt: None,
            kind: None,
            delta_x: 0.0,
            delta_y: 0.0,
            space_pressed: false,
            locked: false,
        }
    }
}

/// Per-frame timing breakdown from [`UiTestHarness::render_frame_no_readback`].
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct FrameTimingSample {
    pub layout_ms: f64,
    pub record_ms: f64,
    pub gpu_ms: f64,
    pub total_ms: f64,
}

mod canvas_and_benchmarks;
mod harness_core;
mod harness_pointer_and_keys;
mod harness_state_and_events;
mod harness_text_and_ime;

/// One synthetic interaction in [`UiTestHarness::run_interaction_benchmark`].
/// Coordinates and durations are logical, matching the rest of the harness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HarnessStep {
    /// Hover motion to a point, including app delivery and repaint.
    PointerMove { x: f64, y: f64 },
    /// A full primary click at a point.
    Click { x: f64, y: f64 },
    /// A press, `steps` interpolated moves, and a drop on a draggable source.
    Drag {
        source: ViewId,
        to: (f64, f64),
        steps: u32,
    },
    /// Advance the animation/timer clock (playback and timer-driven updates).
    Advance { by: Duration },
    /// Change the logical viewport (resize path, relayout, repaint).
    Resize { width: u32, height: u32 },
}

/// Frame-time summary from [`UiTestHarness::run_interaction_benchmark`].
///
/// Timings include the interaction dispatch and a real offscreen repaint plus
/// readback for every step. `render_failures` is counted separately so a
/// renderer error can never masquerade as a fast frame.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct InteractionPerfReport {
    pub frames: u32,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    pub dropped_frames: u32,
    pub render_failures: u32,
    /// Frame budget used to classify drops (60 fps by default).
    pub budget_ms: f64,
}

impl InteractionPerfReport {
    /// Whether the measured run stayed within the 60 fps budget.
    pub fn meets_budget(&self) -> bool {
        self.render_failures == 0 && self.dropped_frames == 0 && self.p95_ms <= self.budget_ms
    }
}

/// Failures encountered while building or laying out a headless test view.
#[derive(Debug)]
pub enum UiTestError {
    Build(ViewBuildError),
    Layout(String),
    /// GPU setup, rendering, or readback failed while capturing a snapshot.
    Render(String),
    /// A pixel-level assertion failed (see `pixel_at`, `uniform_rect`,
    /// `distinct_pixel`).
    Assertion(String),
}

mod layout_tree_collect;

/// Diagnostic helper used by overlay instrumentation to walk the retained tree.
#[doc(hidden)]
pub fn collect_layout_tree(
    harness: &UiTestHarness<impl crate::app::App>,
) -> Vec<crate::view::ViewNode> {
    let mut out = Vec::new();
    fn visit(node: &crate::view::ViewNode, out: &mut Vec<crate::view::ViewNode>) {
        out.push(node.clone());
        for child in &node.children {
            visit(child, out);
        }
    }
    visit(&harness.tree().root, &mut out);
    out
}

impl std::fmt::Display for UiTestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Build(error) => write!(formatter, "view build failed: {error}"),
            Self::Layout(error) => write!(formatter, "headless layout failed: {error}"),
            Self::Render(error) => write!(formatter, "headless render failed: {error}"),
            Self::Assertion(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for UiTestError {}

/// A direct child whose computed box exceeds its parent's box.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayoutOverflow {
    pub parent: ViewId,
    pub node: ViewId,
    pub horizontal: bool,
    pub vertical: bool,
    pub overflow_x: f32,
    pub overflow_y: f32,
    /// Nearest action id on the overflowing node, its descendants, or its ancestors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    /// Inspector label (accessible name, text, or placeholder) for the overflow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Widget kind of the identified overflow node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// Absolute layout measurements for a node and its direct parent.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayoutMetrics {
    /// Node rectangle in logical coordinates: `[x, y, width, height]`.
    pub bounds: [f32; 4],
    /// Center point in logical viewport coordinates: `[x, y]`.
    pub center: [f32; 2],
    /// Parent rectangle in logical viewport coordinates, absent for the root.
    pub parent_bounds: Option<[f32; 4]>,
    /// Node-center minus parent-center: `[dx, dy]`; zero means centered.
    pub parent_center_delta: Option<[f32; 2]>,
    /// Nearest enclosing layout container rectangle, ignoring presentation
    /// wrappers such as opacity and padding.
    pub alignment_reference_bounds: Option<[f32; 4]>,
    /// Node-center minus the nearest layout container center: `[dx, dy]`.
    pub alignment_center_delta: Option<[f32; 2]>,
}

impl LayoutMetrics {
    fn finite_tolerance(tolerance: f32) -> f32 {
        if tolerance.is_finite() {
            tolerance.max(0.0)
        } else {
            0.0
        }
    }

    /// Check horizontal centering within a logical-pixel tolerance.
    pub fn is_centered_x(self, tolerance: f32) -> bool {
        self.parent_center_delta
            .is_some_and(|delta| delta[0].abs() <= Self::finite_tolerance(tolerance))
    }

    /// Check vertical centering within a logical-pixel tolerance.
    pub fn is_centered_y(self, tolerance: f32) -> bool {
        self.parent_center_delta
            .is_some_and(|delta| delta[1].abs() <= Self::finite_tolerance(tolerance))
    }

    /// Check centering on both axes within a logical-pixel tolerance.
    pub fn is_centered(self, tolerance: f32) -> bool {
        self.is_centered_x(tolerance) && self.is_centered_y(tolerance)
    }

    /// Check centering against the nearest enclosing layout container rather
    /// than a direct presentation wrapper.
    pub fn is_centered_in_alignment_reference(self, tolerance: f32) -> bool {
        self.alignment_center_delta.is_some_and(|delta| {
            delta[0].abs() <= Self::finite_tolerance(tolerance)
                && delta[1].abs() <= Self::finite_tolerance(tolerance)
        })
    }
}

/// Physical-pixel glyph diagnostics for one plain text node.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextRasterMeasurement {
    pub node: ViewId,
    pub raster_size: [u32; 2],
    pub ink_pixels: u64,
    pub clipped_pixels: u64,
    /// Number of `.notdef` (glyph_id == 0) glyphs shaped for this text node.
    pub missing_glyphs: u64,
    /// Maximum raster overflow past the text image edges, ordered left, top,
    /// right, bottom. `None` means no glyph ink was clipped.
    pub clipped_bounds_px: Option<[u32; 4]>,
    /// Alpha-weighted visible glyph center in physical pixels.
    pub ink_centroid_px: Option<[f32; 2]>,
    /// Glyph center minus raster center; zero means visually centered.
    pub ink_center_delta_px: Option<[f32; 2]>,
    /// Visible glyph center minus its direct parent's center, in logical
    /// pixels. Includes intrinsic alignment and parent padding/placement.
    pub parent_center_delta_px: Option<[f32; 2]>,
}

impl TextRasterMeasurement {
    /// Whether the glyph ink centroid sits near its direct parent's center,
    /// meaning the node is visually centered inside its container.
    pub fn is_centered(&self, tolerance: f32) -> bool {
        self.parent_center_delta_px
            .map(|[dx, dy]| dx.abs() <= tolerance && dy.abs() <= tolerance)
            .unwrap_or(false)
    }
}

/// A node whose painted rectangle is cut by an active clip layer.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PaintClip {
    pub node: ViewId,
    /// Node rectangle in logical coordinates: `[x, y, width, height]`.
    pub bounds: [f32; 4],
    /// Visible rectangle after intersecting every active clip: `[x, y, w, h]`.
    pub visible_bounds: [f32; 4],
}

/// One painted node recorded by the inspector with its painted bounds and
/// the string the renderer drew into the node (empty for non-text nodes).
#[derive(Debug, Clone, serde::Serialize)]
pub struct PaintedNode {
    pub id: ViewId,
    pub bounds: [f32; 4],
    pub label: String,
}

/// Accessibility action to invoke on a node. The variants mirror the
/// subset of accesskit actions that the native window runtime handles for
/// screen readers, so a headless test can drive the same path.
#[derive(Debug, Clone, PartialEq)]
pub enum AccessibilityAction {
    /// Give the node keyboard focus.
    Focus,
    /// Activate the node: press a button, toggle a checkbox, open a select
    /// or confirm a selection item.
    Click,
    /// Increase a slider by one step.
    Increment,
    /// Decrease a slider by one step.
    Decrement,
    /// Replace a text field's contents (read by screen readers as SetValue).
    SetValue(String),
}

fn find_view_node(node: &crate::view::ViewNode, id: ViewId) -> Option<&crate::view::ViewNode> {
    if node.id == id {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_view_node(child, id))
}

fn is_alignment_container(kind: &crate::view::ViewKind) -> bool {
    use crate::view::ViewKind;
    matches!(
        kind,
        ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::ZStack
            | ViewKind::Grid { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::Frame { .. }
            | ViewKind::RelativeFrame { .. }
            | ViewKind::MaxWidth { .. }
            | ViewKind::LayoutLimits { .. }
    )
}

mod visual_capture;

/// Runtime sizing decisions made by a parent-width adaptive grid.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AdaptiveGridMeasurement {
    pub available_width: f32,
    pub columns: usize,
    pub item_width: f32,
    pub used_width: f32,
    pub trailing_space: f32,
    pub exceeds_available_width: bool,
}

/// Deterministic progress for an active retained-widget animation.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AnimationProgress {
    /// Animated property, such as `opacity` or `scale`.
    pub property: &'static str,
    /// Elapsed time from the tween's current start, in milliseconds.
    pub elapsed_ms: u64,
    /// Declared tween duration, in milliseconds.
    pub duration_ms: u64,
    /// Fraction of elapsed time, from 0 to 1.
    pub time_fraction: f32,
    /// Fraction after applying the easing function.
    pub eased_fraction: f32,
    pub easing: crate::view::Easing,
}

impl AnimationProgress {
    /// Builds a progress value from an eased time fraction without a specific
    /// sampled property (used by size tweens whose axes animate separately).
    pub(crate) fn default_eased(easing: crate::view::Easing, time_fraction: f32) -> Self {
        let eased_fraction = crate::view::apply_easing(easing, time_fraction);
        Self {
            property: "size",
            elapsed_ms: 0,
            duration_ms: 0,
            time_fraction,
            eased_fraction,
            easing,
        }
    }
}

/// Layout and clipping information for the current headless view.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HeadlessMeasurementReport {
    pub viewport: [u32; 2],
    pub scale_factor: f32,
    pub nodes: Vec<HeadlessNodeMeasurement>,
    pub overflows: Vec<LayoutOverflow>,
    pub paint_clips: Vec<PaintClip>,
    /// Glyph ink measured against each supported text node's raster bounds.
    pub text_rasters: Vec<TextRasterMeasurement>,
    /// REQ-561: visual-balance warnings derived from the measured boxes.
    pub layout_quality: crate::layout_quality::LayoutQualityReport,
}

/// A single measured node in a headless report.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HeadlessNodeMeasurement {
    pub id: ViewId,
    pub identity: crate::view::NodePath,
    pub kind: String,
    /// Inspector label for a painted node, useful for locating text or controls.
    pub label: Option<String>,
    /// Explicit accessible name, kept separate from the visible label because
    /// controls such as navigation rows may repeat that name in child text.
    pub accessibility_name: Option<String>,
    pub geometry: Option<LayoutMetrics>,
    /// Axis-aligned painted bounds after presentation transforms such as
    /// scale, before clipping.
    pub visual_bounds: Option<[f32; 4]>,
    /// Declared transition timing for a layout or presentation wrapper.
    pub animation: Option<crate::view::AnimationSpec>,
    /// Current eased transition state for this node's own tween.
    pub animation_progress: Option<AnimationProgress>,
    /// Resolved parent-width metrics for adaptive grid nodes. Always `None`
    /// until the adaptive grid widget reaches the shared runtime tree.
    pub adaptive_grid: Option<AdaptiveGridMeasurement>,
    /// REQ-442: modelled typographic baseline Y for text nodes whose size is
    /// known (derived from painted top plus font metrics). `None` for all
    /// other nodes and for text kinds without an explicit size.
    pub text_baseline: Option<f32>,
    /// REQ-561: table-cell text whose painted origin is vertically centred by
    /// the renderer. Its layout box intentionally stays at the row's top edge.
    #[serde(default, skip_serializing)]
    pub paint_centered: bool,
    /// Live entered text for `text_field` / `text_area` nodes when non-empty
    /// (excluding empty placeholders), used by contrast auditing.
    #[serde(default, skip_serializing)]
    pub input_text: Option<String>,
}

mod headless_measure_report;
mod headless_probe;

/// Pixel-level comparison result for two same-sized UI snapshots.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotDiff {
    /// Number of pixels whose largest RGBA-channel delta exceeds the threshold.
    pub changed_pixels: u64,
    pub total_pixels: u64,
    /// Changed-pixel fraction in `[0, 1]`.
    pub changed_ratio: f64,
    /// Bounding rectangle of changed pixels as `[x, y, width, height]`.
    pub bounds: Option<[u32; 4]>,
    /// Heat-map image showing per-pixel maximum channel difference.
    pub image: image::RgbaImage,
}

#[path = "testing/snapshot.rs"]
mod snapshot;
pub(crate) use snapshot::read_snapshot_texture;
pub use snapshot::{compare_snapshots, save_snapshot_png};

/// Contrast-weighted pixel center of a node and its painted descendants.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct VisualMassMeasurement {
    pub node: ViewId,
    /// Untransformed layout bounds in physical pixels: `[x, y, width, height]`.
    pub bounds_px: [i32; 4],
    /// Contrast-weighted center in physical viewport coordinates.
    pub centroid_px: Option<[f32; 2]>,
    /// Pixel center minus the node bounds center; zero means visually centered.
    pub center_delta_px: Option<[f32; 2]>,
    /// Nearest layout container bounds in physical pixels, when available.
    pub alignment_reference_bounds_px: Option<[i32; 4]>,
    /// Pixel center minus the nearest layout container center.
    pub alignment_center_delta_px: Option<[f32; 2]>,
    /// Sum of pixel contrast weights relative to the app's window background.
    pub contrast_mass: f64,
    /// Number of pixels that differ visibly from the window background.
    pub contributing_pixels: u64,
}

fn contrast_weighted_centroid(
    image: &image::RgbaImage,
    bounds: [i64; 4],
    background: [u8; 4],
) -> (Option<[f32; 2]>, f64, u64) {
    let left = bounds[0].clamp(0, i64::from(image.width()));
    let top = bounds[1].clamp(0, i64::from(image.height()));
    let right = bounds[2].clamp(left, i64::from(image.width()));
    let bottom = bounds[3].clamp(top, i64::from(image.height()));
    let mut total_weight = 0.0f64;
    let mut weighted_x = 0.0f64;
    let mut weighted_y = 0.0f64;
    let mut contributing_pixels = 0u64;
    for y in top..bottom {
        for x in left..right {
            let pixel = image.get_pixel(x as u32, y as u32).0;
            let contrast = pixel[..3]
                .iter()
                .zip(&background[..3])
                .map(|(channel, base)| channel.abs_diff(*base) as u32)
                .max()
                .unwrap_or(0);
            if contrast == 0 {
                continue;
            }
            let weight = f64::from(contrast);
            total_weight += weight;
            weighted_x += weight * f64::from(u32::try_from(x).unwrap_or(0));
            weighted_y += weight * f64::from(u32::try_from(y).unwrap_or(0));
            contributing_pixels += 1;
        }
    }
    if total_weight <= 0.0 {
        return (None, 0.0, contributing_pixels);
    }
    (
        Some([
            (weighted_x / total_weight) as f32,
            (weighted_y / total_weight) as f32,
        ]),
        total_weight,
        contributing_pixels,
    )
}

mod a11y_audit;
mod amec_audit;
pub use amec_audit::{
    AmecAuditOptions, AmecAuditReport, InertiaScrollParams, InertiaScrollReport,
    PlaybackProbeReport,
};
mod assertion_helpers;
mod contrast;
mod gpu_probe;
mod visual_snapshot;
pub use visual_snapshot::{
    RenderedSnapshotVerification, UPDATE_VISUAL_BASELINES_ENV, snapshot_sidecar_path,
    verify_rendered_snapshot_png, visual_baselines_update_requested,
};

pub use a11y_audit::{A11yAuditReport, A11yNodeSummary};
pub use contrast::{
    ContrastAuditReport, TextContrastIssue, audit_text_contrast, audit_text_contrast_with_occluded,
    contrast_ratio, occluded_overlay_node_ids,
};
pub use gpu_probe::{GpuProbeReport, probe_headless_wgpu};
pub use headless_probe::{
    headless_probe_requested, parse_coalesced_samples, parse_modifier_schedule_json,
    parse_modifiers_json, parse_pointer_button_name, parse_pointer_kind_name,
    parse_pointer_phase_name, parse_pointer_tilt, parse_snapshot_schedule_json,
    resolve_canvas_bounds_any, resolve_widget_bounds_any, serve_headless_probe_io,
    serve_headless_probe_stdio,
};

#[cfg(test)]
mod tests;

pub use harness_pointer_and_keys::DragStepTrace;
