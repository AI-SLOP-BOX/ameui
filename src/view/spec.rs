use super::*;

/// Sentinel radius that clamps to a full pill (half the shorter side) at any
/// supported viewport size. Used for `radius: full` in `.ame`.
pub const PILL_RADIUS: f32 = 65_535.0;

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

/// A text range and its inline presentation metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Fractional tracking in 1/1000 logical px: `-50` is -0.05px, `-600` is
    /// -0.6px. Whole-pixel `letter_spacing` wins when both are set, so older
    /// trees keep their exact shaping. Use [`tracking_for_font_size`] to pick
    /// a Linear-style value for a given font size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing_milli: Option<i32>,
    /// Optional registered or system font family for this span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// Visual glyph height relative to the surrounding text in thousandths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_scale_per_mille: Option<u16>,
    /// OpenType feature tag enabled for this run, e.g. `"tnum"` for tabular
    /// numerals. Only `tnum` is interpreted today; other tags are inert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_feature: Option<String>,
    /// Optional inline `#RRGGBB` / `#RRGGBBAA` color override (`REQ-667`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl TextSpan {
    /// Create a plain inline span.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// Create an inline span with an explicit `#RRGGBB` / `#RRGGBBAA` color (`REQ-667`).
    pub fn colored(text: impl Into<String>, color: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            color: Some(color.into()),
            ..Self::default()
        }
    }

    /// Override the inline `#RRGGBB` / `#RRGGBBAA` color on this span (`REQ-667`).
    pub fn with_color(mut self, color: impl Into<String>) -> Self {
        self.color = Some(color.into());
        self
    }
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

/// One control point of a [`CurveEditorView`]: `x` and `y` in normalized
/// 0..=1 units. The first and last points pin to x = 0 and x = 1 so the
/// curve always spans the domain.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    pub x: f32,
    pub y: f32,
}

impl CurvePoint {
    /// Converts this control point into [`vello::kurbo::Point`].
    pub fn to_kurbo(self) -> vello::kurbo::Point {
        vello::kurbo::Point::new(f64::from(self.x), f64::from(self.y))
    }

    /// Creates a [`CurvePoint`] from [`vello::kurbo::Point`].
    pub fn from_kurbo(point: vello::kurbo::Point) -> Self {
        Self {
            x: point.x as f32,
            y: point.y as f32,
        }
    }
}

impl From<CurvePoint> for vello::kurbo::Point {
    fn from(point: CurvePoint) -> Self {
        point.to_kurbo()
    }
}

impl From<vello::kurbo::Point> for CurvePoint {
    fn from(point: vello::kurbo::Point) -> Self {
        Self::from_kurbo(point)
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

pub struct FontPickerView {
    pub selected: String,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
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

/// Linear-style typographic tracking ramp, returned in 1/1000 logical px.
///
/// Large display type is tightened hard (`80px -> -3000` = -3.0px) and the
/// ramp relaxes toward body sizes (`16px -> -50` = -0.05px), staying at zero
/// for small body/caption/button tiers. The 13px eyebrow is the one positive,
/// taxonomy-style tier (`+400` = +0.4px). Values between anchors interpolate
/// linearly, so the result is deterministic and monotonic over 14..=80px.
///
/// Hostile inputs are finite-checked and clamped to `12..=80`; non-finite
/// input returns 0 rather than propagating NaN into the text shaper.
pub fn tracking_for_font_size(font_size: f32) -> i16 {
    if !font_size.is_finite() {
        return 0;
    }
    // Eyebrow taxonomy: the sole positive value in an otherwise negative ramp.
    if (font_size - 13.0).abs() < 0.25 {
        return 400;
    }
    // (size px, tracking in milli-px). The top anchor 80px is handled below
    // so the ramp stays monotonic all the way to the clamp.
    const ANCHORS: [(f32, i16); 9] = [
        (12.0, 0),
        (14.0, 0),
        (16.0, -50),
        (18.0, -100),
        (20.0, -200),
        (22.0, -400),
        (28.0, -600),
        (40.0, -1000),
        (56.0, -1800),
    ];
    const TOP_SIZE: f32 = 80.0;
    const TOP_TRACKING: i16 = -3000;

    let size = font_size.clamp(12.0, TOP_SIZE);
    if size >= TOP_SIZE {
        return TOP_TRACKING;
    }
    for pair in ANCHORS.windows(2) {
        let (lo_size, lo) = pair[0];
        let (hi_size, hi) = pair[1];
        if size <= hi_size {
            let t = ((size - lo_size) / (hi_size - lo_size)).clamp(0.0, 1.0);
            return (lo as f32 + (hi - lo) as f32 * t).round() as i16;
        }
    }
    TOP_TRACKING
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracking_for_non_finite_font_size_returns_zero() {
        assert_eq!(tracking_for_font_size(f32::NAN), 0);
        assert_eq!(tracking_for_font_size(f32::INFINITY), 0);
        assert_eq!(tracking_for_font_size(f32::NEG_INFINITY), 0);
    }

    #[test]
    fn linear_tracking_ramp_matches_spec() {
        assert_eq!(tracking_for_font_size(80.0), -3000);
        assert_eq!(tracking_for_font_size(56.0), -1800);
        assert_eq!(tracking_for_font_size(40.0), -1000);
        assert_eq!(tracking_for_font_size(28.0), -600);
        assert_eq!(tracking_for_font_size(22.0), -400);
        assert_eq!(tracking_for_font_size(20.0), -200);
        assert_eq!(tracking_for_font_size(18.0), -100);
        assert_eq!(tracking_for_font_size(16.0), -50);
        assert_eq!(tracking_for_font_size(14.0), 0);
        assert_eq!(tracking_for_font_size(13.0), 400);
        assert_eq!(tracking_for_font_size(12.0), 0);
    }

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
    fn non_finite_keyframe_progress_returns_finite_sample() {
        let spec = AnimationSpec::with_keyframes(
            1000,
            Easing::Linear,
            vec![
                Keyframe {
                    at_ms: 0,
                    value: 0.0,
                    easing: None,
                },
                Keyframe {
                    at_ms: 1000,
                    value: 1.0,
                    easing: None,
                },
            ],
        );
        assert_eq!(spec.sample_keyframes(f32::NAN), Some(0.0));
        assert_eq!(spec.sample_keyframes(f32::INFINITY), Some(1.0));
        assert_eq!(spec.sample_keyframes(f32::NEG_INFINITY), Some(0.0));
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

mod part01;
pub use part01::*;
