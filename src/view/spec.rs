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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnimationSpec {
    pub duration_ms: u32,
    pub easing: Easing,
    /// Optional custom easing curve as (time_ms, fraction) control points
    /// inside `[0, duration_ms]`. When non-empty, the easing field is used
    /// only as a segment easing for keys that have no expression, and the
    /// sample output is a fraction in `[0, 1]` (or beyond, for overshoot
    /// keyframes) interpolated through these control points.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyframes: Vec<Keyframe>,
    /// Milliseconds to hold the starting value before the transition runs.
    /// Combined with identical durations across siblings it produces
    /// staggered starts (see `examples/stagger.ame`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub delay_ms: u32,
}

/// One control point of a custom animation curve. Values are fractions of
/// the property's `from -> to` range, so a value of `1.4` overshoots the
/// target before settling, matching the behavior of `EaseOutBack`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Milliseconds from animation start.
    pub at_ms: u32,
    pub value: f32,
    /// Easing for the segment ending at this keyframe; falls back to the
    /// spec's `easing` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub easing: Option<Easing>,
}

impl AnimationSpec {
    /// Build a spec with a custom keyframed easing curve.
    pub fn with_keyframes(
        duration_ms: u32,
        default_easing: Easing,
        keyframes: Vec<Keyframe>,
    ) -> Self {
        let mut spec = Self {
            duration_ms: duration_ms.clamp(1, 10_000),
            easing: default_easing,
            keyframes,
            delay_ms: 0,
        };
        spec.keyframes.sort_by_key(|key| key.at_ms);
        spec
    }

    /// Sample the custom keyframed curve at normalized progress `t`.
    /// Returns the fraction of the `from -> to` range to apply. When no
    /// keyframes are configured, `None` is returned and the caller uses
    /// `easing` instead.
    pub(crate) fn sample_keyframes(&self, progress: f32) -> Option<f32> {
        if self.keyframes.is_empty() {
            return None;
        }
        let progress = progress.clamp(0.0, 1.0);
        let total_ms = self.duration_ms as f32;
        let at_ms = progress * total_ms;
        let keys = &self.keyframes;
        let value_at = |fraction_ms: f32| -> f32 {
            if fraction_ms <= keys[0].at_ms as f32 {
                // Before the first key: hold its value (кривa starts at 0
                // only when at_ms == 0, matching caller expectations for
                // pop-in curves that declare an early peak).
                return keys[0].value;
            }
            if fraction_ms >= keys[keys.len() - 1].at_ms as f32 {
                return keys[keys.len() - 1].value;
            }
            for segment in keys.windows(2) {
                let [from, to] = segment else { continue };
                let start = from.at_ms as f32;
                let end = to.at_ms as f32;
                if fraction_ms < start || fraction_ms > end {
                    continue;
                }
                let width = (end - start).max(f32::EPSILON);
                let local = ((fraction_ms - start) / width).clamp(0.0, 1.0);
                let segment_easing = to.easing.unwrap_or(self.easing);
                let eased = apply_easing(segment_easing, local);
                return from.value + (to.value - from.value) * eased;
            }
            keys[keys.len() - 1].value
        };
        Some(value_at(at_ms))
    }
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

fn is_zero(value: &u32) -> bool {
    *value == 0
}

impl AnimationSpec {
    pub fn new(duration_ms: u32, easing: Easing) -> Self {
        Self {
            duration_ms: duration_ms.clamp(1, 10_000),
            easing,
            keyframes: Vec::new(),
            delay_ms: 0,
        }
    }

    /// Animation that holds the starting value for `delay_ms` before running.
    pub fn with_delay(duration_ms: u32, easing: Easing, delay_ms: u32) -> Self {
        let mut spec = Self::new(duration_ms, easing);
        spec.delay_ms = delay_ms.min(10_000);
        spec
    }

    /// Builder variant of `AnimationSpec::new` with a start delay.
    #[must_use]
    pub fn with_delay_ms(mut self, delay_ms: u32) -> Self {
        self.delay_ms = delay_ms.min(10_000);
        self
    }
}

/// Sample an `Easing` curve at normalized progress in `[0, 1]`. The `Spring`
/// variant is a damped second-order step response normalized to land exactly
/// on the target at `t = 1`.
impl Easing {
    /// Samples this curve at normalized progress in `[0, 1]`. Useful for hosts
    /// that want to render the same motion the runtime uses for transitions,
    /// e.g. to animate a host-owned overlay or to synchronize a native timer.
    pub fn sample_progress(self, progress: f32) -> f32 {
        apply_easing(self, progress)
    }
}

pub(crate) fn apply_easing(easing: Easing, progress: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    match easing {
        Easing::Linear => progress,
        Easing::EaseIn => progress * progress,
        Easing::EaseOut => 1.0 - (1.0 - progress) * (1.0 - progress),
        Easing::EaseInOut => {
            if progress < 0.5 {
                2.0 * progress * progress
            } else {
                1.0 - (-2.0 * progress + 2.0).powi(2) / 2.0
            }
        }
        Easing::EaseInOutCubic => {
            if progress < 0.5 {
                4.0 * progress.powi(3)
            } else {
                1.0 - (-2.0 * progress + 2.0).powi(3) / 2.0
            }
        }
        Easing::EaseOutCubic => 1.0 - (1.0 - progress).powi(3),
        Easing::EaseOutBack => {
            let overshoot = 1.70158;
            1.0 + (overshoot + 1.0) * (progress - 1.0).powi(3)
                + overshoot * (progress - 1.0).powi(2)
        }
        Easing::Spring {
            damping_ratio_milli,
        } => {
            fn response(t: f32, damping: f32) -> f32 {
                let omega = 7.0;
                if damping < 0.999 {
                    let damped_omega = omega * (1.0 - damping * damping).sqrt();
                    1.0 - (-damping * omega * t).exp()
                        * ((damped_omega * t).cos()
                            + damping / (1.0 - damping * damping).sqrt() * (damped_omega * t).sin())
                } else if damping <= 1.001 {
                    1.0 - (-omega * t).exp() * (1.0 + omega * t)
                } else {
                    let root = (damping * damping - 1.0).sqrt();
                    let slow = -omega * (damping - root);
                    let fast = -omega * (damping + root);
                    1.0 + (slow * (fast * t).exp() - fast * (slow * t).exp()) / (fast - slow)
                }
            }
            let damping = damping_ratio_milli as f32 / 1000.0;
            if damping <= f32::EPSILON {
                return progress;
            }
            let end = response(1.0, damping);
            if end.abs() > f32::EPSILON {
                response(progress, damping) / end
            } else {
                progress
            }
        }
        Easing::SpringPhysics {
            stiffness,
            damping,
            mass_milli,
        } => {
            // Time-normalized fallback used by callers that sample with a
            // plain progress argument (layout motion, presence, hover state).
            // Explicit explicit widget animations integrate the same physics
            // stateful­ly and carry velocity across retargets; see
            // `WidgetRenderer::register_spring_tween`.
            let mass = (mass_milli as f32 / 1000.0).max(1e-3);
            let k = (stiffness as f32).max(1e-3);
            let c = (damping as f32).max(0.0);
            let ratio = c / (2.0 * (mass * k).sqrt());
            apply_easing(
                Easing::Spring {
                    damping_ratio_milli: (ratio * 1000.0).clamp(0.0, 10_000.0) as u32,
                },
                progress,
            )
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
    /// Damped spring, normalized to land exactly on the target at the
    /// configured duration. `damping_ratio_milli` is the damping ratio in
    /// milli-units: 400 = underdamped (slight overshoot), 1000 = critically
    /// damped (no overshoot), 1200 = overdamped (no overshoot, slow ease).
    Spring {
        damping_ratio_milli: u32,
    },
    /// Velocity-carrying spring driven by physical parameters instead of a
    /// time-normalized curve. `duration_ms` on the `AnimationSpec` acts as a
    /// hard deadline: the tween is force-settled when the wall-clock limit
    /// passes, so callers never observe an infinitely oscillating widget.
    ///
    /// The renderer integrates the closed-form solution per frame and carries
    /// `x`/`v` across mid-flight retargets, so re-targeting a spring-physics
    /// animation preserves the body's momentum — the behavior requested by
    /// REQ-356. `stiffness` and `damping` are dimensionless-scaled
    /// (stiffness/px·s², damping/px·s); `mass_milli` is mass × 1000.
    SpringPhysics {
        stiffness: u32,
        damping: u32,
        mass_milli: u32,
    },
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

/// Easing preset one can apply to a [`CurveEditorView`] with one click. The
/// preset row painted at the bottom of the editor exposes these buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurvePreset {
    /// Flat line from (0, 0) to (1, 1).
    Linear,
    /// Cubic ease-in: `x^3`. Slow at the start, fast at the end.
    EaseIn,
    /// Cubic ease-out: `1 - (1 - x)^3`. Fast at the start, slow at the end.
    EaseOut,
    /// Cubic ease-in-out: `x < 0.5 ? 4 x^3 : 1 - (-2 x + 2)^3 / 2`.
    EaseInOut,
    /// Emphasized deceleration (Material-style): `1 - (1 - x)^1.6`.
    Emphasized,
}

impl CurvePreset {
    pub(crate) const ALL: &'static [CurvePreset] = &[
        CurvePreset::Linear,
        CurvePreset::EaseIn,
        CurvePreset::EaseOut,
        CurvePreset::EaseInOut,
        CurvePreset::Emphasized,
    ];

    /// Short English label for the preset row button.
    pub(crate) fn label(self) -> &'static str {
        match self {
            CurvePreset::Linear => "Linear",
            CurvePreset::EaseIn => "Ease In",
            CurvePreset::EaseOut => "Ease Out",
            CurvePreset::EaseInOut => "Ease In-Out",
            CurvePreset::Emphasized => "Emphasized",
        }
    }

    /// How many sample points to bake into the canonical JSON. Catmull-Rom
    /// smoothing makes a 33-sample polyline visually indistinguishable from
    /// the underlying easing curve.
    const SAMPLES: usize = 33;
}

/// Precomputed point list for an easing curve, sized to the editor's
/// canonical-JSON format (33 samples over `[0, 1]`, y clamped to the valid
/// domain by the parser when the host writes the value back).
pub(crate) fn easing_preset_points(preset: CurvePreset) -> Vec<CurvePoint> {
    let mut points = Vec::with_capacity(CurvePreset::SAMPLES);
    for index in 0..CurvePreset::SAMPLES {
        let x = index as f32 / (CurvePreset::SAMPLES - 1) as f32;
        let y = match preset {
            CurvePreset::Linear => x,
            CurvePreset::EaseIn => x * x * x,
            CurvePreset::EaseOut => {
                let inv = 1.0_f32 - x;
                1.0 - inv * inv * inv
            }
            CurvePreset::EaseInOut => {
                if x < 0.5 {
                    4.0 * x * x * x
                } else {
                    let t = -2.0_f32 * x + 2.0;
                    1.0 - t * t * t / 2.0
                }
            }
            CurvePreset::Emphasized => 1.0 - (1.0_f32 - x).powf(1.6),
        };
        points.push(CurvePoint::new(x, y));
    }
    points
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_easing_is_identity() {
        assert_eq!(apply_easing(Easing::Linear, 0.0), 0.0);
        assert_eq!(apply_easing(Easing::Linear, 0.25), 0.25);
        assert_eq!(apply_easing(Easing::Linear, 1.0), 1.0);
    }

    #[test]
    fn spring_settles_exactly_on_target() {
        for damping in [250u32, 400, 650, 900, 1000, 1200] {
            let value = apply_easing(
                Easing::Spring {
                    damping_ratio_milli: damping,
                },
                1.0,
            );
            assert!(
                (value - 1.0).abs() < 1e-6,
                "spring({damping}) must settle at exactly 1.0, got {value}"
            );
        }
    }

    #[test]
    fn underdamped_spring_overshoots() {
        let under = apply_easing(
            Easing::Spring {
                damping_ratio_milli: 400,
            },
            0.35,
        );
        assert!(
            under > 1.0,
            "underdamped spring should overshoot past 1.0 mid-transition"
        );
    }

    #[test]
    fn critically_damped_spring_does_not_overshoot() {
        for t in [0.2, 0.5, 0.75, 0.9] {
            let value = apply_easing(
                Easing::Spring {
                    damping_ratio_milli: 1000,
                },
                t,
            );
            assert!(
                value <= 1.0 + f32::EPSILON,
                "critical spring must not overshoot, got {value} at {t}"
            );
        }
    }

    #[test]
    fn keyframes_override_the_easing_curve() {
        let spec = AnimationSpec::with_keyframes(
            200,
            Easing::Linear,
            vec![
                Keyframe {
                    at_ms: 0,
                    value: 0.0,
                    easing: None,
                },
                Keyframe {
                    at_ms: 100,
                    value: 2.0,
                    easing: None,
                },
                Keyframe {
                    at_ms: 200,
                    value: 1.0,
                    easing: None,
                },
            ],
        );
        assert_eq!(spec.sample_keyframes(0.0), Some(0.0));
        assert_eq!(spec.sample_keyframes(0.5), Some(2.0));
        assert_eq!(spec.sample_keyframes(1.0), Some(1.0));
        assert_eq!(spec.sample_keyframes(0.25), Some(1.0));
    }

    #[test]
    fn empty_keyframes_fall_back_to_easing() {
        let spec = AnimationSpec::new(100, Easing::EaseOut);
        assert_eq!(spec.sample_keyframes(0.5), None);
    }

    #[test]
    fn keyframes_hold_endpoints() {
        let spec = AnimationSpec::with_keyframes(
            100,
            Easing::Linear,
            vec![
                Keyframe {
                    at_ms: 20,
                    value: 0.5,
                    easing: None,
                },
                Keyframe {
                    at_ms: 80,
                    value: 1.5,
                    easing: None,
                },
            ],
        );
        assert_eq!(spec.sample_keyframes(0.0), Some(0.5));
        assert_eq!(spec.sample_keyframes(1.0), Some(1.5));
    }

    #[test]
    fn keyframes_are_sorted_by_time() {
        let spec = AnimationSpec::with_keyframes(
            100,
            Easing::Linear,
            vec![
                Keyframe {
                    at_ms: 80,
                    value: 0.8,
                    easing: None,
                },
                Keyframe {
                    at_ms: 20,
                    value: 0.2,
                    easing: None,
                },
            ],
        );
        assert!(spec.keyframes.windows(2).all(|w| w[0].at_ms <= w[1].at_ms));
    }
}
