use super::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum ViewKind {
    Canvas {
        canvas_id: String,
    },
    /// Platform-native embed slot (WebView/GeckoView). AmeUI reserves layout space and publishes the bounds through `App::on_native_surface_layout`.
    NativeSurface {
        surface_id: String,
    },
    DragSource {
        action_id: String,
        payload: String,
    },
    DropTarget {
        action_id: String,
        #[serde(default)]
        accepts: Vec<DropAccept>,
        #[serde(default)]
        preview: DropPreview,
    },
    GestureSurface {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pinch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pan_x: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pan_y: Option<String>,
    },
    /// Frosted panel marker (REQ-273). The renderer captures the scene behind the panel to an offscreen target, downsamples and blurs it,
    /// and draws the blurred image under the panel's children.
    BackdropBlur {
        radius: u32,
    },
    /// Declarative paint effect (liquid glass / path morph) applied over the wrapped child. The renderer collects these nodes while drawing and
    /// routes each one to its paint adapter; no host call is required.
    PaintEffect {
        spec: PaintEffectSpec,
    },
    /// Declarative Lottie animation: the renderer samples the declared frame with the pure evaluator and paints it over the wrapped child's bounds.
    Lottie {
        spec: LottieSpec,
    },
    /// Declarative multi-channel level meter: the renderer feeds the declared levels to the pure evaluator and paints its real channel geometry.
    LevelMeter {
        spec: LevelMeterSpec,
    },
    ContextMenu {
        #[serde(with = "kind_types::arc_context_menu_items")]
        items: std::sync::Arc<Vec<ContextMenuItem>>,
    },
    VStack,
    HStack,
    Stack {
        axis: StackAxis,
        spacing: u32,
    },
    AlignedStack {
        axis: StackAxis,
        spacing: u32,
        align_items: CrossAlignment,
    },
    Wrap {
        item_spacing: u32,
        line_spacing: u32,
    },
    ZStack,
    Positioned {
        top: Option<u32>,
        right: Option<u32>,
        bottom: Option<u32>,
        left: Option<u32>,
    },
    Offset {
        x: i32,
        y: i32,
    },
    SplitPane {
        axis: StackAxis,
        ratio: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    Opacity {
        opacity: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
    },
    /// Marks the subtree as inside a named custom cursor region: hosts point at a registered cursor by name and the native window installs it while
    /// the pointer is over this node. Wire-additive since v76.
    Cursor {
        name: String,
    },
    /// REQ-560/audit: a real tooltip wrapper. Keeps the declared options as typed properties; the REQ-560 marker still wraps it for parity queries.
    Tooltip {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shortcut: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_ms: Option<u32>,
    },
    /// Displays exactly one of its children; hidden children stay mounted so the view-state store retains their state (REQ-234). Wire-additive since v76.
    KeepAlive {
        selected: u32,
    },
    /// Marker on a container subtree: when the branch unmounts, the renderer retains a fading ghost of it for REQ-357-style exit transitions even
    /// when the whole-app presence gate (`accessibility { exit_retention: true }`) stays off. Wire-additive since v77.
    AnimatedVisibility,
    /// REQ-386: explicit `static { ... }` / `.static()` opt-in marker. The renderer retains and replays the painted scene of this subtree while it
    /// stays structurally unchanged, including kinds the cacheability heuristic otherwise excludes (Card/CardStyled interactive chrome). The node is a
    /// real single-child wrapper that survives into the view tree so the opt-in is observable, not a lowering no-op. Wire-additive.
    Static,
    Material {
        spec: MaterialSpec,
    },
    PointerLighting {
        #[serde(default)]
        enabled: bool,
    },
    /// A diagonal band that sweeps across the subtree continuously, signalling that the content is a loading placeholder.
    Shimmer {
        duration_ms: u32,
    },
    /// Animated gooey liquid surface: several same-hue blurred blobs drift slowly and fuse visually against the panel, the organic look requested
    /// for hero surfaces and section backgrounds.
    Liquid {},
    /// Pendulum physics for hanging ornaments: the subtree swings around its top edge with damped sinusoidal motion, coming to rest.
    Pendulum {
        /// Frequency in hertz.
        frequency_hz: f32,
        /// Initial angular amplitude in radians.
        amplitude_rad: f32,
        /// Damping time-constant in seconds.
        damping_seconds: f32,
    },
    /// Tactile tap spring-scale: the subtree sinks to `min_scale` while
    /// pressed and springs back with a subtle overshoot on release.
    PressScale {
        /// Scale at full press (usually below 1.0, e.g. `0.94`).
        min_scale: f32,
    },
    /// Transparent declarative feel modifier wrapper (#3172, #3179, #3180,
    /// #3177, #3184, #3182).
    Feel {
        spec: crate::feel_modifiers::FeelModifier,
    },
    /// Expanding ripple ring painted from the tap point.
    Ripple {
        /// Ring lifetime in milliseconds.
        duration_ms: u32,
    },
    /// Elastic rubber-band drag with spring-back inertia on release.
    DragInertia {
        /// Spring stiffness.
        stiffness: f32,
        /// Spring damping; below critical for a gentle release overshoot.
        damping: f32,
        /// Rubber-band travel limit in logical pixels.
        max_offset: f32,
    },
    /// A highlight band that sweeps along the rounded border of the wrapper continuously — the "light runs around the edge" treatment.
    BorderTracer {
        /// Sweep speed in cycles per second.
        speed: f32,
    },
    /// Left-to-right wipe reveal for text and images.
    Reveal {
        /// Milliseconds from mount to fully visible.
        duration_ms: u32,
    },
    /// Heat-haze displacement: the subtree wobbles with slow sinusoidal skew, the classic “heat rising” distortion.
    Haze {
        /// Maximum skew in radians applied at the peak of the cycle.
        amplitude_rad: f32,
        /// Full oscillation cycles per second.
        frequency_hz: f32,
    },
    /// Pulsing halo following the pointer or the clock.
    Glow {},
    /// A hovering card with a breathing drop shadow.
    Float {
        /// Depth multiplier of the shadow oscillation.
        amplitude: f32,
    },
    /// A card that leans toward the pointer, the print-emulated tilt.
    Tilt {
        /// Maximum skew in radians toward the pointer.
        amplitude_rad: f32,
    },
    /// Children revolve around the wrapper center — a ferris wheel of content.
    Orbit {
        /// Revolutions per second.
        revolutions_per_second: f32,
    },
    /// Children fly out from the wrapper center toward their layout slots.
    Radiate {
        /// Milliseconds from mount to fully deployed.
        duration_ms: u32,
    },
    /// Char-by-char reveal with a blinking caret. Typewriter feel.
    Typewriter {
        /// Characters revealed per second.
        chars_per_second: f32,
    },
    /// Directional motion-blur: paints the subtree with a horizontal short-trail ghost profile, the look of rapid travel.
    MotionBlur {
        /// Ghost spread in logical pixels.
        spread: f32,
    },
    /// Paper-curl peel at the top-left corner — the page corner folds back.
    PageCurl {
        /// Degrees peeled back at rest (0..90).
        peel_deg: f32,
    },
    /// Beaten-by-the-chain motion: children sway phase-offset like a chain.
    Chain {
        /// Drive frequency in hertz.
        frequency_hz: f32,
    },
    /// Bounce a child off its container floor with squash on impact.
    Collision {
        /// Impact frequency in hertz.
        frequency_hz: f32,
    },
    /// Flocking of many small dots around a wandering attractor.
    Flocking {},
    /// Vertical reveal that grows the clip from the top downward.
    HeightReveal {
        /// Milliseconds to fully expand.
        duration_ms: u32,
    },
    /// Dock-to-corner shrink: the subtree shrinks into a low dock slot.
    Minimize {
        /// Milliseconds for the shrink.
        duration_ms: u32,
    },
    /// Odometer-style rolling digits for an integer binding.
    RollingNumber {
        /// Integer value to display.
        value: i64,
        /// Milliseconds of roll on change.
        duration_ms: u32,
    },
    /// A line chart that draws itself left-to-right on mount.
    ChartLine {
        /// Milliseconds to finish drawing.
        duration_ms: u32,
    },
    /// Auto-progress bar that morphs into a checkmark at 100%.
    ProgressMorph {
        /// Milliseconds for the bar to fill.
        duration_ms: u32,
    },
    HoverAction {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enter_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_action_id: Option<String>,
        #[serde(default)]
        exit_delay_ms: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hover_group_id: Option<String>,
    },
    Scale {
        factor: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
    },
    /// Continuously rotates the wrapped subtree around its center (for example a reload icon spin).
    Spin {
        duration_ms: u32,
    },
    /// Wrapper that slides its subtree away when the user scrolls down and reveals it again when scrolling up (Safari-style auto-hide chrome).
    AutoHide,
    /// Spring bottom-sheet panel. The panel slides in from below, supports swipe-down dismissal, and invokes `dismiss_action_id` when flung away.
    BottomSheetPanel {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dismiss_action_id: Option<String>,
    },
    /// Cursor-proximity magnification, for dock-style hover effects. The subtree scale is recomputed each frame from the distance between the
    /// pointer and this node's center: fully zoomed at/near the center, the identity scale outside `radius`. The layout slot is unchanged.
    Magnify {
        max_scale: f32,
        radius: f32,
    },
    /// REQ-463: zoom-band gate. Child slot 0 is the detailed branch, slot 1 the simplified placeholder. The renderer selects the painted/hit-tested
    /// branch from the current zoom scale with `lod_allows`.
    ZoomLod {
        min_scale: f32,
        max_scale: f32,
    },
    Grid {
        columns: u32,
        spacing: u32,
    },
    AdaptiveGrid {
        spec: AdaptiveGridSpec,
    },
    Responsive {
        breakpoint: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        regular_breakpoint: Option<u32>,
        #[serde(default, skip_serializing_if = "is_false")]
        has_compact: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        has_regular: bool,
    },
    GridSpan {
        column: Option<u32>,
        row: Option<u32>,
        columns: u32,
        rows: u32,
    },
    VirtualList {
        height: u32,
        row_height: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grid: Option<AdaptiveGridSpec>,
        #[serde(default, skip_serializing_if = "is_false")]
        variable_height: bool,
        #[serde(default, skip_serializing_if = "is_default_scrollbar")]
        scrollbar: ScrollbarVisibility,
    },
    /// Horizontally virtualized list. Layout proceeds left-to-right; item widths are either taken from the (optional) fixed `item_width`, or
    /// read from the bound width field of each row's record for the variable-width case. Only rows in the requested window plus overscan
    /// are emitted into the ViewTree.
    HorizontalVirtualList {
        width: u32,
        height: u32,
        item_width: Option<u32>,
        #[serde(default, skip_serializing_if = "is_false")]
        variable_width: bool,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: Option<String>,
        #[serde(default, skip_serializing_if = "is_default_scrollbar")]
        scrollbar: ScrollbarVisibility,
    },
    Center,
    Overlay {
        dismiss_action_id: Option<String>,
    },
    Card,
    CardStyled {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        padding: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spacing: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hover_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hover_border_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hover_duration_ms: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hover_easing: Option<Easing>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hover_elevation: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hover_strength: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hover_scale: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        background_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        border_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner_radii: Option<[f32; 4]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        border: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        border_width: Option<f32>,
        /// REQ-441: continuous-corner smoothing factor in `0.0..=1.0`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner_smoothing: Option<f32>,
        /// REQ-449: optional inset + two-layer physical soft shadow.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shadows: Option<crate::view::ShadowEffects>,
    },
    Spacer,
    ScrollView {
        height: u32,
        #[serde(default, skip_serializing_if = "is_false")]
        auto_height: bool,
        #[serde(default)]
        follow_bottom: bool,
        #[serde(default)]
        scroll_to: Option<i64>,
        #[serde(default, skip_serializing_if = "is_default_scrollbar")]
        scrollbar: ScrollbarVisibility,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observer: Option<ScrollObserver>,
    },
    SyncScroll {
        views: Vec<String>,
        proportional: bool,
    },
    HorizontalScrollView {
        width: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scroll_to: Option<i64>,
        #[serde(default, skip_serializing_if = "is_default_scrollbar")]
        scrollbar: ScrollbarVisibility,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observer: Option<ScrollObserver>,
    },
    Frame {
        width: Option<u32>,
        height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
    },
    RelativeFrame {
        height: f32,
        min_height: Option<u32>,
        max_height: Option<u32>,
    },
    RelativeWidth {
        width: f32,
        min_width: Option<u32>,
        max_width: Option<u32>,
    },
    Grow {
        weight: u32,
    },
    TableColumnTrack {
        index: u32,
        width: Option<u32>,
        header: bool,
    },
    Aligned {
        alignment: CrossAlignment,
    },
    MaxWidth {
        width: u32,
    },
    LayoutLimits {
        min_width: Option<u32>,
        max_width: Option<u32>,
        min_height: Option<u32>,
        max_height: Option<u32>,
    },
    Padding {
        insets: EdgeInsets,
    },
    ForEach,
    Conditional {
        branch: ConditionalBranch,
    },
    Text(String),
    SelectableText(String),
    Markdown {
        spans: Vec<TextSpan>,
    },
    Title(String),
    Caption(String),
    TextSized {
        text: String,
        size: u32,
        role: TextRole,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line_height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decoration: Option<TextDecoration>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text_overflow: Option<TextOverflow>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_lines: Option<u32>,
        /// Optional `#RRGGBB` / `#RRGGBBAA` color overriding the theme role.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    TextWeighted {
        text: String,
        size: u32,
        role: TextRole,
        weight: TextWeight,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line_height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decoration: Option<TextDecoration>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text_overflow: Option<TextOverflow>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_lines: Option<u32>,
        /// Optional `#RRGGBB` / `#RRGGBBAA` color overriding the theme role.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    /// Backup history / saved-search ledger pane. Paints a header band and ordered row slots for composed children; row actions come from the
    /// children (e.g. a Restore button per row). Used by Backup history and Saved-search panels as a shared chrome.
    Ledger {
        kind: LedgerKind,
        title: String,
    },
    /// iOS-style deck/card switcher: overlapped cards with axis-locked horizontal paging and vertical swipe-to-dismiss. Children are the cards.
    DeckSwitcher {
        #[serde(default)]
        config: crate::deck_switcher::DeckConfig,
        #[serde(default)]
        header: bool,
        #[serde(default)]
        dots: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dismiss_action: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        change_action: Option<String>,
    },
    ProgressBar {
        value: u8,
    },
    Slider {
        value: f32,
        min: f32,
        max: f32,
        #[serde(default)]
        disabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thumb_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track_color: Option<String>,
        /// Track bar thickness in logical pixels (REQ-714). `None` keeps the shipped 6px bar so existing frames are unchanged.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track_thickness: Option<f32>,
        /// Control box height in logical pixels (REQ-714). `None` keeps 32px.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f32>,
    },
    /// REQ-578: rotary knob. `value` is absolute; `step` drives keyboard fine-tuning; `name` is the stable accessibility/focus identity.
    Knob {
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        default: f64,
        name: String,
        #[serde(default)]
        disabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    /// REQ-459: radial pie menu; items sit evenly around a circle and a flick
    /// selects the nearest item by direction.
    PieMenu {
        items: Vec<String>,
        radius: f32,
        cancel_threshold: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    ColorPicker {
        color: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    DatePicker {
        date: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    Stepper {
        value: f32,
        step: f32,
        min: f32,
        max: f32,
        #[serde(default)]
        disabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    Accordion {
        header: String,
        #[serde(default)]
        expanded: bool,
    },
    Pagination {
        page: i64,
        total_pages: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    Badge {
        text: String,
        #[serde(default)]
        tone: BadgeTone,
    },
    /// REQ-477: skeleton loading placeholder: rounded rect + shimmer sweep.
    Skeleton {
        width: u32,
        height: u32,
        radius: u32,
    },
    Timeline {
        playhead: f64,
        duration: f64,
        height: u32,
        #[serde(
            default = "default_timeline_ruler_height",
            skip_serializing_if = "is_default_ruler_height"
        )]
        ruler_height: u32,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        header_indent: u32,
        #[serde(default, skip_serializing_if = "is_default_axis")]
        axis: TimelineTimeAxis,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        time_signature_changes: Vec<TimeSignatureChange>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        zoom: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offset: Option<f64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        markers: Vec<TimelineMarkerSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loop_region: Option<(f64, f64)>,
        #[serde(default, skip_serializing_if = "is_false")]
        loop_gesture_band: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection: Option<(f64, f64)>,
        #[serde(default, skip_serializing_if = "TimelineActions::is_empty")]
        interaction_actions: TimelineActions,
        #[serde(default)]
        disabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    Select {
        selected: String,
        options: Vec<SelectOption>,
        #[serde(default)]
        disabled: bool,
        // Omit false so existing non-searchable Select trees retain their wire shape.
        #[serde(default, skip_serializing_if = "is_false")]
        searchable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    CommandPalette {
        commands: Vec<CommandEntry>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(default)]
        autofocus: bool,
    },
    Diff {
        rows: Vec<DiffRow>,
        #[serde(default)]
        mode: DiffMode,
    },
    FontPicker {
        selected: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    GradientPicker {
        angle: u16,
        stops: Vec<GradientStop>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    CurveEditor {
        points: Vec<CurvePoint>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    Svg {
        source: String,
        width: u32,
        height: u32,
        fit: ImageFit,
        /// REQ-458: hex color bound to `currentColor` at rasterization time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        primary: Option<String>,
        /// REQ-458: hex color bound to `secondaryColor` at rasterization time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secondary: Option<String>,
    },
    Image {
        source: String,
        width: u32,
        height: u32,
        fit: ImageFit,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner_radius: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tint: Option<String>,
    },
    AssetImage {
        asset_id: String,
        revision: u64,
        width: u32,
        height: u32,
        fit: ImageFit,
    },
    Button {
        label: String,
        /// Optional built-in Ame icon rendered beside (or instead of) the label. When the label equals the icon name the button is icon-only and the
        /// label doubles as the accessible name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon_name: Option<String>,
        tone: ButtonTone,
        size: ButtonSize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tooltip: Option<String>,
        #[serde(default)]
        disabled: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        loading: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_value: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection_group: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection_key: Option<String>,
        #[serde(default)]
        selected: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort_field_binding: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort_descending_binding: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        swatch_color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        press_scale: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_radius: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_padding: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_background: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_border: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_text_color: Option<String>,
    },
    /// Invisible hit target: paints nothing of its own, still participates in the accessibility tree and hit testing like a ghost button. For
    /// hosts that need icon-only controls with no material, e.g. collapsed navigation icons.
    AccessibleHitArea {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    SelectionItem {
        group: String,
        key: String,
        action_id: String,
        selected: bool,
    },
    Checkbox {
        label: String,
        checked: bool,
        #[serde(default)]
        indeterminate: bool,
        #[serde(default)]
        disabled: bool,
        #[serde(default = "default_true")]
        strikethrough: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    Switch {
        label: String,
        checked: bool,
        #[serde(default)]
        disabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    TextField {
        value: String,
        placeholder: String,
        invalid: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        disabled: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        password: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        allow_reveal: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        change_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submit_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        debounce_ms: Option<u32>,
        #[serde(default, skip_serializing_if = "is_false")]
        read_only: bool,
        /// REQ-525: select the filename stem (everything before the last `.`) when the field first takes focus, for inline rename.
        #[serde(default, skip_serializing_if = "is_false")]
        select_stem: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        select_all_on_focus: bool,
        /// REQ-542: when present, this field is a compact `DragValue` scrub box.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scrub: Option<crate::view::DragValueScrub>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        leading_icon: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        autofocus: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        borderless: bool,
    },
    TextArea {
        value: String,
        placeholder: String,
        height: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        change_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submit_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        read_only: bool,
    },
}
