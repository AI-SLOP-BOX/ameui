//! Headless helpers for exercising native Rust views without opening a window.
//!
//! This is an interaction-test foundation, not a replacement for platform
//! input tests: it currently lays out a view tree and routes synthetic button,
//! text, focus, and slider interactions through the same widget hit-testing
//! and action registry used by the window runtime. Pointer movement can also
//! drive hover visuals without opening a native window.

use std::sync::Arc;
use std::time::{Duration, Instant};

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
    /// The Arc behind `tree`, kept to skip revalidation of unchanged trees.
    shared_tree: Option<Arc<ViewTree>>,
    renderer: WidgetRenderer,
    state_context: StateContext,
    state: ViewStateStore,
    tree: ViewTree,
    actions: ActionRegistry,
    last_focused_text: Option<crate::view::NodePath>,
    animation_time: Instant,
    /// Headless window-focus latch for measuring focus-loss behavior;
    /// the native runtime owns the real latch.
    window_focused: bool,
    /// Latest pending debounced text change per node id: (expiry, value).
    text_change_debounces: std::collections::HashMap<ViewId, (Instant, String)>,
    /// GPU-rendered snapshot reused by `capture_snapshot_with_assets` when no
    /// rebuild has happened between captures; covers the `amec measure`
    /// "unchanged static viewport" case and avoids a full GPU round trip.
    snapshot_cache: Option<SnapshotCacheEntry>,
    snapshot_cache_hits: u64,
    snapshot_renders: u64,
}

struct SnapshotCacheEntry {
    image: image::RgbaImage,
    viewport: Viewport,
    scale_factor: f32,
}

mod part01;
mod part02;
mod part03;
mod part04;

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

mod pb01;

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
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct LayoutOverflow {
    pub parent: ViewId,
    pub node: ViewId,
    pub horizontal: bool,
    pub vertical: bool,
    pub overflow_x: f32,
    pub overflow_y: f32,
}

/// Absolute layout measurements for a node and its direct parent.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct TextRasterMeasurement {
    pub node: ViewId,
    pub raster_size: [u32; 2],
    pub ink_pixels: u64,
    pub clipped_pixels: u64,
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
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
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

mod pc01;

/// Runtime sizing decisions made by a parent-width adaptive grid.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct AdaptiveGridMeasurement {
    pub available_width: f32,
    pub columns: usize,
    pub item_width: f32,
    pub used_width: f32,
    pub trailing_space: f32,
    pub exceeds_available_width: bool,
}

/// Deterministic progress for an active retained-widget animation.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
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
}

mod pd01;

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

mod pe01;

#[cfg(test)]
mod tests {
    #![allow(unused_imports)]
    use super::*;

    #[test]
    fn search_box_arrows_drive_list_selection_with_search_focus_kept() {
        struct SearchApp;
        impl crate::app::App for SearchApp {
            fn view(&mut self) -> View {
                View::VStack(vec![
                    View::TextField(crate::view::TextFieldView::new("", "Search")),
                    View::selection_item(
                        View::Text("Alpha".to_owned()),
                        "jobs",
                        "a",
                        "jobs.select",
                        false,
                    ),
                    View::selection_item(
                        View::Text("Beta".to_owned()),
                        "jobs",
                        "b",
                        "jobs.select",
                        false,
                    ),
                ])
            }
        }
        let mut harness = UiTestHarness::new(
            SearchApp,
            crate::app::Viewport {
                width: 360,
                height: 240,
            },
        )
        .unwrap();
        let field = harness
            .find_text_field("Search")
            .expect("search field exists");
        // `text_field_bounds` are physical bounds; click the center to focus.
        let [x, y, w, h] = harness
            .renderer
            .text_field_bounds(field)
            .expect("field bounds exist");
        let center = (
            f64::from(x) + f64::from(w) / 2.0,
            f64::from(y) + f64::from(h) / 2.0,
        );
        assert!(
            harness.focus_at(center.0, center.1),
            "search field takes focus"
        );
        assert_eq!(harness.renderer.focused_text_field_id(), Some(field));

        // ArrowDown from the focused search box moves selection onto the first row.
        assert!(
            harness
                .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                .unwrap()
        );
        let row_a = harness
            .renderer
            .focused_button_id()
            .expect("selection focus moved onto Alpha");
        assert_eq!(harness.renderer.focused_text_field_id(), Some(field));

        // ArrowDown again moves onto Beta.
        assert!(
            harness
                .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                .unwrap()
        );
        let row_b = harness
            .renderer
            .focused_button_id()
            .expect("selection focus moved onto Beta");
        assert_ne!(row_a, row_b);
        assert_eq!(harness.renderer.focused_text_field_id(), Some(field));

        // ArrowUp wraps back to Alpha.
        assert!(
            harness
                .press_key("Named(ArrowUp)", crate::event::KeyModifiers::default())
                .unwrap()
        );
        assert_eq!(harness.renderer.focused_button_id(), Some(row_a));
        assert_eq!(harness.renderer.focused_text_field_id(), Some(field));
    }

    #[test]
    fn harness_invokes_hit_area_action_like_a_button() {
        let source = r#"
app HitAreaApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state saved: Bool = false;
  action save { saved = true; }
  view {
    VStack(spacing: 8) {
      HitArea("Save project", action: save) {
        Caption("Click to save")
      }
    }
  }
}
"#;
        let runtime = crate::lang::compile("hit_area_app.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        let nodes = harness.painted_nodes().expect("painted");
        let caption = nodes
            .iter()
            .find(|node| node.label.contains("Click to save"))
            .expect("caption painted");
        let [x, y, w, h] = caption.bounds;
        let clicked = harness
            .click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0)
            .unwrap_or(false);
        assert!(clicked, "hit area registers a click at its center");
        assert_eq!(harness.state_json("saved"), Some(serde_json::json!(true)));
    }

    #[test]
    fn harness_press_key_toggles_ame_shortcut_declared_in_source() {
        let source = r#"
app ShortcutToggleApp {
  window { title: "ShortcutToggleApp" size: 400, 300 min_size: 320, 200 }
  state show_palette: Bool = true;
  action toggle_palette { show_palette = !show_palette; }
  shortcut Primary "Y" action toggle_palette;
  view {
    Padding(20) { VStack(spacing: 8) { Text("palette") } }
  }
}
"#;
        let runtime = crate::lang::compile("shortcut_toggle.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        let mut modifiers = crate::event::KeyModifiers::default();
        #[cfg(target_os = "macos")]
        {
            modifiers.super_key = true;
        }
        #[cfg(not(target_os = "macos"))]
        {
            modifiers.control = true;
        }
        let handled = harness.press_key("y", modifiers);
        assert!(handled.unwrap_or(false));
        assert_eq!(
            harness.state_json("show_palette"),
            Some(serde_json::json!(false))
        );
        let mut modifiers = crate::event::KeyModifiers::default();
        #[cfg(target_os = "macos")]
        {
            modifiers.super_key = true;
        }
        #[cfg(not(target_os = "macos"))]
        {
            modifiers.control = true;
        }
        let handled = harness.press_key("y", modifiers);
        assert!(handled.unwrap_or(false));
        assert_eq!(
            harness.state_json("show_palette"),
            Some(serde_json::json!(true))
        );
    }

    #[test]
    fn harness_open_editor_button_flips_conditional_branch() {
        let source = include_str!("../examples/click_latency_repro.ame");
        let runtime = crate::lang::compile("click_latency_repro.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 960,
                height: 640,
            },
        )
        .expect("harness builds");
        // Initial page renders the Home branch with the Open Editor button.
        let home_nodes = harness.painted_nodes().expect("painted");
        let open_editor = home_nodes
            .iter()
            .find(|node| node.label == "Open Editor")
            .expect("open editor button painted");
        let [x, y, w, h] = open_editor.bounds;
        let clicked = harness
            .click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0)
            .unwrap_or(false);
        assert!(clicked, "click reaches the Open Editor button");
        assert_eq!(
            harness.state_json("editor_page"),
            Some(serde_json::json!(true)),
            "action flips the editor_page binding",
        );
        // The rebuilt tree renders the Editor branch instead of Home.
        let editor_nodes = harness.painted_nodes().expect("painted");
        assert!(
            editor_nodes.iter().any(|node| node.label == "Back Home"),
            "Editor branch mounts after the click",
        );
        assert!(
            !editor_nodes.iter().any(|node| node.label == "Open Editor"),
            "Home branch is no longer painted",
        );
    }

    #[test]
    fn harness_per_node_presence_retains_ghost_when_app_gate_off() {
        let source = r#"
app PerNodePresenceApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state show: Bool = true;
  action toggle { show = !show; }
  view {
    If(show) { AnimatedVisibility { Button("Ghost", action: toggle) } }
  }
}
"#;
        let runtime = crate::lang::compile("per_node_presence.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 200,
            },
        )
        .expect("harness builds");
        assert_eq!(harness.presence_record_count(), 0);
        let nodes = harness.painted_nodes().expect("painted");
        let ghost = nodes
            .iter()
            .find(|node| node.label == "Ghost")
            .expect("animated-visibility button paints");
        let [x, y, w, h] = ghost.bounds;
        let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
        assert_eq!(
            harness.presence_record_count(),
            1,
            "the AnimatedVisibility branch is retained as a ghost"
        );
    }

    #[test]
    fn harness_per_node_presence_does_not_retain_unmarked_branch_when_app_gate_off() {
        let source = r#"
app PerNodePresenceUnmarkedApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state show: Bool = true;
  action toggle { show = !show; }
  view {
    If(show) { Button("Snap", action: toggle) }
  }
}
"#;
        let runtime =
            crate::lang::compile("per_node_presence_unmarked.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 200,
            },
        )
        .expect("harness builds");
        let nodes = harness.painted_nodes().expect("painted");
        let snap = nodes
            .iter()
            .find(|node| node.label == "Snap")
            .expect("button paints");
        let [x, y, w, h] = snap.bounds;
        let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
        assert_eq!(
            harness.presence_record_count(),
            0,
            "an unmarked disappearing branch exits immediately"
        );
    }

    #[test]
    fn harness_exit_retention_retains_vanishing_branch_ghost() {
        let source = r#"
app ExitRetentionApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state show: Bool = true;
  action toggle { show = !show; }
  accessibility { exit_retention: true }
  view {
    If(show) { Button("Ghost", action: toggle) }
  }
}
"#;
        let runtime = crate::lang::compile("exit_retention.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 200,
            },
        )
        .expect("harness builds");
        assert_eq!(harness.presence_record_count(), 0);
        // Find the ghost button and click it: the If branch vanishes and the
        // renderer must retain it as an exit-presence ghost.
        let nodes = harness.painted_nodes().expect("painted");
        let ghost = nodes
            .iter()
            .find(|node| node.label.contains("Ghost"))
            .expect("ghost button paints");
        let [x, y, w, h] = ghost.bounds;
        let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
        assert_eq!(
            harness.presence_record_count(),
            1,
            "the vanishing If branch is retained as a ghost"
        );
    }

    #[test]
    fn notification_chips_toggle_via_keyboard_arrows_and_enter() {
        let source = r#"
app ToastHarness {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  state count: Int = 0;
  action increment { count = count + 1; }
  view {
    Button("Bump", action: increment).toast(on_success: "Bumped")
  }
}
"#;
        let runtime = crate::lang::compile("toast_keyboard.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        // Push a failure toast so the inbox is non-empty, then open the panel.
        let _ = harness.click_at(60.0, 60.0);
        let pill_x = 400.0 - 12.0 - 48.0;
        let pill_y = 12.0 + 10.0;
        let _ = harness.click_at(pill_x, pill_y);
        assert!(harness.notification_center_open());
        assert_eq!(harness.notification_tone_filter_mask(), 0b1111);
        assert_eq!(harness.notification_chip_focus(), None);
        // Focus order follows paint order: Clear all, Read all, All, Info, ...
        // Press Right to walk past the header into the chips row.
        for _ in 0..3 {
            assert!(
                harness
                    .press_key("Named(ArrowRight)", crate::event::KeyModifiers::default())
                    .unwrap_or(false)
            );
        }
        assert_eq!(
            harness.notification_panel_focus_item(),
            Some(crate::widgets::toast_overlay::NotificationFocusItem::Chip(
                0
            )),
            "focus lands on the All chip after navigating the header"
        );
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(harness.notification_tone_filter_mask(), 0b1111);
        // Cycle to the Info chip (index 1) and toggle it off.
        assert!(
            harness
                .press_key("Named(ArrowRight)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(harness.notification_chip_focus(), Some(1));
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(harness.notification_tone_filter_mask(), 0b1110);
        // Enter toggles the same chip back on.
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(harness.notification_tone_filter_mask(), 0b1111);
        // Escape closes the panel and clears chip focus.
        assert!(
            harness
                .press_key("Named(Escape)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert!(!harness.notification_center_open());
        assert!(harness.notification_chip_focus().is_none());
    }

    #[test]
    fn cancel_pill_activates_via_keyboard_focus_and_enter() {
        let source = r#"
app CancelKeyboard {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  bind counter: Int = 9223372036854775807;
  action boom { counter = counter + 1; }
  action abort { counter = -1; }
  action refresh { counter = 0; }
  view {
    Button("Save", action: boom, tone: primary).toast(on_failure: "Save failed", priority: high, retry: refresh, cancel: abort)
  }
}
"#;
        let runtime = crate::lang::compile("cancel_keyboard.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        let _ = harness.click_at(60.0, 60.0);
        let pill_x = 400.0 - 12.0 - 48.0;
        let pill_y = 12.0 + 10.0;
        let _ = harness.click_at(pill_x, pill_y);
        assert!(harness.notification_center_open());
        // Walk until focus lands on the Cancel pill.
        let mut cancel_found = false;
        for _ in 0..16 {
            assert!(
                harness
                    .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                    .unwrap_or(false)
            );
            if harness.notification_panel_focus_item()
                == Some(crate::widgets::toast_overlay::NotificationFocusItem::Cancel(0))
            {
                cancel_found = true;
                break;
            }
        }
        assert!(cancel_found, "keyboard navigation reaches the Cancel pill");
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(
            harness.state_json("counter"),
            Some(serde_json::json!(-1)),
            "the Cancel pill re-dispatches the abort action"
        );
    }

    #[test]
    fn retry_pill_activates_via_keyboard_focus_and_enter() {
        let source = r#"
app RetryKeyboard {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  theme dark;
  bind counter: Int = 9223372036854775807;
  action boom { counter = counter + 1; }
  action refresh { counter = 0; }
  view {
    Button("Save", action: boom, tone: primary).toast(on_failure: "Save failed", priority: high, retry: refresh)
  }
}
"#;
        let runtime = crate::lang::compile("retry_keyboard.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        // Fire the failing action — the .toast(retry: refresh) proposal must
        // become an Error toast with a Retry pill in the inbox.
        let _ = harness.click_at(60.0, 60.0);
        let pill_x = 400.0 - 12.0 - 48.0;
        let pill_y = 12.0 + 10.0;
        let _ = harness.click_at(pill_x, pill_y);
        assert!(harness.notification_center_open());
        assert_eq!(harness.notification_panel_focus_item(), None);
        // Walk the panel focus order with Down and find the Retry pill.
        let mut retry_found = false;
        for _ in 0..16 {
            assert!(
                harness
                    .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
                    .unwrap_or(false)
            );
            if harness.notification_panel_focus_item()
                == Some(crate::widgets::toast_overlay::NotificationFocusItem::Retry(
                    0,
                ))
            {
                retry_found = true;
                break;
            }
        }
        assert!(retry_found, "keyboard navigation reaches the Retry pill");
        // Pressing Enter re-dispatches the named retry action (refresh).
        assert!(
            harness
                .press_key("Named(Enter)", crate::event::KeyModifiers::default())
                .unwrap_or(false)
        );
        assert_eq!(
            harness.state_json("counter"),
            Some(serde_json::json!(0)),
            "the Retry pill re-invokes the named action"
        );
    }

    #[test]
    fn harness_ime_commit_updates_binding_and_keeps_text() {
        let source = r#"
app ImeCommitApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  bind text: String = "";
  view {
    Padding(12) { TextField(text, "placeholder") }
  }
}
"#;
        let runtime = crate::lang::compile("ime_commit_app.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        // The text field binds its value through the implicit binding action;
        // a real host writes the committed text back into the binding after
        // AmeEvent::TextFieldChanged fires.
        let nodes = harness.painted_nodes().expect("painted");
        let field = nodes
            .iter()
            .find(|node| node.label.contains("placeholder"))
            .expect("a text field paints its placeholder label");
        let [x, y, w, h] = field.bounds;
        // Clicking a text field does not activate a control, but the paint
        // path moves keyboard focus to the field bounds.
        let _ = harness.click_at(x as f64 + w as f64 / 2.0, y as f64 + h as f64 / 2.0);
        assert!(
            harness
                .ime_preedit("にほ".to_owned(), Some((0, "にほ".len())))
                .unwrap_or(false),
            "preedit is accepted while focused"
        );
        assert_eq!(harness.state_json("text"), Some(serde_json::json!("")));
        assert!(
            harness.ime_commit("日本").unwrap_or(false),
            "commit inserts the committed text"
        );
        assert_eq!(
            harness.state_json("text"),
            Some(serde_json::json!("日本")),
            "the binding must carry the committed text, not an empty string"
        );
    }

    #[test]
    fn harness_opens_notification_center_via_pill_click() {
        let source = r#"
app ToastHarness {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  state count: Int = 0;
  action increment { count = count + 1; }
  view {
    Button("Bump", action: increment).toast(on_success: "Bumped")
  }
}
"#;
        let runtime = crate::lang::compile("toast_harness.ame", source).expect("compiles");
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness builds");
        // Click the bump button to fire the toast.
        let _ = harness.click_at(60.0, 60.0);
        // The harness paints through the drain path; open the inbox via the
        // INBOX pill at the top-right corner of the viewport.
        let pill_x = 400.0 - 12.0 - 48.0;
        let pill_y = 12.0 + 10.0;
        let _ = harness.click_at(pill_x, pill_y);
        assert!(
            harness.notification_center_open(),
            "clicking the INBOX pill opens the panel"
        );
        assert!(harness.notification_history_len() >= 1);
    }

    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn debounce_ms_keyword_on_textfield_compiles_through_ame() {
        let source = include_str!("../examples/search_debounce.ame");
        let runtime = crate::lang::compile("search_debounce.ame", source).expect("compiles");
        use crate::app::Viewport;
        let harness = crate::testing::UiTestHarness::new(
            runtime,
            Viewport {
                width: 480,
                height: 320,
            },
        )
        .expect("harness builds");
        let tree = harness.tree();
        fn find_text_field(node: &crate::view::ViewNode) -> Option<&crate::view::ViewKind> {
            if matches!(node.kind, crate::view::ViewKind::TextField { .. }) {
                return Some(&node.kind);
            }
            node.children.iter().find_map(find_text_field)
        }
        let kind = find_text_field(&tree.root).expect("text field present");
        let crate::view::ViewKind::TextField { debounce_ms, .. } = kind else {
            panic!("expected text_field kind");
        };
        assert_eq!(*debounce_ms, Some(200));
    }

    #[test]
    fn debounced_search_flushes_after_quiet_window_elapsed() {
        use crate::app::Viewport;
        use crate::view::{TextFieldView, View};

        struct SearchApp(Rc<RefCell<Vec<String>>>);
        impl crate::app::App for SearchApp {
            fn view(&mut self) -> View {
                View::VStack(vec![View::TextField(
                    TextFieldView::new("", "Search")
                        .change_action_id("query_changed")
                        .with_debounce_ms(200),
                )])
            }
            fn on_event(&mut self, event: &crate::event::AmeEvent) {
                if let crate::event::AmeEvent::ActionInvoked {
                    action_id, value, ..
                } = event
                    && action_id == "query_changed"
                    && let Some(crate::event::ActionValue::Text(text)) = value
                {
                    self.0.borrow_mut().push(text.clone());
                }
            }
        }

        let hits = Rc::new(RefCell::new(Vec::<String>::new()));
        let mut harness = UiTestHarness::new(
            SearchApp(Rc::clone(&hits)),
            Viewport {
                width: 400,
                height: 160,
            },
        )
        .expect("harness builds");
        // Type `ab` in quick succession — both insert_text events coalesce.
        harness
            .type_text_in_field("Search", "ab")
            .expect("focus + type");
        let hits_now = hits.borrow();
        assert_eq!(hits_now.len(), 0, "debounce must not have fired yet");
        drop(hits_now);
        let mut fired = 0;
        // Let the debounce window elapse and flush once.
        for _ in 0..3 {
            fired += harness.flush_earliest_text_change_debounce();
        }
        assert_eq!(fired, 1, "exactly one dispatch fires for the quiet window");
        let hits_now = hits.borrow();
        assert_eq!(hits_now.len(), 1, "exactly one action invoked after quiet");
        assert_eq!(hits_now[0], "ab");
    }

    #[test]
    fn debounce_ms_lowering_on_textfield_reaches_the_wire_tree() {
        use crate::app::Viewport;
        use crate::view::{TextFieldView, View};

        struct ProbeApp;
        impl crate::app::App for ProbeApp {
            fn view(&mut self) -> View {
                View::VStack(vec![View::TextField(
                    TextFieldView::new("", "Search")
                        .change_action_id("q")
                        .with_debounce_ms(1500),
                )])
            }
        }

        let mut harness = UiTestHarness::new(
            ProbeApp,
            Viewport {
                width: 320,
                height: 120,
            },
        )
        .expect("harness builds");
        let id = harness.find_text_field("Search").expect("field must exist");
        let tree = harness.tree();
        let node = tree.node(id).expect("field node lookup");
        let crate::view::ViewKind::TextField { debounce_ms, .. } = &node.kind else {
            panic!("node must be a text_field");
        };
        assert_eq!(*debounce_ms, Some(1500));
        // harness debug accesses: the invalidation path persists the wire payload
        let json = serde_json::to_value(tree).unwrap();
        assert_eq!(
            json["root"]["children"][0]["kind"]["value"]["debounce_ms"],
            1500
        );
        // Advance and flush to exercise take path once more
        harness.flush_debounced_text_changes();
    }

    #[test]
    fn named_custom_cursor_under_region_is_reported_by_harness() {
        let source = r#"
app CursorApp {
  window { title: "Cursor" size: 320, 240 min_size: 240, 160 }
  bind query: String = "";
  action noop {}
  view {
    VStack(spacing: 8) { Padding(16) { TextField(query, "Search", action: noop).cursor("pencil") } }
  }
}
"#;
        let runtime = crate::lang::compile("cursor_probe.ame", source).expect("compiles");
        let mut harness = UiTestHarness::new(
            runtime,
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .expect("harness builds");
        let field = harness.find_text_field("Search").expect("field must exist");
        let bounds = harness
            .text_field_bounds(field)
            .expect("field bounds must exist");
        let [x, y, w, h] = bounds;
        let inside = harness.cursor_icon_at(x + w / 2.0, y + h / 2.0);
        assert_eq!(inside, "custom:pencil");
        let outside = harness.cursor_icon_at(0.0, 0.0);
        assert_ne!(outside, "custom:pencil");
    }

    #[test]
    fn named_custom_cursor_inner_region_wins_over_outer() {
        let source = r#"
app CursorApp {
  window { title: "Cursor" size: 320, 240 min_size: 240, 160 }
  view {
    VStack(spacing: 8) {
      Padding(16) {
        Text("outer").cursor("outer")
        Padding(16) {
          Text("inner").cursor("inner")
        }
      }
    }
  }
}
"#;
        let runtime = crate::lang::compile("cursor_inner_outer.ame", source).expect("compiles");
        let mut harness = UiTestHarness::new(
            runtime,
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .expect("harness builds");
        let nodes = harness.painted_nodes().expect("nodes must paint");
        let outer_text = nodes
            .iter()
            .find(|node| node.label == "outer")
            .expect("outer text must be present");
        let inner_text = nodes
            .iter()
            .find(|node| node.label == "inner")
            .expect("inner text must be present");
        let outer_bounds = outer_text.bounds;
        let inner_bounds = inner_text.bounds;
        let center = |b: [f32; 4]| {
            (
                f64::from(b[0]) + f64::from(b[2]) * 0.5,
                f64::from(b[1]) + f64::from(b[3]) * 0.5,
            )
        };
        let (ox, oy) = center(outer_bounds);
        let (ix, iy) = center(inner_bounds);
        assert_eq!(harness.cursor_icon_at(ix, iy), "custom:inner");
        assert_eq!(harness.cursor_icon_at(ox, oy), "custom:outer")
    }

    #[test]
    fn accessibility_action_click_activates_the_button_like_the_native_runtime() {
        use crate::app::Viewport;
        use crate::view::{ButtonView, View};

        struct ClickApp(Rc<RefCell<Vec<String>>>);
        impl crate::app::App for ClickApp {
            fn view(&mut self) -> View {
                View::Button(ButtonView::new("Press me").action_id("press"))
            }

            fn on_event(&mut self, event: &crate::event::AmeEvent) {
                if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
                    self.0.borrow_mut().push(action_id.clone());
                }
            }
        }

        let events = Rc::new(RefCell::new(Vec::new()));
        let mut harness = UiTestHarness::new(
            ClickApp(Rc::clone(&events)),
            Viewport {
                width: 320,
                height: 200,
            },
        )
        .expect("harness must build");
        let button = harness.find_button("Press me").expect("button must exist");
        let invoked = harness
            .invoke_accessibility_action(button, AccessibilityAction::Click)
            .expect("invoke must not fail");
        assert!(invoked);
        assert_eq!(events.borrow().as_slice(), ["press"]);
    }

    #[test]
    fn accessibility_action_click_activates_the_accessible_hit_area() {
        use crate::app::Viewport;
        use crate::testing::AccessibilityAction;
        use crate::view::{AccessibilityRole, View};

        struct HitAreaApp(Rc<RefCell<Vec<String>>>);
        impl crate::app::App for HitAreaApp {
            fn view(&mut self) -> View {
                View::accessible_hit_area(
                    View::Text("Open".to_owned()).frame(Some(160), Some(48)),
                    AccessibilityRole::Button,
                    "Open",
                    "open_item",
                )
            }

            fn on_event(&mut self, event: &crate::event::AmeEvent) {
                if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
                    self.0.borrow_mut().push(action_id.clone());
                }
            }
        }

        let events = Rc::new(RefCell::new(Vec::new()));
        let mut harness = UiTestHarness::new(
            HitAreaApp(Rc::clone(&events)),
            Viewport {
                width: 320,
                height: 200,
            },
        )
        .expect("harness must build");
        fn find_hit_area(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
            match &node.kind {
                crate::view::ViewKind::AccessibleHitArea { .. } => Some(node.id),
                _ => node.children.iter().find_map(find_hit_area),
            }
        }
        let hit_area = find_hit_area(&harness.tree().root).expect("hit area must exist");
        let invoked = harness
            .invoke_accessibility_action(hit_area, AccessibilityAction::Click)
            .expect("invoke must not fail");
        assert!(invoked, "invoke must report success");
        assert_eq!(events.borrow().as_slice(), ["open_item"]);
    }

    #[test]
    fn accessibility_action_rejects_mismatched_node_kinds() {
        use crate::app::Viewport;
        use crate::view::{ButtonView, View};

        struct KindApp;
        impl crate::app::App for KindApp {
            fn view(&mut self) -> View {
                View::Button(ButtonView::new("Press me"))
            }
        }

        let mut harness = UiTestHarness::new(
            KindApp,
            Viewport {
                width: 320,
                height: 200,
            },
        )
        .expect("harness must build");
        let button = harness.find_button("Press me").expect("button must exist");
        let invoked = harness
            .invoke_accessibility_action(button, AccessibilityAction::SetValue("nope".to_owned()))
            .expect("invoke must not fail");
        assert!(!invoked);
    }

    #[test]
    fn accessibility_action_set_value_replaces_a_text_field() {
        use crate::app::Viewport;
        use crate::view::{TextFieldView, View};

        struct TextApp(Rc<RefCell<Vec<String>>>);
        impl crate::app::App for TextApp {
            fn view(&mut self) -> View {
                let events = Rc::clone(&self.0);
                View::TextField(TextFieldView::new("alpha", "hint").on_change(move |text| {
                    events.borrow_mut().push(text);
                }))
            }
        }

        let events = Rc::new(RefCell::new(Vec::new()));
        let mut harness = UiTestHarness::new(
            TextApp(Rc::clone(&events)),
            Viewport {
                width: 320,
                height: 200,
            },
        )
        .expect("harness must build");
        fn find_text_field(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
            if matches!(node.kind, crate::view::ViewKind::TextField { .. }) {
                return Some(node.id);
            }
            node.children.iter().find_map(find_text_field)
        }
        let text = find_text_field(&harness.tree().root).expect("text field must exist");
        let invoked = harness
            .invoke_accessibility_action(text, AccessibilityAction::SetValue("beta".to_owned()))
            .expect("invoke must not fail");
        assert!(invoked);
        assert_eq!(events.borrow().as_slice(), ["beta"]);
    }

    #[test]
    fn pixel_helpers_read_back_the_committed_frame() {
        use crate::app::Viewport;
        use crate::view::View;

        struct SolidApp;
        impl crate::app::App for SolidApp {
            fn view(&mut self) -> View {
                crate::view::Svg(
                    "<svg xmlns='http://www.w3.org/2000/svg' width='64' height='48'><rect width='64' height='48' fill='#FF0000'/></svg>"
                        .to_owned(),
                    64,
                    48,
                )
            }
        }

        let mut harness = UiTestHarness::new(
            SolidApp,
            Viewport {
                width: 64,
                height: 48,
            },
        )
        .expect("harness must build");
        harness
            .set_full_bleed(true)
            .expect("full bleed must enable");
        assert_eq!(
            harness.pixel_at(32.0, 24.0).expect("pixel must read"),
            [255, 0, 0, 255]
        );
        assert_eq!(
            harness
                .uniform_rect(0.0, 0.0, 64.0, 48.0)
                .expect("red rect must be uniform"),
            [255, 0, 0, 255]
        );
        // Same-color samples are rejected, different ones accepted.
        assert!(harness.distinct_pixel((1.0, 1.0), (32.0, 24.0)).is_err());
    }

    #[test]
    fn pixel_helpers_report_mismatches() {
        use crate::app::Viewport;
        use crate::view::View;

        struct HalvesApp;
        impl crate::app::App for HalvesApp {
            fn view(&mut self) -> View {
                crate::view::Svg(
                    "<svg xmlns='http://www.w3.org/2000/svg' width='64' height='48'><rect width='32' height='48' fill='#FF0000'/><rect x='32' width='32' height='48' fill='#0000FF'/></svg>"
                        .to_owned(),
                    64,
                    48,
                )
            }
        }

        let mut harness = UiTestHarness::new(
            HalvesApp,
            Viewport {
                width: 64,
                height: 48,
            },
        )
        .expect("harness must build");
        harness
            .set_full_bleed(true)
            .expect("full bleed must enable");
        harness
            .uniform_rect(0.0, 0.0, 64.0, 48.0)
            .expect_err("mixed rect must not be uniform");
        harness
            .distinct_pixel((1.0, 24.0), (33.0, 24.0))
            .expect("red vs blue halves must differ");
        assert_eq!(
            harness.pixel_at(1.0, 24.0).expect("pixel must read"),
            [255, 0, 0, 255]
        );
        assert_eq!(
            harness.pixel_at(33.0, 24.0).expect("pixel must read"),
            [0, 0, 255, 255]
        );
    }

    #[test]
    fn painted_nodes_reports_labels_and_rects_for_settled_builds() {
        let viewport = crate::app::Viewport {
            width: 800,
            height: 600,
        };
        let app = ViewPreviewApp {
            make_view: || crate::view::View::Text("HEADLESS_PROBE_TARGET".to_owned()),
        };
        let mut harness = UiTestHarness::new(app, viewport).expect("harness must build");
        let nodes = harness.painted_nodes().expect("painted nodes must report");
        assert!(
            nodes
                .iter()
                .any(|node| node.label.contains("HEADLESS_PROBE_TARGET"))
        );
        assert!(nodes.iter().all(|node| node.bounds[2] > 0.0));
        assert!(nodes.iter().all(|node| node.bounds[3] > 0.0));
    }
}

#[test]
fn harness_ime_round_trip_in_rtl_text_preserves_binding() {
    let source = r#"
app ImeRtlApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  bind arabic: String = "";
  view {
    Padding(12) { TextField(arabic, "arabic") }
  }
}
"#;
    let runtime = crate::lang::compile("ime_rtl_app.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    let nodes = harness.painted_nodes().expect("painted");
    let field = nodes
        .iter()
        .find(|node| node.label.contains("arabic"))
        .expect("text field paints its placeholder label");
    let [x, y, w, h] = field.bounds;
    let _ = harness.click_at(
        f64::from(x) + f64::from(w) / 2.0,
        f64::from(y) + f64::from(h) / 2.0,
    );
    let preedit = "مرحبا".to_owned();
    let preedit_range = (0, preedit.len());
    assert!(
        harness
            .ime_preedit(preedit, Some(preedit_range))
            .unwrap_or(false),
        "preedit is accepted on an empty RTL field"
    );
    assert_eq!(harness.state_json("arabic"), Some(serde_json::json!("")));
    assert!(harness.ime_commit("مرحبا").unwrap_or(false));
    assert_eq!(
        harness.state_json("arabic"),
        Some(serde_json::json!("مرحبا")),
        "binding must carry the committed Arabic text"
    );
}

#[test]
fn harness_ime_round_trip_in_mixed_latin_and_rtl_text_preserves_binding() {
    let source = r#"
app ImeMixedApp {
  window { title: "T" size: 400, 300 min_size: 300, 200 }
  bind display: String = "";
  view {
    Padding(12) { TextField(display, "display") }
  }
}
"#;
    let runtime = crate::lang::compile("ime_mixed_app.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    let nodes = harness.painted_nodes().expect("painted");
    let field = nodes
        .iter()
        .find(|node| node.label.contains("display"))
        .expect("text field paints its placeholder label");
    let [x, y, w, h] = field.bounds;
    let _ = harness.click_at(
        f64::from(x) + f64::from(w) / 2.0,
        f64::from(y) + f64::from(h) / 2.0,
    );
    let preedit = "Name: مريم".to_owned();
    assert!(
        harness
            .ime_preedit(preedit, Some((0, "Name: مريم".len())))
            .unwrap_or(false),
        "preedit accepted for mixed-language string"
    );
    assert_eq!(harness.state_json("display"), Some(serde_json::json!("")));
    assert!(harness.ime_commit("Name: مريم").unwrap_or(false));
    assert_eq!(
        harness.state_json("display"),
        Some(serde_json::json!("Name: مريم")),
        "binding preserves the mixed-language committed string verbatim"
    );
}
#[test]
fn palette_search_accepts_type_and_ime_as_measure_target() {
    let source = r#"
app PaletteProbe {
  window { title: "P" size: 400, 300 min_size: 300, 200 }
  action run_command;
  view {
    CommandPalette(action: run_command, placeholder: "search commands") {
      Command("a", "Alpha")
      Command("b", "Beta")
    }
  }
}
"#;
    let runtime = crate::lang::compile("palette_probe.ame", source).expect("compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");

    // `amec measure --type "search commands=..."` resolves the palette
    // search row by placeholder (REQ-404).
    assert!(
        harness
            .type_text_in_field("search commands", "タイムライン")
            .expect("type dispatches"),
        "palette accepts supplied text"
    );
    let (_, query) = harness
        .renderer
        .focused_palette_query(&mut harness.state)
        .expect("palette focused with a query");
    assert_eq!(query, "タイムライン");

    // IME preedit + commit also route into the palette query.
    assert!(
        harness
            .ime_preedit("予定".to_owned(), Some((0, 2)))
            .expect("preedit dispatches")
    );
    assert!(harness.ime_commit("予定").expect("commit dispatches"));
    let (_, query) = harness
        .renderer
        .focused_palette_query(&mut harness.state)
        .expect("palette focused after commit");
    assert!(
        query.contains("予定"),
        "IME commit lands in palette query: {query}"
    );
}
