//! Shared value types used by declarative views and the serialized tree.

use super::*;

/// Optional visual overrides for a card surface. `None` inherits the theme's
/// normal card treatment; explicit `false` disables that paint layer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f32>,
    /// Overrides both corners on one horizontal side for seamless split cards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_left: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_right: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_style: Option<BorderStyle>,
    /// Shadow elevation in logical pixels; `None` keeps the flat default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation: Option<f32>,
}

/// Border treatment for a card. Dash dimensions are in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BorderStyle {
    Solid,
    Dashed { dash: f32, gap: f32 },
}

impl BorderStyle {
    /// Reject invalid dash geometry before it reaches the renderer.
    pub fn is_valid(self) -> bool {
        match self {
            Self::Solid => true,
            Self::Dashed { dash, gap } => {
                dash.is_finite()
                    && gap.is_finite()
                    && (1.0..=64.0).contains(&dash)
                    && (1.0..=64.0).contains(&gap)
            }
        }
    }
}

/// Horizontal alignment applied to text inside its allocated view bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlignment {
    Left,
    Center,
    Right,
}

/// Platform-neutral cursor shape requested while the pointer is inside a view.
/// `Default` restores the usual arrow instead of inheriting a child cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorShape {
    Default,
    Pointer,
    Text,
    Crosshair,
    Grab,
    Grabbing,
    Move,
    NotAllowed,
    NoDrop,
    ZoomIn,
    ZoomOut,
    ColumnResize,
    RowResize,
    EastWestResize,
    NorthSouthResize,
    /// Selects an image registered by the host's `custom_pointer_cursors()`.
    Custom(u64),
}

impl CursorShape {
    pub(crate) fn to_winit(self) -> winit::window::CursorIcon {
        use winit::window::CursorIcon as Native;
        match self {
            Self::Default => Native::Default,
            Self::Pointer => Native::Pointer,
            Self::Text => Native::Text,
            Self::Crosshair => Native::Crosshair,
            Self::Grab => Native::Grab,
            Self::Grabbing => Native::Grabbing,
            Self::Move => Native::Move,
            Self::NotAllowed => Native::NotAllowed,
            Self::NoDrop => Native::NoDrop,
            Self::ZoomIn => Native::ZoomIn,
            Self::ZoomOut => Native::ZoomOut,
            Self::ColumnResize => Native::ColResize,
            Self::RowResize => Native::RowResize,
            Self::EastWestResize => Native::EwResize,
            Self::NorthSouthResize => Native::NsResize,
            // The renderer resolves custom IDs against the event-loop cursor
            // registry before calling this fallback conversion.
            Self::Custom(_) => Native::Default,
        }
    }
}

/// Column specification for a virtualized table view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableColumn {
    /// Column title displayed in the sticky header.
    pub title: String,
    /// Explicit width in logical pixels. When `None`, column expands to available space.
    pub width: Option<u32>,
}

/// Visual treatment attached to a subtree by a declarative UI frontend.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    #[default]
    LiquidGlass,
    Neumorphic,
    Bloom,
    MeshGradient,
    Iridescent,
    LiquidShape,
    Grain,
    GradientBorder,
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MaterialSpec {
    pub kind: MaterialKind,
    pub blur: f32,
    pub refraction: f32,
    pub tint: Option<[f32; 4]>,
    pub specular_border: f32,
    pub iridescence: f32,
    pub intensity: f32,
    pub radius: f32,
    pub elevation: f32,
    pub light_angle: f32,
    pub roughness: f32,
    pub grain_density: f32,
    pub border_width: f32,
}

impl Default for MaterialSpec {
    fn default() -> Self {
        Self {
            kind: MaterialKind::LiquidGlass,
            blur: 0.0,
            refraction: 0.0,
            tint: None,
            specular_border: 0.0,
            iridescence: 0.0,
            intensity: 1.0,
            radius: 16.0,
            elevation: 0.0,
            light_angle: 0.0,
            roughness: 0.0,
            grain_density: 0.0,
            border_width: 0.0,
        }
    }
}

impl MaterialSpec {
    pub fn is_valid(&self) -> bool {
        let finite = [
            self.blur,
            self.refraction,
            self.specular_border,
            self.iridescence,
            self.intensity,
            self.radius,
            self.elevation,
            self.light_angle,
            self.roughness,
            self.grain_density,
            self.border_width,
        ]
        .into_iter()
        .all(f32::is_finite);
        finite
            && (0.0..=128.0).contains(&self.blur)
            && (0.0..=1.0).contains(&self.refraction)
            && (0.0..=100.0).contains(&self.specular_border)
            && (0.0..=1.0).contains(&self.iridescence)
            && (0.0..=1.0).contains(&self.intensity)
            && (0.0..=128.0).contains(&self.radius)
            && (0.0..=256.0).contains(&self.elevation)
            && (0.0..=360.0).contains(&self.light_angle)
            && (0.0..=1.0).contains(&self.roughness)
            && (0.0..=1.0).contains(&self.grain_density)
            && (0.0..=16.0).contains(&self.border_width)
            && self.tint.is_none_or(|rgba| {
                rgba.into_iter()
                    .all(|value| value.is_finite() && (0.0..=1.0).contains(&value))
            })
    }

    /// Returns whether every configured material effect is implemented by the
    /// current renderer. Values may be structurally valid while still being
    /// unsupported; rejecting those values prevents silent visual no-ops.
    pub fn is_render_supported(&self) -> bool {
        self.blur == 0.0
            && self.refraction == 0.0
            && self.grain_density == 0.0
            && match self.kind {
                MaterialKind::LiquidGlass => true,
                MaterialKind::Iridescent => self.specular_border > 0.0 && self.iridescence > 0.0,
                MaterialKind::GradientBorder => {
                    self.border_width > 0.0 || self.specular_border > 0.0
                }
                MaterialKind::Neumorphic => self.elevation > 0.0,
                MaterialKind::Bloom => true,
                MaterialKind::MeshGradient => true,
                MaterialKind::LiquidShape | MaterialKind::Grain | MaterialKind::Custom(_) => false,
            }
    }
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

impl DropPreview {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Column sizing applied when a windowed `ForEach` is hosted by an adaptive grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdaptiveGridSpec {
    pub min_item_width: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_item_width: Option<u32>,
    pub max_columns: u32,
    pub spacing: u32,
}

/// Source and viewport settings shared by a windowed virtual list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualListWindowSpec {
    pub height: u32,
    pub row_height: u32,
    pub overscan: u32,
    pub total_count: usize,
    pub start_index: usize,
    pub source_id: String,
    pub scroll_to: Option<u64>,
}

/// Viewport and grid settings for a virtualized adaptive grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualGridWindowSpec {
    pub list: VirtualListWindowSpec,
    pub grid: AdaptiveGridSpec,
}

/// Bounds and transition settings for an animated parent-relative frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimatedRelativeFrameConstraints {
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub min_width: Option<u32>,
    pub max_width: Option<u32>,
    pub min_height: Option<u32>,
    pub max_height: Option<u32>,
    pub duration_ms: u32,
    pub easing: Easing,
}

/// Edge placement, explicit size, and transition for a positioned view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimatedPositionedSpec {
    pub top: Option<i32>,
    pub right: Option<i32>,
    pub bottom: Option<i32>,
    pub left: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: u32,
    pub easing: Easing,
}

impl AnimationSpec {
    pub fn new(duration_ms: u32, easing: Easing) -> Self {
        Self {
            duration_ms: duration_ms.clamp(1, 10_000),
            easing,
        }
    }

    pub(crate) fn is_valid(&self) -> bool {
        (1..=10_000).contains(&self.duration_ms)
            && match self.easing {
                Easing::Spring {
                    damping_ratio_milli,
                } => (100..=2_000).contains(&damping_ratio_milli),
                _ => true,
            }
    }

    /// Creates a commonly used interaction animation with consistent timing
    /// and easing. Explicit `new` values remain available for custom motion.
    pub const fn preset(preset: MotionPreset) -> Self {
        match preset {
            MotionPreset::Feedback => Self {
                duration_ms: 120,
                easing: Easing::EaseOut,
            },
            MotionPreset::Selection => Self {
                duration_ms: 160,
                easing: Easing::EaseOut,
            },
            MotionPreset::Hover => Self {
                duration_ms: 180,
                easing: Easing::EaseOutCubic,
            },
            MotionPreset::Emphasis => Self {
                duration_ms: 200,
                easing: Easing::EaseOutBack,
            },
            MotionPreset::Transition => Self {
                duration_ms: 320,
                easing: Easing::EaseOutCubic,
            },
            MotionPreset::Panel => Self {
                duration_ms: 240,
                easing: Easing::EaseOutCubic,
            },
            MotionPreset::Content => Self {
                duration_ms: 140,
                easing: Easing::EaseOut,
            },
        }
    }
}

/// Semantic motion choices for common UI interactions.
///
/// Presets provide a coherent starting point for state changes without
/// requiring every view to repeat timing numbers. They can be used from Rust
/// as `AnimationSpec::preset(...)` and from `.ame` as
/// `.animate(preset: hover)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionPreset {
    /// Brief press and focus feedback.
    Feedback,
    /// Selected navigation and control state changes.
    Selection,
    /// Pointer hover affordances.
    Hover,
    /// Small expressive emphasis such as a play affordance appearing.
    Emphasis,
    /// Larger layout and content transitions.
    Transition,
    /// Sliding or resizing persistent panels.
    Panel,
    /// Brief changes between page or content states.
    Content,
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
    /// A damped spring curve. The ratio is stored in thousandths so the value
    /// remains deterministic across the serialized tree and host languages.
    Spring {
        damping_ratio_milli: u16,
    },
}

impl Easing {
    /// Build a spring easing with a damping ratio from 0.1 to 2.0. Ratios below
    /// 1 overshoot; 1 is critically damped; larger values settle without
    /// oscillation. Non-finite input uses 0.72.
    pub fn spring(damping_ratio: f32) -> Self {
        let ratio = if damping_ratio.is_finite() {
            damping_ratio.clamp(0.1, 2.0)
        } else {
            0.72
        };
        Self::Spring {
            damping_ratio_milli: (ratio * 1000.0).round() as u16,
        }
    }

    pub fn spring_damping_ratio(self) -> Option<f32> {
        match self {
            Self::Spring {
                damping_ratio_milli,
            } => Some(f32::from(damping_ratio_milli) / 1000.0),
            _ => None,
        }
    }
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
    /// Aligns the first text baselines when this view participates in a row.
    Baseline,
}

/// Semantic text role retained when a caller overrides its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextRole {
    Body,
    Title,
    Caption,
    Accent,
}

/// Inline text treatment used by the shared rich-text representation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSpanStyle {
    #[default]
    Plain,
    Strong,
    Emphasis,
    Code,
    Link,
}

/// A text range and its inline presentation metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextSpan {
    pub text: String,
    #[serde(default)]
    pub style: TextSpanStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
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
    pub(super) fn child_slot(&self, slot: u32) -> Self {
        let mut path = self.clone();
        path.segments.push(NodePathSegment::Slot(slot));
        path
    }

    pub(super) fn child_key(&self, key: StableKey) -> Self {
        let mut path = self.clone();
        path.segments.push(NodePathSegment::Key(key));
        path
    }

    pub(super) fn branch(&self, branch: ConditionalBranch) -> Self {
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
