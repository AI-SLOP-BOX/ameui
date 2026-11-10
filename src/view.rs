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

/// Deserialization default for the omitted ruler height; must match the
/// skip predicate above so an omitted field round-trips to the same value
/// the builder produces (and stays inside the schema's 16..=96 range).
fn default_timeline_ruler_height() -> u32 {
    DEFAULT_TIMELINE_RULER_HEIGHT
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

fn is_default_axis(value: &TimelineTimeAxis) -> bool {
    matches!(value, TimelineTimeAxis::Seconds)
}

/// Column specification for a virtualized table view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableColumn {
    /// Column title displayed in the sticky header.
    pub title: String,
    /// Explicit width in logical pixels. When `None`, column expands to available space.
    pub width: Option<u32>,
}

impl TableColumn {
    /// Creates a column with flexible width.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            width: None,
        }
    }

    /// Sets an explicit width in logical pixels.
    pub fn width(mut self, width: u32) -> Self {
        self.width = Some(width);
        self
    }
}

// The builder consumes this private sentinel and serializes a normal height
// plus `auto_height`, keeping the special overlay behavior explicit on the wire.
pub(crate) const OVERLAY_AUTO_SCROLL_HEIGHT: u32 = u32::MAX;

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
    SelectionItem {
        group: String,
        key: String,
        action_id: String,
        selected: bool,
        child: Box<View>,
    },
    VStack(Vec<View>),
    HStack(Vec<View>),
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
    /// Applies a declarative material treatment to the wrapped subtree.
    /// Effects render around and over the child; unsupported parameter
    /// combinations fail tree validation instead of silently doing nothing.
    Material {
        spec: MaterialSpec,
        child: Box<View>,
    },
    /// Highlights the wrapped subtree with a soft radial light that follows
    /// the pointer while it is inside the node's bounds.
    PointerLighting {
        enabled: bool,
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
        border: Option<bool>,
    },
    Spacer,
    ScrollView {
        height: u32,
        follow_bottom: bool,
        scroll_to: Option<i64>,
        children: Vec<View>,
    },
    HorizontalScrollView {
        width: u32,
        children: Vec<View>,
    },
    /// Horizontal viewport with an identity used by a `SyncScroll` group.
    HorizontalScrollViewSynced {
        width: u32,
        id: String,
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
    TextSized {
        text: String,
        size: u32,
        role: TextRole,
    },
    /// Text with an explicit font weight, retained through layout and painting.
    TextWeighted {
        text: String,
        size: u32,
        role: TextRole,
        weight: TextWeight,
    },
    Title(String),
    Caption(String),
    ProgressBar(u8),
    Slider(SliderView),
    ColorPicker(ColorPickerView),
    DatePicker(DatePickerView),
    Stepper(StepperView),
    Accordion(AccordionView),
    Pagination(PaginationView),
    Badge(BadgeView),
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
    TextField(TextFieldView),
    TextArea(TextAreaView),
}

impl View {
    /// Creates a horizontal viewport with a stable identity for synchronized scrolling.
    pub fn horizontal_scroll_view_synced(
        width: u32,
        id: impl Into<String>,
        children: impl IntoIterator<Item = View>,
    ) -> Self {
        Self::HorizontalScrollViewSynced {
            width,
            id: id.into(),
            children: children.into_iter().collect(),
        }
    }

    /// Synchronizes scroll offsets for matching identified viewports below this view.
    pub fn sync_scroll(
        views: impl IntoIterator<Item = impl Into<String>>,
        proportional: bool,
        child: View,
    ) -> Self {
        Self::SyncScroll {
            views: views.into_iter().map(Into::into).collect(),
            proportional,
            child: Box::new(child),
        }
    }

    /// Creates a card with optional layout and hover-feedback overrides.
    /// The hover color accepts `#RRGGBB`; strength scales the fill, border,
    /// and shadow together so the feedback remains visually balanced.
    pub fn card_styled(
        children: impl IntoIterator<Item = View>,
        padding: Option<u32>,
        spacing: Option<u32>,
        hover_color: Option<String>,
        hover_strength: Option<f32>,
    ) -> Self {
        Self::card_hover_styled(
            children,
            padding,
            spacing,
            hover_color,
            hover_strength,
            None,
        )
    }

    /// Creates a card with layout, hover color, intensity, and scale overrides.
    /// Hover scale is limited to a subtle 0.8–1.2 range and leaves layout bounds
    /// untouched while the complete painted subtree animates around its center.
    pub fn card_hover_styled(
        children: impl IntoIterator<Item = View>,
        padding: Option<u32>,
        spacing: Option<u32>,
        hover_color: Option<String>,
        hover_strength: Option<f32>,
        hover_scale: Option<f32>,
    ) -> Self {
        Self::CardStyled {
            children: children.into_iter().collect(),
            padding,
            spacing,
            hover_color,
            hover_border_color: None,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: None,
            hover_strength,
            hover_scale,
            background_color: None,
            border_color: None,
            radius: None,
            border: None,
        }
    }

    /// Creates a card with an explicit hover outline color. The outline fades
    /// with the existing hover transition; keyboard focus keeps its theme ring.
    pub fn card_hover_border_styled(
        children: impl IntoIterator<Item = View>,
        hover_color: Option<String>,
        hover_border_color: Option<String>,
    ) -> Self {
        Self::CardStyled {
            children: children.into_iter().collect(),
            padding: None,
            spacing: None,
            hover_color,
            hover_border_color,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: None,
            hover_strength: None,
            hover_scale: None,
            background_color: None,
            border_color: None,
            radius: None,
            border: None,
        }
    }

    /// Creates a card whose complete contents gently scale while hovered.
    /// The scale is applied visually around the card center and does not
    /// change the space reserved by layout.
    pub fn card_hover_scaled(children: impl IntoIterator<Item = View>, hover_scale: f32) -> Self {
        Self::card_hover_styled(children, None, None, None, None, Some(hover_scale))
    }

    /// Creates a themed surface with the same hover and focus treatment as a card.
    /// Surface is a semantic alias so applications can name panels by their role
    /// without creating a second rendering path.
    pub fn surface(
        children: impl IntoIterator<Item = View>,
        hover_color: Option<String>,
        hover_strength: Option<f32>,
    ) -> Self {
        Self::card_styled(children, None, None, hover_color, hover_strength)
    }

    /// Creates a surface with explicit colors and corner radius. Colors use `#RRGGBB`.
    pub fn surface_styled(
        children: impl IntoIterator<Item = View>,
        background_color: Option<String>,
        border_color: Option<String>,
        radius: Option<f32>,
        border: Option<bool>,
    ) -> Self {
        Self::CardStyled {
            children: children.into_iter().collect(),
            padding: None,
            spacing: None,
            hover_color: None,
            hover_border_color: None,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: None,
            hover_strength: None,
            hover_scale: None,
            background_color,
            border_color,
            radius,
            border,
        }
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

    /// Alias for [`Self::drop_target_for`] used by docking and workspace
    /// layouts that carry explicit accept categories.
    pub fn drop_target_with_options(
        action_id: impl Into<String>,
        accepts: Vec<DropAccept>,
        preview: DropPreview,
        child: View,
    ) -> Self {
        Self::drop_target_for(action_id, accepts, preview, child)
    }

    /// Makes a view a drop target. Its action receives the active drag payload.
    pub fn drop_target(action_id: impl Into<String>, child: View) -> Self {
        Self::DropTarget {
            action_id: action_id.into(),
            accepts: Vec::new(),
            preview: DropPreview::default(),
            child: Box::new(child),
        }
    }

    /// Makes a drop target that only accepts the listed payload categories and
    /// shows `preview` while a compatible drag hovers over it. An empty
    /// `accepts` list accepts everything.
    pub fn drop_target_for(
        action_id: impl Into<String>,
        accepts: impl IntoIterator<Item = DropAccept>,
        preview: DropPreview,
        child: View,
    ) -> Self {
        Self::DropTarget {
            action_id: action_id.into(),
            accepts: accepts.into_iter().collect(),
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
        let icon = View::Frame {
            width: Some(20),
            height: Some(20),
            animation: None,
            child: Box::new(icon.into()),
        };
        let label_role = if selected {
            TextRole::Accent
        } else {
            TextRole::Body
        };
        let label = View::Grow {
            weight: 1,
            child: Box::new(View::TextSized {
                text: label.to_string(),
                size: 15,
                role: label_role,
            }),
        };
        let content = View::Stack {
            axis: StackAxis::Horizontal,
            spacing: 12,
            children: vec![icon, label],
        }
        .padding_insets(EdgeInsets {
            top: 0,
            right: 14,
            bottom: 0,
            left: 16,
        });
        let row = View::Frame {
            width: Some(width),
            height: Some(44),
            animation: None,
            child: Box::new(content),
        };
        Self::selection_item(row, group, key, action_id, selected)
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
                live: None,
            },
        }
    }

    /// Declares the live-region level for dynamic status text so screen
    /// readers announce changes without relying on role defaults.
    pub fn with_live(mut self, live: AccessibilityLive) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.live = Some(live);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    role: None,
                    name: None,
                    description: None,
                    live: Some(live),
                },
            }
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
                    live: None,
                },
            }
        }
    }
    /// Places a modal-style foreground over a full-size base view. The
    /// foreground is wrapped in an auto-height scroll region capped at 88% of
    /// the viewport, with equal grow spacers so short dialogs center while
    /// long dialogs stay scrollable from the top.
    pub fn overlay(base: impl Into<View>, foreground: impl Into<View>) -> Self {
        Self::Overlay {
            base: Box::new(base.into()),
            foreground: Box::new(View::Center(vec![View::ScrollView {
                height: OVERLAY_AUTO_SCROLL_HEIGHT,
                follow_bottom: false,
                scroll_to: None,
                children: vec![
                    View::Grow {
                        weight: 1,
                        child: Box::new(View::Spacer),
                    },
                    foreground.into(),
                    View::Grow {
                        weight: 1,
                        child: Box::new(View::Spacer),
                    },
                ],
            }])),
            dismiss_action_id: None,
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
            foreground: Box::new(View::Center(vec![View::ScrollView {
                height: OVERLAY_AUTO_SCROLL_HEIGHT,
                follow_bottom: false,
                scroll_to: None,
                children: vec![
                    View::Grow {
                        weight: 1,
                        child: Box::new(View::Spacer),
                    },
                    foreground.into(),
                    View::Grow {
                        weight: 1,
                        child: Box::new(View::Spacer),
                    },
                ],
            }])),
            dismiss_action_id: Some(action_id.into()),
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

    /// Scales this subtree around its center while leaving sibling layout unchanged.
    pub fn scale(self, factor: f32) -> Self {
        Self::Scale {
            factor,
            animation: None,
            child: Box::new(self),
        }
    }

    /// Animates a center anchored scale while preserving the layout slot and hit target.
    pub fn animated_scale(self, factor: f32, duration_ms: u32, easing: Easing) -> Self {
        Self::Scale {
            factor,
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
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

/// Insets applied around a child view, in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeInsets {
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub left: u32,
}

/// The main axis used by a configurable stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StackAxis {
    Vertical,
    Horizontal,
}

/// Parent-width adaptive grid parameters. Column count resolves from the
/// measured container width so wide windows show more, narrower items.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AdaptiveGridSpec {
    pub min_item_width: u32,
    pub max_item_width: Option<u32>,
    pub max_columns: u32,
    pub spacing: u32,
}

impl Default for AdaptiveGridSpec {
    fn default() -> Self {
        Self {
            min_item_width: 160,
            max_item_width: None,
            max_columns: 8,
            spacing: 12,
        }
    }
}

impl AdaptiveGridSpec {
    pub fn is_valid(&self) -> bool {
        (1..=8192).contains(&self.min_item_width)
            && self
                .max_item_width
                .is_none_or(|width| width >= self.min_item_width && width <= 8192)
            && (1..=32).contains(&self.max_columns)
            && self.spacing <= 256
    }
}

/// Validates a `#RRGGBB` color string used by color-driven widgets.
pub fn is_valid_hex_color(color: &str) -> bool {
    let hex = color.strip_prefix('#').unwrap_or(color);
    hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Parses `#RRGGBB` (or `RRGGBB`) into `[r, g, b]` bytes.
pub fn hex_to_rgb(color: &str) -> Option<[u8; 3]> {
    let hex = color.strip_prefix('#').unwrap_or(color);
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some([
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ])
}

/// Formats `[r, g, b]` bytes as `#RRGGBB`.
pub fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// Timing for animating a controlled layout value when its target changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnimationSpec {
    pub duration_ms: u32,
    pub easing: Easing,
}
/// Payload categories that a drop target can accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DropAccept {
    File,
    Image,
    Audio,
    Video,
    Text,
    Internal,
    /// An internal drag whose payload uses Ame's `ame.dock.panel.` namespace.
    DockPanel,
}

/// Visual treatment while a compatible drag is over a drop target.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DropPreview {
    #[default]
    InsertionMarker,
    Dock,
    Outline,
    Highlight,
    Ghost,
    None,
}

impl AnimationSpec {
    pub fn new(duration_ms: u32, easing: Easing) -> Self {
        Self {
            duration_ms: duration_ms.clamp(1, 10_000),
            easing,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    EaseInOutCubic,
    EaseOutCubic,
    EaseOutBack,
}

/// Alignment of a view on its parent's cross axis (horizontal in a vertical
/// stack, vertical in a horizontal stack).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossAlignment {
    Start,
    Center,
    End,
    Stretch,
    Baseline,
}

/// Semantic text role retained when a caller overrides its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextRole {
    Body,
    Title,
    Caption,
    Low,
    Accent,
}

/// Relative text contrast tier, mapped to existing theme colors. High uses the
/// primary token, medium secondary text, and low placeholder text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextContrast {
    #[default]
    High,
    Medium,
    Low,
}

/// Font weight for standalone text. Medium and semibold are distinct from bold
/// so dense desktop interfaces can establish hierarchy without overemphasis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextWeight {
    #[default]
    Regular,
    Medium,
    Semibold,
    Bold,
}

/// Inline text treatment used by the shared rich-text representation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSpanStyle {
    #[default]
    Plain,
    Medium,
    Semibold,
    Strong,
    Emphasis,
    Underline,
    EmphasisUnderline,
    Code,
    Link,
}

/// Text overflow and trimming behavior for bounded labels and headings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextOverflow {
    /// Render the text without truncation; characters outside the allocated bounds
    /// overflow naturally (or get clipped by container bounds).
    Visible,
    /// Clip text cleanly at the allocated container bounds without an ellipsis.
    Clip,
    /// Truncate text that exceeds available width with an ellipsis at the trailing end (`abc…`).
    #[default]
    Ellipsis,
    /// Truncate text that exceeds available width with an ellipsis at the leading start (`…xyz`).
    StartEllipsis,
    /// Truncate text that exceeds available width with an ellipsis in the center (`ab…yz`).
    CenterEllipsis,
}

impl TextOverflow {
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Ellipsis)
    }
}

/// A text range and its inline presentation metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextSpan {
    pub text: String,
    #[serde(default)]
    pub style: TextSpanStyle,
    /// Optional semantic role for themed size and color on this text run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<TextRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Extra logical pixels between adjacent glyphs in this span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<i16>,
    /// Optional registered or system font family for this span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// Visual glyph height relative to the surrounding text in thousandths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_scale_per_mille: Option<u16>,
}

/// Layout for a [`DiffView`]: two synchronized columns, or one column of
/// `-`/`+` rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffMode {
    /// Side-by-side old and new columns.
    #[default]
    Split,
    /// Single unified column with deletion and insertion rows.
    Unified,
}

/// One resolved line of a diff. `highlights` are changed-word spans in
/// byte-offset `(start, len)` pairs so renderers can draw the runs without
/// re-running a word diff.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiffLine {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<(u32, u32)>,
}

/// One diff row: an unchanged line shared by both sides, an inserted line
/// (new side only), or a deleted line (old side only).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DiffRow {
    Equal {
        old_number: u32,
        new_number: u32,
        text: String,
    },
    Insert {
        new_number: u32,
        line: DiffLine,
    },
    Delete {
        old_number: u32,
        line: DiffLine,
    },
}

/// A font picker: the host's available family names with previews rendered
/// in each face. The list comes from the runtime font system at paint time,
/// so it is not part of the wire tree; the chosen family name is a String
/// the host owns.
/// One color stop of a gradient picker: position in percent (0..=100) and
/// an `#RRGGBB` or `#RRGGBBAA` color.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub position: f32,
    pub color: String,
}

impl GradientStop {
    /// Creates a stop at `position` percent with `color`.
    pub fn new(position: f32, color: impl Into<String>) -> Self {
        Self {
            position: position.clamp(0.0, 100.0),
            color: color.into(),
        }
    }
}

/// A linear-gradient editor: a preview track with draggable color stops.
/// Dragging a handle moves it, clicking empty track inserts an interpolated
/// stop, and double-clicking a handle removes it (two stops always remain).
/// Every edit emits the canonical CSS `linear-gradient(...)` string.
pub struct GradientPickerView {
    pub(crate) angle_degrees: u16,
    pub(crate) stops: Vec<GradientStop>,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
}

impl GradientPickerView {
    /// Creates a horizontal gradient editor over `stops` (at least two).
    pub fn new(stops: impl IntoIterator<Item = GradientStop>) -> Self {
        Self {
            angle_degrees: 90,
            stops: stops.into_iter().collect(),
            action_id: None,
            on_change: None,
        }
    }

    /// Declares the gradient axis angle in degrees (CSS convention).
    pub fn angle(mut self, degrees: u16) -> Self {
        self.angle_degrees = degrees % 360;
        self
    }

    /// Declares the action invoked with the CSS gradient string.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives the CSS gradient string after every edit.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<GradientPickerView> for View {
    fn from(picker: GradientPickerView) -> Self {
        Self::GradientPicker(picker)
    }
}

/// Parses the canonical `linear-gradient(<angle>deg, <pos>% #hex, ...)`
/// strings emitted by [`format_gradient_css`]; used by the DSL lowering so
/// host-written CSS round-trips into a rebuilt tree.
pub fn parse_gradient_css(css: &str) -> Option<(u16, Vec<GradientStop>)> {
    let inner = css.strip_prefix("linear-gradient(")?.strip_suffix(')')?;
    let mut parts = inner.splitn(2, ',');
    let angle_part = parts.next()?.trim();
    let angle = angle_part.strip_suffix("deg")?.parse::<u16>().ok()?;
    let stops_text = parts.next()?;
    let mut stops = Vec::new();
    for stop_text in stops_text.split(',') {
        let stop_text = stop_text.trim();
        let (position_text, color) = stop_text.split_once("% ")?;
        let position: f32 = position_text.trim().parse().ok()?;
        let color = color.trim();
        if !(color.starts_with('#')
            && (color.len() == 7 || color.len() == 9)
            && color.bytes().skip(1).all(|byte| byte.is_ascii_hexdigit()))
        {
            return None;
        }
        stops.push(GradientStop::new(position, color));
    }
    if stops.len() < 2 {
        return None;
    }
    stops.sort_by(|a, b| {
        a.position
            .partial_cmp(&b.position)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Some((angle % 360, stops))
}

/// Formats stops and an angle as the canonical CSS gradient string emitted
/// by gradient edits.
pub fn format_gradient_css(angle_degrees: u16, stops: &[GradientStop]) -> String {
    let mut css = format!("linear-gradient({}deg", angle_degrees);
    for stop in stops {
        css.push_str(&format!(", {}% {}", stop.position, stop.color));
    }
    css.push(')');
    css
}

/// One control point of a [`CurveEditorView`]: `x` and `y` in normalized
/// 0..=1 units. The first and last points pin to x = 0 and x = 1 so the
/// curve always spans the domain.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    pub x: f32,
    pub y: f32,
}

impl CurvePoint {
    /// Creates a control point, clamping both axes into 0..=1.
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
        }
    }
}

/// A curve editor: draggable control points over a smooth spline in a
/// normalized 0..=1 domain. Dragging moves a point (endpoints keep their
/// x), clicking empty canvas inserts an interpolated point, and every edit
/// emits the canonical JSON `[[x, y], ...]` string.
pub struct CurveEditorView {
    pub points: Vec<CurvePoint>,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
}

impl CurveEditorView {
    /// Creates an editor over `points` (at least the two endpoints).
    pub fn new(points: impl IntoIterator<Item = CurvePoint>) -> Self {
        Self {
            points: points.into_iter().collect(),
            action_id: None,
            on_change: None,
        }
    }

    /// Receives the JSON points string after every edit.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    /// Declares the action invoked with the JSON points string.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }
}

impl From<CurveEditorView> for View {
    fn from(editor: CurveEditorView) -> Self {
        Self::CurveEditor(editor)
    }
}

/// Formats points as the canonical JSON `[[x, y], ...]` string emitted by
/// curve edits (three decimal places, enough for percent precision).
pub fn format_curve_json(points: &[CurvePoint]) -> String {
    let mut json = String::from("[");
    for (index, point) in points.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        json.push_str(&format!("[{:.3},{:.3}]", point.x, point.y));
    }
    json.push(']');
    json
}

/// Parses the canonical `[[x, y], ...]` JSON used by curve bindings.
pub fn parse_curve_json(json: &str) -> Option<Vec<CurvePoint>> {
    let points: Vec<(f64, f64)> = serde_json::from_str(json).ok()?;
    if points.len() < 2 {
        return None;
    }
    let mut points: Vec<CurvePoint> = points
        .into_iter()
        .map(|(x, y)| CurvePoint::new(x as f32, y as f32))
        .collect();
    points.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    // Endpoints must pin to the domain edges.
    if points.first()?.x.abs() > 1e-3 || points.last()?.x.abs() - 1.0 > 1e-3 {
        return None;
    }
    Some(points)
}

pub struct FontPickerView {
    pub selected: String,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
}

impl FontPickerView {
    /// Creates a picker whose `selected` binding holds a family name.
    pub fn new(selected: impl Into<String>) -> Self {
        Self {
            selected: selected.into(),
            action_id: None,
            on_change: None,
        }
    }

    /// Declares the action invoked with the chosen family name.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives the chosen family name.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<FontPickerView> for View {
    fn from(picker: FontPickerView) -> Self {
        Self::FontPicker(picker)
    }
}

/// A read-only text diff between two strings. Rows are resolved when the
/// view is built, so repaints never re-run the diff and hosts can ship the
/// resolved rows across the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffView {
    pub rows: Vec<DiffRow>,
    pub mode: DiffMode,
}

impl DiffView {
    /// Creates a split diff from the resolved rows.
    pub fn new(rows: Vec<DiffRow>) -> Self {
        Self {
            rows,
            mode: DiffMode::Split,
        }
    }

    /// Switches to the unified `-`/`+` layout.
    pub fn unified(mut self) -> Self {
        self.mode = DiffMode::Unified;
        self
    }

    /// Overrides the layout mode.
    pub fn mode(mut self, mode: DiffMode) -> Self {
        self.mode = mode;
        self
    }
}

impl From<DiffView> for View {
    fn from(diff: DiffView) -> Self {
        Self::Diff(diff)
    }
}

/// The largest inputs [`compute_diff_rows`] accepts.
pub const DIFF_MAX_LINES: usize = 5_000;
/// The largest per-side character count [`compute_diff_rows`] accepts.
pub const DIFF_MAX_CHARS: usize = 1_000_000;
/// Inputs up to this many middle lines use the exact LCS; larger middles
/// fall back to prefix/suffix alignment without inner matching.
const DIFF_EXACT_LCS_LINES: usize = 1_000;
/// Word-level highlight pairing is skipped beyond this many words per line.
const DIFF_EXACT_WORD_LINES: usize = 200;

/// Computes line-level diff rows between `old` and `new` (with word-level
/// highlight spans for replaced line pairs). Lines split on `\n`; a trailing
/// newline does not produce an empty final line.
pub fn compute_diff_rows(old: &str, new: &str) -> Result<Vec<DiffRow>, String> {
    let count_lines = |text: &str| text.lines().count();
    if count_lines(old) > DIFF_MAX_LINES || count_lines(new) > DIFF_MAX_LINES {
        return Err(format!(
            "diff inputs must contain at most {DIFF_MAX_LINES} lines each"
        ));
    }
    if old.chars().count() > DIFF_MAX_CHARS || new.chars().count() > DIFF_MAX_CHARS {
        return Err(format!(
            "diff inputs must contain at most {DIFF_MAX_CHARS} characters each"
        ));
    }
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut rows = Vec::new();

    // Trim the common prefix and suffix so the LCS only sees the changed
    // middle; unchanged flanks are emitted directly with running numbers.
    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_lines.len() - prefix
        && suffix < new_lines.len() - prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let old_number = |index: usize| (index + 1) as u32;
    let new_number = |index: usize| (index + 1) as u32;
    for (index, line) in old_lines[..prefix].iter().enumerate() {
        rows.push(DiffRow::Equal {
            old_number: (index + 1) as u32,
            new_number: (index + 1) as u32,
            text: (*line).to_owned(),
        });
    }
    let old_middle = &old_lines[prefix..old_lines.len() - suffix];
    let new_middle = &new_lines[prefix..new_lines.len() - suffix];
    let old_start = prefix;
    let new_start = prefix;

    if old_middle.is_empty() {
        for (index, line) in new_middle.iter().enumerate() {
            rows.push(DiffRow::Insert {
                new_number: new_number(new_start + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
    } else if new_middle.is_empty() {
        for (index, line) in old_middle.iter().enumerate() {
            rows.push(DiffRow::Delete {
                old_number: old_number(old_start + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
    } else if old_middle.len() <= DIFF_EXACT_LCS_LINES && new_middle.len() <= DIFF_EXACT_LCS_LINES {
        let matches = lcs_matches(old_middle.len(), new_middle.len(), |a, b| {
            old_middle[a] == new_middle[b]
        });
        let emit_run = |rows: &mut Vec<DiffRow>,
                        deletes: &[usize],
                        inserts: &[usize],
                        old_start: usize,
                        new_start: usize,
                        old_middle: &[&str],
                        new_middle: &[&str],
                        old_number: &dyn Fn(usize) -> u32,
                        new_number: &dyn Fn(usize) -> u32| {
            for &delete_index in deletes {
                rows.push(DiffRow::Delete {
                    old_number: old_number(old_start + delete_index),
                    line: DiffLine {
                        text: (*old_middle[delete_index]).to_owned(),
                        highlights: Vec::new(),
                    },
                });
            }
            for (run_index, &insert_index) in inserts.iter().enumerate() {
                let line = deletes
                    .get(run_index)
                    .map(|&delete_index| {
                        diff_line_with_word_highlights(
                            old_middle[delete_index],
                            new_middle[insert_index],
                        )
                    })
                    .unwrap_or_else(|| DiffLine {
                        text: (*new_middle[insert_index]).to_owned(),
                        highlights: Vec::new(),
                    });
                rows.push(DiffRow::Insert {
                    new_number: new_number(new_start + insert_index),
                    line,
                });
            }
        };
        let mut old_index = 0;
        let mut new_index = 0;
        let mut pending_deletes: Vec<usize> = Vec::new();
        let mut pending_inserts: Vec<usize> = Vec::new();
        for (match_old, match_new) in matches {
            while old_index < match_old {
                pending_deletes.push(old_index);
                old_index += 1;
            }
            while new_index < match_new {
                pending_inserts.push(new_index);
                new_index += 1;
            }
            emit_run(
                &mut rows,
                &pending_deletes,
                &pending_inserts,
                old_start,
                new_start,
                old_middle,
                new_middle,
                &old_number,
                &new_number,
            );
            pending_deletes.clear();
            pending_inserts.clear();
            rows.push(DiffRow::Equal {
                old_number: old_number(old_start + match_old),
                new_number: new_number(new_start + match_new),
                text: (*old_middle[match_old]).to_owned(),
            });
            old_index += 1;
            new_index += 1;
        }
        while old_index < old_middle.len() {
            pending_deletes.push(old_index);
            old_index += 1;
        }
        while new_index < new_middle.len() {
            pending_inserts.push(new_index);
            new_index += 1;
        }
        emit_run(
            &mut rows,
            &pending_deletes,
            &pending_inserts,
            old_start,
            new_start,
            old_middle,
            new_middle,
            &old_number,
            &new_number,
        );
    } else {
        // Oversized middles keep a stable O(n) shape: every removed line
        // pairs positionally with its replacement so the block still reads
        // as a coherent replacement instead of one giant blob.
        let paired = old_middle.len().min(new_middle.len());
        for (index, line) in old_middle[..paired].iter().enumerate() {
            rows.push(DiffRow::Delete {
                old_number: old_number(old_start + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
        for (index, line) in new_middle[..paired].iter().enumerate() {
            rows.push(DiffRow::Insert {
                new_number: new_number(new_start + index),
                line: diff_line_with_word_highlights(old_middle[index], line),
            });
        }
        for (index, line) in old_middle[paired..].iter().enumerate() {
            rows.push(DiffRow::Delete {
                old_number: old_number(old_start + paired + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
        for (index, line) in new_middle[paired..].iter().enumerate() {
            rows.push(DiffRow::Insert {
                new_number: new_number(new_start + paired + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
    }
    for index in 0..suffix {
        let old_index = old_lines.len() - suffix + index;
        let new_index = new_lines.len() - suffix + index;
        rows.push(DiffRow::Equal {
            old_number: (old_index + 1) as u32,
            new_number: (new_index + 1) as u32,
            text: old_lines[old_index].to_owned(),
        });
    }
    Ok(rows)
}

/// Longest-common-subsequence match pairs, walked front-to-back. The table
/// holds suffix lengths so the walk is deterministic without a second pass.
fn lcs_matches(
    a_len: usize,
    b_len: usize,
    equal: impl Fn(usize, usize) -> bool,
) -> Vec<(usize, usize)> {
    let stride = b_len + 1;
    let mut table = vec![0u32; (a_len + 1) * stride];
    for a in (0..a_len).rev() {
        for b in (0..b_len).rev() {
            table[a * stride + b] = if equal(a, b) {
                table[(a + 1) * stride + b + 1] + 1
            } else {
                table[(a + 1) * stride + b].max(table[a * stride + b + 1])
            };
        }
    }
    let mut matches = Vec::new();
    let (mut a, mut b) = (0usize, 0usize);
    while a < a_len && b < b_len {
        if equal(a, b) && table[a * stride + b] == table[(a + 1) * stride + b + 1] + 1 {
            matches.push((a, b));
            a += 1;
            b += 1;
        } else if table[(a + 1) * stride + b] >= table[a * stride + b + 1] {
            a += 1;
        } else {
            b += 1;
        }
    }
    matches
}

/// Computes a diff line for an inserted line paired with its deleted
/// predecessor: words present only in the new line are highlighted.
fn diff_line_with_word_highlights(old_text: &str, new_text: &str) -> DiffLine {
    if old_text.chars().count() > DIFF_EXACT_WORD_LINES
        || new_text.chars().count() > DIFF_EXACT_WORD_LINES
    {
        return DiffLine {
            text: new_text.to_owned(),
            highlights: Vec::new(),
        };
    }
    let words = |text: &str| -> Vec<(String, u32, u32)> {
        let mut words = Vec::new();
        let mut start: Option<u32> = None;
        for (index, ch) in text.char_indices() {
            if ch.is_whitespace() {
                if let Some(start) = start.take() {
                    words.push((
                        text[start as usize..index].to_owned(),
                        start,
                        (index - start as usize) as u32,
                    ));
                }
            } else if start.is_none() {
                start = Some(index as u32);
            }
        }
        if let Some(start) = start {
            words.push((
                text[start as usize..].to_owned(),
                start,
                (text.len() - start as usize) as u32,
            ));
        }
        words
    };
    let old_words = words(old_text);
    let new_words = words(new_text);
    let matches = lcs_matches(old_words.len(), new_words.len(), |a, b| {
        old_words[a].0 == new_words[b].0
    });
    let mut matched_new = vec![false; new_words.len()];
    for (_, b) in &matches {
        matched_new[*b] = true;
    }
    let highlights = new_words
        .iter()
        .enumerate()
        .filter(|(index, _)| !matched_new[*index])
        .map(|(_, (_, start, len))| (*start, *len))
        .collect();
    DiffLine {
        text: new_text.to_owned(),
        highlights,
    }
}

/// How an image is scaled inside its fixed logical-pixel frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    /// Preserve aspect ratio and show the entire image, leaving transparent space.
    #[default]
    Contain,
    /// Preserve aspect ratio, fill the frame, and crop overflow from the center.
    Cover,
    /// Fill the frame exactly, allowing the image aspect ratio to change.
    Fill,
}

impl EdgeInsets {
    pub const fn all(value: u32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    pub const fn vertical_horizontal(vertical: u32, horizontal: u32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }
}

impl View {
    /// Shifts this view in logical pixels without moving its siblings. The
    /// layout slot is unchanged for flow purposes; paint and hit testing
    /// follow the shift.
    pub fn offset(self, x: i32, y: i32) -> Self {
        View::Offset {
            x: x.clamp(-32_768, 32_768),
            y: y.clamp(-32_768, 32_768),
            child: Box::new(self),
        }
    }

    /// Applies a declarative material treatment to this subtree.
    pub fn material(self, spec: MaterialSpec) -> Self {
        View::Material {
            spec,
            child: Box::new(self),
        }
    }

    /// Highlights this subtree with a pointer-following radial light.
    pub fn pointer_lighting(self, enabled: bool) -> Self {
        View::PointerLighting {
            enabled,
            child: Box::new(self),
        }
    }

    /// Fires named actions when the pointer enters or exits this subtree.
    pub fn on_hover(
        self,
        enter_action: Option<String>,
        exit_action: Option<String>,
        exit_delay_ms: u32,
        hover_group_id: Option<String>,
    ) -> Self {
        View::HoverAction {
            enter_action_id: enter_action.filter(|id| !id.is_empty()),
            exit_action_id: exit_action.filter(|id| !id.is_empty()),
            exit_delay_ms: exit_delay_ms.min(60_000),
            hover_group_id: hover_group_id.filter(|id| !id.is_empty()),
            child: Box::new(self),
        }
    }

    /// Layers keyed children in paint order. The first child defines the
    /// stack's size; each child keeps its stable key so node-scoped state
    /// survives reorders and page swaps.
    pub fn keyed_zstack(children: impl IntoIterator<Item = (StableKey, View)>) -> Self {
        Self::ZStack(
            children
                .into_iter()
                .map(|(key, view)| View::ForEach(vec![(key, view)]))
                .collect(),
        )
    }

    /// Fades a page in or out while keeping its layout slot. Set `active` on
    /// the new page; inactive pages do not receive pointer input because the
    /// opacity animation collapses their painted content.
    pub fn navigation_page(
        self,
        active: bool,
        _inactive_offset: i32,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        View::Opacity {
            opacity: if active { 1.0 } else { 0.0 },
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
        }
    }

    /// Constrains this view to a fixed width and/or height, in logical pixels.
    pub fn frame(self, width: Option<u32>, height: Option<u32>) -> Self {
        Self::Frame {
            width,
            height,
            animation: None,
            child: Box::new(self),
        }
    }

    /// Constrains this view and animates size changes toward the target while
    /// keeping the laid-out slot stable for siblings.
    pub fn animated_frame(
        self,
        width: Option<u32>,
        height: Option<u32>,
        duration_ms: u32,
        easing: Easing,
    ) -> Self {
        Self::Frame {
            width,
            height,
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
        }
    }

    /// Sizes this view to a fraction of its parent's content height, with optional pixel bounds.
    pub fn relative_height(
        self,
        height: f32,
        min_height: Option<u32>,
        max_height: Option<u32>,
    ) -> Self {
        Self::RelativeFrame {
            height,
            min_height,
            max_height,
            child: Box::new(self),
        }
    }

    /// Gives this view a proportional share of remaining stack space.
    pub fn grow(self, weight: u32) -> Self {
        Self::Grow {
            weight,
            child: Box::new(self),
        }
    }

    /// Aligns this view on the cross axis of its parent stack.
    pub fn align(self, alignment: CrossAlignment) -> Self {
        Self::Aligned {
            alignment,
            child: Box::new(self),
        }
    }

    /// Fills the available width up to a maximum, keeping desktop content readable.
    pub fn max_width(self, width: u32) -> Self {
        Self::MaxWidth {
            width,
            child: Box::new(self),
        }
    }

    /// Places children in equally sized grid columns with automatically sized rows.
    /// Creates a parent-width adaptive grid. Columns resolve from the
    /// measured width, bounded by `spec.max_columns`.
    pub fn adaptive_grid(spec: AdaptiveGridSpec, children: impl IntoIterator<Item = View>) -> Self {
        Self::AdaptiveGrid {
            spec,
            children: children.into_iter().collect(),
        }
    }

    pub fn grid(columns: u32, spacing: u32, children: impl IntoIterator<Item = View>) -> Self {
        Self::Grid {
            columns,
            spacing,
            children: children.into_iter().collect(),
        }
    }

    /// Makes a child of a Grid span the requested number of columns and rows.
    pub fn grid_span(columns: u32, rows: u32, child: View) -> Self {
        Self::grid_item(None, None, columns, rows, child)
    }

    /// Places a grid item at an optional 1-based cell and spans its tracks.
    pub fn grid_item(
        column: Option<u32>,
        row: Option<u32>,
        columns: u32,
        rows: u32,
        child: View,
    ) -> Self {
        Self::GridSpan {
            column,
            row,
            columns,
            rows,
            child: Box::new(child),
        }
    }

    /// Scrolls a stable-keyed row collection while laying out only visible rows.
    pub fn virtual_list(
        height: u32,
        row_height: u32,
        overscan: u32,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        let children: Vec<_> = children.into_iter().collect();
        Self::VirtualList {
            height,
            row_height,
            overscan,
            total_count: children.len(),
            start_index: 0,
            source_id: None,
            grid: None,
            variable_height: false,
            children,
        }
    }

    /// Builds a windowed list whose children represent `start_index..` within
    /// a larger collection. Used by language frontends for true lazy lowering.
    pub fn virtual_list_windowed(
        height: u32,
        row_height: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: impl Into<String>,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        Self::VirtualList {
            height,
            row_height,
            overscan,
            total_count,
            start_index,
            source_id: Some(source_id.into()),
            grid: None,
            variable_height: false,
            children: children.into_iter().collect(),
        }
    }

    /// Builds a windowed virtual list whose window lays out as a wrapping
    /// adaptive grid. `row_height` estimates one grid ITEM's height for the
    /// scroll extent; columns resolve from the measured container width.
    #[allow(clippy::too_many_arguments)]
    pub fn virtual_list_grid_windowed(
        height: u32,
        row_height: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: impl Into<String>,
        grid: AdaptiveGridSpec,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        Self::VirtualList {
            height,
            row_height,
            overscan,
            total_count,
            start_index,
            source_id: Some(source_id.into()),
            grid: Some(grid),
            variable_height: false,
            children: children.into_iter().collect(),
        }
    }

    /// Builds a fixed-size virtual list whose rows may measure taller or
    /// shorter than `row_height`. `row_height` acts as the estimate for rows
    /// that have not been measured yet; measured heights are cached per row
    /// and refine the scroll extent and window placement as rows become
    /// visible.
    pub fn virtual_list_variable_height(
        height: u32,
        estimated_row_height: u32,
        overscan: u32,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        let mut list = Self::virtual_list(height, estimated_row_height, overscan, children);
        if let Self::VirtualList {
            variable_height, ..
        } = &mut list
        {
            *variable_height = true;
        }
        list
    }

    /// Windowed variable-height virtual list for language frontends: the
    /// children represent `start_index..` of `total_count` rows and heights
    /// refine as rows are measured.
    pub fn virtual_list_variable_height_windowed(
        height: u32,
        estimated_row_height: u32,
        overscan: u32,
        total_count: usize,
        start_index: usize,
        source_id: impl Into<String>,
        children: impl IntoIterator<Item = (StableKey, View)>,
    ) -> Self {
        let mut list = Self::virtual_list_windowed(
            height,
            estimated_row_height,
            overscan,
            total_count,
            start_index,
            source_id,
            children,
        );
        if let Self::VirtualList {
            variable_height, ..
        } = &mut list
        {
            *variable_height = true;
        }
        list
    }

    /// Convenience for fixed Rust `view!` rows, whose source order supplies keys.
    pub fn virtual_list_static(
        height: u32,
        row_height: u32,
        overscan: u32,
        children: impl IntoIterator<Item = View>,
    ) -> Self {
        Self::virtual_list(
            height,
            row_height,
            overscan,
            children
                .into_iter()
                .enumerate()
                .map(|(index, child)| (StableKey::from(index as u64), child)),
        )
    }

    /// Constructs a high-performance virtualized data table with a sticky column header.
    ///
    /// Headers remain fixed at the top while rows virtualize with bounded memory overhead.
    pub fn table(
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Self {
        let columns_count = columns.len().max(1);

        // Build header row
        let mut header_cells = Vec::with_capacity(columns_count);
        for col in &columns {
            let mut label_view = View::Caption(col.title.clone());
            if let Some(w) = col.width {
                label_view = label_view.frame(Some(w), None);
            }
            header_cells.push(label_view);
        }
        let header_row = View::Card(vec![View::HStack(header_cells)]);

        // Build virtual rows
        let row_views = rows.into_iter().map(|(key, cells)| {
            let mut row_cells = Vec::with_capacity(cells.len());
            for (idx, cell) in cells.into_iter().enumerate() {
                if let Some(col) = columns.get(idx)
                    && let Some(w) = col.width
                {
                    row_cells.push(cell.frame(Some(w), None));
                } else {
                    row_cells.push(cell);
                }
            }
            (key, View::HStack(row_cells))
        });

        let body_height = height.saturating_sub(row_height.max(32));
        let virtual_body = Self::virtual_list(body_height, row_height, 2, row_views);

        Self::accessible(
            View::VStack(vec![header_row, virtual_body]),
            AccessibilityRole::Group,
            "Table",
        )
    }

    /// Creates a horizontally scrollable virtualized table with its header
    /// synchronized to the body. Every column must declare a width.
    pub fn table_with_horizontal_scroll(
        id: impl Into<String>,
        viewport_width: u32,
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Result<Self, String> {
        Self::table_with_pinned_columns(
            id.into(),
            viewport_width,
            0,
            height,
            row_height,
            columns,
            rows,
        )
    }

    /// Creates a horizontally scrollable table with the first `frozen_columns`
    /// fixed in place and the remaining columns synchronized across header and rows.
    pub fn table_with_frozen_columns(
        id: impl Into<String>,
        viewport_width: u32,
        frozen_columns: usize,
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Result<Self, String> {
        if frozen_columns == 0 || frozen_columns >= columns.len() {
            return Err("frozen_columns must leave at least one scrollable column".to_owned());
        }
        Self::table_with_pinned_columns(
            id.into(),
            viewport_width,
            frozen_columns,
            height,
            row_height,
            columns,
            rows,
        )
    }

    fn table_with_pinned_columns(
        id: String,
        viewport_width: u32,
        frozen_columns: usize,
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = (StableKey, Vec<View>)>,
    ) -> Result<Self, String> {
        if id.trim().is_empty() || id.len() > 96 {
            return Err("table scroll ID must contain 1–96 bytes".to_owned());
        }
        if viewport_width == 0 || viewport_width > 32_768 {
            return Err("table viewport width must be between 1 and 32768".to_owned());
        }
        if row_height == 0 || height <= row_height {
            return Err("table height must exceed a positive row height".to_owned());
        }
        if columns.is_empty()
            || columns.len() > 64
            || columns
                .iter()
                .any(|column| column.width.is_none_or(|width| width == 0))
        {
            return Err(
                "horizontally scrollable tables require 1–64 columns with positive explicit widths"
                    .to_owned(),
            );
        }
        let content_width = columns
            .iter()
            .filter_map(|column| column.width)
            .try_fold(0_u32, u32::checked_add)
            .ok_or_else(|| "table content width overflowed".to_owned())?;
        if content_width > 32_768 {
            return Err("table content width must not exceed 32768".to_owned());
        }
        let frozen_width = columns
            .iter()
            .take(frozen_columns)
            .filter_map(|column| column.width)
            .fold(0_u32, u32::saturating_add);
        if frozen_columns > 0 && frozen_width >= viewport_width {
            return Err("frozen columns must leave visible width for scrolling columns".to_owned());
        }

        let rows = rows.into_iter().collect::<Vec<_>>();
        if let Some((index, (_, cells))) = rows
            .iter()
            .enumerate()
            .find(|(_, (_, cells))| cells.len() != columns.len())
        {
            // Reject malformed rows before splitting pinned and scrolling cells;
            // silently accepting them shifts every following cell under the wrong header.
            return Err(format!(
                "table row {index} has {} cells, expected {}",
                cells.len(),
                columns.len()
            ));
        }

        let mut header_cells = columns
            .iter()
            .map(|column| View::Caption(column.title.clone()).frame(column.width, None))
            .collect::<Vec<_>>();
        let mut sync_ids = Vec::new();
        let header = if frozen_columns > 0 {
            let scrolling = header_cells.split_off(frozen_columns);
            let header_scroll_id = format!("{id}.header");
            sync_ids.push(header_scroll_id.clone());
            View::HStack(vec![
                View::HStack(header_cells),
                View::horizontal_scroll_view_synced(
                    viewport_width - frozen_width,
                    header_scroll_id,
                    vec![View::HStack(scrolling).frame(Some(content_width - frozen_width), None)],
                ),
            ])
        } else {
            View::horizontal_scroll_view_synced(
                viewport_width,
                format!("{id}.header"),
                vec![View::HStack(header_cells).frame(Some(content_width), None)],
            )
        }
        .frame(Some(viewport_width), Some(row_height));

        let row_views = rows.into_iter().enumerate().map(|(index, (key, cells))| {
            let mut row_cells = cells
                .into_iter()
                .enumerate()
                .map(|(column_index, cell)| {
                    if let Some(column) = columns.get(column_index) {
                        cell.frame(column.width, None)
                    } else {
                        cell
                    }
                })
                .collect::<Vec<_>>();
            let row = if frozen_columns > 0 {
                let scrolling = if row_cells.len() >= frozen_columns {
                    row_cells.split_off(frozen_columns)
                } else {
                    Vec::new()
                };
                let row_scroll_id = format!("{id}.row.{index}");
                sync_ids.push(row_scroll_id.clone());
                View::HStack(vec![
                    View::HStack(row_cells),
                    View::horizontal_scroll_view_synced(
                        viewport_width - frozen_width,
                        row_scroll_id,
                        vec![
                            View::HStack(scrolling).frame(Some(content_width - frozen_width), None),
                        ],
                    ),
                ])
            } else {
                View::horizontal_scroll_view_synced(
                    viewport_width,
                    format!("{id}.row.{index}"),
                    vec![View::HStack(row_cells).frame(Some(content_width), None)],
                )
            };
            (key, row.frame(Some(viewport_width), Some(row_height)))
        });
        let body = Self::virtual_list(height.saturating_sub(row_height), row_height, 2, row_views);

        if frozen_columns > 0 {
            if sync_ids.len() >= 2 {
                Ok(View::sync_scroll(
                    sync_ids,
                    false,
                    View::VStack(vec![header, body]),
                ))
            } else {
                // An empty table has a header viewport but no row viewport to
                // synchronize with; a one-member SyncScroll group is invalid.
                Ok(View::VStack(vec![header, body]))
            }
        } else {
            let header_id = format!("{id}.header");
            let body_id = format!("{id}.body");
            // Keep the viewport identity on the body, while its child width
            // represents the full table so offset and thumb geometry agree.
            let body = View::horizontal_scroll_view_synced(
                viewport_width,
                body_id.clone(),
                vec![body.frame(Some(content_width), None)],
            );
            Ok(View::sync_scroll(
                [header_id, body_id],
                false,
                View::VStack(vec![header, body]),
            ))
        }
    }

    /// Convenience builder for static rows in a table.
    pub fn table_static(
        height: u32,
        row_height: u32,
        columns: Vec<TableColumn>,
        rows: impl IntoIterator<Item = Vec<View>>,
    ) -> Self {
        Self::table(
            height,
            row_height,
            columns,
            rows.into_iter()
                .enumerate()
                .map(|(i, cells)| (StableKey::from(i as u64), cells)),
        )
    }

    /// Applies optional minimum and maximum dimensions in logical pixels.
    /// Invalid min/max pairs are normalized so the minimum wins.
    pub fn layout_limits(
        self,
        min_width: Option<u32>,
        max_width: Option<u32>,
        min_height: Option<u32>,
        max_height: Option<u32>,
    ) -> Self {
        let max_width = max_width.map(|max| min_width.map_or(max, |min| max.max(min)));
        let max_height = max_height.map(|max| min_height.map_or(max, |min| max.max(min)));
        Self::LayoutLimits {
            min_width,
            max_width,
            min_height,
            max_height,
            child: Box::new(self),
        }
    }

    /// Adds equal padding on each side of this view.
    pub fn padding(self, inset: u32) -> Self {
        Self::Padding {
            insets: EdgeInsets::all(inset),
            child: Box::new(self),
        }
    }

    /// Adds custom padding around this view.
    pub fn padding_insets(self, insets: EdgeInsets) -> Self {
        Self::Padding {
            insets,
            child: Box::new(self),
        }
    }

    /// Sets the logical-pixel font size of text.
    pub fn font_size(self, size: u32) -> Self {
        let (text, role) = match self {
            Self::Text(text) => (text, TextRole::Body),
            Self::Title(text) => (text, TextRole::Title),
            Self::Caption(text) => (text, TextRole::Caption),
            Self::TextSized { text, role, .. } => (text, role),
            Self::TextWeighted { text, role, .. } => (text, role),
            other => return other,
        };
        Self::TextSized {
            text,
            size: size.clamp(1, 512),
            role,
        }
    }

    /// Sets the font weight while preserving the text's semantic role and size.
    pub fn weight(self, weight: TextWeight) -> Self {
        let (text, size, role) = match self {
            Self::Text(text) => (text, 16, TextRole::Body),
            Self::Title(text) => (text, 28, TextRole::Title),
            Self::Caption(text) => (text, 13, TextRole::Caption),
            Self::TextSized { text, size, role }
            | Self::TextWeighted {
                text, size, role, ..
            } => (text, size, role),
            other => return other,
        };
        Self::TextWeighted {
            text,
            size,
            role,
            weight,
        }
    }

    /// Selects a theme-backed contrast tier without changing text size or weight.
    pub fn contrast(self, contrast: TextContrast) -> Self {
        let role = match contrast {
            TextContrast::High => TextRole::Body,
            TextContrast::Medium => TextRole::Caption,
            TextContrast::Low => TextRole::Low,
        };
        self.with_text_role(role)
    }

    /// Uses the active theme's accent color for this text while preserving its size.
    pub fn accent(self) -> Self {
        self.with_text_role(TextRole::Accent)
    }

    /// Uses the active theme's secondary text color while preserving its size.
    pub fn secondary(self) -> Self {
        self.with_text_role(TextRole::Caption)
    }

    fn with_text_role(self, role: TextRole) -> Self {
        let (text, size, weight) = match self {
            Self::Text(text) => (text, 16, TextWeight::Regular),
            Self::Title(text) => (text, 28, TextWeight::Regular),
            Self::Caption(text) => (text, 13, TextWeight::Regular),
            Self::TextSized { text, size, .. } => (text, size, TextWeight::Regular),
            Self::TextWeighted {
                text, size, weight, ..
            } => (text, size, weight),
            other => return other,
        };
        Self::TextWeighted {
            text,
            size,
            role,
            weight,
        }
    }
}

#[allow(non_snake_case)]
pub fn VStack(children: impl IntoIterator<Item = View>) -> View {
    View::VStack(children.into_iter().collect())
}

#[allow(non_snake_case)]
pub fn HStack(children: impl IntoIterator<Item = View>) -> View {
    View::HStack(children.into_iter().collect())
}

/// Paints children on top of one another; later children appear above earlier ones.
#[allow(non_snake_case)]
pub fn ZStack(children: impl IntoIterator<Item = View>) -> View {
    View::ZStack(children.into_iter().collect())
}

/// Positions a child relative to its nearest `ZStack` using logical-pixel offsets.
#[allow(non_snake_case)]
pub fn Positioned(
    top: Option<u32>,
    right: Option<u32>,
    bottom: Option<u32>,
    left: Option<u32>,
    child: View,
) -> View {
    View::Positioned {
        top,
        right,
        bottom,
        left,
        child: Box::new(child),
    }
}

#[allow(non_snake_case)]
pub fn SplitPane(axis: StackAxis, ratio: f32, first: View, second: View) -> View {
    SplitPaneView::new(axis, ratio, first, second).into()
}

#[allow(non_snake_case)]
pub fn Center(children: impl IntoIterator<Item = View>) -> View {
    View::Center(children.into_iter().collect())
}

#[allow(non_snake_case)]
pub fn Card(children: impl IntoIterator<Item = View>) -> View {
    View::Card(children.into_iter().collect())
}

/// Expands along its parent stack's main axis to push neighboring content apart.
#[allow(non_snake_case)]
pub fn Spacer() -> View {
    View::Spacer
}

/// Constrains a child to the available width up to a maximum logical-pixel width.
#[allow(non_snake_case)]
pub fn MaxWidth(width: u32, child: View) -> View {
    child.max_width(width)
}

/// Shares remaining stack space in proportion to this weight (1–64).
#[allow(non_snake_case)]
pub fn Grow(weight: u32, child: View) -> View {
    child.grow(weight)
}

#[allow(non_snake_case)]
pub fn ScrollView(height: u32, children: impl IntoIterator<Item = View>) -> View {
    View::ScrollView {
        height,
        follow_bottom: false,
        scroll_to: None,
        children: children.into_iter().collect(),
    }
}

/// Builds a vertical scroll view that can follow new content and accept
/// one-shot offset requests. `scroll_to == -1` requests the current bottom;
/// any non-negative value requests a logical-pixel offset. Change the request
/// value to issue another command.
pub fn controlled_scroll_view(
    height: u32,
    follow_bottom: bool,
    scroll_to: Option<i64>,
    children: impl IntoIterator<Item = View>,
) -> View {
    View::ScrollView {
        height,
        follow_bottom,
        scroll_to,
        children: children.into_iter().collect(),
    }
}

#[allow(non_snake_case)]
pub fn HorizontalScrollView(width: u32, children: impl IntoIterator<Item = View>) -> View {
    View::HorizontalScrollView {
        width,
        children: children.into_iter().collect(),
    }
}

#[allow(non_snake_case)]
pub fn Text(text: impl ToString) -> View {
    View::Text(text.to_string())
}

/// Renders a label whose contents can be selected with the pointer and copied.
#[allow(non_snake_case)]
pub fn SelectableText(text: impl ToString) -> View {
    View::SelectableText(text.to_string())
}

#[allow(non_snake_case)]
pub fn Title(text: impl ToString) -> View {
    View::Title(text.to_string())
}

#[allow(non_snake_case)]
pub fn Caption(text: impl ToString) -> View {
    View::Caption(text.to_string())
}

/// Displays a non-interactive progress indicator. Values are clamped to 0–100.
#[allow(non_snake_case)]
pub fn ProgressBar(percent: u8) -> View {
    View::ProgressBar(percent.min(100))
}

/// A controlled floating-point slider. Values and bounds are normalized at build time.
#[allow(non_snake_case)]
pub fn Badge(text: impl Into<String>) -> BadgeView {
    BadgeView::new(text)
}

#[allow(non_snake_case)]
pub fn ColorPicker(color: impl Into<String>) -> ColorPickerView {
    ColorPickerView::new(color)
}

#[allow(non_snake_case)]
pub fn Pagination(page: i64, total_pages: i64) -> PaginationView {
    PaginationView::new(page, total_pages)
}

#[allow(non_snake_case)]
pub fn Accordion(header: impl Into<String>, body: impl Into<View>) -> AccordionView {
    AccordionView::new(header, body)
}

#[allow(non_snake_case)]
pub fn Stepper(value: f32, step: f32, min: f32, max: f32) -> StepperView {
    StepperView::new(value, step, min, max)
}

#[allow(non_snake_case)]
pub fn DatePicker(date: impl Into<String>) -> DatePickerView {
    DatePickerView::new(date)
}

#[allow(non_snake_case)]
pub fn Slider(value: f32, range: std::ops::RangeInclusive<f32>) -> SliderView {
    SliderView::new(value, *range.start(), *range.end())
}

/// A compact numeric editor paired with a drag slider. Text is accepted when
/// it parses as a finite `f32`; values are clamped to the supplied range.
#[allow(non_snake_case)]
pub fn DragValue(value: f32, range: std::ops::RangeInclusive<f32>) -> DragValueView {
    DragValueView::new(value, *range.start(), *range.end())
}

/// Displays SVG markup at a fixed logical-pixel size.
#[allow(non_snake_case)]
pub fn Svg(source: impl Into<String>, width: u32, height: u32) -> View {
    View::Svg {
        source: source.into(),
        width,
        height,
        fit: ImageFit::Contain,
    }
}

/// Creates a crisp icon from Ame's built-in SVG icon set.
///
/// The resulting tree contains an ordinary SVG node, so the icon remains
/// portable through the shared view-tree format.
#[allow(non_snake_case)]
pub fn Icon(name: &str, size: u32) -> Result<View, String> {
    if !(8..=256).contains(&size) {
        return Err("icon size must be between 8 and 256".to_owned());
    }
    let source =
        crate::icons::svg(name, size).ok_or_else(|| format!("unknown Ame icon `{name}`"))?;
    Ok(View::Svg {
        source,
        width: size,
        height: size,
        fit: ImageFit::Contain,
    })
}

/// Creates a built-in SVG icon with a per-instance monochrome color override.
/// Color must be an RGB hex value such as `"#57A6FF"`.
#[allow(non_snake_case)]
pub fn IconWithColor(name: &str, size: u32, color: &str) -> Result<View, String> {
    if !(8..=256).contains(&size) {
        return Err("icon size must be between 8 and 256".to_owned());
    }
    let source = crate::icons::svg_with_color(name, size, color)?;
    Ok(View::Svg {
        source,
        width: size,
        height: size,
        fit: ImageFit::Contain,
    })
}

/// Displays SVG markup with an explicit aspect-ratio fitting mode.
#[allow(non_snake_case)]
pub fn SvgWithFit(source: impl Into<String>, width: u32, height: u32, fit: ImageFit) -> View {
    View::Svg {
        source: source.into(),
        width,
        height,
        fit,
    }
}

/// Displays an embedded PNG, JPEG, or WebP data URI at a fixed logical-pixel size.
#[allow(non_snake_case)]
pub fn Image(source: impl Into<String>, width: u32, height: u32) -> View {
    View::Image {
        source: source.into(),
        width,
        height,
        fit: ImageFit::Contain,
    }
}

/// Displays a raster image with an explicit aspect-ratio fitting mode.
#[allow(non_snake_case)]
pub fn ImageWithFit(source: impl Into<String>, width: u32, height: u32, fit: ImageFit) -> View {
    View::Image {
        source: source.into(),
        width,
        height,
        fit,
    }
}

/// Displays app-managed image data by stable asset ID and revision.
#[allow(non_snake_case)]
pub fn AssetImageWithFit(
    asset_id: impl Into<String>,
    revision: u64,
    width: u32,
    height: u32,
    fit: ImageFit,
) -> View {
    View::AssetImage {
        asset_id: asset_id.into(),
        revision,
        width,
        height,
        fit,
    }
}

#[allow(non_snake_case)]
pub fn Button(label: impl Into<String>) -> ButtonView {
    ButtonView::new(label)
}

/// Builds a compact star rating from ordinary accessible buttons.
///
/// Each star invokes `action_id` with its one-based rating as a string. The
/// host owns the value and rebuilds this view after accepting a change; zero
/// means unrated and `max` is capped so accidental input cannot grow an
/// unbounded button row.
#[allow(non_snake_case)]
pub fn Rating(value: u8, max: u8, action_id: impl Into<String>) -> View {
    let max = max.clamp(1, 10);
    let value = value.min(max);
    let action_id = action_id.into();
    let stars = (1..=max)
        .map(|rating| {
            let selected = rating <= value;
            let description = if selected {
                format!("Rate {rating} of {max} stars; current rating")
            } else {
                format!("Rate {rating} of {max} stars")
            };
            let button = ButtonView::new(if selected { "★" } else { "☆" })
                .small()
                .action_id(action_id.clone())
                .action_value(rating.to_string())
                .tooltip(description.clone());
            View::accessible(
                View::Button(if selected {
                    button.primary()
                } else {
                    button.secondary()
                }),
                AccessibilityRole::Button,
                description,
            )
        })
        .collect();
    View::accessible(View::HStack(stars), AccessibilityRole::Group, "Rating")
}

/// One breadcrumb destination. `target` is returned as the button action value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreadcrumbItem {
    pub label: String,
    pub target: String,
}

impl BreadcrumbItem {
    pub fn new(label: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            target: target.into(),
        }
    }
}

/// Builds an accessible breadcrumb trail from standard composable views.
/// Earlier entries are navigable ghost buttons; the last item is non-interactive text.
#[allow(non_snake_case)]
pub fn Breadcrumb(
    items: impl IntoIterator<Item = BreadcrumbItem>,
    action_id: impl Into<String>,
) -> View {
    let items = items.into_iter().collect::<Vec<_>>();
    let action_id = action_id.into();
    let last = items.len().saturating_sub(1);
    let mut children = Vec::with_capacity(items.len().saturating_mul(2));
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            children.push(View::Caption("/".to_owned()));
        }
        if index == last {
            children.push(View::Text(item.label));
        } else {
            children.push(View::Button(
                ButtonView::new(item.label)
                    .small()
                    .secondary()
                    .action_id(&action_id)
                    .action_value(item.target),
            ));
        }
    }
    View::accessible(
        View::HStack(children),
        AccessibilityRole::Group,
        "Breadcrumb",
    )
}

/// An action item for the `AppHeroLauncher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroAction {
    pub label: String,
    pub action_id: String,
    pub primary: bool,
}

impl HeroAction {
    pub fn primary(label: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action_id: action_id.into(),
            primary: true,
        }
    }

    pub fn secondary(label: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action_id: action_id.into(),
            primary: false,
        }
    }
}

/// A secondary link item for the `AppHeroLauncher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroLink {
    pub label: String,
    pub action_id: String,
}

impl HeroLink {
    pub fn new(label: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action_id: action_id.into(),
        }
    }
}

/// Minimal responsive hero launcher pattern for creative and studio apps (REQ-338).
/// Centers title, subtitle, prominent action buttons, and secondary link without manual coordinates.
#[allow(non_snake_case)]
pub fn AppHeroLauncher(
    title: impl Into<String>,
    subtitle: impl Into<String>,
    actions: impl IntoIterator<Item = HeroAction>,
    links: impl IntoIterator<Item = HeroLink>,
) -> View {
    let action_buttons: Vec<View> = actions
        .into_iter()
        .map(|act| {
            let button = ButtonView::new(act.label).action_id(act.action_id);
            View::Button(if act.primary {
                button.primary()
            } else {
                button.secondary()
            })
        })
        .collect();

    let link_views: Vec<View> = links
        .into_iter()
        .map(|link| {
            View::Button(
                ButtonView::new(link.label)
                    .small()
                    .secondary()
                    .action_id(link.action_id),
            )
        })
        .collect();

    let mut content = vec![
        View::Text(title.into()),
        View::Caption(subtitle.into()),
        View::HStack(action_buttons),
    ];
    if !link_views.is_empty() {
        content.push(View::HStack(link_views));
    }

    View::accessible(
        View::Center(vec![View::VStack(content)]),
        AccessibilityRole::Group,
        "AppHeroLauncher",
    )
}

/// A menu item for a menu bar popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuBarItem {
    pub label: String,
    pub action_id: String,
    pub shortcut: Option<String>,
    pub disabled: bool,
}

impl MenuBarItem {
    pub fn new(label: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action_id: action_id.into(),
            shortcut: None,
            disabled: false,
        }
    }

    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A top-level menu dropdown in a menu bar (e.g. `ファイル(F)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuBarMenu {
    pub label: String,
    pub access_key: Option<char>,
    pub items: Vec<MenuBarItem>,
}

impl MenuBarMenu {
    pub fn new(label: impl Into<String>, items: Vec<MenuBarItem>) -> Self {
        let label = label.into();
        let access_key = parse_access_key(&label);
        Self {
            label,
            access_key,
            items,
        }
    }
}

fn parse_access_key(label: &str) -> Option<char> {
    // Looks for patterns like "ファイル(F)" or "&File"
    if let Some(amp_idx) = label.find('&') {
        return label[amp_idx + 1..]
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase());
    }
    if let Some(open) = label.rfind('(')
        && let Some(close) = label.rfind(')')
        && close > open + 1
    {
        let inside = &label[open + 1..close];
        if inside.chars().count() == 1 {
            return inside.chars().next().map(|c| c.to_ascii_uppercase());
        }
    }
    None
}

/// Desktop MenuBar component with access-key and popup support (REQ-341).
/// Composes horizontal menu headers that open context menu dropdowns on click.
#[allow(non_snake_case)]
pub fn MenuBar(menus: impl IntoIterator<Item = MenuBarMenu>) -> View {
    let buttons = menus
        .into_iter()
        .map(|menu| {
            let context_items = menu
                .items
                .into_iter()
                .map(|item| {
                    let mut display_label = item.label;
                    if let Some(shortcut) = item.shortcut {
                        display_label.push_str("    ");
                        display_label.push_str(&shortcut);
                    }
                    ContextMenuItem::new(item.action_id, display_label).disabled(item.disabled)
                })
                .collect::<Vec<_>>();

            let button = ButtonView::new(menu.label).small().secondary();
            View::context_menu(View::Button(button), context_items)
        })
        .collect::<Vec<_>>();

    View::accessible(View::HStack(buttons), AccessibilityRole::Group, "MenuBar")
}

/// A node in a hierarchical tree view (REQ-263).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeNode {
    pub id: String,
    pub label: String,
    pub children: Vec<TreeNode>,
    pub icon: Option<String>,
}

impl TreeNode {
    pub fn leaf(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            children: Vec::new(),
            icon: None,
        }
    }

    pub fn branch(
        id: impl Into<String>,
        label: impl Into<String>,
        children: impl IntoIterator<Item = TreeNode>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            children: children.into_iter().collect(),
            icon: None,
        }
    }

    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }
}

/// Flattened row representation of a tree node for virtualized display.
struct FlattenedTreeRow {
    id: String,
    label: String,
    depth: usize,
    has_children: bool,
    expanded: bool,
    icon: Option<String>,
}

fn flatten_tree_nodes(
    nodes: &[TreeNode],
    expanded_ids: &HashSet<String>,
    depth: usize,
    output: &mut Vec<FlattenedTreeRow>,
) {
    for node in nodes {
        let has_children = !node.children.is_empty();
        let expanded = has_children && expanded_ids.contains(&node.id);
        output.push(FlattenedTreeRow {
            id: node.id.clone(),
            label: node.label.clone(),
            depth,
            has_children,
            expanded,
            icon: node.icon.clone(),
        });
        if expanded {
            flatten_tree_nodes(&node.children, expanded_ids, depth + 1, output);
        }
    }
}

/// Builds a virtualized hierarchical tree view (REQ-263).
///
/// Hierarchical tree structures (file explorer, layer tree, scene graph)
/// are flattened into a bounded-memory `virtual_list` with indentation,
/// toggle disclosure controls, node selection, and expand actions.
#[allow(non_snake_case)]
pub fn TreeView(
    nodes: impl IntoIterator<Item = TreeNode>,
    expanded_ids: impl IntoIterator<Item = impl Into<String>>,
    height: u32,
    row_height: u32,
    toggle_action_id: impl Into<String>,
    select_action_id: impl Into<String>,
) -> View {
    let nodes: Vec<TreeNode> = nodes.into_iter().collect();
    let expanded_set: HashSet<String> = expanded_ids.into_iter().map(Into::into).collect();
    let toggle_action = toggle_action_id.into();
    let select_action = select_action_id.into();

    let mut flattened = Vec::new();
    flatten_tree_nodes(&nodes, &expanded_set, 0, &mut flattened);

    let rows = flattened.into_iter().map(|item| {
        let key = StableKey::String(item.id.clone());
        let indent_width = (item.depth as u32) * 16;

        let mut row_items = Vec::new();
        if indent_width > 0 {
            row_items.push(View::Spacer.frame(Some(indent_width), None));
        }

        if item.has_children {
            let disclosure_symbol = if item.expanded { "⌄" } else { "›" };
            row_items.push(View::Button(
                ButtonView::new(disclosure_symbol)
                    .small()
                    .secondary()
                    .action_id(&toggle_action)
                    .action_value(item.id.clone()),
            ));
        } else {
            row_items.push(View::Caption("  ".to_string()));
        }

        if let Some(icon) = item.icon {
            row_items.push(View::Caption(icon));
        }

        let select_button = ButtonView::new(item.label)
            .small()
            .secondary()
            .action_id(&select_action)
            .action_value(item.id);
        row_items.push(View::Button(select_button));

        (key, View::HStack(row_items))
    });

    let virtual_body = View::virtual_list(height, row_height, 2, rows);
    View::accessible(virtual_body, AccessibilityRole::Group, "TreeView")
}

/// Displays a controlled, keyboard-focusable checkbox with a change callback.
#[allow(non_snake_case)]
pub fn Checkbox(label: impl Into<String>, checked: bool) -> CheckboxView {
    CheckboxView::new(label, checked)
}

#[allow(non_snake_case)]
pub fn TextField(value: impl ToString, placeholder: impl Into<String>) -> TextFieldView {
    TextFieldView::new(value.to_string(), placeholder)
}

/// Displays a controlled, multiline text editor. Enter inserts a line break;
/// Command/Control+Enter submits when a submit action is configured.
#[allow(non_snake_case)]
pub fn TextArea(value: impl ToString, placeholder: impl Into<String>) -> TextAreaView {
    TextAreaView::new(value.to_string(), placeholder)
}

/// A stable, typed key for an element in a dynamic collection.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum StableKey {
    String(String),
    Integer(i64),
    Unsigned(u64),
}

impl From<String> for StableKey {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for StableKey {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<i64> for StableKey {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<i32> for StableKey {
    fn from(value: i32) -> Self {
        Self::Integer(i64::from(value))
    }
}

impl From<u64> for StableKey {
    fn from(value: u64) -> Self {
        Self::Unsigned(value)
    }
}

impl From<u32> for StableKey {
    fn from(value: u32) -> Self {
        Self::Unsigned(u64::from(value))
    }
}

impl From<usize> for StableKey {
    fn from(value: usize) -> Self {
        Self::Unsigned(value as u64)
    }
}

/// A persistent structural identity path, separate from transient `ViewId`s.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePath {
    pub segments: Vec<NodePathSegment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum NodePathSegment {
    Slot(u32),
    Key(StableKey),
    Branch(ConditionalBranch),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionalBranch {
    Then,
    Else,
}

impl NodePath {
    fn child_slot(&self, slot: u32) -> Self {
        let mut path = self.clone();
        path.segments.push(NodePathSegment::Slot(slot));
        path
    }

    fn child_key(&self, key: StableKey) -> Self {
        let mut path = self.clone();
        path.segments.push(NodePathSegment::Key(key));
        path
    }

    fn branch(&self, branch: ConditionalBranch) -> Self {
        let mut path = self.clone();
        path.segments.push(NodePathSegment::Branch(branch));
        path
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewBuildError {
    InvalidSvgSize {
        width: u32,
        height: u32,
    },
    InvalidImageSize {
        width: u32,
        height: u32,
    },
    DuplicateKey {
        key: StableKey,
        collection: NodePath,
    },
    UnsafeIntegerKey {
        key: StableKey,
        collection: NodePath,
    },
    InvalidTree(String),
}

impl std::fmt::Display for ViewBuildError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSvgSize { width, height } => write!(
                formatter,
                "SVG size must be between 1 and 4096 logical pixels per side; got {width}x{height}"
            ),
            Self::InvalidImageSize { width, height } => write!(
                formatter,
                "image size must be between 1 and 4096 logical pixels per side; got {width}x{height}"
            ),
            Self::DuplicateKey { key, collection } => {
                write!(formatter, "duplicate stable key {key:?} in {collection:?}")
            }
            Self::UnsafeIntegerKey { key, collection } => write!(
                formatter,
                "key {key:?} exceeds the interoperable JSON integer range in {collection:?}"
            ),
            Self::InvalidTree(error) => write!(formatter, "invalid view tree: {error}"),
        }
    }
}

impl std::error::Error for ViewBuildError {}

#[cfg(test)]
#[path = "view/tests.rs"]
mod tests;

/// Creates keyed dynamic children. Keys must be unique within this collection.
pub fn for_each<T, K, I, V>(items: I, key: impl Fn(&T) -> K, content: impl Fn(T) -> V) -> View
where
    I: IntoIterator<Item = T>,
    K: Into<StableKey>,
    V: Into<View>,
{
    View::ForEach(
        items
            .into_iter()
            .map(|item| (key(&item).into(), content(item).into()))
            .collect(),
    )
}

/// A Rust button declaration. Its callback stays outside the shared UI tree.
pub struct ButtonView {
    label: String,
    icon_name: Option<String>,
    content: Option<Box<View>>,
    tone: ButtonTone,
    size: ButtonSize,
    tooltip: Option<String>,
    disabled: bool,
    loading: bool,
    action_id: Option<String>,
    action_value: Option<String>,
    selection_group: Option<String>,
    selection_key: Option<String>,
    selected: bool,
    sort_field_binding: Option<String>,
    sort_descending_binding: Option<String>,
    swatch_color: Option<String>,
    on_press: Option<Box<dyn FnMut(PressEvent)>>,
}

/// A numeric field with −/+ buttons bound to a Float state.
pub struct StepperView {
    value: f32,
    step: f32,
    min: f32,
    max: f32,
    disabled: bool,
    action_id: Option<String>,
    on_change: Option<Box<dyn FnMut(f32)>>,
}

impl StepperView {
    pub fn new(value: f32, step: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            step: if step.is_finite() && step > 0.0 {
                step
            } else {
                1.0
            },
            min: min.min(max),
            max,
            disabled: false,
            action_id: None,
            on_change: None,
        }
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives each adjusted value while buttons are pressed.
    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    /// Prevents pointer and keyboard activation while staying visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Page controls bound to an Int `page` state (1-based) and a total count.
/// ◀/▶ buttons deliver `page-1`/`page+1` values through the binding-update
/// pipeline; the indicator shows `page / total`.
pub struct PaginationView {
    page: i64,
    total_pages: i64,
    action_id: Option<String>,
}

impl PaginationView {
    pub fn new(page: i64, total_pages: i64) -> Self {
        Self {
            page,
            total_pages: total_pages.max(1),
            action_id: None,
        }
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }
}

/// A collapsible section: clicking the header toggles the body. The open
/// state is node-scoped, so sibling sections stay independent.
pub struct AccordionView {
    header: String,
    body: Box<View>,
    expanded: bool,
}

impl AccordionView {
    pub fn new(header: impl Into<String>, body: impl Into<View>) -> Self {
        Self {
            header: header.into(),
            body: Box::new(body.into()),
            expanded: false,
        }
    }

    /// Opens the section by default.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }
}

/// A named marker drawn on a timeline ruler and track area.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineMarker {
    /// Marker position in axis units (seconds, or beats with
    /// [`TimelineView::beats_domain`]) from the timeline start.
    pub time: f64,
    /// Presentation label shown next to the marker flag.
    pub label: String,
}

impl TimelineMarker {
    pub fn new(time: f64, label: impl Into<String>) -> Self {
        Self {
            time,
            label: label.into(),
        }
    }
}

/// Time axis presentation mode for a timeline: standard real time in seconds (M:SS),
/// musical beats/bars driven by BPM, or pure beats domain where all quantities
/// (playhead, duration, zoom [px/beat], offset [beats], markers, loop/selection)
/// are in musical beat space independent of tempo changes.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TimelineTimeAxis {
    /// Standard seconds-based time axis.
    #[default]
    Seconds,
    /// Musical beats and bars axis driven by BPM and time signature (e.g. 4/4)
    /// where positions and durations are converted to/from seconds.
    Beats {
        bpm: f64,
        #[serde(default = "default_time_signature_numerator")]
        numerator: u32,
        #[serde(default = "default_time_signature_denominator")]
        denominator: u32,
    },
    /// Pure musical beats domain: playhead, duration, zoom (px/beat), offset (beats),
    /// markers (beat), and loop/selection regions (beats) operate directly in
    /// musical beat units without tempo-to-seconds conversion.
    BeatsDomain {
        #[serde(default = "default_time_signature_numerator")]
        numerator: u32,
        #[serde(default = "default_time_signature_denominator")]
        denominator: u32,
    },
}

fn default_time_signature_numerator() -> u32 {
    4
}

fn default_time_signature_denominator() -> u32 {
    4
}

/// Node-scoped timeline navigation state: zoom in logical pixels per axis
/// unit (seconds, or beats in `BeatsDomain`) and the pan offset in the same
/// unit. Lives in the view-state store so it survives rebuilds without
/// touching app bindings.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TimelineNavigation {
    pub zoom: f32,
    pub offset: f64,
}

/// Wire representation of a timeline marker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineMarkerSpec {
    pub time: f64,
    pub label: String,
}

/// The default ruler strip height in logical pixels.
pub const DEFAULT_TIMELINE_RULER_HEIGHT: u32 = 24;
/// The default zoom in logical pixels per axis unit (seconds, or beats in
/// `BeatsDomain`).
pub const DEFAULT_TIMELINE_ZOOM: f32 = 60.0;

/// A time axis with ruler ticks, a scrubbable playhead, pan/zoom, markers,
/// a loop region, and a selection range. The playhead is controlled: it is a
/// Float state (or an `on_scrub` callback) and dragging the ruler updates it.
/// Pan and zoom are node-scoped and survive rebuilds.
pub struct TimelineView {
    playhead: f64,
    duration: f64,
    height: u32,
    ruler_height: u32,
    header_indent: u32,
    axis: TimelineTimeAxis,
    zoom: Option<f32>,
    offset: Option<f64>,
    markers: Vec<TimelineMarker>,
    loop_region: Option<(f64, f64)>,
    selection: Option<(f64, f64)>,
    disabled: bool,
    action_id: Option<String>,
    on_scrub: Option<Box<dyn FnMut(f64)>>,
    on_zoom: Option<Box<dyn FnMut(f32)>>,
    on_pan: Option<Box<dyn FnMut(f64)>>,
    on_navigation: Option<Box<dyn FnMut(f32, f64)>>,
    on_marker_move: Option<Box<dyn FnMut(usize, f64)>>,
    on_marker_add: Option<Box<dyn FnMut(f64)>>,
    on_marker_delete: Option<Box<dyn FnMut(usize)>>,
    on_loop_region_change: Option<Box<dyn FnMut(f64, f64)>>,
    on_selection_change: Option<Box<dyn FnMut(f64, f64)>>,
}

impl TimelineView {
    /// Creates a timeline `height` logical pixels tall showing `duration`
    /// axis units (seconds by default, beats with [`Self::beats_domain`])
    /// with a `playhead` position.
    pub fn new(playhead: f64, duration: f64, height: u32) -> Self {
        Self {
            playhead,
            duration,
            height,
            ruler_height: DEFAULT_TIMELINE_RULER_HEIGHT,
            header_indent: 0,
            axis: TimelineTimeAxis::Seconds,
            zoom: None,
            offset: None,
            markers: Vec::new(),
            loop_region: None,
            selection: None,
            disabled: false,
            action_id: None,
            on_scrub: None,
            on_zoom: None,
            on_pan: None,
            on_navigation: None,
            on_marker_move: None,
            on_marker_add: None,
            on_marker_delete: None,
            on_loop_region_change: None,
            on_selection_change: None,
        }
    }

    /// Sets the ruler strip height (ticks and labels).
    pub fn ruler_height(mut self, ruler_height: u32) -> Self {
        self.ruler_height = ruler_height.clamp(16, 96);
        self
    }

    /// Sets the header column indent in logical pixels (e.g. 104px lane-header in DAW arrange views).
    /// Ruler ticks, grid lines, and playhead will start at `x + header_indent`.
    pub fn header_indent(mut self, indent: u32) -> Self {
        self.header_indent = indent;
        self
    }

    /// Sets the timeline axis mode (e.g. seconds or musical beats/bars).
    pub fn axis(mut self, axis: TimelineTimeAxis) -> Self {
        self.axis = axis;
        self
    }

    /// Configures musical beats/bars axis with BPM and time signature (default 4/4).
    pub fn beats(mut self, bpm: f64) -> Self {
        self.axis = TimelineTimeAxis::Beats {
            bpm: bpm.max(1.0),
            numerator: 4,
            denominator: 4,
        };
        self
    }

    /// Configures musical beats/bars axis with BPM, numerator, and denominator.
    pub fn time_signature(mut self, bpm: f64, numerator: u32, denominator: u32) -> Self {
        self.axis = TimelineTimeAxis::Beats {
            bpm: bpm.max(1.0),
            numerator: numerator.clamp(1, 64),
            denominator: denominator.clamp(1, 64),
        };
        self
    }

    /// Configures pure musical beats domain (independent of BPM/tempo), where
    /// playhead, duration, zoom (px/beat), offset (beats), markers, and loop/selection
    /// regions operate directly in musical beat space.
    pub fn beats_domain(mut self, numerator: u32, denominator: u32) -> Self {
        self.axis = TimelineTimeAxis::BeatsDomain {
            numerator: numerator.clamp(1, 64),
            denominator: denominator.clamp(1, 64),
        };
        self
    }

    /// Sets the controlled zoom in logical pixels per axis unit (seconds, or beats in beats-domain mode).
    pub fn zoom(mut self, zoom: f32) -> Self {
        self.zoom = Some(zoom);
        self
    }

    /// Declares an optional controlled zoom in logical pixels per axis unit (seconds, or beats in beats-domain mode).
    pub fn zoom_if(mut self, zoom: Option<f32>) -> Self {
        self.zoom = zoom;
        self
    }

    /// Sets the controlled pan offset in axis units (seconds, or beats in
    /// beats-domain mode).
    pub fn offset(mut self, offset: f64) -> Self {
        self.offset = Some(offset.max(0.0));
        self
    }

    /// Declares an optional controlled pan offset in axis units (seconds, or
    /// beats in beats-domain mode).
    pub fn offset_if(mut self, offset: Option<f64>) -> Self {
        self.offset = offset.map(|o| o.max(0.0));
        self
    }

    /// Declares ruler/track markers.
    pub fn markers(mut self, markers: impl IntoIterator<Item = TimelineMarker>) -> Self {
        self.markers = markers.into_iter().collect();
        self
    }

    /// Declares the loop region as `(start, end)` in axis units (seconds, or
    /// beats with [`Self::beats_domain`]).
    pub fn loop_region(mut self, start: f64, end: f64) -> Self {
        self.loop_region = Some((start.min(end), end.max(start)));
        self
    }

    /// Declares an optional loop region; `None` clears it. Used by language
    /// frontends whose region bindings resolve to nothing.
    pub fn loop_region_if(mut self, region: Option<(f64, f64)>) -> Self {
        self.loop_region = region.map(|(start, end)| (start.min(end), end.max(start)));
        self
    }

    /// Declares the selected range as `(start, end)` in axis units (seconds,
    /// or beats with [`Self::beats_domain`]).
    pub fn selection(mut self, start: f64, end: f64) -> Self {
        self.selection = Some((start.min(end), end.max(start)));
        self
    }

    /// Declares an optional selection range; `None` clears it.
    pub fn selection_if(mut self, range: Option<(f64, f64)>) -> Self {
        self.selection = range.map(|(start, end)| (start.min(end), end.max(start)));
        self
    }

    /// Prevents pointer scrubbing and panning while staying visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Names the scrub action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives each scrubbed playhead time while the pointer drags.
    pub fn on_scrub(mut self, action: impl FnMut(f64) + 'static) -> Self {
        self.on_scrub = Some(Box::new(action));
        self
    }

    /// Receives zoom updates (pixels per axis unit: seconds, or beats in
    /// beats-domain mode) from modifier-wheel zooming.
    pub fn on_zoom(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_zoom = Some(Box::new(action));
        self
    }

    /// Receives pan offset updates (axis units: seconds, or beats in
    /// beats-domain mode) from track dragging or wheel scrolling.
    pub fn on_pan(mut self, action: impl FnMut(f64) + 'static) -> Self {
        self.on_pan = Some(Box::new(action));
        self
    }

    /// Receives both zoom and offset whenever navigation changes.
    pub fn on_navigation(mut self, action: impl FnMut(f32, f64) + 'static) -> Self {
        self.on_navigation = Some(Box::new(action));
        self
    }

    /// Receives marker move edits `(marker_index, new_time)` when marker flags
    /// are dragged along the ruler. Positions are in axis units (seconds, or
    /// beats in beats-domain mode).
    pub fn on_marker_move(mut self, action: impl FnMut(usize, f64) + 'static) -> Self {
        self.on_marker_move = Some(Box::new(action));
        self
    }

    /// Receives marker add requests `time` when the ruler's empty tick area is
    /// double-clicked, in axis units (seconds, or beats in beats-domain mode).
    /// The host owns the marker list: append a marker at `time` and rebuild.
    pub fn on_marker_add(mut self, action: impl FnMut(f64) + 'static) -> Self {
        self.on_marker_add = Some(Box::new(action));
        self
    }

    /// Receives marker delete requests `marker_index` when an existing marker
    /// flag on the ruler is double-clicked. The host owns the marker list:
    /// remove the marker at `marker_index` and rebuild.
    pub fn on_marker_delete(mut self, action: impl FnMut(usize) + 'static) -> Self {
        self.on_marker_delete = Some(Box::new(action));
        self
    }

    /// Receives loop region range updates `(start, end)` when the loop band or
    /// its boundary handles are dragged, in axis units (seconds, or beats in
    /// beats-domain mode). Boundary handles resize; dragging the painted band
    /// in the track area moves the whole region.
    pub fn on_loop_region_change(mut self, action: impl FnMut(f64, f64) + 'static) -> Self {
        self.on_loop_region_change = Some(Box::new(action));
        self
    }

    /// Receives selection range updates `(start, end)` when the selection band
    /// or its boundary handles are dragged, in axis units (seconds, or beats
    /// in beats-domain mode). Boundary handles resize; dragging the painted
    /// band in the track area moves the whole range.
    pub fn on_selection_change(mut self, action: impl FnMut(f64, f64) + 'static) -> Self {
        self.on_selection_change = Some(Box::new(action));
        self
    }
}

impl From<TimelineView> for View {
    fn from(timeline: TimelineView) -> Self {
        Self::Timeline(timeline)
    }
}

/// A compact status pill for counts, labels, and states.
pub struct BadgeView {
    text: String,
    tone: BadgeTone,
}

impl BadgeView {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: BadgeTone::default(),
        }
    }

    /// Selects the badge's semantic treatment.
    pub fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }
}

/// A month calendar bound to an ISO `YYYY-MM-DD` String state.
pub struct DatePickerView {
    date: String,
    action_id: Option<String>,
    on_change: Option<Box<dyn FnMut(String)>>,
}

impl DatePickerView {
    pub fn new(date: impl Into<String>) -> Self {
        Self {
            date: date.into(),
            action_id: None,
            on_change: None,
        }
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives each selected `YYYY-MM-DD` value.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

/// Parses `YYYY-MM-DD` into `(year, month 1-12, day 1-31)` with real
/// calendar validation (month lengths, leap years).
pub fn parse_iso_date(date: &str) -> Option<(i32, u32, u32)> {
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || year.abs() > 999_999 {
        return None;
    }
    let days_in_month = days_in_month(year, month);
    if !(1..=days_in_month).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

/// Number of days in `month` (1-12) of `year`, honoring leap years.
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Gregorian leap-year rule.
pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Formats `(year, month, day)` as `YYYY-MM-DD` (zero-padded).
pub fn iso_date(year: i32, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// A hue/saturation/value color picker bound to a `#RRGGBB` String state.
pub struct ColorPickerView {
    color: String,
    action_id: Option<String>,
    on_change: Option<Box<dyn FnMut(String)>>,
}

impl ColorPickerView {
    pub fn new(color: impl Into<String>) -> Self {
        Self {
            color: color.into(),
            action_id: None,
            on_change: None,
        }
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives each picked `#RRGGBB` value while the pointer drags.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

/// A page in a controlled tab view. Only the selected page is placed in the
/// built tree; its keyed identity prevents state from migrating between pages.
pub struct TabPage {
    id: String,
    label: String,
    content: View,
}

impl TabPage {
    pub fn new(id: impl Into<String>, label: impl Into<String>, content: impl Into<View>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            content: content.into(),
        }
    }
}

/// Builds a tab bar and its selected page from portable button actions.
pub struct TabsView {
    selected: String,
    action_id: String,
    pages: Vec<TabPage>,
}

impl TabsView {
    pub fn new(selected: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            selected: selected.into(),
            action_id: action_id.into(),
            pages: Vec::new(),
        }
    }

    pub fn page(mut self, page: TabPage) -> Self {
        self.pages.push(page);
        self
    }

    pub fn into_view(self) -> Result<View, String> {
        if self.action_id.is_empty() || self.pages.is_empty() {
            return Err("TabsView requires an action ID and at least one page".to_owned());
        }
        let mut ids = HashSet::new();
        for page in &self.pages {
            if page.id.is_empty()
                || page.id.len() > 128
                || !page
                    .id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
            {
                return Err("tab IDs must be 1–128 ASCII letters, digits, `_`, or `-`".to_owned());
            }
            if !ids.insert(page.id.as_str()) {
                return Err(format!("duplicate tab ID `{}`", page.id));
            }
        }
        let active_index = self
            .pages
            .iter()
            .position(|page| page.id == self.selected)
            .ok_or_else(|| format!("selected tab `{}` does not exist", self.selected))?;
        let buttons = self
            .pages
            .iter()
            .map(|page| {
                let button = ButtonView::new(&page.label)
                    .small()
                    .action_id(&self.action_id)
                    .action_value(&page.id);
                View::Button(if page.id == self.selected {
                    button.primary()
                } else {
                    button.secondary()
                })
            })
            .collect();
        let active = self
            .pages
            .into_iter()
            .nth(active_index)
            .ok_or_else(|| "selected tab disappeared while building TabsView".to_owned())?;
        Ok(View::Stack {
            axis: StackAxis::Vertical,
            spacing: 12,
            children: vec![
                View::Stack {
                    axis: StackAxis::Horizontal,
                    spacing: 6,
                    children: buttons,
                },
                View::ForEach(vec![(StableKey::String(self.selected), active.content)]),
            ],
        })
    }
}

/// Semantic treatment for a compact status badge.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BadgeTone {
    #[default]
    Neutral,
    Primary,
    Destructive,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonTone {
    #[default]
    Primary,
    Secondary,
    Destructive,
    /// Transparent surface with restrained hover and pressed overlays.
    Ghost,
    /// Reveals icon or label on hover/focus over artwork without covering it.
    Overlay,
}

/// A compact, standard, or prominent button density.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonSize {
    Small,
    #[default]
    Regular,
    Large,
}

impl ButtonView {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon_name: None,
            content: None,
            tone: ButtonTone::Primary,
            size: ButtonSize::Regular,
            tooltip: None,
            disabled: false,
            loading: false,
            action_id: None,
            action_value: None,
            selection_group: None,
            selection_key: None,
            selected: false,
            sort_field_binding: None,
            sort_descending_binding: None,
            swatch_color: None,
            on_press: None,
        }
    }

    pub fn primary(mut self) -> Self {
        self.tone = ButtonTone::Primary;
        self
    }

    pub fn secondary(mut self) -> Self {
        self.tone = ButtonTone::Secondary;
        self
    }

    pub fn destructive(mut self) -> Self {
        self.tone = ButtonTone::Destructive;
        self
    }

    /// Uses a transparent surface with a restrained hover and pressed overlay.
    pub fn ghost(mut self) -> Self {
        self.tone = ButtonTone::Ghost;
        self
    }

    /// Reveals an icon or label on hover/focus over artwork without covering it.
    pub fn overlay(mut self) -> Self {
        self.tone = ButtonTone::Overlay;
        self
    }

    pub fn small(mut self) -> Self {
        self.size = ButtonSize::Small;
        self
    }

    pub fn large(mut self) -> Self {
        self.size = ButtonSize::Large;
        self
    }

    /// Shows a built-in Ame icon beside the label. Passing the icon name as
    /// the label renders an icon-only button whose accessible name is the
    /// icon identity. Unknown names fail tree validation.
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon_name = Some(name.into());
        self
    }

    /// Replaces the visible label with an arbitrary presentational view while
    /// keeping `label` as the button's accessible name. The child should not
    /// contain independent interactive controls; the button owns the hit target.
    pub fn content(mut self, content: impl Into<View>) -> Self {
        self.content = Some(Box::new(content.into()));
        self
    }

    /// Shows a delayed hover tooltip for this button.
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Prevents pointer and keyboard activation while keeping the button visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Keeps the button's measured size while showing a spinner and blocking
    /// activation until the owner clears the in-flight state.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn on_press(mut self, action: impl FnMut(PressEvent) + 'static) -> Self {
        self.on_press = Some(Box::new(action));
        self
    }

    /// Names this action in the language-neutral tree for non-Rust frontends.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Attaches a portable string payload to the named button action.
    pub fn action_value(mut self, value: impl Into<String>) -> Self {
        self.action_value = Some(value.into());
        self
    }

    /// Updates the active table sort bindings when this column action fires.
    /// The optional direction binding toggles when the same column is chosen again.
    pub fn table_sort_binding(
        mut self,
        field_binding: impl Into<String>,
        descending_binding: Option<String>,
    ) -> Self {
        self.sort_field_binding = Some(field_binding.into());
        self.sort_descending_binding = descending_binding;
        self
    }

    /// Turns this action button into a circular palette swatch.
    pub fn color_swatch(mut self, color: impl Into<String>, selected: bool) -> Self {
        self.swatch_color = Some(color.into());
        self.selected = selected;
        self
    }

    /// Makes this button part of a host-controlled multi-selection group.
    /// Selection changes are emitted as a complete list of stable keys.
    pub fn selectable(
        mut self,
        group: impl Into<String>,
        key: impl Into<String>,
        selected: bool,
    ) -> Self {
        self.selection_group = Some(group.into());
        self.selection_key = Some(key.into());
        self.selected = selected;
        self
    }
}

impl From<ButtonView> for View {
    fn from(button: ButtonView) -> Self {
        Self::Button(button)
    }
}

/// A controlled checkbox declaration. The current value remains in app state.
pub struct CheckboxView {
    label: String,
    checked: bool,
    indeterminate: bool,
    disabled: bool,
    action_id: Option<String>,
    on_toggle: Option<Box<dyn FnMut(bool)>>,
}

impl CheckboxView {
    pub fn new(label: impl Into<String>, checked: bool) -> Self {
        Self {
            label: label.into(),
            checked,
            indeterminate: false,
            disabled: false,
            action_id: None,
            on_toggle: None,
        }
    }

    pub fn on_toggle(mut self, action: impl FnMut(bool) + 'static) -> Self {
        self.on_toggle = Some(Box::new(action));
        self
    }

    /// Shows the mixed state used by aggregate selection controls.
    /// Activating a mixed checkbox emits `true`, selecting all items.
    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    /// Prevents pointer and keyboard toggles while keeping the checkbox visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }
}

impl From<CheckboxView> for View {
    fn from(checkbox: CheckboxView) -> Self {
        Self::Checkbox(checkbox)
    }
}

/// A controlled single-line text input declaration.
pub struct TextFieldView {
    value: String,
    placeholder: String,
    invalid: bool,
    password: bool,
    allow_reveal: bool,
    change_action_id: Option<String>,
    submit_action_id: Option<String>,
    on_change: Option<Box<dyn FnMut(String)>>,
    on_submit: Option<Box<dyn FnMut()>>,
    pub(crate) on_focus_change: Option<Box<dyn FnMut(bool)>>,
}

impl TextFieldView {
    /// Creates a field whose displayed text is controlled by `value`.
    ///
    /// On every rebuild Ame compares the declared value with what the editor
    /// is showing: unchanged values keep the caret, selection, IME
    /// composition, and undo history exactly as the user left them, while a
    /// changed value (document switch, form reset, external write) replaces
    /// the text and resets that editing state. Editing always writes back
    /// through `on_change` / the change action, so the host stays the source
    /// of truth.
    pub fn new(value: impl Into<String>, placeholder: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            placeholder: placeholder.into(),
            invalid: false,
            password: false,
            allow_reveal: false,
            change_action_id: None,
            submit_action_id: None,
            on_change: None,
            on_submit: None,
            on_focus_change: None,
        }
    }

    /// Marks the field value as invalid, using the theme's error color.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Masks the field's displayed value while keeping its controlled value intact.
    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    /// Adds a trailing reveal control while keeping the initial value masked.
    pub fn allow_reveal(mut self, allow: bool) -> Self {
        self.allow_reveal = allow;
        self
    }

    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    pub fn on_submit(mut self, action: impl FnMut() + 'static) -> Self {
        self.on_submit = Some(Box::new(action));
        self
    }

    /// Names the change action for language-neutral frontends.
    pub fn change_action_id(mut self, id: impl Into<String>) -> Self {
        self.change_action_id = Some(id.into());
        self
    }

    /// Names the submit action for language-neutral frontends.
    pub fn submit_action_id(mut self, id: impl Into<String>) -> Self {
        self.submit_action_id = Some(id.into());
        self
    }

    /// Receives `true` when the field gains keyboard focus and `false` when it
    /// loses it (clicking elsewhere, tabbing away, or the field leaving the
    /// tree). Use this to commit edits on blur without forcing Enter.
    pub fn on_focus_change(mut self, action: impl FnMut(bool) + 'static) -> Self {
        self.on_focus_change = Some(Box::new(action));
        self
    }
}

impl From<TextFieldView> for View {
    fn from(field: TextFieldView) -> Self {
        Self::TextField(field)
    }
}

/// A controlled multiline text editor declaration.
pub struct TextAreaView {
    value: String,
    placeholder: String,
    height: u32,
    change_action_id: Option<String>,
    submit_action_id: Option<String>,
    on_change: Option<Box<dyn FnMut(String)>>,
    on_submit: Option<Box<dyn FnMut()>>,
}

impl TextAreaView {
    pub fn new(value: impl Into<String>, placeholder: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            placeholder: placeholder.into(),
            height: 160,
            change_action_id: None,
            submit_action_id: None,
            on_change: None,
            on_submit: None,
        }
    }

    pub fn height(mut self, height: u32) -> Self {
        self.height = height;
        self
    }

    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    pub fn on_submit(mut self, action: impl FnMut() + 'static) -> Self {
        self.on_submit = Some(Box::new(action));
        self
    }

    pub fn change_action_id(mut self, id: impl Into<String>) -> Self {
        self.change_action_id = Some(id.into());
        self
    }

    pub fn submit_action_id(mut self, id: impl Into<String>) -> Self {
        self.submit_action_id = Some(id.into());
        self
    }
}

impl From<TextAreaView> for View {
    fn from(area: TextAreaView) -> Self {
        Self::TextArea(area)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressEvent {
    pub x: f64,
    pub y: f64,
}

/// A horizontal, controlled slider with an optional Rust callback or portable action ID.
pub struct SliderView {
    pub(crate) value: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) disabled: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(f32)>>,
    pub(crate) on_release: Option<Box<dyn FnMut(f32)>>,
}

/// Numeric text entry and pointer scrubbing presented as one control.
pub struct DragValueView {
    value: f32,
    min: f32,
    max: f32,
    action_id: Option<String>,
    on_change: Option<Box<dyn FnMut(f32)>>,
}

/// A controlled single-selection menu. Values are stable IDs; labels are presentation text.
pub struct SelectView {
    pub(crate) selected: String,
    pub(crate) options: Vec<SelectOption>,
    pub(crate) disabled: bool,
    pub(crate) searchable: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
}

/// A two-pane layout whose divider can be resized by the user.
pub struct SplitPaneView {
    pub(crate) axis: StackAxis,
    pub(crate) ratio: f32,
    pub(crate) animation: Option<AnimationSpec>,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(f32)>>,
    pub(crate) first: Box<View>,
    pub(crate) second: Box<View>,
}

/// A subtree opacity value with optional target-change animation.
pub struct OpacityView {
    opacity: f32,
    animation: Option<AnimationSpec>,
    child: Box<View>,
}

impl OpacityView {
    pub fn new(opacity: f32, child: impl Into<View>) -> Self {
        Self {
            opacity,
            animation: None,
            child: Box::new(child.into()),
        }
    }

    pub fn animate(mut self, duration_ms: u32, easing: Easing) -> Self {
        self.animation = Some(AnimationSpec::new(duration_ms, easing));
        self
    }
}

impl From<OpacityView> for View {
    fn from(opacity: OpacityView) -> Self {
        Self::Opacity {
            opacity: opacity.opacity,
            animation: opacity.animation,
            child: opacity.child,
        }
    }
}

impl SplitPaneView {
    pub fn new(
        axis: StackAxis,
        ratio: f32,
        first: impl Into<View>,
        second: impl Into<View>,
    ) -> Self {
        Self {
            axis,
            ratio,
            animation: None,
            action_id: None,
            on_change: None,
            first: Box::new(first.into()),
            second: Box::new(second.into()),
        }
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Smoothly animates programmatic ratio changes. User dragging remains immediate.
    pub fn animate(mut self, duration_ms: u32, easing: Easing) -> Self {
        self.animation = Some(AnimationSpec::new(duration_ms, easing));
        self
    }

    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<SplitPaneView> for View {
    fn from(split: SplitPaneView) -> Self {
        Self::SplitPane {
            axis: split.axis,
            ratio: split.ratio,
            animation: split.animation,
            action_id: split.action_id,
            on_change: split.on_change,
            first: split.first,
            second: split.second,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextMenuItem {
    pub action_id: String,
    pub label: String,
    #[serde(default)]
    pub disabled: bool,
}

impl ContextMenuItem {
    pub fn new(action_id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            action_id: action_id.into(),
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl SelectOption {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

impl SelectView {
    pub fn new(
        selected: impl Into<String>,
        options: impl IntoIterator<Item = SelectOption>,
    ) -> Self {
        Self {
            selected: selected.into(),
            options: options.into_iter().collect(),
            disabled: false,
            searchable: false,
            action_id: None,
            on_change: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Shows a text filter in the expanded menu for long option lists.
    pub fn searchable(mut self, searchable: bool) -> Self {
        self.searchable = searchable;
        self
    }
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<SelectView> for View {
    fn from(select: SelectView) -> Self {
        Self::Select(select)
    }
}

/// One command offered by a [`CommandPaletteView`]. IDs are stable values the
/// host dispatches on; labels are presentation text and `hint` is an optional
/// right-aligned annotation such as a key binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandEntry {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl CommandEntry {
    /// Creates a command with no hint annotation.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
        }
    }

    /// Sets the right-aligned hint annotation (for example a key binding).
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// A keyboard-first command search: a query row over a filtered command list.
/// The query and highlighted row are node-scoped state, so they survive
/// rebuilds without touching app bindings; choosing a command reports its
/// stable `id` through `on_change` (and the declared action in `.ame`).
#[derive(Default)]
pub struct CommandPaletteView {
    pub(crate) commands: Vec<CommandEntry>,
    pub(crate) action_id: Option<String>,
    pub(crate) placeholder: Option<String>,
    pub(crate) on_query: Option<Box<dyn FnMut(String)>>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
}

impl CommandPaletteView {
    /// Creates a palette offering `commands`.
    pub fn new(commands: impl IntoIterator<Item = CommandEntry>) -> Self {
        Self {
            commands: commands.into_iter().collect(),
            action_id: None,
            placeholder: None,
            on_query: None,
            on_change: None,
        }
    }

    /// Sets the placeholder shown while the query is empty.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Declares the action invoked when a command is chosen. The host
    /// receives the command's stable `id` as the action value.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives query text updates as the user types.
    pub fn on_query(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_query = Some(Box::new(action));
        self
    }

    /// Receives the chosen command's stable `id`.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<CommandPaletteView> for View {
    fn from(palette: CommandPaletteView) -> Self {
        Self::CommandPalette(palette)
    }
}

/// Node-scoped command palette state: the query text, the highlighted
/// row within the current filtered list, and the recently activated
/// command ids (most recent first) that rank first on an empty query.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CommandPaletteState {
    pub query: String,
    pub selected: usize,
    pub recent: Vec<String>,
}

impl SliderView {
    pub fn new(value: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            min,
            max,
            disabled: false,
            action_id: None,
            on_change: None,
            on_release: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    /// Receives the committed value once when a drag ends (or a keyboard step
    /// lands), so hosts can create one undo entry per gesture instead of one
    /// per tick. `on_change` still fires continuously during drags.
    pub fn on_release(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_release = Some(Box::new(action));
        self
    }
}

impl DragValueView {
    pub fn new(value: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            min,
            max,
            action_id: None,
            on_change: None,
        }
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<DragValueView> for View {
    fn from(mut field: DragValueView) -> Self {
        use std::{cell::RefCell, rc::Rc};

        let callback = Rc::new(RefCell::new(field.on_change.take()));
        let text_callback = Rc::clone(&callback);
        let slider_callback = Rc::clone(&callback);
        let min = field.min;
        let max = field.max;
        let mut text = TextFieldView::new(field.value.to_string(), "").on_change(move |text| {
            let Ok(value) = text.trim().parse::<f32>() else {
                return;
            };
            if value.is_finite()
                && let Some(callback) = text_callback.borrow_mut().as_mut()
            {
                callback(value.clamp(min, max));
            }
        });
        let mut slider =
            SliderView::new(field.value, field.min, field.max).on_change(move |value| {
                if let Some(callback) = slider_callback.borrow_mut().as_mut() {
                    callback(value);
                }
            });
        if let Some(action_id) = field.action_id {
            text = text.change_action_id(action_id.clone());
            slider = slider.action_id(action_id);
        }
        View::HStack(vec![
            View::TextField(text).frame(Some(96), None),
            View::Slider(slider).frame(Some(144), None),
        ])
    }
}

impl From<SliderView> for View {
    fn from(slider: SliderView) -> Self {
        Self::Slider(slider)
    }
}

/// Rust-only callbacks attached while a declarative view is lowered.
#[derive(Default)]
pub struct ActionRegistry {
    actions: HashMap<ViewId, Box<dyn FnMut(PressEvent)>>,
    text_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    text_submissions: HashMap<ViewId, Box<dyn FnMut()>>,
    text_focus_changes: HashMap<ViewId, Box<dyn FnMut(bool)>>,
    checkbox_changes: HashMap<ViewId, Box<dyn FnMut(bool)>>,
    slider_changes: HashMap<ViewId, Box<dyn FnMut(f32)>>,
    slider_releases: HashMap<ViewId, Box<dyn FnMut(f32)>>,
    timeline_scrubs: HashMap<ViewId, Box<dyn FnMut(f64)>>,
    timeline_zooms: HashMap<ViewId, Box<dyn FnMut(f32)>>,
    timeline_pans: HashMap<ViewId, Box<dyn FnMut(f64)>>,
    timeline_navigations: HashMap<ViewId, Box<dyn FnMut(f32, f64)>>,
    timeline_marker_moves: HashMap<ViewId, Box<dyn FnMut(usize, f64)>>,
    timeline_marker_adds: HashMap<ViewId, Box<dyn FnMut(f64)>>,
    timeline_marker_deletes: HashMap<ViewId, Box<dyn FnMut(usize)>>,
    timeline_loop_changes: HashMap<ViewId, Box<dyn FnMut(f64, f64)>>,
    timeline_selection_changes: HashMap<ViewId, Box<dyn FnMut(f64, f64)>>,
    color_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    date_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    stepper_changes: HashMap<ViewId, Box<dyn FnMut(f32)>>,
    select_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    palette_queries: HashMap<ViewId, Box<dyn FnMut(String)>>,
    font_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    gradient_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    curve_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    palette_selections: HashMap<ViewId, Box<dyn FnMut(String)>>,
    split_pane_changes: HashMap<ViewId, Box<dyn FnMut(f32)>>,
}

impl ActionRegistry {
    pub fn invoke(&mut self, id: ViewId, event: PressEvent) -> bool {
        if let Some(action) = self.actions.get_mut(&id) {
            action(event);
            true
        } else {
            false
        }
    }

    /// Runs a text field's focus/blur callback with the new focused state.
    pub fn invoke_text_focus_change(&mut self, id: ViewId, focused: bool) -> bool {
        if let Some(action) = self.text_focus_changes.get_mut(&id) {
            action(focused);
            true
        } else {
            false
        }
    }

    pub fn invoke_text_change(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.text_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_text_submit(&mut self, id: ViewId) -> bool {
        if let Some(action) = self.text_submissions.get_mut(&id) {
            action();
            true
        } else {
            false
        }
    }

    pub fn invoke_checkbox_change(&mut self, id: ViewId, checked: bool) -> bool {
        if let Some(action) = self.checkbox_changes.get_mut(&id) {
            action(checked);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's scrub callback with the new playhead time.
    pub fn invoke_timeline_scrub(&mut self, id: ViewId, time: f64) -> bool {
        if let Some(action) = self.timeline_scrubs.get_mut(&id) {
            action(time);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's zoom callback with the new zoom in px/sec.
    pub fn invoke_timeline_zoom(&mut self, id: ViewId, zoom: f32) -> bool {
        if let Some(action) = self.timeline_zooms.get_mut(&id) {
            action(zoom);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's pan callback with the new pan offset in axis units
    /// (seconds, or beats in beats-domain mode).
    pub fn invoke_timeline_pan(&mut self, id: ViewId, offset: f64) -> bool {
        if let Some(action) = self.timeline_pans.get_mut(&id) {
            action(offset);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's navigation callback with the new zoom and pan offset.
    pub fn invoke_timeline_navigation(&mut self, id: ViewId, zoom: f32, offset: f64) -> bool {
        if let Some(action) = self.timeline_navigations.get_mut(&id) {
            action(zoom, offset);
            true
        } else {
            false
        }
    }

    /// Runs a curve editor's change callback with the JSON points string.
    pub fn invoke_curve_change(&mut self, id: ViewId, json: String) -> bool {
        if let Some(action) = self.curve_changes.get_mut(&id) {
            action(json);
            true
        } else {
            false
        }
    }

    /// Runs a gradient picker's change callback with the CSS gradient string.
    pub fn invoke_gradient_change(&mut self, id: ViewId, css: String) -> bool {
        if let Some(action) = self.gradient_changes.get_mut(&id) {
            action(css);
            true
        } else {
            false
        }
    }

    /// Runs a font picker's change callback with the chosen family name.
    pub fn invoke_font_change(&mut self, id: ViewId, family: String) -> bool {
        if let Some(action) = self.font_changes.get_mut(&id) {
            action(family);
            true
        } else {
            false
        }
    }

    /// Runs a command palette's query callback with the new query text.
    pub fn invoke_palette_query(&mut self, id: ViewId, query: String) -> bool {
        if let Some(action) = self.palette_queries.get_mut(&id) {
            action(query);
            true
        } else {
            false
        }
    }

    /// Runs a command palette's selection callback with the chosen command id.
    pub fn invoke_palette_selection(&mut self, id: ViewId, command_id: String) -> bool {
        if let Some(action) = self.palette_selections.get_mut(&id) {
            action(command_id);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's marker move callback with marker index and the updated position.
    pub fn invoke_timeline_marker_move(&mut self, id: ViewId, index: usize, time: f64) -> bool {
        if let Some(action) = self.timeline_marker_moves.get_mut(&id) {
            action(index, time);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's marker add callback with the requested position.
    pub fn invoke_timeline_marker_add(&mut self, id: ViewId, time: f64) -> bool {
        if let Some(action) = self.timeline_marker_adds.get_mut(&id) {
            action(time);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's marker delete callback with the marker index.
    pub fn invoke_timeline_marker_delete(&mut self, id: ViewId, index: usize) -> bool {
        if let Some(action) = self.timeline_marker_deletes.get_mut(&id) {
            action(index);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's loop region callback with updated (start, end) positions.
    pub fn invoke_timeline_loop_change(&mut self, id: ViewId, start: f64, end: f64) -> bool {
        if let Some(action) = self.timeline_loop_changes.get_mut(&id) {
            action(start, end);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's selection callback with updated (start, end) positions.
    pub fn invoke_timeline_selection_change(&mut self, id: ViewId, start: f64, end: f64) -> bool {
        if let Some(action) = self.timeline_selection_changes.get_mut(&id) {
            action(start, end);
            true
        } else {
            false
        }
    }

    /// Runs the slider's release/commit callback once per gesture end.
    pub fn invoke_slider_release(&mut self, id: ViewId, value: f32) -> bool {
        if let Some(action) = self.slider_releases.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_slider_change(&mut self, id: ViewId, value: f32) -> bool {
        if let Some(action) = self.slider_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_stepper_change(&mut self, id: ViewId, value: f32) -> bool {
        if let Some(action) = self.stepper_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_date_change(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.date_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_color_change(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.color_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_select_change(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.select_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_split_pane_change(&mut self, id: ViewId, value: f32) -> bool {
        if let Some(action) = self.split_pane_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }
}

pub struct BuiltView {
    pub tree: ViewTree,
    pub actions: ActionRegistry,
}

impl View {
    pub fn build(self) -> Result<BuiltView, ViewBuildError> {
        let mut next_id = 0;
        let mut actions = ActionRegistry::default();
        let root = builder::build_node(self, &mut next_id, &mut actions, &NodePath::default())?;
        let tree = ViewTree {
            version: ViewTree::CURRENT_VERSION,
            root,
        };
        tree.validate_built().map_err(ViewBuildError::InvalidTree)?;
        Ok(BuiltView { tree, actions })
    }
}

/// A tree node with a transient event ID and a structural state identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewNode {
    /// Preorder ID used to route events in this particular built tree.
    pub id: ViewId,
    /// Structural identity used to retain view-local state across rebuilds.
    pub identity: NodePath,
    /// Runtime-local state reads performed while this node's declarative expression ran.
    #[serde(skip)]
    pub dependencies: Vec<StateId>,
    pub kind: ViewKind,
    /// Optional semantic role and spoken text for assistive technologies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessibility: Option<AccessibilityProperties>,
    pub children: Vec<ViewNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessibilityProperties {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<AccessibilityRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<AccessibilityLive>,
}

/// The accessibility live-region announcement level for dynamic text:
/// screen readers announce polite updates without interrupting and
/// assertive updates immediately; `Off` silences announcements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessibilityLive {
    Off,
    Polite,
    Assertive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessibilityRole {
    Group,
    Heading,
    Button,
    Checkbox,
    TextField,
    TextArea,
    Slider,
    Select,
    Image,
    Status,
}

/// Transient ID. Use `ViewNode::identity` for state associated with a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ViewId(pub u64);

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
        #[serde(default)]
        accepts: Vec<DropAccept>,
        #[serde(default)]
        preview: DropPreview,
    },
    ContextMenu {
        items: Vec<ContextMenuItem>,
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
    Material {
        spec: MaterialSpec,
    },
    PointerLighting {
        #[serde(default)]
        enabled: bool,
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
        border: Option<bool>,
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
        height: f32,
        min_height: Option<u32>,
        max_height: Option<u32>,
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
    },
    TextWeighted {
        text: String,
        size: u32,
        role: TextRole,
        weight: TextWeight,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        zoom: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offset: Option<f64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        markers: Vec<TimelineMarkerSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loop_region: Option<(f64, f64)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection: Option<(f64, f64)>,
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
        /// Optional built-in Ame icon rendered beside (or instead of) the label.
        /// When the label equals the icon name the button is icon-only and the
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_id: Option<String>,
    },
    TextField {
        value: String,
        placeholder: String,
        invalid: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        password: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        allow_reveal: bool,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewTree {
    pub version: u32,
    pub root: ViewNode,
}

impl ViewTree {
    /// Collects the state IDs read by tracked declarative nodes. The window
    /// runtime retains this reverse index so event-time relevance checks do
    /// not walk the view tree.
    pub(crate) fn dependency_ids(&self) -> HashSet<StateId> {
        let mut dependencies = HashSet::new();
        let mut pending = vec![&self.root];
        while let Some(node) = pending.pop() {
            dependencies.extend(node.dependencies.iter().copied());
            pending.extend(node.children.iter());
        }
        dependencies
    }
}

pub(crate) fn responsive_selected_child_index(
    breakpoint: u32,
    regular_breakpoint: Option<u32>,
    has_compact: bool,
    has_regular: bool,
    child_count: usize,
    width: f32,
) -> usize {
    let compact_index = 0;
    let regular_index = usize::from(has_compact);
    let wide_index = child_count.saturating_sub(1);
    if has_compact && width < breakpoint as f32 {
        compact_index
    } else if has_regular && regular_breakpoint.is_some_and(|threshold| width < threshold as f32) {
        regular_index
    } else {
        wide_index
    }
}

mod multi_split;
#[path = "view/tree.rs"]
mod tree;

pub use multi_split::{MultiSplitPaneError, multi_split_pane, multi_split_pane_with_action};

/// A conservative snapshot diff. Event callbacks are runtime-local and deliberately
/// excluded; the new snapshot's action registry must still replace the old one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeDiff {
    pub from_version: u32,
    pub to_version: u32,
    pub requires_full_rebuild: bool,
    pub changes: Vec<NodeChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeChange {
    pub identity: NodePath,
    pub kind: NodeChangeKind,
    pub layout_dirty: bool,
    pub paint_dirty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeChangeKind {
    Inserted,
    Removed,
    Moved,
    Updated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedViewTreeVersion {
    pub found: u32,
    pub supported: u32,
}

impl std::fmt::Display for UnsupportedViewTreeVersion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "unsupported Ame UI tree version {}; this runtime supports version {}",
            self.found, self.supported
        )
    }
}

impl std::error::Error for UnsupportedViewTreeVersion {}

#[path = "view/builder.rs"]
mod builder;

/// Captures cloned handles before evaluating an expression or closure.
///
/// # Example
/// ```rust
/// use ame_ui::clone;
///
/// let a = "hello".to_string();
/// let b = 42;
/// let closure = clone!(a, b => move |extra: i32| {
///     format!("{a} {b} {extra}")
/// });
/// ```
#[macro_export]
macro_rules! clone {
    ($($var:ident),+ $(,)? => $expr:expr) => {{
        $( let $var = $var.clone(); )+
        $expr
    }};
}

/// Builds a view tree from the compact `VStack` / `Text` / `Button` syntax.
///
/// ```ignore
/// let tree = ame_ui::view! {
///     VStack {
///         Text("Hello, Ame!")
///         Button("クリック").on_press(|_| println!("clicked"))
///     }
/// }.build();
/// ```
#[macro_export]
macro_rules! view {
    (ContextMenu($items:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::context_menu(
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
            $items,
        ))
    };
    (DragSource($payload:expr, action: $action:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::drag_source(
            $action,
            ($payload).to_string(),
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
        ))
    };
    (DropTarget(action: $action:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::drop_target(
            $action,
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
        ))
    };
    (SplitPane($axis:expr, $ratio:expr, $first:expr, $second:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::SplitPaneView::new($axis, $ratio, $first, $second).on_change($($action)*).into())
    };
    (SplitPane($axis:expr, $ratio:expr, $first:expr, $second:expr) . animate ($duration_ms:expr, $easing:expr)) => {
        $crate::state::track_view(|| $crate::view::SplitPaneView::new($axis, $ratio, $first, $second).animate($duration_ms, $easing).into())
    };
    (SplitPane($axis:expr, $ratio:expr, $first:expr, $second:expr) . action_id ($action_id:expr)) => {
        $crate::state::track_view(|| $crate::view::SplitPaneView::new($axis, $ratio, $first, $second).action_id($action_id).into())
    };
    (SplitPane($axis:expr, $ratio:expr, $first:expr, $second:expr)) => {
        $crate::state::track_view(|| $crate::view::SplitPaneView::new($axis, $ratio, $first, $second).into())
    };
    (HorizontalScrollView($width:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::HorizontalScrollView($width, $crate::view!(@children [] ; $($children)*)))
    };
    (VStack(spacing: $spacing:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Vertical,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($children)*),
        })
    };
    (HStack(spacing: $spacing:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Horizontal,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($children)*),
        })
    };
    (Wrap(item_spacing: $item:expr, line_spacing: $line:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::wrap(
            $item,
            $line,
            $crate::view!(@children [] ; $($children)*),
        ))
    };
    (ZStack { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::ZStack($crate::view!(@children [] ; $($children)*)))
    };
    (Positioned(top: $top:expr, right: $right:expr, bottom: $bottom:expr, left: $left:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Positioned {
            top: $top, right: $right, bottom: $bottom, left: $left,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (Grid(columns: $columns:expr, spacing: $spacing:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::grid(
            $columns,
            $spacing,
            $crate::view!(@children [] ; $($children)*),
        ))
    };
    (GridSpan(column: $column:expr, row: $row:expr, columns: $columns:expr, rows: $rows:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::grid_item(
            Some($column),
            Some($row),
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
        ))
    };
    (GridSpan(columns: $columns:expr, rows: $rows:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::grid_span(
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
        ))
    };
    (VirtualList(height: $height:expr, row_height: $row_height:expr, overscan: $overscan:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::virtual_list_static(
            $height,
            $row_height,
            $overscan,
            $crate::view!(@children [] ; $($children)*),
        ))
    };
    (Table(height: $height:expr, row_height: $row_height:expr, columns: $columns:expr, rows: $rows:expr)) => {
        $crate::state::track_view(|| $crate::view::View::table(
            $height,
            $row_height,
            $columns,
            $rows,
        ))
    };
    (VStack { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)))
    };
    (HStack { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::HStack($crate::view!(@children [] ; $($children)*)))
    };
    (Center { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Center($crate::view!(@children [] ; $($children)*)))
    };
    (Overlay($base:expr, $foreground:expr)) => {
        $crate::state::track_view(|| $crate::view::View::overlay($base, $foreground))
    };
    (Opacity($opacity:expr, animate: ($duration_ms:expr, $easing:expr)) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))).animate($duration_ms, $easing).into())
    };
    (Opacity($opacity:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))).into())
    };
    (Card { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Card($crate::view!(@children [] ; $($children)*)))
    };
    (Grow($weight:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Grow {
            weight: $weight,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (Spacer()) => {
        $crate::state::track_view(|| $crate::view::View::Spacer)
    };
    (Align($alignment:ident) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::frame_content($crate::view!(@children [] ; $($children)*)).align($crate::view::CrossAlignment::$alignment))
    };
    (Frame($width:expr, $height:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Frame {
            width: $width,
            height: $height,
animation: None,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (MaxWidth($width:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::MaxWidth {
            width: $width,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (LayoutLimits($min_width:expr, $max_width:expr, $min_height:expr, $max_height:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::LayoutLimits {
            min_width: $min_width,
            max_width: $max_width,
            min_height: $min_height,
            max_height: $max_height,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (ScrollView($height:expr, follow_bottom: $follow:expr, scroll_to: $scroll_to:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, Some($scroll_to), $crate::view!(@children [] ; $($children)*)))
    };
    (ScrollView($height:expr, follow_bottom: $follow:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, None, $crate::view!(@children [] ; $($children)*)))
    };
    (ScrollView($height:expr, scroll_to: $scroll_to:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, false, Some($scroll_to), $crate::view!(@children [] ; $($children)*)))
    };
    (ScrollView($height:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::ScrollView($height, $crate::view!(@children [] ; $($children)*)))
    };
    (Canvas($canvas_id:expr)) => {
        $crate::state::track_view(|| $crate::view::View::canvas($canvas_id))
    };
    (Text($text:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Text(($text).to_string()))
    };
    (SelectableText($text:expr)) => {
        $crate::state::track_view(|| $crate::view::View::SelectableText(($text).to_string()))
    };
    (Text($text:expr) . font_size ($size:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Text(($text).to_string()).font_size($size))
    };
    (Title($text:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Title(($text).to_string()))
    };
    (Caption($text:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Caption(($text).to_string()))
    };
    (Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled)
        ))
    };
    (Checkbox($label:expr, $checked:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked)
        ))
    };
    (ProgressBar($value:expr)) => {
        $crate::state::track_view(|| $crate::view::ProgressBar($value))
    };
    (Slider($value:expr, $min:expr, $max:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).on_change($($action)*)))
    };
    (Slider($value:expr, $min:expr, $max:expr) . action_id ($action_id:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).action_id($action_id)))
    };
    (DragValue($value:expr, $range:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::DragValue($value, $range).on_change($($action)*).into())
    };
    (DragValue($value:expr, $range:expr)) => {
        $crate::state::track_view(|| $crate::view::DragValue($value, $range).into())
    };
    (Slider($value:expr, $min:expr, $max:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max)))
    };
    (Select($selected:expr, $options:expr) . on_change ($action:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).on_change($action)
        ))
    };
    (Select($selected:expr, $options:expr) . action_id ($action_id:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).action_id($action_id)
        ))
    };
    (Select($selected:expr, $options:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options)
        ))
    };
    (Svg($source:expr, $width:expr, $height:expr)) => {
        $crate::state::track_view(|| $crate::view::Svg($source, $width, $height))
    };
    (Image($source:expr, $width:expr, $height:expr)) => {
        $crate::state::track_view(|| $crate::view::Image($source, $width, $height))
    };
    (Button($($label:tt)*) . disabled ($disabled:expr) . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled).on_press($($action)*)))
    };
    (Button($($label:tt)*) . disabled ($disabled:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled)))
    };
    (Button($($label:tt)*) . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).on_press($($action)*)))
    };
    (Button($($label:tt)*) . primary () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary().on_press($($action)*)))
    };
    (Button($($label:tt)*) . secondary () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().on_press($($action)*)))
    };
    (Button($($label:tt)*) . secondary () . small () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small().on_press($($action)*)))
    };
    (Button($($label:tt)*) . destructive () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().on_press($($action)*)))
    };
    (Button($($label:tt)*) . destructive () . small () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small().on_press($($action)*)))
    };
    (Button($($label:tt)*) . small () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small().on_press($($action)*)))
    };
    (Button($($label:tt)*) . small ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small()))
    };
    (Button($($label:tt)*) . secondary () . small ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small()))
    };
    (Button($($label:tt)*) . destructive () . small ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small()))
    };
    (Button($($label:tt)*) . secondary ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary()))
    };
    (Button($($label:tt)*) . destructive ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive()))
    };
    (Button($($label:tt)*) . primary ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary()))
    };
    (Button($($label:tt)*) . action_id ($action_id:expr) . action_value ($action_value:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).action_id($action_id).action_value($action_value)))
    };
    (Button($($label:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*)))
    };
    (TextField($value:expr, $placeholder:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($action)*)))
    };
    (TextField($value:expr, $placeholder:expr) . on_submit ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_submit($($action)*)))
    };
    (TextField($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*)))
    };
    (TextField($value:expr, $placeholder:expr)) => {
        $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder)))
    };
    (TextArea($value:expr, $placeholder:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($action)*)))
    };
    (TextArea($value:expr, $placeholder:expr) . on_submit ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_submit($($action)*)))
    };
    (TextArea($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*)))
    };
    (TextArea($value:expr, $placeholder:expr)) => {
        $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder)))
    };
    (@children [$($built:expr,)*] ;) => {
        vec![$($built,)*]
    };
    (@children [$($built:expr,)*] ; DragSource($payload:expr, action: $action:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::drag_source(
            $action,
            ($payload).to_string(),
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; DropTarget(action: $action:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::drop_target(
            $action,
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; VStack(spacing: $spacing:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Vertical,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($nested)*),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; HStack(spacing: $spacing:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Horizontal,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($nested)*),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Grid(columns: $columns:expr, spacing: $spacing:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::grid(
            $columns,
            $spacing,
            $crate::view!(@children [] ; $($nested)*),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; GridSpan(column: $column:expr, row: $row:expr, columns: $columns:expr, rows: $rows:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::grid_item(
            Some($column),
            Some($row),
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; GridSpan(columns: $columns:expr, rows: $rows:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::grid_span(
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; VirtualList(height: $height:expr, row_height: $row_height:expr, overscan: $overscan:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::virtual_list_static(
            $height,
            $row_height,
            $overscan,
            $crate::view!(@children [] ; $($nested)*),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Table(height: $height:expr, row_height: $row_height:expr, columns: $columns:expr, rows: $rows:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::table(
            $height,
            $row_height,
            $columns,
            $rows,
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Text($text:expr) . font_size ($size:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Text(($text).to_string()).font_size($size)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Text($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Text(($text).to_string())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; SelectableText($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::SelectableText(($text).to_string())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Title($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Title(($text).to_string())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Caption($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Caption(($text).to_string())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Canvas($canvas_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::canvas($canvas_id)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Spacer() $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Spacer),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Align($alignment:ident) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*)).align($crate::view::CrossAlignment::$alignment)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ProgressBar($value:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::ProgressBar($value)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Slider($value:expr, $min:expr, $max:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).on_change($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Slider($value:expr, $min:expr, $max:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).action_id($action_id))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; DragValue($value:expr, $range:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::DragValue($value, $range).on_change($($action)*).into()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; DragValue($value:expr, $range:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::DragValue($value, $range).into()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Slider($value:expr, $min:expr, $max:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Select($selected:expr, $options:expr) . on_change ($action:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).on_change($action)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Select($selected:expr, $options:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).action_id($action_id)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Select($selected:expr, $options:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Svg($source:expr, $width:expr, $height:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::Svg($source, $width, $height)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Image($source:expr, $width:expr, $height:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::Image($source, $width, $height)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled).action_id($action_id)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).action_id($action_id)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . disabled ($disabled:expr) . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled).on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . disabled ($disabled:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . primary () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . secondary () . small () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . secondary () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . destructive () . small () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . destructive () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . small () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . small () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . secondary () . small () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . destructive () . small () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . secondary () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . destructive () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . primary () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . action_id ($action_id:expr) . action_value ($action_value:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).action_id($action_id).action_value($action_value))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_submit ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_submit($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) . on_submit ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_submit($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ForEach($items:expr, $key:expr, $content:expr,) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::for_each($items, $key, $content)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ForEach($items:expr, $key:expr, $content:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::for_each($items, $key, $content)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; VStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; HStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::HStack($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Wrap(item_spacing: $item:expr, line_spacing: $line:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::wrap(
            $item,
            $line,
            $crate::view!(@children [] ; $($nested)*),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ZStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::ZStack($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Positioned(top: $top:expr, right: $right:expr, bottom: $bottom:expr, left: $left:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Positioned {
            top: $top, right: $right, bottom: $bottom, left: $left,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Center { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Center($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Overlay($base:expr, $foreground:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::overlay($base, $foreground)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Opacity($opacity:expr, animate: ($duration_ms:expr, $easing:expr)) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))).animate($duration_ms, $easing).into()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Opacity($opacity:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))).into()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Card { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Card($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Grow($weight:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Grow {
            weight: $weight,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Frame($width:expr, $height:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Frame {
            width: $width,
            height: $height,
animation: None,
            child: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; MaxWidth($width:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::MaxWidth {
            width: $width,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; LayoutLimits($min_width:expr, $max_width:expr, $min_height:expr, $max_height:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::LayoutLimits {
            min_width: $min_width,
            max_width: $max_width,
            min_height: $min_height,
            max_height: $max_height,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ScrollView($height:expr, follow_bottom: $follow:expr, scroll_to: $scroll_to:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, Some($scroll_to), $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ScrollView($height:expr, follow_bottom: $follow:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, None, $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ScrollView($height:expr, scroll_to: $scroll_to:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, false, Some($scroll_to), $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ScrollView($height:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::ScrollView($height, $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; HorizontalScrollView($width:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::HorizontalScrollView($width, $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; If($($condition:tt)*) { $($then:tt)* } else { $($otherwise:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::If {
            condition: ($($condition)*),
            then_view: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($then)*))),
            else_view: Some(Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($otherwise)*)))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; If($($condition:tt)*) { $($then:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::If {
            condition: ($($condition)*),
            then_view: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($then)*))),
            else_view: None,
        }),] ; $($rest)*)
    };
}
