use super::*;

#[derive(Debug, Clone)]
pub(super) enum Expr {
    Literal(Value),
    EnumCase {
        enum_id: u32,
        value: String,
    },
    TypedNull(AmeType),
    Variable(String),
    Modifier(ModifierKey),
    Optionalize(Box<Expr>),
    Arithmetic {
        op: ArithmeticOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Negate(Box<Expr>),
    Compare {
        op: CompareOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Logical {
        op: LogicalOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Not(Box<Expr>),
    Length(Box<Expr>),
    Count(Box<Expr>),
    Spacing(SpacingToken),
    Clamp([Box<Expr>; 3]),
    ResponsiveLength([Box<Expr>; 4]),
    ViewportWidth,
    ResponsiveHeight([Box<Expr>; 4]),
    ViewportHeight,
    Coalesce {
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Conditional {
        condition: Box<Expr>,
        when_true: Box<Expr>,
        when_false: Box<Expr>,
    },
}

#[derive(Debug, Clone, Copy)]
pub(super) enum SpacingToken {
    Xsmall,
    Small,
    Medium,
    Large,
    Xlarge,
    Xxlarge,
}

impl SpacingToken {
    pub(super) fn value(self, spacing: crate::theme::SpacingTokens) -> f64 {
        match self {
            Self::Xsmall => spacing.xsmall,
            Self::Small => spacing.small,
            Self::Medium => spacing.medium,
            Self::Large => spacing.large,
            Self::Xlarge => spacing.xlarge,
            Self::Xxlarge => spacing.xxlarge,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum ModifierKey {
    Shift,
    Control,
    Alt,
    Super,
}

#[derive(Debug, Clone)]
pub(super) struct PureFunction {
    pub(super) parameters: Vec<ComponentParameter>,
    pub(super) body: Expr,
}

pub(super) fn substitute_expression<'a>(
    expression: &Expr,
    substitutions: &HashMap<&'a str, &'a Expr>,
) -> Expr {
    match expression {
        Expr::Literal(value) => Expr::Literal(value.clone()),
        Expr::EnumCase { enum_id, value } => Expr::EnumCase {
            enum_id: *enum_id,
            value: value.clone(),
        },
        Expr::TypedNull(ty) => Expr::TypedNull(*ty),
        Expr::Variable(name) => substitutions
            .get(name.as_str())
            .map(|value| (*value).clone())
            .unwrap_or_else(|| Expr::Variable(name.clone())),
        Expr::Modifier(key) => Expr::Modifier(*key),
        Expr::Optionalize(value) => {
            Expr::Optionalize(Box::new(substitute_expression(value, substitutions)))
        }
        Expr::Arithmetic { op, left, right } => Expr::Arithmetic {
            op: *op,
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Negate(value) => Expr::Negate(Box::new(substitute_expression(value, substitutions))),
        Expr::Compare { op, left, right } => Expr::Compare {
            op: *op,
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Logical { op, left, right } => Expr::Logical {
            op: *op,
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Not(value) => Expr::Not(Box::new(substitute_expression(value, substitutions))),
        Expr::Length(value) => Expr::Length(Box::new(substitute_expression(value, substitutions))),
        Expr::Count(value) => Expr::Count(Box::new(substitute_expression(value, substitutions))),
        Expr::Spacing(token) => Expr::Spacing(*token),
        Expr::Clamp(values) => Expr::Clamp(
            values
                .each_ref()
                .map(|value| Box::new(substitute_expression(value, substitutions))),
        ),
        Expr::ResponsiveLength(values) => Expr::ResponsiveLength(
            values
                .each_ref()
                .map(|value| Box::new(substitute_expression(value, substitutions))),
        ),
        Expr::ViewportWidth => Expr::ViewportWidth,
        Expr::ResponsiveHeight(values) => Expr::ResponsiveHeight(
            values
                .each_ref()
                .map(|value| Box::new(substitute_expression(value, substitutions))),
        ),
        Expr::ViewportHeight => Expr::ViewportHeight,
        Expr::Coalesce { left, right } => Expr::Coalesce {
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => Expr::Conditional {
            condition: Box::new(substitute_expression(condition, substitutions)),
            when_true: Box::new(substitute_expression(when_true, substitutions)),
            when_false: Box::new(substitute_expression(when_false, substitutions)),
        },
    }
}

pub(super) fn expanded_expression_size(
    expression: &Expr,
    substitutions: &HashMap<&str, usize>,
    depth: usize,
    limit: usize,
) -> Option<usize> {
    if depth > 256 {
        return None;
    }
    let next_depth = depth + 1;
    let unary_size = |value: &Expr| {
        let total = 1usize.checked_add(expanded_expression_size(
            value,
            substitutions,
            next_depth,
            limit,
        )?)?;
        (total <= limit).then_some(total)
    };
    let binary_size = |left: &Expr, right: &Expr| {
        let left = expanded_expression_size(left, substitutions, next_depth, limit)?;
        let total = 1usize.checked_add(left)?;
        if total > limit {
            return None;
        }
        let total = total.checked_add(expanded_expression_size(
            right,
            substitutions,
            next_depth,
            limit,
        )?)?;
        (total <= limit).then_some(total)
    };
    match expression {
        Expr::Variable(name) => {
            let size = substitutions.get(name.as_str()).copied().unwrap_or(1);
            (size <= limit).then_some(size)
        }
        Expr::Optionalize(value)
        | Expr::Negate(value)
        | Expr::Not(value)
        | Expr::Length(value)
        | Expr::Count(value) => unary_size(value),
        Expr::Spacing(_) => Some(1),
        Expr::Clamp(values) => {
            let mut total = 1usize;
            for value in values {
                total = total.checked_add(expanded_expression_size(
                    value,
                    substitutions,
                    next_depth,
                    limit,
                )?)?;
                if total > limit {
                    return None;
                }
            }
            Some(total)
        }
        Expr::ResponsiveLength(values) => {
            let mut total = 1usize;
            for value in values {
                total = total.checked_add(expanded_expression_size(
                    value,
                    substitutions,
                    next_depth,
                    limit,
                )?)?;
                if total > limit {
                    return None;
                }
            }
            Some(total)
        }
        Expr::ViewportWidth => Some(1),
        Expr::ResponsiveHeight(values) => {
            let mut total = 1usize;
            for value in values {
                total = total.checked_add(expanded_expression_size(
                    value,
                    substitutions,
                    next_depth,
                    limit,
                )?)?;
                if total > limit {
                    return None;
                }
            }
            Some(total)
        }
        Expr::ViewportHeight => Some(1),
        Expr::Arithmetic { left, right, .. }
        | Expr::Compare { left, right, .. }
        | Expr::Logical { left, right, .. }
        | Expr::Coalesce { left, right } => binary_size(left, right),
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            let condition = expanded_expression_size(condition, substitutions, next_depth, limit)?;
            let when_true = expanded_expression_size(when_true, substitutions, next_depth, limit)?;
            let when_false =
                expanded_expression_size(when_false, substitutions, next_depth, limit)?;
            let total = 1usize
                .checked_add(condition)?
                .checked_add(when_true)?
                .checked_add(when_false)?;
            (total <= limit).then_some(total)
        }
        Expr::Literal(_) | Expr::EnumCase { .. } | Expr::TypedNull(_) | Expr::Modifier(_) => {
            Some(1)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LogicalOp {
    And,
    Or,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum ArithmeticOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CompareOp {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Debug, Clone)]
pub(super) struct Assignment {
    pub(super) name: String,
    pub(super) value: Expr,
}

#[derive(Debug, Clone)]
pub(super) struct ComponentParameter {
    pub(super) name: String,
    pub(super) ty: AmeType,
}

#[derive(Debug, Clone)]
pub(super) struct Component {
    pub(super) parameters: Vec<ComponentParameter>,
    pub(super) body: Widget,
    pub(super) has_children_slot: bool,
}

#[derive(Debug, Clone)]
pub(super) enum Widget {
    Canvas(String),
    Stack {
        axis: StackAxis,
        spacing: Expr,
        children: Vec<Widget>,
    },
    Wrap {
        item_spacing: Expr,
        line_spacing: Expr,
        children: Vec<Widget>,
    },
    ZStack(Vec<Widget>),
    Positioned {
        top: Option<Expr>,
        right: Option<Expr>,
        bottom: Option<Expr>,
        left: Option<Expr>,
        width: Option<Expr>,
        height: Option<Expr>,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    Offset {
        x: Expr,
        y: Expr,
        animation: Option<AnimationSpec>,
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
    Opacity {
        binding: String,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    IgnorePointer {
        binding: String,
        child: Box<Widget>,
    },
    AnimatedVisibility {
        binding: String,
        animation: AnimationSpec,
        slide_x: Option<Expr>,
        slide_y: Option<Expr>,
        child: Box<Widget>,
    },
    Scale {
        factor: Expr,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    Grid {
        columns: u32,
        spacing: Expr,
        children: Vec<Widget>,
    },
    AdaptiveGrid {
        min_item_width: u32,
        max_item_width: Option<u32>,
        max_columns: u32,
        spacing: Expr,
        children: Vec<Widget>,
    },
    GridSpan {
        column: Option<u32>,
        row: Option<u32>,
        columns: u32,
        rows: u32,
        child: Box<Widget>,
    },
    Center(Vec<Widget>),
    PortalAnchor {
        anchor_id: String,
        child: Box<Widget>,
    },
    Portal {
        anchor_id: String,
        placement: crate::view::PortalPlacement,
        child: Box<Widget>,
    },
    Card(Vec<Widget>),
    StyledCard {
        children: Vec<Widget>,
        surface: Option<bool>,
        border: Option<bool>,
        radius: Option<Expr>,
        radius_left: Option<Expr>,
        radius_right: Option<Expr>,
        border_style: Option<crate::view::BorderStyle>,
        elevation: Option<Expr>,
        padding: Option<Expr>,
        spacing: Option<Expr>,
    },
    ActionCard {
        action: String,
        label: String,
        children: Vec<Widget>,
    },
    ActionArea {
        action: String,
        label: String,
        child: Box<Widget>,
    },
    Overlay {
        children: Vec<Widget>,
        dismiss_action: Option<String>,
    },
    Padding {
        amount: Expr,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    PaddingXY {
        horizontal: Expr,
        vertical: Expr,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    PaddingEdges {
        top: Expr,
        right: Expr,
        bottom: Expr,
        left: Expr,
        animation: Option<AnimationSpec>,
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
    DynamicFrame {
        width: Option<Expr>,
        height: Option<Expr>,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    RelativeFrame {
        width: Option<Expr>,
        height: Option<Expr>,
        min_width: Option<Expr>,
        max_width: Option<Expr>,
        min_height: Option<Expr>,
        max_height: Option<Expr>,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    Accessible {
        role: AccessibilityRole,
        name: String,
        description: Option<String>,
        child: Box<Widget>,
    },
    TabOrder {
        order: u32,
        child: Box<Widget>,
    },
    FocusPolicy {
        policy: crate::view::FocusPolicy,
        child: Box<Widget>,
    },
    AspectRatio {
        ratio: Expr,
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
    HoverAction {
        enter_action: Option<String>,
        exit_action: Option<String>,
        exit_delay_ms: u32,
        hover_group: Option<String>,
        child: Box<Widget>,
    },
    FocusAction {
        enter_action: Option<String>,
        exit_action: Option<String>,
        child: Box<Widget>,
    },
    Dialog {
        open: Expr,
        action: String,
        base: Box<Widget>,
        content: Box<Widget>,
    },
    ScrollView {
        height: Expr,
        follow_binding: Option<String>,
        scroll_binding: Option<String>,
        id: Option<String>,
        children: Vec<Widget>,
    },
    HorizontalScrollView {
        width: Expr,
        id: Option<String>,
        children: Vec<Widget>,
    },
    Divider {
        vertical: bool,
        thickness: u32,
    },
    Spacer,
    Text(String),
    Markdown(String),
    CodeText(String),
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
    /// Plain text whose content is bolded without interpreting it as Markdown.
    TextBold(String),
    TextBoldExpression(Expr),
    TextAlignment {
        alignment: crate::view::TextAlignment,
        child: Box<Widget>,
    },
    Title(String),
    Caption(String),
    ProgressBar(ProgressBarValue),
    Spinner(u32),
    Rating {
        binding: String,
        max: u8,
        action: String,
    },
    Slider {
        binding: String,
        min: f64,
        max: f64,
        step: Option<f64>,
        action: String,
    },
    DragValue {
        binding: String,
        min: f64,
        max: f64,
        action: String,
    },
    Select {
        binding: String,
        action: String,
        options: Vec<SelectOption>,
        searchable: bool,
    },
    RadioGroup {
        binding: String,
        action: String,
        options: Vec<SelectOption>,
    },
    Tabs {
        binding: String,
        action: String,
        tabs: Vec<TabItem>,
    },
    DockSpace {
        layout_binding: String,
        action: String,
        initial_layout: Option<crate::docking::DockLayout>,
        panels: Vec<DockPanelDecl>,
    },
    Button {
        label: String,
        icon_name: Option<String>,
        icon_stroke_width: Option<f32>,
        icon_gap: Option<u32>,
        padding_x: Option<u32>,
        padding_y: Option<u32>,
        corner_radius: Option<u32>,
        border_width: Option<u32>,
        bold: bool,
        icon_placement: crate::view::ButtonIconPlacement,
        action: String,
        tone: ButtonTone,
        size: ButtonSize,
        tooltip: Option<String>,
        disabled: Option<Expr>,
        loading: Option<Expr>,
    },
    NavigationItem {
        label: String,
        width: Expr,
        compact_width: Option<u32>,
        collapse_breakpoint: Option<u32>,
        selected: Expr,
        group: String,
        key: Expr,
        action: String,
        gap: Option<u32>,
        padding_x: Option<u32>,
        padding_y: Option<u32>,
        icon: Box<Widget>,
    },
    TextField {
        binding: String,
        placeholder: String,
        prefix: Option<String>,
        suffix: Option<String>,
        clearable: bool,
        action: String,
        submit_action: Option<String>,
        invalid: Option<Expr>,
        password: bool,
        allow_reveal: bool,
        underline: bool,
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
        stroke_width: Option<f32>,
    },
    Image {
        source: Expr,
        width: u32,
        height: u32,
    },
    AssetImage {
        asset_id: Expr,
        revision: Expr,
        width: Expr,
        height: Expr,
    },
    Checkbox {
        label: String,
        binding: String,
        mixed: Option<Expr>,
        action: String,
    },
    Switch {
        binding: String,
        action: String,
        disabled: Option<Expr>,
    },
    Badge {
        label: String,
        child: Box<Widget>,
    },
    Chip {
        label: String,
    },
    Stepper {
        value: Expr,
        min: i64,
        max: i64,
        step: i64,
        action: String,
    },
    Breadcrumb {
        items: Vec<(String, String)>,
        action: String,
    },
    Pagination {
        current_page: Expr,
        page_count: Expr,
        action: String,
    },
    CollapsibleSection {
        title: String,
        expanded: Expr,
        action: String,
        child: Box<Widget>,
    },
    If {
        condition: Expr,
        then_widget: Box<Widget>,
        else_widget: Option<Box<Widget>>,
    },
    Responsive {
        breakpoint: u32,
        regular_breakpoint: Option<u32>,
        width_binding: Option<String>,
        compact: Option<Box<Widget>>,
        regular: Option<Box<Widget>>,
        wide: Box<Widget>,
    },
    AdaptiveNavigationRail {
        collapse_breakpoint: u32,
        expanded_width: u32,
        compact_width: u32,
        children: Vec<Widget>,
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
        height_binding: Option<String>,
        row_height: Option<u32>,
        row_height_field: Option<String>,
        row_heights_revision: Option<String>,
        overscan: Option<u32>,
        scroll_to: Option<String>,
        adaptive_grid: Option<AdaptiveGridDecl>,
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
    },
    Table {
        collection: String,
        key_field: String,
        height: u32,
        row_height: u32,
        overscan: u32,
        source_id: String,
        sort_action: Option<String>,
        selected_field: Option<String>,
        select_action: Option<String>,
        horizontal_scroll: Option<(String, u32)>,
        columns: Vec<TableColumn>,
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
        child: Box<Widget>,
    },
    ContextMenu {
        items: Vec<ContextMenuEntry>,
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
    CursorRegion {
        cursor: crate::view::CursorShape,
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
        id: String,
        modal: bool,
        escape_dismiss: bool,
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
    NotificationToast {
        status_binding: String,
        on_success: Option<String>,
        on_failure: Option<String>,
        duration_ms: u32,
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
        body: Box<Widget>,
    },
}

#[derive(Debug, Clone)]
pub(super) enum ContextMenuEntry {
    Item {
        label: String,
        action: String,
    },
    Separator,
    Submenu {
        label: String,
        items: Vec<ContextMenuEntry>,
    },
}

#[derive(Debug, Clone)]
pub(super) enum ProgressBarValue {
    Literal(u8),
    Binding(String),
}

#[derive(Debug, Clone)]
pub(super) struct TabItem {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) content: Widget,
}

#[derive(Debug, Clone)]
pub(super) struct DockPanelDecl {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) content: Widget,
}

#[derive(Debug, Clone)]
pub(super) struct AdaptiveGridDecl {
    pub(super) min_item_width: u32,
    pub(super) max_item_width: Option<u32>,
    pub(super) max_columns: u32,
    pub(super) spacing: Expr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ThemeMode {
    #[default]
    Light,
    Dark,
    Carbon,
    System,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ThemeOverrides {
    pub(super) accent: Option<[u8; 3]>,
    pub(super) background: Option<[u8; 3]>,
    pub(super) surface: Option<[u8; 3]>,
    pub(super) border: Option<[u8; 3]>,
    pub(super) text: Option<[u8; 3]>,
    pub(super) secondary_text: Option<[u8; 3]>,
    pub(super) placeholder_text: Option<[u8; 3]>,
    pub(super) input_background: Option<[u8; 3]>,
    pub(super) input_border: Option<[u8; 3]>,
    pub(super) panel_radius: Option<f64>,
    pub(super) panel_padding_x: Option<f64>,
    pub(super) panel_padding_y: Option<f64>,
    pub(super) control_radius: Option<f64>,
    pub(super) input_radius: Option<f64>,
    pub(super) scrollbar_width: Option<f32>,
    pub(super) scrollbar_hover_width: Option<f32>,
    pub(super) scrollbar_inset: Option<f32>,
    pub(super) scrollbar_auto_hide: Option<bool>,
    pub(super) scrollbar_auto_hide_delay_ms: Option<u32>,
    pub(super) scrollbar_fade_duration_ms: Option<u32>,
    pub(super) scrollbar_opacity: Option<f32>,
    pub(super) scrollbar_hover_opacity: Option<f32>,
    pub(super) motion_scale: Option<f32>,
    pub(super) density: Option<crate::theme::UiDensity>,
    pub(super) spacing_xsmall: Option<f64>,
    pub(super) spacing_small: Option<f64>,
    pub(super) spacing_medium: Option<f64>,
    pub(super) spacing_large: Option<f64>,
    pub(super) spacing_xlarge: Option<f64>,
    pub(super) spacing_xxlarge: Option<f64>,
    pub(super) body_size: Option<u32>,
    pub(super) input_size: Option<u32>,
    pub(super) title_size: Option<u32>,
    pub(super) caption_size: Option<u32>,
    pub(super) button_small_size: Option<u32>,
    pub(super) button_regular_size: Option<u32>,
    pub(super) button_large_size: Option<u32>,
}
