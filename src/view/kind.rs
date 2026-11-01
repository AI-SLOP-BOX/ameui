//! Serialized node kinds shared by Rust, `.ame`, and host frontends.

use super::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum ViewKind {
    Canvas {
        canvas_id: String,
    },
    DragSource {
        action_id: String,
        payload: String,
    },
    DropTarget {
        action_id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        accepts: Vec<DropAccept>,
        #[serde(default, skip_serializing_if = "DropPreview::is_default")]
        preview: DropPreview,
    },
    ContextMenu {
        items: Vec<ContextMenuItem>,
    },
    Tooltip {
        text: String,
        delay_ms: u32,
    },
    CursorRegion {
        cursor: CursorShape,
    },
    NotificationToast {
        status: String,
        message: Option<String>,
        duration_ms: u32,
    },
    FocusScope {
        trap: bool,
    },
    VStack,
    HStack,
    Stack {
        axis: StackAxis,
        spacing: u32,
    },
    Wrap {
        item_spacing: u32,
        line_spacing: u32,
    },
    ZStack,
    Positioned {
        top: Option<i32>,
        right: Option<i32>,
        bottom: Option<i32>,
        left: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
    },
    Offset {
        x: i32,
        y: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        initial_x: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        initial_y: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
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
        initial_opacity: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
    },
    IgnorePointer {
        ignoring: bool,
    },
    Scale {
        factor: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
    },
    HoverAction {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enter_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        exit_delay_ms: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hover_group_id: Option<String>,
    },
    FocusAction {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enter_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_action_id: Option<String>,
    },
    Grid {
        columns: u32,
        spacing: u32,
    },
    AdaptiveGrid {
        min_item_width: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_item_width: Option<u32>,
        max_columns: u32,
        spacing: u32,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row_heights: Option<std::sync::Arc<[u32]>>,
        /// Cache hint that must change whenever `row_heights` changes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row_heights_revision: Option<u64>,
        overscan: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grid: Option<AdaptiveGridSpec>,
        total_count: usize,
        start_index: usize,
        source_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scroll_to: Option<u64>,
    },
    Center,
    Overlay {
        dismiss_action_id: Option<String>,
        #[serde(default = "default_true")]
        modal: bool,
        #[serde(default = "default_true")]
        escape_dismiss: bool,
        #[serde(default = "default_true")]
        focus_return: bool,
    },
    PortalAnchor {
        anchor_id: String,
    },
    Portal {
        anchor_id: String,
        placement: PortalPlacement,
    },
    Card,
    CardStyled {
        style: CardStyle,
    },
    TextAlignment {
        alignment: TextAlignment,
    },
    Material {
        spec: MaterialSpec,
    },
    Spacer,
    ScrollView {
        height: u32,
        #[serde(default)]
        follow_bottom: bool,
        #[serde(default)]
        scroll_to: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    SyncScroll {
        views: Vec<String>,
        proportional: bool,
    },
    HorizontalScrollView {
        width: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    Frame {
        width: Option<u32>,
        height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
    },
    RelativeFrame {
        width: Option<f32>,
        height: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
    },
    AspectRatio {
        ratio: f32,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        animation: Option<AnimationSpec>,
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
    },
    ProgressBar {
        value: u8,
    },
    Spinner {
        size: u32,
    },
    Slider {
        value: f32,
        min: f32,
        max: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f32>,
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
        #[serde(default, skip_serializing_if = "is_false")]
        searchable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    Svg {
        source: String,
        width: u32,
        height: u32,
        fit: ImageFit,
    },
    Image {
        source: String,
        width: u32,
        height: u32,
        fit: ImageFit,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon_stroke_width: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon_gap: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        padding_x: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        padding_y: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner_radius: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        border_width: Option<u32>,
        #[serde(default, skip_serializing_if = "is_false")]
        bold: bool,
        #[serde(default, skip_serializing_if = "button_icon_is_leading")]
        icon_placement: ButtonIconPlacement,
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
    },
    SelectionItem {
        group: String,
        key: String,
        action_id: String,
        selected: bool,
    },
    ActionCard {
        action_id: String,
        label: String,
    },
    ActionArea {
        action_id: String,
        label: String,
        #[serde(default)]
        disabled: bool,
    },
    Checkbox {
        label: String,
        checked: bool,
        #[serde(default)]
        indeterminate: bool,
        #[serde(default)]
        disabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    RadioButton {
        group: String,
        key: String,
        label: String,
        selected: bool,
        #[serde(default)]
        disabled: bool,
        action_id: String,
    },
    Switch {
        checked: bool,
        #[serde(default)]
        disabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    Divider {
        orientation: StackAxis,
        thickness: u32,
    },
    TextField {
        value: String,
        placeholder: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prefix: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        suffix: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        clearable: bool,
        invalid: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        password: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        allow_reveal: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        underline: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        change_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submit_action_id: Option<String>,
    },
    TextArea {
        value: String,
        placeholder: String,
        height: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        change_action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submit_action_id: Option<String>,
    },
}

fn button_icon_is_leading(placement: &ButtonIconPlacement) -> bool {
    *placement == ButtonIconPlacement::Leading
}
