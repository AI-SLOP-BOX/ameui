use super::*;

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


