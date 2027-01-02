//! Declarative UI tree primitives.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

pub use crate::lang::{MaterialKind, MaterialSpec};
use crate::state::StateId;

pub(super) const MAX_VIEW_TREE_DEPTH: usize = 256;
pub(super) const MAX_VIEW_TREE_NODES: usize = 100_000;

fn is_false(value: &bool) -> bool {
    !value
}

fn is_default_ruler_height(value: &u32) -> bool {
    *value == DEFAULT_TIMELINE_RULER_HEIGHT
}

/// Omitted ruler height default, matching the skip predicate and schema range.
fn default_timeline_ruler_height() -> u32 {
    DEFAULT_TIMELINE_RULER_HEIGHT
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

fn is_default_axis(value: &TimelineTimeAxis) -> bool {
    matches!(value, TimelineTimeAxis::Seconds)
}

// The builder consumes this private sentinel and serializes a normal height
// plus `auto_height`, keeping the special overlay behavior explicit on the wire.
pub(crate) const OVERLAY_AUTO_SCROLL_HEIGHT: u32 = u32::MAX;

#[path = "view/tree_types.rs"]
mod tree_types;
pub use tree_types::*;

/// A small declarative view description that can be converted into a shared tree.
/// Opt-in scroll observation bindings/action for `ScrollView` and `HorizontalScrollView` (#1223).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollObserver {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_binding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_offset_binding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport_binding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_end_binding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_scroll: Option<String>,
}

impl ScrollObserver {
    pub fn is_empty(&self) -> bool {
        self.offset_binding.is_none()
            && self.max_offset_binding.is_none()
            && self.viewport_binding.is_none()
            && self.at_end_binding.is_none()
            && self.on_scroll.is_none()
    }
}

pub enum View {
    Tracked {
        view: Box<View>,
        dependencies: Vec<StateId>,
    },
    Accessible {
        child: Box<View>,
        properties: AccessibilityProperties,
    },
    WithModifiers {
        child: Box<View>,
        modifiers: ModifierBag,
    },
    /// Invisible hit target on top of a child subtree: registers it in hit
    /// testing and the accessibility tree without painting any material of
    /// its own. Combine with visible children for icon-only aliases.
    AccessibleHitArea {
        child: Box<View>,
        role: AccessibilityRole,
        name: String,
        action_id: Option<String>,
    },
    DragSource {
        action_id: String,
        payload: String,
        child: Box<View>,
    },
    DropTarget {
        action_id: String,
        accepts: Vec<DropAccept>,
        preview: DropPreview,
        child: Box<View>,
    },
    GestureSurface {
        pinch: Option<String>,
        pan_x: Option<String>,
        pan_y: Option<String>,
        child: Box<View>,
    },
    /// Frosted panel: blurs the scene behind the panel and paints it under
    /// the children as a clipped image, followed by children unchanged.
    BackdropBlur {
        radius: u32,
        child: Box<View>,
    },
    /// Declarative paint effect routed to the liquid-glass / path-morph paint
    /// adapters during drawing. The wrapped child paints normally; the effect
    /// is applied over the wrapper's bounds.
    PaintEffect {
        spec: PaintEffectSpec,
        child: Box<View>,
    },
    /// Lottie animation declared by a wire-safe spec. The wrapped child paints
    /// normally; the sampled frame is painted over the wrapper's bounds.
    Lottie {
        spec: LottieSpec,
        child: Box<View>,
    },
    /// Multi-channel level meter declared by a wire-safe spec. The wrapped
    /// child paints normally; the meter geometry is painted over the bounds.
    LevelMeter {
        spec: LevelMeterSpec,
        child: Box<View>,
    },
    ContextMenu {
        items: Vec<ContextMenuItem>,
        child: Box<View>,
    },
    SelectionItem {
        group: String,
        key: String,
        action_id: String,
        selected: bool,
        child: Box<View>,
    },
    VStack(Vec<View>),
    HStack(Vec<View>),
    /// Backup / saved-search ledger pane: paints a header band and hosts
    /// row children dispatched as composed views (same renderer path as a card).
    Ledger {
        kind: crate::view::LedgerKind,
        title: String,
        children: Vec<View>,
    },
    /// iOS-style deck/card switcher. Cards are supplied as children and are
    /// painted with overlapped transforms, axis-locked paging, and
    /// swipe-to-dismiss physics.
    DeckSwitcher {
        config: crate::deck_switcher::DeckConfig,
        header: bool,
        dots: bool,
        dismiss_action: Option<String>,
        change_action: Option<String>,
        children: Vec<View>,
    },
    Stack {
        axis: StackAxis,
        spacing: u32,
        children: Vec<View>,
    },
    AlignedStack {
        axis: StackAxis,
        spacing: u32,
        align_items: CrossAlignment,
        children: Vec<View>,
    },
    Wrap {
        item_spacing: u32,
        line_spacing: u32,
        children: Vec<View>,
    },
    /// Layers children in paint order. The first child defines the stack's size.
    ZStack(Vec<View>),
    /// Shifts this view in logical pixels without moving its siblings. The
    /// layout slot is unchanged for flow purposes; paint and hit testing
    /// follow the shift.
    Offset {
        x: i32,
        y: i32,
        child: Box<View>,
    },
    /// Positions a child against the nearest ZStack using logical-pixel insets.
    Positioned {
        top: Option<u32>,
        right: Option<u32>,
        bottom: Option<u32>,
        left: Option<u32>,
        child: Box<View>,
    },
    SplitPane {
        axis: StackAxis,
        ratio: f32,
        animation: Option<AnimationSpec>,
        action_id: Option<String>,
        on_change: Option<Box<dyn FnMut(f32)>>,
        first: Box<View>,
        second: Box<View>,
    },
    Opacity {
        opacity: f32,
        animation: Option<AnimationSpec>,
        child: Box<View>,
    },
    /// Registers a named custom cursor offered by this subtree.
    Cursor {
        name: String,
        child: Box<View>,
    },
    /// Renders all children but displays only the selected one (REQ-234).
    /// Hidden children stay mounted so the view-state store retains their
    /// state across selection changes — this is how `.ame Tabs(keep_alive: true)` works.
    KeepAlive {
        selected: u32,
        children: Vec<View>,
    },
    /// Applies a declarative material treatment to the wrapped subtree.
    /// Effects render around and over the child; unsupported parameter
    /// combinations fail tree validation instead of silently doing nothing.
    Material {
        spec: MaterialSpec,
        child: Box<View>,
    },
    /// A hover tooltip anchored to the wrapped subtree. `shortcut`/`delay_ms`
    /// are typed properties (the REQ-560 marker keeps its detail string too).
    Tooltip {
        text: String,
        shortcut: Option<String>,
        delay_ms: Option<u32>,
        child: Box<View>,
    },
    /// Highlights the wrapped subtree with a soft radial light that follows
    /// the pointer while it is inside the node's bounds.
    PointerLighting {
        enabled: bool,
        child: Box<View>,
    },
    /// A continuous shimmer band for loading-state placeholders.
    Shimmer {
        duration_ms: u32,
        child: Box<View>,
    },
    /// An animated liquid surface for hero/banner backgrounds.
    Liquid {
        child: Box<View>,
    },
    /// Pendulum physics for hanging ornaments: the subtree swings around
    /// its top edge with damped sinusoidal motion, coming to rest.
    Pendulum {
        frequency_hz: f32,
        amplitude_rad: f32,
        damping_seconds: f32,
        child: Box<View>,
    },
    /// Spring-driven press scale: the subtree sinks toward `min_scale` while
    /// pressed and springs back with a subtle overshoot on release.
    PressScale {
        min_scale: f32,
        child: Box<View>,
    },
    /// Transparent declarative feel modifier wrapper (#3172, #3179, #3180,
    /// #3177, #3184, #3182).
    Feel {
        spec: crate::feel_modifiers::FeelModifier,
        child: Box<View>,
    },
    /// Expanding ripple ring from the tap point, fading over `duration_ms`.
    Ripple {
        duration_ms: u32,
        child: Box<View>,
    },
    /// Elastic rubber-band drag with spring-back inertia on release.
    DragInertia {
        stiffness: f32,
        damping: f32,
        max_offset: f32,
        child: Box<View>,
    },
    /// A highlight band that sweeps along the rounded border of the wrapper
    /// continuously — the "light runs around the edge" treatment.
    BorderTracer {
        speed: f32,
        child: Box<View>,
    },
    /// Left-to-right wipe reveal for text and images.
    Reveal {
        duration_ms: u32,
        child: Box<View>,
    },
    Haze {
        amplitude_rad: f32,
        frequency_hz: f32,
        child: Box<View>,
    },
    Glow {
        child: Box<View>,
    },
    Float {
        amplitude: f32,
        child: Box<View>,
    },
    Tilt {
        amplitude_rad: f32,
        child: Box<View>,
    },
    Orbit {
        revolutions_per_second: f32,
        child: Box<View>,
    },
    Radiate {
        duration_ms: u32,
        child: Box<View>,
    },
    Typewriter {
        chars_per_second: f32,
        child: Box<View>,
    },
    MotionBlur {
        spread: f32,
        child: Box<View>,
    },
    PageCurl {
        peel_deg: f32,
        child: Box<View>,
    },
    Chain {
        frequency_hz: f32,
        child: Box<View>,
    },
    Collision {
        frequency_hz: f32,
        child: Box<View>,
    },
    Flocking {
        child: Box<View>,
    },
    HeightReveal {
        duration_ms: u32,
        child: Box<View>,
    },
    Minimize {
        duration_ms: u32,
        child: Box<View>,
    },
    RollingNumber {
        value: i64,
        duration_ms: u32,
        child: Box<View>,
    },
    ChartLine {
        duration_ms: u32,
        child: Box<View>,
    },
    ProgressMorph {
        duration_ms: u32,
        child: Box<View>,
    },
    /// Fires named actions when the pointer enters or exits the subtree.
    /// A shared `hover_group_id` keeps the whole group "entered" while any
    /// member is hovered, and `exit_delay_ms` delays the exit action.
    HoverAction {
        enter_action_id: Option<String>,
        exit_action_id: Option<String>,
        exit_delay_ms: u32,
        hover_group_id: Option<String>,
        child: Box<View>,
    },
    /// Scales a subtree around its layout center without changing its layout slot.
    Scale {
        factor: f32,
        animation: Option<AnimationSpec>,
        child: Box<View>,
    },
    /// Rotates a subtree continuously around its layout center.
    Spin {
        duration_ms: u32,
        child: Box<View>,
    },
    AutoHide {
        child: Box<View>,
    },
    /// Spring bottom-sheet panel with swipe-down dismissal.
    BottomSheetPanel {
        dismiss_action: Option<String>,
        child: Box<View>,
    },
    /// Cursor-proximity magnification, for dock-style hover effects. The
    /// subtree scale is recomputed each frame from the distance between the
    /// pointer and this node's center: fully zoomed at/near the center, the
    /// identity scale outside `radius`. The layout slot is unchanged.
    Magnify {
        max_scale: f32,
        radius: f32,
        child: Box<View>,
    },
    /// REQ-463: zoom-linked declarative level of detail. When the renderer's
    /// current zoom scale is inside `[min_scale, max_scale]` the `detail`
    /// branch is painted and hit-tested; otherwise it is replaced by the
    /// cheaper `simplified` placeholder in both paths. Both branches stay in
    /// the tree so scale changes preserve their view-local state.
    ZoomLod {
        min_scale: f32,
        max_scale: f32,
        detail: Box<View>,
        simplified: Box<View>,
    },
    Grid {
        columns: u32,
        spacing: u32,
        children: Vec<View>,
    },
    /// A grid whose column count adapts to the measured container width while
    /// honoring the declared item bounds. Children keep stable identities so
    /// reflow preserves node-scoped state.
    AdaptiveGrid {
        spec: AdaptiveGridSpec,
        children: Vec<View>,
    },
    /// Selects compact, regular, or wide children from this view's measured
    /// width. Children are retained in the tree so resize changes preserve identity.
    Responsive {
        breakpoint: u32,
        regular_breakpoint: Option<u32>,
        compact: Option<Box<View>>,
        regular: Option<Box<View>>,
        wide: Box<View>,
    },
    GridSpan {
        column: Option<u32>,
        row: Option<u32>,
        columns: u32,
        rows: u32,
        child: Box<View>,
    },
    VirtualList {
        height: u32,
        row_height: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: Option<String>,
        /// When present, the visible window lays out as a wrapping grid
        /// instead of fixed-height rows.
        grid: Option<AdaptiveGridSpec>,
        /// Rows measure their natural height; `row_height` is the estimate
        /// for unmeasured rows and measured heights refine the scroll extent.
        variable_height: bool,
        scrollbar: ScrollbarVisibility,
        children: Vec<(StableKey, View)>,
    },
    /// Horizontal variant of VirtualList; bounded emission, horizontal scroll.
    HorizontalVirtualList {
        width: u32,
        height: u32,
        item_width: Option<u32>,
        variable_width: bool,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: Option<String>,
        scrollbar: ScrollbarVisibility,
        children: Vec<(StableKey, View)>,
    },
    Center(Vec<View>),
    /// Keeps a base view and a centered foreground layer in the same viewport.
    /// The foreground blocks pointer and keyboard interaction with the base.
    Overlay {
        base: Box<View>,
        foreground: Box<View>,
        dismiss_action_id: Option<String>,
    },
    Card(Vec<View>),
    CardStyled {
        children: Vec<View>,
        padding: Option<u32>,
        spacing: Option<u32>,
        /// Optional `#RRGGBB` override for this card's hover fill.
        hover_color: Option<String>,
        /// Optional `#RRGGBB` override for the card's hover outline.
        hover_border_color: Option<String>,
        /// Per-surface hover transition duration; defaults to the shared hover preset.
        hover_duration_ms: Option<u32>,
        /// Per-surface hover transition easing; defaults to ease-out.
        hover_easing: Option<Easing>,
        /// Hover shadow elevation in logical pixels; zero disables the shadow.
        hover_elevation: Option<f32>,
        /// Multiplier for the card hover fill, border, and shadow (0.0 to 1.0).
        hover_strength: Option<f32>,
        /// Optional whole-surface scale at full hover (0.8 to 1.2).
        hover_scale: Option<f32>,
        background_color: Option<String>,
        border_color: Option<String>,
        radius: Option<f32>,
        corner_radii: Option<[f32; 4]>,
        border: Option<bool>,
        /// Optional border stroke width in logical pixels (`0.0..=32.0`).
        border_width: Option<f32>,
        /// REQ-441: continuous-corner smoothing factor in `0.0..=1.0`.
        /// `0.0` is the ordinary circular arc, larger values interpolate the
        /// corner toward a G2-continuous superellipse-like shape.
        corner_smoothing: Option<f32>,
        /// REQ-449: optional inset + two-layer physical soft shadow.
        shadows: Option<ShadowEffects>,
    },
    Spacer,
    ScrollView {
        height: u32,
        follow_bottom: bool,
        scroll_to: Option<i64>,
        children: Vec<View>,
    },
    ScrollbarPolicy {
        visibility: ScrollbarVisibility,
        child: Box<View>,
    },
    ScrollObserve {
        observer: ScrollObserver,
        child: Box<View>,
    },
    HorizontalScrollView {
        width: u32,
        scroll_to: Option<i64>,
        children: Vec<View>,
    },
    /// Horizontal viewport with an identity used by a `SyncScroll` group.
    HorizontalScrollViewSynced {
        width: u32,
        id: String,
        scroll_to: Option<i64>,
        children: Vec<View>,
    },
    /// Synchronizes the named scroll view identities inside this subtree.
    SyncScroll {
        views: Vec<String>,
        proportional: bool,
        child: Box<View>,
    },
    Frame {
        width: Option<u32>,
        height: Option<u32>,
        animation: Option<AnimationSpec>,
        child: Box<View>,
    },
    RelativeFrame {
        height: f32,
        min_height: Option<u32>,
        max_height: Option<u32>,
        child: Box<View>,
    },
    RelativeWidth {
        width: f32,
        min_width: Option<u32>,
        max_width: Option<u32>,
        child: Box<View>,
    },
    /// Declares that this subtree must persist as a fading ghost after unmount,
    /// even when the whole-app presence gate is off (REQ-357 phase 2).
    AnimatedVisibility {
        child: Box<View>,
    },
    /// REQ-386: explicit opt-in marker. Lowers to a real `ViewKind::Static`
    /// wrapper so the renderer retains and replays this subtree's scene even
    /// when a descendant kind (e.g. Card) is otherwise excluded from caching.
    Static {
        child: Box<View>,
    },
    Grow {
        weight: u32,
        child: Box<View>,
    },
    Aligned {
        alignment: CrossAlignment,
        child: Box<View>,
    },
    MaxWidth {
        width: u32,
        child: Box<View>,
    },
    LayoutLimits {
        min_width: Option<u32>,
        max_width: Option<u32>,
        min_height: Option<u32>,
        max_height: Option<u32>,
        child: Box<View>,
    },
    /// Splice a versioned tree from another frontend, such as `.ame`, into a
    /// Rust-authored view. Node IDs and identities are rebased at build time.
    EmbeddedTree(ViewTree),
    /// Splice a memoized component subtree that was built once already.
    /// Node IDs and identities are rebased at build time, identical to
    /// `EmbeddedTree`, but this bypasses re-lowering entirely (REQ-231
    /// component-level memoization).
    #[doc(hidden)]
    #[allow(missing_docs)]
    EmbeddedArc(std::sync::Arc<ViewNode>),
    Padding {
        insets: EdgeInsets,
        child: Box<View>,
    },
    ForEach(Vec<(StableKey, View)>),
    If {
        condition: bool,
        then_view: Box<View>,
        else_view: Option<Box<View>>,
    },
    Text(String),
    /// Inline Markdown content rendered with the active theme and font fallback.
    Markdown(Vec<TextSpan>),
    /// Plain text that can receive keyboard focus and be copied by selection.
    SelectableText(String),
    Canvas(String),
    NativeSurface(String),
    TextSized {
        text: String,
        size: u32,
        role: TextRole,
        line_height: Option<u32>,
        decoration: Option<crate::view::TextDecoration>,
        text_overflow: Option<TextOverflow>,
        max_lines: Option<u32>,
        color: Option<String>,
    },
    /// Text with an explicit font weight, retained through layout and painting.
    TextWeighted {
        text: String,
        size: u32,
        role: TextRole,
        weight: TextWeight,
        line_height: Option<u32>,
        decoration: Option<crate::view::TextDecoration>,
        text_overflow: Option<TextOverflow>,
        max_lines: Option<u32>,
        color: Option<String>,
    },
    Title(String),
    Caption(String),
    ProgressBar(u8),
    Slider(SliderView),
    /// REQ-578: rotary knob; `KnobView` carries min/max/step/value.
    Knob(KnobView),
    /// REQ-459: radial pie menu with flick selection.
    PieMenu(PieMenuView),
    ColorPicker(ColorPickerView),
    DatePicker(DatePickerView),
    Stepper(StepperView),
    Accordion(AccordionView),
    Pagination(PaginationView),
    Badge(BadgeView),
    /// REQ-477: a skeleton loading placeholder leaf (rounded shimmer rect).
    Skeleton {
        width: u32,
        height: u32,
        radius: u32,
    },
    Timeline(TimelineView),
    Select(SelectView),
    CommandPalette(CommandPaletteView),
    Diff(DiffView),
    FontPicker(FontPickerView),
    GradientPicker(GradientPickerView),
    CurveEditor(CurveEditorView),
    Svg {
        source: String,
        width: u32,
        height: u32,
        fit: ImageFit,
        /// REQ-458: hex color bound to `currentColor` at rasterization time.
        primary: Option<String>,
        /// REQ-458: hex color bound to `secondaryColor` at rasterization time.
        secondary: Option<String>,
    },
    Image {
        source: String,
        width: u32,
        height: u32,
        fit: ImageFit,
        corner_radius: Option<f32>,
        /// Optional `#RRGGBB` / `#RRGGBBAA` tint multiplied into decoded pixels.
        tint: Option<String>,
    },
    AssetImage {
        asset_id: String,
        revision: u64,
        width: u32,
        height: u32,
        fit: ImageFit,
    },
    Button(ButtonView),
    Checkbox(CheckboxView),
    Switch(SwitchView),
    TextField(TextFieldView),
    TextArea(TextAreaView),
    /// Internal: one column slot in a fixed-header or frozen-column Table.
    /// Carries the table-relative column index and its declared width so the
    /// paint phase can register resize bounds for the header track.
    TableColumnTrack {
        index: u32,
        width: Option<u32>,
        header: bool,
        child: Box<View>,
    },
}

#[cfg(test)]
#[path = "view/tests.rs"]
mod tests;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewTree {
    pub version: u32,
    pub root: ViewNode,
}

mod multi_split;
#[path = "view/tree.rs"]
mod tree;

pub use multi_split::{MultiSplitPaneError, multi_split_pane, multi_split_pane_with_action};

#[path = "view/builder.rs"]
pub(crate) mod builder;
#[path = "view/builder/builder_motion.rs"]
mod builder_motion;
#[path = "view/builder/builder_tail.rs"]
mod builder_tail;
#[path = "view/leaves.rs"]
mod leaves;
#[path = "view/validate.rs"]
mod validate;
#[path = "view/validate/validate_details.rs"]
mod validate_details;

pub use constructors::*;
pub use controls::*;
pub use diff::*;
#[path = "view/text_decoration.rs"]
mod text_decoration;
pub use kind::*;
pub use navigation::*;
pub use paths::*;
pub use registry::*;
pub use spec::*;
pub use text_decoration::*;
pub use timeline::*;
pub use widgets::*;

mod constructors;
mod controls;
mod diff;
mod kind;
#[path = "view/macros.rs"]
mod macros;
#[path = "view/modifiers.rs"]
mod modifiers;
mod navigation;
mod paths;
#[path = "view/table_column.rs"]
mod table_column;
pub use table_column::*;
pub(crate) mod registry;
mod spec;
mod timeline;
mod widgets;
