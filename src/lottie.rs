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

#![forbid(unsafe_code)]

use serde_json::Value;

mod parser;
#[cfg(test)]
mod tests;
mod tracks;

use tracks::finite_or;
pub use tracks::{Keyframe, Lerp, LottieError, Rgba, Track, Transform, Vec2};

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
        )
        .max(0.001);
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
            layers.push(parser::parse_layer(raw, out_frame)?);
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
