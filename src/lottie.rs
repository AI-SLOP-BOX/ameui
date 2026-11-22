//! REQ-439 — opt-in lightweight vector-animation widget (`LottieView`).
//!
//! This is the **pure, data-side core** of the opt-in Lottie feature. It parses
//! a deliberately small subset of Lottie JSON and evaluates shape / colour /
//! transform state at a requested frame. Everything here is deterministic,
//! total and side-effect-free, so the same input yields the same answer on
//! native, wasm and in headless tests.
//!
//! Supported subset:
//! * composition fields `fr`, `ip`, `op`, `w`, `h`;
//! * shape layers (`ty: 4`) carrying `ks.p` / `ks.o` / `ks.s` keyframed tracks;
//! * a solid-fill colour (`shapes[].fl.c`) keyframed track;
//! * a primary shape kind (`rc`, `el`, `sr`, `sh`, including inside a `gr`).
//!
//! Keyframes are linearly interpolated between their `s` (start) values; the
//! `e`, `i`/`o` easing handles and spatial `to`/`ti` tangents of full Lottie are
//! ignored (residual). Frames are clamped to the composition's `ip..=op` range
//! and each track clamps to its own keyframe range, so no input can produce an
//! out-of-range or non-finite sample.
//!
//! No Vello paint/scene wiring, no `View` variant and no `.ame` DSL declaration
//! exist here — those host integrations are residual. Only the pure evaluator
//! and its pins are consumed today.
//!
//! Why the pins are discriminating:
//! * `interpolation_yields_distinct_values_at_different_frames` reads three
//!   interior/endpoint frames and requires three *different* transform+colour
//!   states with exact linear midpoints. A stub that only snaps to the nearest
//!   keyframe (or returns a constant) fails immediately.
//! * `out_of_range_frames_clamp_to_endpoints` requires that frames before/after
//!   the composition range produce byte-for-byte the endpoint frames. A naive
//!   implementation that extrapolates or returns an empty frame fails.

#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::fmt;

use serde_json::Value;

/// A 2-D vector in Lottie's composition coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl Default for Vec2 {
    fn default() -> Self {
        Self::ZERO
    }
}

/// Normalized RGBA colour; Lottie stores channels in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
}

impl Default for Rgba {
    fn default() -> Self {
        Self::WHITE
    }
}

/// Animated transform of a shape layer at one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Position in composition pixels.
    pub position: Vec2,
    /// `0.0..=100.0` (Lottie's opacity scale).
    pub opacity: f32,
    /// Percent scale; `100.0` is identity.
    pub scale: Vec2,
}

/// Linear interpolation between two keyframe values.
pub trait Lerp: Copy {
    fn lerp(self, to: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(self, to: Self, t: f32) -> Self {
        self + (to - self) * t
    }
}

impl Lerp for Vec2 {
    fn lerp(self, to: Self, t: f32) -> Self {
        Self::new(self.x.lerp(to.x, t), self.y.lerp(to.y, t))
    }
}

impl Lerp for Rgba {
    fn lerp(self, to: Self, t: f32) -> Self {
        Self::new(
            self.r.lerp(to.r, t),
            self.g.lerp(to.g, t),
            self.b.lerp(to.b, t),
            self.a.lerp(to.a, t),
        )
    }
}

/// Replace NaN / infinities with a finite fallback before any math touches a
/// value, so every emitted sample is finite.
fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// One keyframe of a [`Track`], at an absolute composition frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe<T> {
    pub frame: f32,
    pub value: T,
}

impl<T> Keyframe<T> {
    pub fn new(frame: f32, value: T) -> Self {
        Self {
            frame: finite_or(frame, 0.0),
            value,
        }
    }
}

/// A sorted, linearly-interpolated sequence of [`Keyframe`]s.
#[derive(Debug, Clone, PartialEq)]
pub struct Track<T> {
    keyframes: Vec<Keyframe<T>>,
}

impl<T: Lerp + Default> Track<T> {
    /// Build a track, sorting keyframes by frame (host JSON need not be sorted).
    pub fn new(mut keyframes: Vec<Keyframe<T>>) -> Self {
        keyframes.sort_by(|a, b| a.frame.partial_cmp(&b.frame).unwrap_or(Ordering::Equal));
        Self { keyframes }
    }

    /// A track whose value never changes.
    pub fn constant(value: T) -> Self {
        Self::new(vec![Keyframe::new(0.0, value)])
    }

    pub fn keyframes(&self) -> &[Keyframe<T>] {
        &self.keyframes
    }

    pub fn len(&self) -> usize {
        self.keyframes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keyframes.is_empty()
    }

    /// Value at `frame`, linearly interpolated and clamped to the keyframe
    /// range. Equal/duplicate frames resolve to the later value.
    pub fn sample(&self, frame: f32) -> T {
        if self.keyframes.is_empty() {
            return T::default();
        }
        let frame = finite_or(frame, self.keyframes[0].frame);
        let first = &self.keyframes[0];
        if frame <= first.frame {
            return first.value;
        }
        let last = &self.keyframes[self.keyframes.len() - 1];
        if frame >= last.frame {
            return last.value;
        }
        for pair in self.keyframes.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if frame >= a.frame && frame <= b.frame {
                let span = b.frame - a.frame;
                let t = if span > 0.0 {
                    ((frame - a.frame) / span).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                return a.value.lerp(b.value, t);
            }
        }
        last.value
    }
}

/// Reasons a Lottie document cannot be parsed into a [`LottieView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LottieError {
    MalformedJson,
    MissingLayers,
    MissingField(&'static str),
}

impl fmt::Display for LottieError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedJson => write!(f, "malformed Lottie JSON"),
            Self::MissingLayers => write!(f, "Lottie composition has no `layers` array"),
            Self::MissingField(name) => write!(f, "Lottie property missing `{name}`"),
        }
    }
}

impl std::error::Error for LottieError {}

// ---------------------------------------------------------------------------
// Minimal Lottie JSON reading
// ---------------------------------------------------------------------------

/// A Lottie property is either a single static value or a keyframed list.
enum Prop<'a> {
    Static(&'a Value),
    Animated(Vec<(f32, &'a Value)>),
}

/// Read `{"a": 0|1, "k": ...}` for one transform property.
fn read_property<'a>(prop: &'a Value, field: &'static str) -> Result<Prop<'a>, LottieError> {
    let k = prop.get("k").ok_or(LottieError::MissingField(field))?;
    // A keyframed list is normally flagged with `a: 1`. Also accept an array
    // of `{"t": ...}` objects without the flag, which some exporters emit.
    let animated = prop.get("a").and_then(Value::as_i64).unwrap_or(0) != 0
        || k.as_array()
            .and_then(|arr| arr.first())
            .and_then(|first| first.get("t"))
            .is_some();
    if animated {
        let arr = k.as_array().ok_or(LottieError::MissingField(field))?;
        let mut frames = Vec::with_capacity(arr.len());
        for keyframe in arr {
            let frame = keyframe
                .get("t")
                .and_then(Value::as_f64)
                .ok_or(LottieError::MissingField(field))?;
            let start = keyframe.get("s").ok_or(LottieError::MissingField(field))?;
            frames.push((frame as f32, start));
        }
        Ok(Prop::Animated(frames))
    } else {
        Ok(Prop::Static(k))
    }
}

/// Read numeric component `index` from an array (`[x, y, ...]`) or a scalar.
fn component(value: &Value, index: usize) -> Option<f32> {
    match value {
        Value::Array(arr) => arr.get(index).and_then(Value::as_f64).map(|v| v as f32),
        Value::Number(n) if index == 0 => n.as_f64().map(|v| v as f32),
        _ => None,
    }
}

fn vec2_or(value: &Value, default: Vec2) -> Vec2 {
    Vec2::new(
        component(value, 0).unwrap_or(default.x),
        component(value, 1).unwrap_or(default.y),
    )
}

fn rgba_or(value: &Value, default: Rgba) -> Rgba {
    Rgba::new(
        component(value, 0).unwrap_or(default.r),
        component(value, 1).unwrap_or(default.g),
        component(value, 2).unwrap_or(default.b),
        component(value, 3).unwrap_or(default.a),
    )
}

fn scalar_track(
    prop: &Value,
    default: f32,
    field: &'static str,
) -> Result<Track<f32>, LottieError> {
    let mut frames = Vec::new();
    match read_property(prop, field)? {
        Prop::Static(value) => {
            frames.push(Keyframe::new(0.0, component(&value, 0).unwrap_or(default)))
        }
        Prop::Animated(list) => {
            for (frame, value) in list {
                frames.push(Keyframe::new(frame, component(value, 0).unwrap_or(default)));
            }
        }
    }
    Ok(Track::new(frames))
}

fn vec2_track(
    prop: &Value,
    default: Vec2,
    field: &'static str,
) -> Result<Track<Vec2>, LottieError> {
    let mut frames = Vec::new();
    match read_property(prop, field)? {
        Prop::Static(value) => frames.push(Keyframe::new(0.0, vec2_or(&value, default))),
        Prop::Animated(list) => {
            for (frame, value) in list {
                frames.push(Keyframe::new(frame, vec2_or(value, default)));
            }
        }
    }
    Ok(Track::new(frames))
}

fn color_track(
    prop: &Value,
    default: Rgba,
    field: &'static str,
) -> Result<Track<Rgba>, LottieError> {
    let mut frames = Vec::new();
    match read_property(prop, field)? {
        Prop::Static(value) => frames.push(Keyframe::new(0.0, rgba_or(&value, default))),
        Prop::Animated(list) => {
            for (frame, value) in list {
                frames.push(Keyframe::new(frame, rgba_or(value, default)));
            }
        }
    }
    Ok(Track::new(frames))
}

/// Detect the first "real" shape kind in a layer, looking inside groups too.
fn primary_shape(layer: &Value) -> Option<String> {
    let shapes = layer.get("shapes")?.as_array()?;
    for shape in shapes {
        let mut candidates: Vec<&Value> = vec![shape];
        if let Some(items) = shape.get("it").and_then(Value::as_array) {
            candidates.extend(items);
        }
        for candidate in candidates {
            if let Some(kind) = candidate.get("ty").and_then(Value::as_str)
                && matches!(kind, "rc" | "el" | "sr" | "sh")
            {
                return Some(kind.to_owned());
            }
        }
    }
    None
}

/// Find the first solid-fill (`fl`) colour property in a layer.
fn fill_color(layer: &Value) -> Option<Result<Track<Rgba>, LottieError>> {
    let shapes = layer.get("shapes")?.as_array()?;
    for shape in shapes {
        let mut candidates: Vec<&Value> = vec![shape];
        if let Some(items) = shape.get("it").and_then(Value::as_array) {
            candidates.extend(items);
        }
        for candidate in candidates {
            if candidate.get("ty").and_then(Value::as_str) == Some("fl")
                && let Some(color) = candidate.get("c")
            {
                return Some(color_track(color, Rgba::WHITE, "c"));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Evaluated frames and the LottieView entry point
// ---------------------------------------------------------------------------

/// One layer's state at a single evaluated frame.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerFrame {
    pub name: String,
    /// Primary shape kind (`rc`, `el`, `sr`, `sh`) when declared.
    pub shape: Option<String>,
    pub transform: Transform,
    /// Solid-fill colour when declared, interpolated at this frame.
    pub color: Option<Rgba>,
}

/// A whole composition evaluated at a single (clamped) frame.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationFrame {
    /// The requested frame after clamping to `ip..=op`.
    pub time: f32,
    /// Active layers, in document order.
    pub layers: Vec<LayerFrame>,
}

#[derive(Debug, Clone, PartialEq)]
struct Layer {
    name: String,
    in_frame: f32,
    out_frame: f32,
    position: Track<Vec2>,
    opacity: Track<f32>,
    scale: Track<Vec2>,
    color: Option<Track<Rgba>>,
    shape: Option<String>,
}

impl Layer {
    fn is_active(&self, frame: f32) -> bool {
        frame >= self.in_frame && frame <= self.out_frame
    }

    fn frame_at(&self, frame: f32) -> LayerFrame {
        LayerFrame {
            name: self.name.clone(),
            shape: self.shape.clone(),
            transform: Transform {
                position: self.position.sample(frame),
                opacity: self.opacity.sample(frame),
                scale: self.scale.sample(frame),
            },
            color: self.color.as_ref().map(|track| track.sample(frame)),
        }
    }
}

/// Opt-in lightweight Lottie player: parsed composition + frame evaluator.
#[derive(Debug, Clone, PartialEq)]
pub struct LottieView {
    frame_rate: f32,
    in_frame: f32,
    out_frame: f32,
    width: f32,
    height: f32,
    layers: Vec<Layer>,
}

impl LottieView {
    /// Parse a Lottie JSON document into an evaluator.
    pub fn from_json(text: &str) -> Result<Self, LottieError> {
        let root: Value = serde_json::from_str(text).map_err(|_| LottieError::MalformedJson)?;
        Self::from_value(&root)
    }

    /// Parse an already-decoded JSON value into an evaluator.
    pub fn from_value(root: &Value) -> Result<Self, LottieError> {
        let in_frame = finite_or(
            root.get("ip").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            0.0,
        );
        let out_frame = finite_or(
            root.get("op")
                .and_then(Value::as_f64)
                .unwrap_or(in_frame as f64 + 1.0) as f32,
            in_frame + 1.0,
        )
        .max(in_frame);
        let frame_rate = finite_or(
            root.get("fr").and_then(Value::as_f64).unwrap_or(30.0) as f32,
            30.0,
        );
        let width = finite_or(
            root.get("w").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            0.0,
        );
        let height = finite_or(
            root.get("h").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            0.0,
        );

        let raw_layers = root
            .get("layers")
            .and_then(Value::as_array)
            .ok_or(LottieError::MissingLayers)?;
        let mut layers = Vec::with_capacity(raw_layers.len());
        for raw in raw_layers {
            layers.push(parse_layer(raw, out_frame)?);
        }

        Ok(Self {
            frame_rate,
            in_frame,
            out_frame,
            width,
            height,
            layers,
        })
    }

    /// Clamp a requested frame into the composition's `ip..=op` range.
    pub fn clamp_frame(&self, frame: f32) -> f32 {
        finite_or(frame, self.in_frame).clamp(self.in_frame, self.out_frame)
    }

    /// Evaluate the composition at `frame`. Out-of-range values (including
    /// NaN) are clamped first, so the returned `time` is always playable.
    pub fn frame_at(&self, frame: f32) -> AnimationFrame {
        let clamped = self.clamp_frame(frame);
        let layers = self
            .layers
            .iter()
            .filter(|layer| layer.is_active(clamped))
            .map(|layer| layer.frame_at(clamped))
            .collect();
        AnimationFrame {
            time: clamped,
            layers,
        }
    }

    pub fn frame_rate(&self) -> f32 {
        self.frame_rate
    }

    pub fn duration_frames(&self) -> f32 {
        (self.out_frame - self.in_frame).max(0.0)
    }

    pub fn duration_seconds(&self) -> f32 {
        if self.frame_rate > 0.0 {
            self.duration_frames() / self.frame_rate
        } else {
            0.0
        }
    }

    pub fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }
}

fn parse_layer(raw: &Value, default_out: f32) -> Result<Layer, LottieError> {
    let name = raw
        .get("nm")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let in_frame = finite_or(
        raw.get("ip").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        0.0,
    );
    let out_frame = finite_or(
        raw.get("op")
            .and_then(Value::as_f64)
            .unwrap_or(default_out as f64) as f32,
        default_out,
    )
    .max(in_frame);

    let null = Value::Null;
    let ks = raw.get("ks").unwrap_or(&null);
    let position = match ks.get("p") {
        Some(prop) => vec2_track(prop, Vec2::ZERO, "p")?,
        None => Track::constant(Vec2::ZERO),
    };
    let opacity = match ks.get("o") {
        Some(prop) => scalar_track(prop, 100.0, "o")?,
        None => Track::constant(100.0),
    };
    let scale = match ks.get("s") {
        Some(prop) => vec2_track(prop, Vec2::new(100.0, 100.0), "s")?,
        None => Track::constant(Vec2::new(100.0, 100.0)),
    };
    let color = fill_color(raw).transpose()?;

    Ok(Layer {
        name,
        in_frame,
        out_frame,
        position,
        opacity,
        scale,
        color,
        shape: primary_shape(raw),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f32, expected: f32, what: &str) {
        assert!(
            (actual - expected).abs() <= 1e-6,
            "{what}: expected {expected}, got {actual}"
        );
    }

    /// Composition used by the interpolation and clamping pins: every tracked
    /// property moves linearly from frame 0 to frame 10.
    fn sample_json() -> &'static str {
        r#"{
            "v": "5.7.4", "fr": 30, "ip": 0, "op": 10, "w": 200, "h": 100,
            "layers": [{
                "ty": 4, "nm": "box", "ip": 0, "op": 10,
                "ks": {
                    "p": {"a": 1, "k": [
                        {"t": 0, "s": [0, 0, 0]},
                        {"t": 10, "s": [100, 200, 0]}
                    ]},
                    "o": {"a": 1, "k": [
                        {"t": 0, "s": [0]},
                        {"t": 10, "s": [100]}
                    ]},
                    "s": {"a": 1, "k": [
                        {"t": 0, "s": [50, 50, 100]},
                        {"t": 10, "s": [150, 250, 100]}
                    ]}
                },
                "shapes": [
                    {"ty": "rc"},
                    {"ty": "fl", "c": {"a": 1, "k": [
                        {"t": 0, "s": [1, 0, 0, 1]},
                        {"t": 10, "s": [0, 0, 1, 1]}
                    ]}}
                ]
            }]
        }"#
    }

    /// PIN (REQ-439): two different frames must yield *different interpolated
    /// values*, with exact linear midpoints, and a third frame distinct again.
    /// A nearest-keyframe or constant stub cannot produce these numbers.
    #[test]
    fn interpolation_yields_distinct_values_at_different_frames() {
        let view = LottieView::from_json(sample_json()).expect("sample parses");
        let start = view.frame_at(0.0);
        let mid = view.frame_at(5.0);
        let end = view.frame_at(10.0);

        assert_eq!(start.layers.len(), 1);
        assert_eq!(mid.layers.len(), 1);
        assert_eq!(end.layers.len(), 1);
        let (a, m, b) = (&start.layers[0], &mid.layers[0], &end.layers[0]);

        // The three sampled frames are genuinely different states.
        assert_ne!(a, m, "frame 0 and frame 5 must differ");
        assert_ne!(m, b, "frame 5 and frame 10 must differ");
        assert_ne!(a, b, "endpoints must differ");

        // Transform interpolates linearly, on both position components,
        // opacity and both scale components.
        close(m.transform.position.x, 50.0, "mid position x");
        close(m.transform.position.y, 100.0, "mid position y");
        close(m.transform.opacity, 50.0, "mid opacity");
        close(m.transform.scale.x, 100.0, "mid scale x");
        close(m.transform.scale.y, 150.0, "mid scale y");

        // Endpoints are exact, not reconstructed.
        assert_eq!(a.transform.position, Vec2::new(0.0, 0.0));
        assert_eq!(b.transform.position, Vec2::new(100.0, 200.0));
        close(a.transform.opacity, 0.0, "start opacity");
        close(b.transform.opacity, 100.0, "end opacity");
        assert_eq!(a.transform.scale, Vec2::new(50.0, 50.0));
        assert_eq!(b.transform.scale, Vec2::new(150.0, 250.0));

        // Colour interpolates too (red -> blue through purple).
        let color = m.color.expect("fill colour present");
        close(color.r, 0.5, "mid red");
        close(color.g, 0.0, "mid green");
        close(color.b, 0.5, "mid blue");
        close(color.a, 1.0, "mid alpha");
        assert_eq!(a.shape.as_deref(), Some("rc"));
    }

    /// PIN (REQ-439): frames outside the composition range clamp to the exact
    /// endpoint frames (including the reported time and evaluated layers).
    /// Extrapolation, empty frames or a shifted window all fail this.
    #[test]
    fn out_of_range_frames_clamp_to_endpoints() {
        let view = LottieView::from_json(sample_json()).expect("sample parses");
        let start = view.frame_at(0.0);
        let end = view.frame_at(10.0);

        let before = view.frame_at(-1000.0);
        let after = view.frame_at(9999.0);
        assert_eq!(before, start, "negative frames clamp to the in-point");
        assert_eq!(after, end, "past-end frames clamp to the out-point");
        close(before.time, 0.0, "clamped start time");
        close(after.time, 10.0, "clamped end time");

        // NaN degrades to the in-point rather than poisoning the frame.
        assert_eq!(view.frame_at(f32::NAN), start);
    }

    /// Static properties hold their value at every frame; metadata is kept.
    #[test]
    fn static_properties_and_metadata_are_preserved() {
        let json = r#"{
            "fr": 24, "ip": 2, "op": 6, "w": 64, "h": 48,
            "layers": [{
                "ty": 4, "nm": "circle", "ip": 2, "op": 6,
                "ks": {
                    "p": {"a": 0, "k": [10, 20, 0]},
                    "o": {"a": 0, "k": 75},
                    "s": {"a": 0, "k": [200, 200, 100]}
                },
                "shapes": [{"ty": "el"}]
            }]
        }"#;
        let view = LottieView::from_json(json).expect("static composition parses");
        assert_eq!(view.frame_rate(), 24.0);
        close(view.duration_frames(), 4.0, "duration in frames");
        close(view.duration_seconds(), 4.0 / 24.0, "duration in seconds");
        assert_eq!(view.size(), (64.0, 48.0));
        assert_eq!(view.layer_count(), 1);

        for frame in [2.0, 4.0, 6.0] {
            let sampled = view.frame_at(frame);
            assert_eq!(sampled.layers.len(), 1);
            let layer = &sampled.layers[0];
            assert_eq!(layer.name, "circle");
            assert_eq!(layer.shape.as_deref(), Some("el"));
            assert_eq!(layer.transform.position, Vec2::new(10.0, 20.0));
            close(layer.transform.opacity, 75.0, "constant opacity");
            assert_eq!(layer.transform.scale, Vec2::new(200.0, 200.0));
        }
    }

    /// Tracks sort unsorted keyframes and clamp to their own range.
    #[test]
    fn keyframes_are_sorted_and_track_clamps_to_its_own_range() {
        let track = Track::new(vec![
            Keyframe::new(20.0, 200.0),
            Keyframe::new(0.0, 0.0),
            Keyframe::new(10.0, 100.0),
        ]);
        assert_eq!(track.len(), 3);
        close(track.sample(-5.0), 0.0, "below first keyframe");
        close(track.sample(5.0), 50.0, "first bracket midpoint");
        close(track.sample(15.0), 150.0, "second bracket midpoint");
        close(track.sample(99.0), 200.0, "above last keyframe");
        assert!(Track::<f32>::new(vec![]).is_empty());
        close(
            Track::<f32>::new(vec![]).sample(3.0),
            0.0,
            "empty track default",
        );
    }

    /// Layers outside their own in/out window are skipped; malformed input is
    /// reported rather than silently producing a bogus frame.
    #[test]
    fn layer_windows_and_invalid_documents() {
        let json = r#"{
            "ip": 0, "op": 10,
            "layers": [{
                "ty": 4, "nm": "late", "ip": 5, "op": 7,
                "ks": {"p": {"a": 0, "k": [1, 2, 0]}}
            }]
        }"#;
        let view = LottieView::from_json(json).expect("layered composition parses");
        assert!(
            view.frame_at(0.0).layers.is_empty(),
            "before layer in-point"
        );
        assert_eq!(view.frame_at(6.0).layers.len(), 1, "inside layer window");
        assert!(
            view.frame_at(10.0).layers.is_empty(),
            "after layer out-point"
        );

        assert_eq!(
            LottieView::from_json("not json").unwrap_err(),
            LottieError::MalformedJson
        );
        assert_eq!(
            LottieView::from_json(r#"{"fr":30,"ip":0,"op":1}"#).unwrap_err(),
            LottieError::MissingLayers
        );
    }
}
