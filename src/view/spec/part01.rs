pub use super::*;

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
    pub fn sample_keyframes(&self, progress: f32) -> Option<f32> {
        if self.keyframes.is_empty() {
            return None;
        }
        let progress = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else if progress == f32::INFINITY {
            1.0
        } else {
            0.0
        };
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
pub fn is_zero(value: &u32) -> bool {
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

pub fn apply_easing(easing: Easing, progress: f32) -> f32 {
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

impl TextOverflow {
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Ellipsis)
    }
}

impl GradientStop {
    /// Creates a stop at `position` percent with `color`.
    pub fn new(position: f32, color: impl Into<String>) -> Self {
        Self {
            position: if position.is_finite() {
                position.clamp(0.0, 100.0)
            } else {
                0.0
            },
            color: color.into(),
        }
    }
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

/// Parsed background gradient specification accepted in `.ame` `background:`.
#[derive(Clone, Debug, PartialEq)]
pub enum BackgroundGradient {
    Linear {
        angle_degrees: f32,
        stops: Vec<GradientStop>,
    },
    Radial {
        stops: Vec<GradientStop>,
    },
}

fn parse_hex_stop_color(text: &str) -> Option<String> {
    let color = text.trim();
    if color.starts_with('#')
        && matches!(color.len(), 7 | 9)
        && color.bytes().skip(1).all(|byte| byte.is_ascii_hexdigit())
    {
        Some(color.to_ascii_uppercase())
    } else {
        None
    }
}

fn parse_gradient_stop_list(parts: &[&str]) -> Option<Vec<GradientStop>> {
    if parts.is_empty() {
        return None;
    }
    let mut stops = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        let mut tokens = part.split_whitespace();
        let first = tokens.next()?;
        let (color, explicit_position) = if first.starts_with('#') {
            (
                parse_hex_stop_color(first)?,
                tokens.next().map(|pos| pos.trim_end_matches('%').to_owned()),
            )
        } else {
            let position = first.trim_end_matches('%').to_owned();
            let color = parse_hex_stop_color(tokens.next()?)?;
            (color, Some(position))
        };
        if tokens.next().is_some() {
            return None;
        }
        let position = match explicit_position {
            Some(value) => value.parse::<f32>().ok().filter(|v| v.is_finite())?,
            None => {
                if parts.len() == 1 {
                    0.0
                } else {
                    (index as f32) * 100.0 / ((parts.len() - 1) as f32)
                }
            }
        };
        stops.push(GradientStop::new(position, color));
    }
    (stops.len() >= 2).then_some(stops)
}

/// Parses `.ame` `background:` gradient values in either
/// `linear_gradient(<angle>, #hex, ...)` / `radial_gradient(#hex, ...)` form
/// or the CSS `linear-gradient(...)` / `radial-gradient(...)` spelling.
#[must_use]
pub fn parse_background_gradient_css(css: &str) -> Option<BackgroundGradient> {
    let trimmed = css.trim();
    let (kind, inner) = if let Some(inner) = trimmed
        .strip_prefix("linear_gradient(")
        .or_else(|| trimmed.strip_prefix("linear-gradient("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        ("linear", inner)
    } else if let Some(inner) = trimmed
        .strip_prefix("radial_gradient(")
        .or_else(|| trimmed.strip_prefix("radial-gradient("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        ("radial", inner)
    } else {
        return None;
    };
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if kind == "linear" {
        if parts.len() < 3 {
            return None;
        }
        let angle_text = parts[0].trim_end_matches("deg");
        let angle = angle_text.parse::<f32>().ok().filter(|v| v.is_finite())?;
        let stops = parse_gradient_stop_list(&parts[1..])?;
        Some(BackgroundGradient::Linear {
            angle_degrees: angle,
            stops,
        })
    } else {
        if parts.len() < 2 {
            return None;
        }
        let stops = parse_gradient_stop_list(&parts)?;
        Some(BackgroundGradient::Radial { stops })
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
    stops.sort_by(|a, b| a.position.total_cmp(&b.position));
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

impl CurvePoint {
    /// Creates a control point, clamping both axes into 0..=1.
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x: if x.is_finite() {
                x.clamp(0.0, 1.0)
            } else {
                0.0
            },
            y: if y.is_finite() {
                y.clamp(0.0, 1.0)
            } else {
                0.0
            },
        }
    }
}

impl CurvePreset {
    pub const ALL: &'static [CurvePreset] = &[
        CurvePreset::Linear,
        CurvePreset::EaseIn,
        CurvePreset::EaseOut,
        CurvePreset::EaseInOut,
        CurvePreset::Emphasized,
    ];

    /// Short English label for the preset row button.
    pub fn label(self) -> &'static str {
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
pub fn easing_preset_points(preset: CurvePreset) -> Vec<CurvePoint> {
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
    pub action_id: Option<String>,
    pub on_change: Option<Box<dyn FnMut(String)>>,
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
    if !(2..=128).contains(&points.len()) {
        return None;
    }
    if points.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return None;
    }
    let mut points: Vec<CurvePoint> = points
        .into_iter()
        .map(|(x, y)| CurvePoint::new(x as f32, y as f32))
        .collect();
    points.sort_by(|a, b| a.x.total_cmp(&b.x));
    // Endpoints must pin to the domain edges.
    if points.first()?.x.abs() > 1e-3 || (points.last()?.x - 1.0).abs() > 1e-3 {
        return None;
    }
    Some(points)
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

#[cfg(test)]
mod curve_and_gradient_guard_tests {
    use super::*;

    #[test]
    fn parse_curve_json_rejects_unpinned_right_endpoint() {
        assert!(parse_curve_json("[[0.0, 0.0], [0.5, 1.0]]").is_none());
        assert!(parse_curve_json("[[0.0, 0.0], [1.0, 1.0]]").is_some());
    }

    #[test]
    fn constructors_sanitize_nan_values() {
        let stop = GradientStop::new(f32::NAN, "#000000");
        assert_eq!(stop.position, 0.0);
        let point = CurvePoint::new(f32::NAN, f32::INFINITY);
        assert_eq!(point.x, 0.0);
        assert_eq!(point.y, 0.0);
    }
}
