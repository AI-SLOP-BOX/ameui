use super::*;

/// One `Item(...)` entry inside an `.ame` `Breadcrumb` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BreadcrumbEntry {
    pub(crate) label: String,
    pub(crate) target: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) enum Widget {
    Canvas(String),
    Stack {
        axis: StackAxis,
        spacing: u32,
        align_items: Option<CrossAlignment>,
        children: Vec<Widget>,
    },
    Wrap {
        item_spacing: u32,
        line_spacing: u32,
        children: Vec<Widget>,
    },
    ZStack(Vec<Widget>),
    Positioned {
        top: Option<u32>,
        right: Option<u32>,
        bottom: Option<u32>,
        left: Option<u32>,
        child: Box<Widget>,
    },
    SplitPane {
        axis: StackAxis,
        binding: String,
        action: String,
        animation: Option<AnimationSpec>,
        first: Box<Widget>,
        second: Box<Widget>,
    },
    MultiSplit {
        axis: StackAxis,
        action: String,
        ratio_bindings: Vec<String>,
        children: Vec<Widget>,
    },
    Opacity {
        binding: String,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    Cursor {
        name: String,
        child: Box<Widget>,
    },
    Scale {
        factor: Expr,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    Liquid {
        child: Box<Widget>,
    },
    BackdropBlur {
        radius: u32,
        child: Box<Widget>,
    },
    Pendulum {
        frequency_hz: f64,
        amplitude_rad: f64,
        damping_seconds: f64,
        child: Box<Widget>,
    },
    BorderTracer {
        speed: f64,
        child: Box<Widget>,
    },
    Reveal {
        duration_ms: u32,
        child: Box<Widget>,
    },
    Haze {
        amplitude_rad: f64,
        frequency_hz: f64,
        child: Box<Widget>,
    },
    Glow {
        child: Box<Widget>,
    },
    Tilt {
        amplitude_rad: f64,
        child: Box<Widget>,
    },
    Float {
        amplitude: f64,
        child: Box<Widget>,
    },
    Orbit {
        revolutions_per_second: f64,
        child: Box<Widget>,
    },
    Radiate {
        duration_ms: u32,
        child: Box<Widget>,
    },
    Typewriter {
        chars_per_second: f64,
        child: Box<Widget>,
    },
    MotionBlur {
        spread: f64,
        child: Box<Widget>,
    },
    PageCurl {
        peel_deg: f64,
        child: Box<Widget>,
    },
    Chain {
        frequency_hz: f64,
        child: Box<Widget>,
    },
    Collision {
        frequency_hz: f64,
        child: Box<Widget>,
    },
    Flocking {
        child: Box<Widget>,
    },
    HeightReveal {
        duration_ms: u32,
        child: Box<Widget>,
    },
    Minimize {
        duration_ms: u32,
        child: Box<Widget>,
    },
    RollingNumber {
        value: i64,
        duration_ms: u32,
        child: Box<Widget>,
    },
    ChartLine {
        duration_ms: u32,
        child: Box<Widget>,
    },
    ProgressMorph {
        duration_ms: u32,
        child: Box<Widget>,
    },
    Shimmer {
        duration_ms: u32,
        child: Box<Widget>,
    },
    Magnify {
        max_scale: Expr,
        radius: Expr,
        child: Box<Widget>,
    },
    Grid {
        columns: u32,
        spacing: u32,
        children: Vec<Widget>,
    },
    AdaptiveGrid {
        min_item_width: u32,
        max_item_width: Option<u32>,
        max_columns: u32,
        spacing: Expr,
        children: Vec<Widget>,
    },
    SettingsRow {
        label: String,
        label_width: u32,
        children: Vec<Widget>,
    },
    SettingsSection {
        title: String,
        children: Vec<Widget>,
    },
    AttachedButton {
        label: String,
        action: String,
        child: Box<Widget>,
    },
    SettingsCard {
        title: String,
        children: Vec<Widget>,
    },
    UnitPicker {
        value_binding: String,
        unit_binding: String,
        min: f64,
        max: f64,
        value_action: String,
        unit_action: String,
        options: Vec<SelectOption>,
    },
    ColorSwatches {
        binding: String,
        colors: Vec<String>,
    },
    ShortcutEditor {
        category_binding: String,
        search_binding: String,
        reset_action: String,
        import_action: String,
        export_action: String,
        categories: Vec<ShortcutEditorCategory>,
    },
    AdaptiveLabel {
        full_label: String,
        compact_label: String,
        breakpoint: u32,
    },
    GridSpan {
        column: Option<u32>,
        row: Option<u32>,
        columns: u32,
        rows: u32,
        child: Box<Widget>,
    },
    Center(Vec<Widget>),
    Card(Vec<Widget>),
    CardStyled {
        children: Vec<Widget>,
        padding: Option<u32>,
        spacing: Option<u32>,
        hover_color: Option<String>,
        hover_border_color: Option<String>,
        hover_duration_ms: Option<u32>,
        hover_easing: Option<Easing>,
        hover_elevation: Option<f32>,
        hover_strength: Option<f32>,
        hover_scale: Option<f32>,
        background_color: Option<String>,
        border_color: Option<String>,
        radius: Option<f32>,
        border: Option<bool>,
    },
    Overlay {
        children: Vec<Widget>,
        dismiss_action: Option<String>,
    },
    AnimatedVisibility {
        child: Box<Widget>,
    },
    PaddingXY {
        horizontal: u32,
        vertical: u32,
        child: Box<Widget>,
    },
    Indent {
        depth: Expr,
        child: Box<Widget>,
    },
    MaxWidth {
        width: u32,
        child: Box<Widget>,
    },
    Frame {
        width: Option<u32>,
        height: Option<u32>,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    Offset {
        x: Expr,
        y: Expr,
        child: Box<Widget>,
    },
    HoverAction {
        enter_action: Option<String>,
        exit_action: Option<String>,
        exit_delay_ms: u32,
        hover_group: Option<String>,
        child: Box<Widget>,
    },
    RelativeFrame {
        height: Expr,
        min_height: Option<u32>,
        max_height: Option<u32>,
        child: Box<Widget>,
    },
    RelativeWidth {
        width: Expr,
        min_width: Option<u32>,
        max_width: Option<u32>,
        child: Box<Widget>,
    },
    MinWidth {
        width: u32,
        child: Box<Widget>,
    },
    Grow {
        weight: u32,
        child: Box<Widget>,
    },
    Align {
        alignment: CrossAlignment,
        child: Box<Widget>,
    },
    /// One entry in a `Breadcrumb(...)` block: a label and an optional
    /// `target`. Every item except the last must carry a target; the last
    /// is the current page and renders as plain text.
    Breadcrumb {
        action: String,
        items: Vec<BreadcrumbEntry>,
    },
    Dialog {
        open: Expr,
        action: String,
        base: Box<Widget>,
        content: Box<Widget>,
    },
    ScrollView {
        height: u32,
        follow_binding: Option<String>,
        scroll_binding: Option<String>,
        children: Vec<Widget>,
    },
    HorizontalScrollView {
        width: u32,
        children: Vec<Widget>,
    },
    NavigationItem {
        label: String,
        width: u32,
        selected_expr: Expr,
        group: String,
        key: String,
        action: String,
        compact_expr: Option<Expr>,
        child: Box<Widget>,
    },
    Spacer,
    Divider {
        thickness: u32,
    },
    Text(String),
    Markdown(String),
    SelectableText(String),
    SelectableTextExpression(Expr),
    TextExpression(Expr),
    TextExpressionSized {
        expression: Expr,
        size: u32,
    },
    TextSecondary(String),
    TextExpressionSecondary(Expr),
    TextAccent(String),
    TextExpressionAccent(Expr),
    TextSecondarySized(String, u32),
    TextExpressionSecondarySized(Expr, u32),
    TextAccentSized(String, u32),
    TextExpressionAccentSized(Expr, u32),
    TextSized {
        template: String,
        size: u32,
    },
    TextWeight {
        weight: TextWeight,
        child: Box<Widget>,
    },
    /// Explicit line-height override; cascades transparently onto text views.
    LineHeight {
        height: u32,
        child: Box<Widget>,
    },
    /// Inline italic/underline treatment for plain Text and Text expressions.
    TextDecoration {
        style: Option<crate::view::TextSpanStyle>,
        letter_spacing: Option<i16>,
        font_family: Option<String>,
        role: Option<TextRole>,
        child: Box<Widget>,
    },
    TextContrast {
        contrast: TextContrast,
        child: Box<Widget>,
    },
    Title(String),
    Caption(String),
    ProgressBar(ProgressBarValue),
    Slider {
        binding: String,
        min: f64,
        max: f64,
        action: String,
    },
    ColorPicker {
        binding: String,
        action: Option<String>,
    },
    Accordion {
        header: String,
        expanded: Option<Expr>,
        body: Box<Widget>,
    },
    Stepper {
        binding: String,
        step: f64,
        min: f64,
        max: f64,
        action: Option<String>,
    },
    Pagination {
        page: String,
        total_pages: String,
        action: Option<String>,
    },
    Timeline {
        binding: String,
        duration: f64,
        height: Option<u32>,
        ruler_height: Option<u32>,
        header_indent: Option<u32>,
        bpm: Option<f64>,
        time_signature: Option<(u32, u32)>,
        beats_domain: Option<(u32, u32)>,
        zoom: Option<f64>,
        offset: Option<String>,
        markers: Option<String>,
        loop_start: Option<String>,
        loop_end: Option<String>,
        selection_start: Option<String>,
        selection_end: Option<String>,
        action: Option<String>,
        keyframe_action: Option<String>,
    },
    DatePicker {
        binding: String,
        action: Option<String>,
    },
    ValueSlider {
        binding: String,
        min: f64,
        max: f64,
        unit: String,
        precision: u8,
        action: String,
    },
    DragValue {
        binding: String,
        min: f64,
        max: f64,
        action: String,
        step: Option<f64>,
        unit: Option<String>,
    },
    /// REQ-401: a declarative node graph container.
    NodeGraph {
        nodes: String,
        on_move: String,
        on_connect: String,
    },
    /// REQ-402: a two-axis XY pad bound to two Float bindings.
    Vec2Pad {
        x_binding: String,
        y_binding: String,
        min: f64,
        max: f64,
        action: String,
    },
    /// REQ-402: a hue/saturation wheel with a text label.
    ColorWheel {
        x_binding: String,
        y_binding: String,
        label: String,
        action: String,
        min: f64,
        max: f64,
    },
    Select {
        binding: String,
        action: String,
        options: Vec<SelectOption>,
        searchable: bool,
    },
    CommandPalette {
        commands: Vec<CommandEntry>,
        action: String,
        placeholder: Option<String>,
    },
    Diff {
        old: DiffSource,
        new: DiffSource,
        mode: Option<DiffMode>,
    },
    FontPicker {
        binding: String,
        action: String,
    },
    GradientPicker {
        binding: String,
        action: String,
    },
    CurveEditor {
        binding: String,
        action: String,
    },
    Tabs {
        binding: String,
        action: String,
        keep_alive: bool,
        tabs: Vec<TabItem>,
    },
    Button {
        label: String,
        action: String,
        tone: ButtonTone,
        size: ButtonSize,
        tooltip: Option<String>,
        disabled: Option<Expr>,
        loading: Option<Expr>,
        icon_name: Option<String>,
        content: Option<Box<Widget>>,
    },
    TextField {
        binding: String,
        placeholder: String,
        action: String,
        submit_action: Option<String>,
        invalid: Option<Expr>,
        password: Option<Expr>,
        allow_reveal: Option<Expr>,
        debounce_ms: Option<u32>,
    },
    FormField {
        label: String,
        error_binding: Option<String>,
        child: Box<Widget>,
    },
    TextArea {
        binding: String,
        placeholder: String,
        height: u32,
        action: String,
        submit_action: Option<String>,
    },
    Svg {
        source: String,
        width: u32,
        height: u32,
    },
    Icon {
        name: String,
        size: u32,
        color: Option<String>,
    },
    Image {
        source: String,
        width: u32,
        height: u32,
    },
    AssetImage {
        asset_id: String,
        revision: u64,
        width: u32,
        height: u32,
    },
    Checkbox {
        label: String,
        binding: String,
        mixed: Option<Expr>,
        action: String,
    },
    Switch {
        label: String,
        binding: String,
        action: String,
    },
    Rating {
        binding: String,
        max: u8,
        action: String,
    },
    If {
        condition: Expr,
        then_widget: Box<Widget>,
        else_widget: Option<Box<Widget>>,
    },
    Responsive {
        #[allow(dead_code)]
        breakpoint: u32,
        narrow: Box<Widget>,
        wide: Box<Widget>,
    },
    ComponentCall {
        name: String,
        arguments: Vec<(String, Expr)>,
        children: Option<Box<Widget>>,
    },
    Slot,
    ForEach {
        collection: String,
        item_name: String,
        key_field: String,
        filter: Option<Expr>,
        sort_by: Option<String>,
        sort_descending: bool,
        height: Option<u32>,
        row_height: Option<u32>,
        overscan: Option<u32>,
        adaptive_grid: Option<AdaptiveGridOptions>,
        source_id: String,
        body: Box<Widget>,
    },
    Tree {
        collection: String,
        height: u32,
        row_height: u32,
        overscan: u32,
        source_id: String,
        key_field: String,
        depth_field: String,
        label_field: String,
        has_children_field: String,
        expanded_field: String,
        selected_field: String,
        select_action: String,
        toggle_action: String,
        filter: Option<Expr>,
        sort_by: Option<String>,
        sort_descending: bool,
    },
    Table {
        collection: String,
        key_field: String,
        height: u32,
        row_height: u32,
        overscan: u32,
        horizontal_scroll: Option<u32>,
        source_id: String,
        sort_action: Option<String>,
        sort_field: Option<String>,
        sort_descending: Option<String>,
        filter: Option<String>,
        selected_field: Option<String>,
        select_action: Option<String>,
        selection: Option<String>,
        column_widths: Option<String>,
        columns: Vec<TableColumn>,
        frozen_columns: usize,
        depth_field: Option<String>,
        has_children_field: Option<String>,
        expanded_field: Option<String>,
        fold_action: Option<String>,
    },
    AccessibleHitArea {
        role: crate::view::AccessibilityRole,
        name: String,
        action_id: String,
        child: Box<Widget>,
    },
    DragSource {
        payload: Expr,
        action: String,
        child: Box<Widget>,
    },
    DropTarget {
        action: String,
        #[allow(dead_code)]
        accepts: Vec<String>,
        #[allow(dead_code)]
        preview: Option<String>,
        #[allow(dead_code)]
        bind: Option<String>,
        child: Box<Widget>,
    },
    /// A container that claims pinch/pan gestures over its bounds and feeds
    /// their deltas directly into declared `.ame` Float bindings — no host
    /// Rust needed for canvas-free zoom/pan surfaces (REQ-397).
    GestureSurface {
        pinch: Option<String>,
        pan_x: Option<String>,
        pan_y: Option<String>,
        child: Box<Widget>,
    },
    ContextMenu {
        items: Vec<(String, String)>,
        child: Box<Widget>,
    },
    Tooltip {
        #[allow(dead_code)]
        text: String,
        #[allow(dead_code)]
        shortcut: Option<String>,
        #[allow(dead_code)]
        delay_ms: Option<u32>,
        child: Box<Widget>,
    },
    FocusScope {
        #[allow(dead_code)]
        trap: bool,
        child: Box<Widget>,
    },
    AsyncBoundary {
        binding: String,
        loading: Box<Widget>,
        error: Option<Box<Widget>>,
        cancelled: Option<Box<Widget>>,
        timeout: Option<Box<Widget>>,
        content: Box<Widget>,
    },
    SharedElement {
        #[allow(dead_code)]
        key: String,
        child: Box<Widget>,
    },
    Material {
        #[allow(dead_code)]
        material: String,
        child: Box<Widget>,
    },
    PointerLighting {
        #[allow(dead_code)]
        enabled: bool,
        child: Box<Widget>,
    },
    EditableText {
        binding: String,
        action: String,
        #[allow(dead_code)]
        cancel_action: Option<String>,
        #[allow(dead_code)]
        non_empty: bool,
    },
    SyncScroll {
        #[allow(dead_code)]
        views: Vec<String>,
        #[allow(dead_code)]
        proportional: bool,
        child: Box<Widget>,
    },
    ManagedOverlay {
        #[allow(dead_code)]
        id: String,
        #[allow(dead_code)]
        modal: bool,
        #[allow(dead_code)]
        escape_dismiss: bool,
        #[allow(dead_code)]
        focus_return: bool,
        dismiss_action: Option<String>,
        base: Box<Widget>,
        overlay: Box<Widget>,
    },
    EmptyState {
        collection: String,
        on_empty: Box<Widget>,
        content: Box<Widget>,
    },
    Transformable {
        #[allow(dead_code)]
        handles: Vec<String>,
        #[allow(dead_code)]
        preserve_aspect: bool,
        #[allow(dead_code)]
        snap_grid: Option<u32>,
        child: Box<Widget>,
    },
    Badge {
        template: String,
        tone: crate::view::BadgeTone,
    },
    Ledger {
        kind: crate::view::LedgerKind,
        title: String,
        children: Vec<Widget>,
    },
    NotificationToast {
        on_success: Option<String>,
        on_failure: Option<String>,
        priority: Option<crate::notification::ToastPriority>,
        retry_action: Option<String>,
        cancel_action: Option<String>,
        child: Box<Widget>,
    },
    CompositeInput {
        label: String,
        children: Vec<Widget>,
    },
    VirtualList {
        collection: String,
        item_name: String,
        key_field: String,
        height: u32,
        row_height: u32,
        overscan: u32,
        filter: Option<Expr>,
        sort_by: Option<String>,
        sort_descending: bool,
        adaptive_grid: Option<AdaptiveGridOptions>,
        variable_height: Option<Expr>,
        lazy: bool,
        source_id: String,
        body: Box<Widget>,
    },
    /// Horizontally windowed list. Items are laid out left-to-right; the
    /// host pushes only the visible slice for ranges it asks for through
    /// `set_virtual_list_ranges`.
    HorizontalVirtualList {
        collection: String,
        item_name: String,
        key_field: String,
        width: u32,
        height: u32,
        item_width: Option<u32>,
        variable_width: bool,
        overscan: u32,
        filter: Option<Expr>,
        sort_by: Option<String>,
        sort_descending: bool,
        lazy: bool,
        source_id: String,
        body: Box<Widget>,
    },
    DockSpace {
        #[allow(dead_code)]
        binding: String,
        #[allow(dead_code)]
        action: Option<String>,
        #[allow(dead_code)]
        children: Vec<Widget>,
    },
    DockPanel {
        #[allow(dead_code)]
        id: String,
        #[allow(dead_code)]
        title: String,
        #[allow(dead_code)]
        child: Box<Widget>,
    },
}
