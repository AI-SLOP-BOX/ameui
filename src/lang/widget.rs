use super::*;
#[path = "lower/widgets/dock_decl.rs"]
mod dock_decl;
pub(crate) use dock_decl::*;
#[path = "widget_menu_specs.rs"]
mod widget_menu_specs;
pub(crate) use widget_menu_specs::{CommandNodeSpec, ContextMenuNodeSpec, SelectOptionNode};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EnumExpr<T> {
    Literal(T),
    Conditional {
        condition: Expr,
        when_true: Box<EnumExpr<T>>,
        when_false: Box<EnumExpr<T>>,
    },
}

impl<T: Copy> EnumExpr<T> {
    pub(crate) fn check(&self, types: &HashMap<String, AmeType>, label: &str) -> Result<(), String> {
        match self {
            Self::Literal(_) => Ok(()),
            Self::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if check_expression(condition, types).map_err(|e| e.message)? != AmeType::Bool {
                    return Err(format!("{label} condition must have type Bool"));
                }
                when_true.check(types, label)?;
                when_false.check(types, label)
            }
        }
    }

    pub(crate) fn evaluate(&self, states: &dyn StateLookup, label: &str) -> Result<T, String> {
        match self {
            Self::Literal(value) => Ok(*value),
            Self::Conditional {
                condition,
                when_true,
                when_false,
            } => match evaluate(condition, states).map_err(|e| e.message)? {
                Value::Bool(true) => when_true.evaluate(states, label),
                Value::Bool(false) => when_false.evaluate(states, label),
                _ => Err(format!("{label} condition must evaluate to Bool")),
            },
        }
    }
}

#[derive(Debug, Clone)]
#[rustfmt::skip]
pub(crate) enum Widget {
    AlignGroup(Vec<Widget>),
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
    Liquid { child: Box<Widget> },
    BackdropBlur { radius: u32, child: Box<Widget> },
    /// Unified frosted-glass surface (blur / alpha / radius / border / highlight).
    Frosted {
        spec: crate::frosted_panel::FrostedSpec,
        child: Box<Widget>,
    },
    Pendulum {
        frequency_hz: f64,
        amplitude_rad: f64,
        damping_seconds: f64,
        child: Box<Widget>,
    },
    BorderTracer { speed: f64, child: Box<Widget> },
    Reveal { duration_ms: u32, child: Box<Widget> },
    Haze { amplitude_rad: f64, frequency_hz: f64, child: Box<Widget> },
    Glow { child: Box<Widget> },
    Tilt { amplitude_rad: f64, child: Box<Widget> },
    Float { amplitude: f64, child: Box<Widget> },
    Orbit { revolutions_per_second: f64, child: Box<Widget> },
    Radiate { duration_ms: u32, child: Box<Widget> },
    Typewriter { chars_per_second: f64, child: Box<Widget> },
    MotionBlur { spread: f64, child: Box<Widget> },
    PageCurl { peel_deg: f64, child: Box<Widget> },
    Chain { frequency_hz: f64, child: Box<Widget> },
    Collision { frequency_hz: f64, child: Box<Widget> },
    Flocking { child: Box<Widget> },
    HeightReveal { duration_ms: u32, child: Box<Widget> },
    Minimize { duration_ms: u32, child: Box<Widget> },
    RollingNumber {
        value: i64,
        duration_ms: u32,
        child: Box<Widget>,
    },
    ChartLine { duration_ms: u32, child: Box<Widget> },
    ProgressMorph { duration_ms: u32, child: Box<Widget> },
    Shimmer { duration_ms: u32, child: Box<Widget> },
    ZoomLod {
        min_scale: f64,
        max_scale: f64,
        detailed_child: Box<Widget>,
        simple_child: Box<Widget>,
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
    AttachedButton {
        label: String,
        action: String,
        child: Box<Widget>,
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
    Static {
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
        scrollbar: crate::view::ScrollbarVisibility,
        children: Vec<Widget>,
    },
    HorizontalScrollView {
        width: u32,
        scroll_binding: Option<String>,
        scrollbar: crate::view::ScrollbarVisibility,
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
    Skeleton { width: u32, height: u32, radius: u32 },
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
    Decorate {
        spec: crate::view::TextDecoration,
        child: Box<Widget>,
    },
    LineHeight {
        height: u32,
        child: Box<Widget>,
    },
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
        disabled: Option<Expr>,
        track_color: Option<String>,
        active_color: Option<String>,
        thumb_color: Option<String>,
        track_thickness: Option<f32>,
        height: Option<f32>,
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
        interaction_actions: crate::view::TimelineActions,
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
        compact: Option<Expr>,
        fine_step: Option<Expr>,
        default: Option<Expr>,
        precision: Option<Expr>,
    },
    /// REQ-578: rotary knob; lowering supplies optional model defaults.
    Knob {
        binding: String,
        min: f64,
        max: f64,
        action: String,
        step: Option<f64>,
        default: Option<f64>,
        name: Option<String>,
    },
    NodeGraph {
        nodes: String,
        on_move: String,
        on_connect: String,
    },
    Vec2Pad {
        x_binding: String,
        y_binding: String,
        min: f64,
        max: f64,
        action: String,
    },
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
        options: Vec<SelectOptionNode>,
        options_source: Option<Expr>,
        searchable: bool,
        disabled: Option<Expr>,
    },
    CommandPalette {
        commands: Vec<CommandNodeSpec>,
        action: String,
        placeholder: Option<String>,
        autofocus: Option<Expr>,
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
        tone: EnumExpr<ButtonTone>,
        size: EnumExpr<ButtonSize>,
        tooltip: Option<String>,
        disabled: Option<Expr>,
        loading: Option<Expr>,
        icon_name: Option<String>,
        content: Option<Box<Widget>>,
    },
    RadioGroup {
        binding: String,
        action: String,
        options: Vec<(String, String)>,
    },
    TextField {
        binding: String,
        placeholder: String,
        action: String,
        submit_action: Option<String>,
        invalid: Option<Expr>,
        password: Option<Expr>,
        allow_reveal: Option<Expr>,
        secure: Option<bool>,
        debounce_ms: Option<u32>,
        disabled: Option<Expr>,
        read_only: Option<bool>,
        select_stem: Option<bool>,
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
        read_only: Option<bool>,
    },
    Svg {
        source: String,
        width: u32,
        height: u32,
        primary: Option<Expr>,
        secondary: Option<Expr>,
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
        disabled: Option<Expr>,
        strikethrough: Option<Expr>,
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
        /// REQ-544: bound list of selected stable keys (`selection: selected_ids`).
        selection: Option<String>,
        select_action: Option<String>,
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
    DragSource {
        payload: Expr,
        action: String,
        child: Box<Widget>,
    },
    DropTarget {
        action: String,
        accepts: Vec<String>,
        #[allow(dead_code)]
        preview: Option<String>,
        #[allow(dead_code)]
        bind: Option<String>,
        /// REQ-544: stable key of the target row (lowered to a `SelectionItem`).
        key: Option<Expr>,
        /// Selection group the target row belongs to.
        group: Option<String>,
        selected: Option<Expr>,
        /// Optional pure insertion hint: before | inside | after.
        insertion: Option<String>,
        child: Box<Widget>,
    },
    GestureSurface {
        pinch: Option<String>,
        pan_x: Option<String>,
        pan_y: Option<String>,
        child: Box<Widget>,
    },
    MenuBar {
        menus: MenuBarSpec,
    },
    ContextMenu {
        items: Vec<ContextMenuNodeSpec>,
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
    /// REQ-543: named custom cursor for the wrapped canvas region.
    CanvasCursor {
        name: String,
        child: Box<Widget>,
    },
    /// REQ-543: opt the wrapped canvas into a locked pointer grab while dragging.
    CanvasPointerLock {
        enabled: bool,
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
    Badge { template: String, tone: crate::view::BadgeTone },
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
        empty: Option<Box<Widget>>,
    },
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
        id: Option<String>,
        body: Box<Widget>,
    },
    Magnify {
        max_scale: Expr,
        radius: Expr,
        child: Box<Widget>,
    },
    DockSpace {
        binding: String,
        action: Option<String>,
        children: Vec<Widget>,
    },
    DockPanel {
        id: String,
        title: String,
        child: Box<Widget>,
    },
    DockWorkspace(Box<DockWorkspaceDecl>),
    Misc(Box<crate::lang::WidgetMisc>),
}
