//! Declarative view descriptions and their compositional builder API.

use super::*;

/// Layout controls for a navigation row. Values are logical pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationItemLayout {
    pub width: u32,
    pub selected: bool,
    pub group: String,
    pub key: String,
    pub action_id: String,
    pub gap: u32,
    pub padding_x: u32,
    pub padding_y: u32,
}
use crate::state::StateId;

/// A small declarative view description that can be converted into a shared tree.
pub enum View {
    Tracked {
        view: Box<View>,
        dependencies: Vec<StateId>,
    },
    Accessible {
        child: Box<View>,
        properties: AccessibilityProperties,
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
    ContextMenu {
        items: Vec<ContextMenuItem>,
        child: Box<View>,
    },
    Tooltip {
        text: String,
        delay_ms: u32,
        child: Box<View>,
    },
    CursorRegion {
        cursor: CursorShape,
        child: Box<View>,
    },
    NotificationToast {
        status: String,
        message: Option<String>,
        duration_ms: u32,
        child: Box<View>,
    },
    FocusScope {
        trap: bool,
        child: Box<View>,
    },
    SelectionItem {
        group: String,
        key: String,
        action_id: String,
        selected: bool,
        child: Box<View>,
    },
    /// A card-sized action surface that responds to pointer, keyboard, and accessibility activation.
    ActionCard {
        action_id: String,
        label: String,
        children: Vec<View>,
    },
    /// Adds an accessible activation target without adding paint, padding, or
    /// an intrinsic size of its own.
    ActionArea {
        action_id: String,
        label: String,
        disabled: bool,
        child: Box<View>,
    },
    VStack(Vec<View>),
    HStack(Vec<View>),
    Stack {
        axis: StackAxis,
        spacing: u32,
        children: Vec<View>,
    },
    Wrap {
        item_spacing: u32,
        line_spacing: u32,
        children: Vec<View>,
    },
    /// Layers children in paint order. The first child defines the stack's size.
    ZStack(Vec<View>),
    /// Layers stable-keyed children in paint order, preserving page identities
    /// when pages enter or leave an animated stack.
    KeyedZStack(Vec<(StableKey, View)>),
    /// Positions a child against the nearest ZStack using logical-pixel insets.
    Positioned {
        top: Option<i32>,
        right: Option<i32>,
        bottom: Option<i32>,
        left: Option<i32>,
        width: Option<u32>,
        height: Option<u32>,
        animation: Option<AnimationSpec>,
        child: Box<View>,
    },
    /// Applies a visual offset while preserving this view's place in its layout flow.
    Offset {
        x: i32,
        y: i32,
        initial_x: Option<i32>,
        initial_y: Option<i32>,
        animation: Option<AnimationSpec>,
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
        initial_opacity: Option<f32>,
        animation: Option<AnimationSpec>,
        child: Box<View>,
    },
    /// Paints a subtree while optionally removing it from pointer hit testing.
    IgnorePointer {
        ignoring: bool,
        child: Box<View>,
    },
    /// Scales a subtree around its layout center without changing its layout slot.
    Scale {
        factor: f32,
        animation: Option<AnimationSpec>,
        child: Box<View>,
    },
    /// Invokes declared actions when the pointer enters or leaves a view's
    /// painted bounds. The wrapper itself has no visual effect.
    HoverAction {
        enter_action_id: Option<String>,
        exit_action_id: Option<String>,
        exit_delay_ms: u32,
        hover_group_id: Option<String>,
        child: Box<View>,
    },
    /// Invokes actions when keyboard or accessibility focus enters or leaves
    /// any focusable descendant. This is independent of pointer hover.
    FocusAction {
        enter_action_id: Option<String>,
        exit_action_id: Option<String>,
        child: Box<View>,
    },
    Grid {
        columns: u32,
        spacing: u32,
        children: Vec<View>,
    },
    AdaptiveGrid {
        min_item_width: u32,
        max_item_width: Option<u32>,
        max_columns: u32,
        spacing: u32,
        children: Vec<View>,
    },
    /// Selects compact, regular, or wide content from this container's
    /// measured width instead of the app window width.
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
        row_heights: Option<std::sync::Arc<[u32]>>,
        row_heights_revision: Option<u64>,
        overscan: u32,
        grid: Option<AdaptiveGridSpec>,
        total_count: usize,
        start_index: usize,
        source_id: Option<String>,
        scroll_to: Option<u64>,
        children: Vec<(StableKey, View)>,
    },
    Center(Vec<View>),
    /// Keeps a base view and a centered foreground layer in the same viewport.
    /// The flags control modality, Escape dismissal, and focus restoration.
    Overlay {
        base: Box<View>,
        foreground: Box<View>,
        dismiss_action_id: Option<String>,
        modal: bool,
        escape_dismiss: bool,
        focus_return: bool,
    },
    /// Marks the visible rectangle used to position a window-level portal.
    PortalAnchor {
        anchor_id: String,
        child: Box<View>,
    },
    /// Paints a child above the entire window, positioned relative to a named anchor.
    Portal {
        anchor_id: String,
        placement: PortalPlacement,
        child: Box<View>,
    },
    Card(Vec<View>),
    /// A card with independently configurable surface, border, and corner radius.
    CardStyled {
        children: Vec<View>,
        style: CardStyle,
    },
    /// Aligns rendered text to the left, center, or right within its layout box.
    TextAlignment {
        alignment: TextAlignment,
        child: Box<View>,
    },
    Material {
        spec: MaterialSpec,
        child: Box<View>,
    },
    Spacer,
    ScrollView {
        height: u32,
        follow_bottom: bool,
        scroll_to: Option<i64>,
        id: Option<String>,
        children: Vec<View>,
    },
    HorizontalScrollView {
        width: u32,
        id: Option<String>,
        children: Vec<View>,
    },
    SyncScroll {
        views: Vec<String>,
        proportional: bool,
        child: Box<View>,
    },
    Frame {
        width: Option<u32>,
        height: Option<u32>,
        child: Box<View>,
    },
    AnimatedFrame {
        width: Option<u32>,
        height: Option<u32>,
        animation: AnimationSpec,
        child: Box<View>,
    },
    /// Constrains this view to fractions of its parent's available width and/or height.
    RelativeFrame {
        width: Option<f32>,
        height: Option<f32>,
        min_width: Option<u32>,
        max_width: Option<u32>,
        min_height: Option<u32>,
        max_height: Option<u32>,
        child: Box<View>,
    },
    /// Animates parent-relative frame fractions while keeping layout and hit testing in sync.
    AnimatedRelativeFrame {
        width: Option<f32>,
        height: Option<f32>,
        min_width: Option<u32>,
        max_width: Option<u32>,
        min_height: Option<u32>,
        max_height: Option<u32>,
        animation: AnimationSpec,
        child: Box<View>,
    },
    /// Fills the available width and derives the child's height from its ratio.
    AspectRatio {
        ratio: f32,
        child: Box<View>,
    },
    Grow {
        weight: u32,
        child: Box<View>,
    },
    /// A table column track shared by the sticky header and every virtual row.
    TableColumnTrack {
        index: u32,
        width: Option<u32>,
        header: bool,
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
    Padding {
        insets: EdgeInsets,
        child: Box<View>,
    },
    AnimatedPadding {
        insets: EdgeInsets,
        animation: AnimationSpec,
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
    TextSized {
        text: String,
        size: u32,
        role: TextRole,
    },
    Title(String),
    Caption(String),
    ProgressBar(u8),
    /// An animated indeterminate progress indicator with a fixed logical size.
    Spinner(u32),
    Slider(SliderView),
    Select(SelectView),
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
    Button(ButtonView),
    Checkbox(CheckboxView),
    RadioButton(RadioButtonView),
    Switch(SwitchView),
    Divider(DividerView),
    TextField(TextFieldView),
    TextArea(TextAreaView),
}

impl View {
    /// Creates one controlled option in an exclusive radio group.
    /// Activate it with the supplied action ID; the event payload is the
    /// replacement selection (`group`, `key`, `mode = Replace`).
    pub fn radio_button(
        group: impl Into<String>,
        key: impl Into<String>,
        label: impl Into<String>,
        selected: bool,
        action_id: impl Into<String>,
    ) -> Self {
        Self::RadioButton(RadioButtonView::new(group, key, label, selected, action_id))
    }

    /// Renders a standalone code label with a monospace face.
    pub fn monospace_text(text: impl Into<String>) -> Self {
        Self::Markdown(vec![TextSpan {
            text: text.into(),
            style: TextSpanStyle::Code,
            target: None,
        }])
    }

    /// Reserves a layout-backed custom drawing surface for the host app.
    /// The host receives its bounds through `App::draw_canvas` while the
    /// ordinary `.ame` or Rust tree retains ownership of layout and stacking.
    pub fn canvas(id: impl Into<String>) -> Self {
        Self::Canvas(id.into())
    }

    /// Makes a view a drag source. Once a pointer drag crosses the platform
    /// threshold, the named action receives the stable payload string.
    pub fn drag_source(
        action_id: impl Into<String>,
        payload: impl Into<String>,
        child: View,
    ) -> Self {
        Self::DragSource {
            action_id: action_id.into(),
            payload: payload.into(),
            child: Box::new(child),
        }
    }

    /// Makes a view a drop target. Its action receives the active drag payload.
    pub fn drop_target(action_id: impl Into<String>, child: View) -> Self {
        Self::drop_target_with_options(action_id, Vec::new(), DropPreview::default(), child)
    }

    /// Makes a view a drop target with payload-type filtering and a chosen
    /// hover preview. An empty `accepts` list accepts every payload type.
    pub fn drop_target_with_options(
        action_id: impl Into<String>,
        accepts: Vec<DropAccept>,
        preview: DropPreview,
        child: View,
    ) -> Self {
        Self::DropTarget {
            action_id: action_id.into(),
            accepts,
            preview,
            child: Box::new(child),
        }
    }

    /// Adds a native-feeling, keyboard-dismissible context menu to a view.
    /// Each item's action ID is delivered through `AmeEvent::ActionInvoked`.
    pub fn context_menu(child: impl Into<View>, items: Vec<ContextMenuItem>) -> Self {
        Self::ContextMenu {
            items,
            child: Box::new(child.into()),
        }
    }

    /// Adds a delayed tooltip to any view. It appears after pointer hover or
    /// keyboard focus; a zero delay shows it on the next update. Delays are
    /// limited to ten seconds by tree validation.
    pub fn tooltip(text: impl Into<String>, delay_ms: u32, child: impl Into<View>) -> Self {
        Self::Tooltip {
            text: text.into(),
            delay_ms,
            child: Box::new(child.into()),
        }
    }

    /// Requests a native cursor shape while the pointer is inside this view.
    /// More specific active interactions (such as dragging a splitter) take precedence.
    pub fn cursor_region(cursor: CursorShape, child: impl Into<View>) -> Self {
        Self::CursorRegion {
            cursor,
            child: Box::new(child.into()),
        }
    }

    /// Shows a transient toast when an async status enters a terminal state.
    /// `status` is the current binding value; `message` is `Some` for a
    /// success or failure state and `None` while the operation is pending.
    pub fn notification_toast(
        child: impl Into<View>,
        status: impl Into<String>,
        message: Option<String>,
        duration_ms: u32,
    ) -> Self {
        Self::NotificationToast {
            status: status.into(),
            message,
            duration_ms,
            child: Box::new(child.into()),
        }
    }

    /// Groups descendants into a focus scope. When `trap` is true, Tab and
    /// Shift+Tab cycle inside the scope while focus remains within it.
    pub fn focus_scope(child: impl Into<View>, trap: bool) -> Self {
        Self::FocusScope {
            trap,
            child: Box::new(child.into()),
        }
    }

    /// Lays out children in rows, wrapping them when the available width is full.
    pub fn wrap(item_spacing: u32, line_spacing: u32, children: Vec<View>) -> Self {
        Self::Wrap {
            item_spacing,
            line_spacing,
            children,
        }
    }

    /// Makes an arbitrary row or compound view respond to multi-selection.
    pub fn selection_item(
        child: impl Into<View>,
        group: impl Into<String>,
        key: impl Into<String>,
        action_id: impl Into<String>,
        selected: bool,
    ) -> Self {
        Self::SelectionItem {
            group: group.into(),
            key: key.into(),
            action_id: action_id.into(),
            selected,
            child: Box::new(child.into()),
        }
    }

    /// Creates a card-sized, fully clickable action surface.
    pub fn action_card(
        action_id: impl Into<String>,
        label: impl Into<String>,
        children: Vec<View>,
    ) -> Self {
        Self::ActionCard {
            action_id: action_id.into(),
            label: label.into(),
            children,
        }
    }

    /// Makes the child's existing bounds clickable and keyboard accessible,
    /// without drawing a button surface or changing its layout size.
    pub fn action_area(
        action_id: impl Into<String>,
        label: impl Into<String>,
        child: impl Into<View>,
    ) -> Self {
        Self::ActionArea {
            action_id: action_id.into(),
            label: label.into(),
            disabled: false,
            child: Box::new(child.into()),
        }
    }

    /// Builds a full-width navigation row with a reserved icon slot, label,
    /// and the shared selected-row treatment. Keeping the icon inside its own
    /// frame and padding the content prevents it from colliding with the
    /// selection rail at the row's leading edge.
    pub fn navigation_item(
        label: impl ToString,
        icon: impl Into<View>,
        width: u32,
        selected: bool,
        group: impl Into<String>,
        key: impl Into<String>,
        action_id: impl Into<String>,
    ) -> Self {
        Self::navigation_item_with_layout(
            label,
            icon,
            NavigationItemLayout {
                width,
                selected,
                group: group.into(),
                key: key.into(),
                action_id: action_id.into(),
                gap: 12,
                padding_x: 15,
                padding_y: 0,
            },
        )
    }

    /// Builds a navigation row with explicit icon gap and horizontal/vertical
    /// content insets, useful for dense sidebars and compact tool navigation.
    pub fn navigation_item_with_layout(
        label: impl ToString,
        icon: impl Into<View>,
        layout: NavigationItemLayout,
    ) -> Self {
        let NavigationItemLayout {
            width,
            selected,
            group,
            key,
            action_id,
            gap,
            padding_x,
            padding_y,
        } = layout;
        let accessible_label = label.to_string();
        let icon = View::Frame {
            width: Some(20),
            height: Some(20),
            child: Box::new(icon.into()),
        };
        let icon = icon.align(CrossAlignment::Center);
        let label = View::Grow {
            weight: 1,
            child: Box::new(
                View::TextSized {
                    text: accessible_label.clone(),
                    size: 15,
                    role: TextRole::Body,
                }
                .align(CrossAlignment::Center),
            ),
        }
        .align(CrossAlignment::Stretch);
        let content = View::Stack {
            axis: StackAxis::Horizontal,
            spacing: gap,
            children: vec![icon, label],
        }
        .padding_insets(EdgeInsets {
            top: padding_y,
            // Keep the historical one-pixel leading bias that clears the
            // selection rail while exposing one compact horizontal inset.
            right: padding_x.saturating_sub(1),
            bottom: padding_y,
            left: padding_x.saturating_add(1),
        });
        let row = View::Frame {
            width: Some(width),
            // Keep selection paint close to the label's 22px line box; explicit
            // vertical padding grows the row instead of stacking theme padding.
            height: Some(24 + padding_y.saturating_mul(2)),
            child: Box::new(content),
        };
        Self::accessible(
            Self::selection_item(row, group, key, action_id, selected),
            AccessibilityRole::Button,
            accessible_label,
        )
    }

    /// Adds language-neutral screen-reader semantics to a view without changing
    /// its visual layout or event identity.
    pub fn accessible(
        child: impl Into<View>,
        role: AccessibilityRole,
        name: impl Into<String>,
    ) -> Self {
        Self::Accessible {
            child: Box::new(child.into()),
            properties: AccessibilityProperties {
                role: Some(role),
                name: Some(name.into()),
                description: None,
                expanded: None,
                selected: None,
                level: None,
                tab_order: None,
                focus_policy: None,
            },
        }
    }

    /// Adds an accessibility role while preserving the child's inferred or
    /// explicitly assigned accessible name and description.
    pub fn with_accessibility_role(self, role: AccessibilityRole) -> Self {
        match self {
            Self::Accessible {
                child,
                mut properties,
            } => {
                properties.role = Some(role);
                Self::Accessible { child, properties }
            }
            child => Self::Accessible {
                child: Box::new(child),
                properties: AccessibilityProperties {
                    role: Some(role),
                    name: None,
                    description: None,
                    expanded: None,
                    selected: None,
                    level: None,
                    tab_order: None,
                    focus_policy: None,
                },
            },
        }
    }

    /// Announces whether this accessible item is expanded or collapsed.
    pub fn with_accessibility_expanded(self, expanded: bool) -> Self {
        self.with_accessibility_properties(|properties| properties.expanded = Some(expanded))
    }

    /// Announces whether this item is selected. `false` is explicit and is
    /// distinct from a view that does not participate in selection.
    pub fn with_accessibility_selected(self, selected: bool) -> Self {
        self.with_accessibility_properties(|properties| properties.selected = Some(selected))
    }

    /// Sets a one-based hierarchy level for tree items and outline rows.
    pub fn with_accessibility_level(self, level: u32) -> Self {
        self.with_accessibility_properties(|properties| properties.level = Some(level.max(1)))
    }

    fn with_accessibility_properties(
        self,
        update: impl FnOnce(&mut AccessibilityProperties),
    ) -> Self {
        match self {
            Self::Accessible {
                child,
                mut properties,
            } => {
                update(&mut properties);
                Self::Accessible { child, properties }
            }
            child => {
                let mut properties = AccessibilityProperties::default();
                update(&mut properties);
                Self::Accessible {
                    child: Box::new(child),
                    properties,
                }
            }
        }
    }

    /// Places this focusable view at an explicit position in Tab traversal.
    /// Lower values are visited first; equal values and unspecified views keep
    /// their declaration order. This helps grids whose tree order differs from
    /// the intended keyboard reading order.
    pub fn tab_order(mut self, order: i32) -> Self {
        match &mut self {
            Self::Accessible { properties, .. } => properties.tab_order = Some(order),
            _ => {
                let properties = AccessibilityProperties {
                    tab_order: Some(order),
                    ..AccessibilityProperties::default()
                };
                self = Self::Accessible {
                    child: Box::new(self),
                    properties,
                };
            }
        }
        self
    }

    /// Sets whether this view accepts pointer focus, Tab focus, both, or neither.
    pub fn focus_policy(mut self, policy: FocusPolicy) -> Self {
        match &mut self {
            Self::Accessible { properties, .. } => properties.focus_policy = Some(policy),
            _ => {
                let properties = AccessibilityProperties {
                    focus_policy: Some(policy),
                    ..AccessibilityProperties::default()
                };
                self = Self::Accessible {
                    child: Box::new(self),
                    properties,
                };
            }
        }
        self
    }

    /// Exposes changing status text as a polite screen-reader live region.
    /// Rebuild this view with the latest message when the status changes.
    pub fn status(message: impl Into<String>) -> Self {
        let message = message.into();
        Self::accessible(
            Self::Text(message.clone()),
            AccessibilityRole::Status,
            message,
        )
    }

    /// Invokes optional named actions when the pointer enters or leaves this
    /// view. Actions are delivered only when the pointer crosses the view's
    /// visible, clipped bounds; use the actions to update state and animate
    /// related layout or opacity values.
    pub fn on_hover(self, enter_action_id: Option<String>, exit_action_id: Option<String>) -> Self {
        Self::HoverAction {
            enter_action_id,
            exit_action_id,
            exit_delay_ms: 0,
            hover_group_id: None,
            child: Box::new(self),
        }
    }

    /// Invokes the exit action only after the pointer has remained outside
    /// this view for `exit_delay_ms`. Re-entering cancels the pending exit.
    /// This is useful for edge-revealed panels whose trigger and content are
    /// separated by a small pointer gap.
    pub fn on_hover_with_exit_delay(
        self,
        enter_action_id: Option<String>,
        exit_action_id: Option<String>,
        exit_delay_ms: u32,
    ) -> Self {
        Self::HoverAction {
            enter_action_id,
            exit_action_id,
            exit_delay_ms,
            hover_group_id: None,
            child: Box::new(self),
        }
    }

    /// Attaches a view to a named hover group. While any wrapper in the group
    /// is hovered, pending delayed exits for the group are cancelled. This
    /// keeps a panel open while the pointer crosses its edge trigger into its
    /// content.
    pub fn on_hover_group(
        self,
        group_id: impl Into<String>,
        enter_action_id: Option<String>,
        exit_action_id: Option<String>,
        exit_delay_ms: u32,
    ) -> Self {
        Self::HoverAction {
            enter_action_id,
            exit_action_id,
            exit_delay_ms,
            hover_group_id: Some(group_id.into()),
            child: Box::new(self),
        }
    }

    /// Invokes optional actions when focus enters or leaves this view's
    /// focusable descendants, including keyboard and accessibility focus.
    pub fn on_focus(self, enter_action_id: Option<String>, exit_action_id: Option<String>) -> Self {
        Self::FocusAction {
            enter_action_id,
            exit_action_id,
            child: Box::new(self),
        }
    }

    /// Adds a longer screen-reader description to a view.
    pub fn with_accessibility_description(mut self, description: impl Into<String>) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.description = Some(description.into());
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    role: None,
                    name: None,
                    description: Some(description.into()),
                    expanded: None,
                    selected: None,
                    level: None,
                    tab_order: None,
                    focus_policy: None,
                },
            }
        }
    }
    /// Places a modal-style foreground over a full-size base view.
    pub fn overlay(base: impl Into<View>, foreground: impl Into<View>) -> Self {
        Self::Overlay {
            base: Box::new(base.into()),
            foreground: Box::new(View::Center(vec![foreground.into()])),
            dismiss_action_id: None,
            modal: true,
            escape_dismiss: true,
            focus_return: true,
        }
    }

    /// Builds a centered dialog card with a desktop-friendly default width.
    ///
    /// Use it as the foreground of [`View::overlay`]. The explicit 400–560px
    /// bounds prevent short titles and compact contents from collapsing into
    /// narrow columns. Narrow-window adaptation remains the caller's concern.
    pub fn dialog(title: impl Into<String>, content: impl Into<View>) -> Self {
        let body = View::Card(vec![View::VStack(vec![
            View::Title(title.into()),
            content.into(),
        ])]);
        View::LayoutLimits {
            min_width: Some(400),
            max_width: Some(560),
            min_height: None,
            max_height: None,
            child: Box::new(body),
        }
    }

    /// Creates a modal overlay whose backdrop and Escape key invoke a named action.
    pub fn overlay_with_dismissal(
        base: impl Into<View>,
        foreground: impl Into<View>,
        action_id: impl Into<String>,
    ) -> Self {
        Self::Overlay {
            base: Box::new(base.into()),
            foreground: Box::new(View::Center(vec![foreground.into()])),
            dismiss_action_id: Some(action_id.into()),
            modal: true,
            escape_dismiss: true,
            focus_return: true,
        }
    }

    /// Creates an overlay with explicit modality, Escape dismissal, and focus restoration behavior.
    pub fn managed_overlay(
        base: impl Into<View>,
        foreground: impl Into<View>,
        dismiss_action_id: Option<String>,
        modal: bool,
        escape_dismiss: bool,
        focus_return: bool,
    ) -> Self {
        Self::Overlay {
            base: Box::new(base.into()),
            foreground: Box::new(View::Center(vec![foreground.into()])),
            dismiss_action_id,
            modal,
            escape_dismiss,
            focus_return,
        }
    }

    /// Marks this view as an anchor that a window-level portal can follow.
    pub fn portal_anchor(self, anchor_id: impl Into<String>) -> Self {
        Self::PortalAnchor {
            anchor_id: anchor_id.into(),
            child: Box::new(self),
        }
    }

    /// Paints a popup above window content and attaches it to a named view.
    pub fn portal(
        anchor_id: impl Into<String>,
        placement: PortalPlacement,
        child: impl Into<View>,
    ) -> Self {
        Self::Portal {
            anchor_id: anchor_id.into(),
            placement,
            child: Box::new(child.into()),
        }
    }

    /// Embed another frontend's validated tree as a subtree in a Rust view.
    pub fn embedded_tree(tree: ViewTree) -> Self {
        Self::EmbeddedTree(tree)
    }

    #[doc(hidden)]
    pub fn frame_content(mut children: Vec<View>) -> View {
        match children.len() {
            1 => children.pop().unwrap_or(View::VStack(Vec::new())),
            _ => View::VStack(children),
        }
    }

    pub(crate) fn with_dependencies(self, dependencies: Vec<StateId>) -> Self {
        if dependencies.is_empty() {
            self
        } else {
            Self::Tracked {
                view: Box::new(self),
                dependencies,
            }
        }
    }

    /// Applies opacity to a subtree. Use [`OpacityView::animate`] to animate
    /// target changes instead of switching opacity immediately.
    pub fn opacity(self, opacity: f32) -> OpacityView {
        OpacityView::new(opacity, self)
    }

    /// Keeps this view painted and laid out while suppressing its input targets.
    /// Ignored subtrees are also omitted from keyboard focus and accessibility.
    pub fn ignore_pointer(self, ignoring: bool) -> Self {
        Self::IgnorePointer {
            ignoring,
            child: Box::new(self),
        }
    }

    /// Fade a subtree between visible and hidden while keeping its layout slot.
    /// Hidden content is removed from input targets and accessibility semantics.
    pub fn animated_visibility(self, visible: bool, duration_ms: u32, easing: Easing) -> Self {
        self.animated_visibility_with_offset(visible, 0, 0, duration_ms, easing)
    }

    /// Fades and offsets a subtree as it appears while keeping its layout slot.
    /// The offset is the hidden position relative to the visible position.
    /// Hidden content is removed from input targets and accessibility semantics.
    pub fn animated_visibility_with_offset(
        self,
        visible: bool,
        hidden_x: i32,
        hidden_y: i32,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        let animation = AnimationSpec::new(duration_ms, easing);
        let mut content = Self::Opacity {
            opacity: if visible { 1.0 } else { 0.0 },
            initial_opacity: None,
            animation: Some(animation),
            child: Box::new(self),
        };
        let x = hidden_x.clamp(-32_768, 32_768);
        let y = hidden_y.clamp(-32_768, 32_768);
        if x != 0 || y != 0 {
            content = Self::Offset {
                x: if visible { 0 } else { x },
                y: if visible { 0 } else { y },
                initial_x: None,
                initial_y: None,
                animation: Some(animation),
                child: Box::new(content),
            };
        }
        Self::IgnorePointer {
            ignoring: !visible,
            child: Box::new(content),
        }
    }

    /// Animates a page in or out horizontally while keeping its layout slot.
    ///
    /// Keep both the outgoing and incoming page in the same `ZStack` and give
    /// each page a stable identity. Set `active` on the new page and pass a
    /// positive `inactive_offset` for the incoming page and a negative one for
    /// the outgoing page. The offset and opacity changes animate together;
    /// inactive pages do not receive pointer input.
    pub fn navigation_page(
        self,
        active: bool,
        inactive_offset: i32,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        let animation = AnimationSpec::new(duration_ms, easing);
        let content = Self::Offset {
            x: if active {
                0
            } else {
                inactive_offset.clamp(-32_768, 32_768)
            },
            y: 0,
            initial_x: Some(if active {
                inactive_offset.clamp(-32_768, 32_768)
            } else {
                0
            }),
            initial_y: Some(0),
            animation: Some(animation),
            child: Box::new(Self::Opacity {
                opacity: if active { 1.0 } else { 0.0 },
                initial_opacity: Some(if active { 0.0 } else { 1.0 }),
                animation: Some(animation),
                child: Box::new(self),
            }),
        };
        Self::IgnorePointer {
            ignoring: !active,
            child: Box::new(content),
        }
    }

    /// Wraps this view with an animated opacity transition.
    pub fn transition(self, opacity: f32, duration_ms: u32, easing: Easing) -> OpacityView {
        OpacityView::new(opacity, self).animate(duration_ms, easing)
    }

    /// Convenience helper to smoothly fade this view in with the specified duration and easing.
    pub fn fade_in(self, duration_ms: u32, easing: Easing) -> OpacityView {
        self.transition(1.0, duration_ms, easing)
    }

    /// Convenience helper to smoothly fade this view out with the specified duration and easing.
    pub fn fade_out(self, duration_ms: u32, easing: Easing) -> OpacityView {
        self.transition(0.0, duration_ms, easing)
    }
}
