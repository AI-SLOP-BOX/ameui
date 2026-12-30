use super::Layer;
use super::tracks::{Keyframe, LottieError, Rgba, Track, Vec2, finite_or};
use serde_json::Value;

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
            let frame = frame as f32;
            if !frame.is_finite() {
                return Err(LottieError::NonFiniteValue(field));
            }
            let start = keyframe.get("s").ok_or(LottieError::MissingField(field))?;
            frames.push((frame, start));
        }
        Ok(Prop::Animated(frames))
    } else {
        Ok(Prop::Static(k))
    }
}

/// Read numeric component `index` from an array (`[x, y, ...]`) or a scalar.
/// Values that overflow `f32` are rejected so parsed tracks stay finite.
fn component(value: &Value, index: usize) -> Option<f32> {
    let raw = match value {
        Value::Array(arr) => arr.get(index).and_then(Value::as_f64),
        Value::Number(n) if index == 0 => n.as_f64(),
        _ => None,
    }?;
    let f = raw as f32;
    f.is_finite().then_some(f)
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
            frames.push(Keyframe::new(0.0, component(value, 0).unwrap_or(default)))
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
        Prop::Static(value) => frames.push(Keyframe::new(0.0, vec2_or(value, default))),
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
        Prop::Static(value) => frames.push(Keyframe::new(0.0, rgba_or(value, default))),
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

pub(super) fn parse_layer(raw: &Value, default_out: f32) -> Result<Layer, LottieError> {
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
