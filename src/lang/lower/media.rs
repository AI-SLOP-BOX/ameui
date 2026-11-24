//! Lowering of the built-in declarative animation / meter component syntax.
//!
//! `.ame` screens use component-shaped calls:
//!
//! ```text
//! Lottie(preset: bounce, progress: 0.5) { Text("Bouncing dot") }
//! Lottie(document: "{\"fr\":30,...}", frame: 5) { Text("Frame 5") }
//! LevelMeter(channels: 2, orientation: horizontal, levels: "0.4 0.8") {
//!   Text("Stereo")
//! }
//! ```
//!
//! The general widget parser already turns these into `Widget::ComponentCall`
//! with named arguments and a child block, so no parser change is needed. The
//! names below are reserved built-ins: lowering and validation intercept them
//! before the ordinary user-component lookup, just like `PaintEffect`.

use super::*;
use crate::view::{LevelMeterSpec, LottieSpec, MeterOrientation};

/// Built-in component names that declare declarative media.
const BUILTIN_NAMES: &[&str] = &["Lottie", "LottieView", "LevelMeter", "Meter"];

/// Whether `name` is one of the reserved declarative-media declarations.
pub(super) fn is_builtin_media(name: &str) -> bool {
    BUILTIN_NAMES.contains(&name)
}

/// Small built-in compositions so `.ame` demos need no embedded JSON.
fn preset_document(name: &str) -> Option<&'static str> {
    match name {
        "bounce" | "dot" => Some(r#"{
            "fr": 30, "ip": 0, "op": 10, "w": 100, "h": 100,
            "layers": [{
                "ty": 4, "nm": "dot", "ip": 0, "op": 10,
                "ks": {
                    "p": {"a": 1, "k": [
                        {"t": 0, "s": [0, 0, 0]}, {"t": 10, "s": [100, 100, 0]}
                    ]},
                    "o": {"a": 1, "k": [
                        {"t": 0, "s": [0]}, {"t": 10, "s": [100]}
                    ]},
                    "s": {"a": 1, "k": [
                        {"t": 0, "s": [100, 100, 100]}, {"t": 10, "s": [150, 150, 100]}
                    ]}
                },
                "shapes": [{"ty": "el"}, {"ty": "fl", "c": {"a": 0, "k": [1, 0, 0, 1]}}]
            }]
        }"#),
        "pulse" | "square" => Some(r#"{
            "fr": 24, "ip": 0, "op": 8, "w": 100, "h": 60,
            "layers": [{
                "ty": 4, "nm": "square", "ip": 0, "op": 8,
                "ks": {
                    "p": {"a": 0, "k": [50, 30, 0]},
                    "o": {"a": 0, "k": 100},
                    "s": {"a": 1, "k": [
                        {"t": 0, "s": [50, 50, 100]}, {"t": 8, "s": [150, 150, 100]}
                    ]}
                },
                "shapes": [{"ty": "rc"}, {"ty": "fl", "c": {"a": 0, "k": [0, 0.6, 1, 1]}}]
            }]
        }"#),
        _ => None,
    }
}

fn literal_string(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Literal(Value::String(text)) => Some(text.clone()),
        // `preset: bounce` / `orientation: horizontal` parse as bare names.
        Expr::Variable(name) | Expr::EnumCase { value: name, .. } => Some(name.clone()),
        _ => None,
    }
}

fn literal_number(expression: &Expr) -> Option<f64> {
    match expression {
        Expr::Literal(Value::Int(value)) => Some(*value as f64),
        Expr::Literal(Value::Float(value)) => Some(*value),
        _ => None,
    }
}

fn argument<'a>(arguments: &'a [(String, Expr)], name: &str) -> Option<&'a Expr> {
    arguments
        .iter()
        .find(|(argument_name, _)| argument_name == name)
        .map(|(_, expression)| expression)
}

fn number_argument(arguments: &[(String, Expr)], name: &str, default: f64) -> Result<f64, String> {
    match argument(arguments, name) {
        None => Ok(default),
        Some(expression) => literal_number(expression).ok_or_else(|| {
            format!("`{name}` must be a numeric literal, not a binding or expression")
        }),
    }
}

fn u64_argument(arguments: &[(String, Expr)], name: &str, default: u64) -> Result<u64, String> {
    let value = number_argument(arguments, name, default as f64)?;
    if value < 0.0 || value.fract() != 0.0 {
        return Err(format!("`{name}` must be a non-negative integer"));
    }
    Ok(value as u64)
}

/// `levels` is a string of whitespace/comma separated numeric literals, e.g.
/// `"0.4 0.8"`. Component-call arguments go through `parse_expression`, which
/// deliberately has no list-literal grammar, so a string is the wire-safe way
/// to pass a variable number of channels.
fn levels_argument(arguments: &[(String, Expr)]) -> Result<Vec<f32>, String> {
    let Some(expression) = argument(arguments, "levels") else {
        return Ok(Vec::new());
    };
    let text = literal_string(expression)
        .ok_or_else(|| "`levels` must be a string of numeric literals, e.g. \"0.4 0.8\"".to_owned())?;
    text.split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry
                .parse::<f32>()
                .map_err(|_| format!("`levels` contains a non-numeric entry `{entry}`"))
        })
        .collect()
}

/// Translate a built-in call into a wire-safe Lottie spec.
pub(super) fn lottie_spec_from_arguments(
    name: &str,
    arguments: &[(String, Expr)],
) -> Result<LottieSpec, String> {
    let document = if let Some(document) = argument(arguments, "document").and_then(literal_string) {
        document
    } else if let Some(preset) = argument(arguments, "preset").and_then(literal_string) {
        preset_document(&preset.to_ascii_lowercase()).ok_or_else(|| {
            format!("unknown Lottie preset `{preset}` (expected `bounce` or `pulse`)")
        })?
        .to_owned()
    } else {
        return Err(format!("{name} requires `document` or `preset`"));
    };
    let mut spec = LottieSpec::new(document).with_progress(number_argument(arguments, "progress", 0.5)? as f32);
    if let Some(frame) = argument(arguments, "frame") {
        spec = spec.with_frame(literal_number(frame).ok_or_else(|| {
            "`frame` must be a numeric literal, not a binding or expression".to_owned()
        })? as f32);
    }
    spec.validate()?;
    Ok(spec)
}

/// Translate a built-in call into a wire-safe level-meter spec.
pub(super) fn meter_spec_from_arguments(
    arguments: &[(String, Expr)],
) -> Result<LevelMeterSpec, String> {
    let channels = number_argument(arguments, "channels", 2.0)?;
    if channels < 1.0 || channels > 32.0 || channels.fract() != 0.0 {
        return Err("`channels` must be an integer in 1..=32".to_owned());
    }
    let orientation = match argument(arguments, "orientation")
        .and_then(literal_string)
        .unwrap_or_else(|| "vertical".to_owned())
        .to_ascii_lowercase()
        .as_str()
    {
        "horizontal" | "h" => MeterOrientation::Horizontal,
        "vertical" | "v" => MeterOrientation::Vertical,
        other => return Err(format!("unknown meter orientation `{other}`")),
    };
    let mut spec = LevelMeterSpec::new(channels as usize);
    spec.orientation = orientation;
    spec.ticks = u64_argument(arguments, "ticks", spec.ticks as u64)? as usize;
    spec.hold_ms = u64_argument(arguments, "hold_ms", spec.hold_ms)?;
    spec.ceiling = number_argument(arguments, "ceiling", spec.ceiling as f64)? as f32;
    spec.levels = levels_argument(arguments)?;
    spec.now = argument(arguments, "now")
        .map(|_| u64_argument(arguments, "now", 0))
        .transpose()?;
    spec.validate()?;
    Ok(spec)
}

fn is_meter_call(name: &str) -> bool {
    matches!(name, "LevelMeter" | "Meter")
}

/// Lower a built-in media call. Non-built-in widgets are left for the ordinary
/// lowering chain.
pub(super) fn lower_media(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let Widget::ComponentCall {
        name,
        arguments,
        children,
    } = widget
    else {
        return Ok(None);
    };
    if !is_builtin_media(name) {
        return Ok(None);
    }
    let child = match children {
        Some(children) => lower_widget(children, states, components, component_stack)?,
        None => View::Text(String::new()),
    };
    let view = if is_meter_call(name) {
        View::level_meter(meter_spec_from_arguments(arguments)?, child)
    } else {
        View::lottie(lottie_spec_from_arguments(name, arguments)?, child)
    };
    Ok(Some(view))
}

/// Validate a built-in media call, including its child subtree. Returns
/// `Ok(true)` when the widget was handled here.
#[allow(clippy::too_many_arguments)]
pub(super) fn validate_media_call(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, (AmeType, &'static str)>,
    bindings: &HashSet<String>,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<bool, String> {
    let Widget::ComponentCall {
        name,
        arguments,
        children,
    } = widget
    else {
        return Ok(false);
    };
    if !is_builtin_media(name) {
        return Ok(false);
    }
    if is_meter_call(name) {
        meter_spec_from_arguments(arguments)?;
    } else {
        lottie_spec_from_arguments(name, arguments)?;
    }
    if let Some(children) = children {
        super::validate_widget(
            children,
            state_types,
            actions,
            host_actions,
            host_action_types,
            bindings,
            components,
            component_stack,
            records,
            collection_types,
        )?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{LottieSpec as SpecAlias, ViewKind};
    use crate::widgets::draw_pipeline::media_dispatch::{
        MediaAdapter, declarative_media_adapters,
    };

    fn compile_view(source: &str) -> crate::view::ViewTree {
        crate::lang::compile("media_probe.ame", source)
            .expect("compiles")
            .view_tree()
            .expect("view tree builds")
    }

    #[test]
    fn ame_lottie_lowers_to_lottie_kind() {
        let tree = compile_view(
            r##"
app LottieProbe {
  window { title: "Lottie" size: 480, 320 min_size: 320, 240 }
  view {
    Lottie(preset: bounce, progress: 0.5) {
      Text("Bouncing dot")
    }
  }
}
"##,
        );
        tree.validate().expect("tree validates");
        let ViewKind::Lottie { spec } = &tree.root.kind else {
            panic!("expected Lottie kind, got {:?}", tree.root.kind);
        };
        assert_eq!(spec.progress, 0.5);
        assert!(spec.document.contains("\"w\": 100"), "{}", spec.document);
        assert_eq!(tree.root.children.len(), 1);
        assert_eq!(
            declarative_media_adapters(&tree),
            vec![MediaAdapter::Lottie]
        );
    }

    #[test]
    fn ame_inline_lottie_document_is_accepted() {
        let tree = compile_view(
            r##"
app InlineLottie {
  window { title: "Inline" size: 320, 240 min_size: 320, 240 }
  view {
    Lottie(document: "{\"fr\":30,\"ip\":0,\"op\":10,\"w\":40,\"h\":40,\"layers\":[]}", frame: 3) {
      Text("Inline")
    }
  }
}
"##,
        );
        tree.validate().expect("tree validates");
        let ViewKind::Lottie { spec } = &tree.root.kind else {
            panic!("expected Lottie kind, got {:?}", tree.root.kind);
        };
        assert_eq!(spec.frame, Some(3.0));
        assert!(spec.document.contains("\"w\":40"));
    }

    #[test]
    fn ame_level_meter_lowers_to_level_meter_kind() {
        let tree = compile_view(
            r##"
app MeterProbe {
  window { title: "Meter" size: 480, 320 min_size: 320, 240 }
  view {
    LevelMeter(channels: 2, orientation: horizontal, ticks: 5, levels: "0.4 0.8", now: 100) {
      Text("Stereo")
    }
  }
}
"##,
        );
        tree.validate().expect("tree validates");
        let ViewKind::LevelMeter { spec } = &tree.root.kind else {
            panic!("expected LevelMeter kind, got {:?}", tree.root.kind);
        };
        assert_eq!(spec.channels, 2);
        assert_eq!(spec.orientation, MeterOrientation::Horizontal);
        assert_eq!(spec.levels, vec![0.4, 0.8]);
        assert_eq!(spec.now, Some(100));
        assert_eq!(tree.root.children.len(), 1);
        assert_eq!(
            declarative_media_adapters(&tree),
            vec![MediaAdapter::LevelMeter]
        );
    }

    #[test]
    fn aliases_and_frame_are_accepted() {
        let tree = compile_view(
            r##"
app AliasProbe {
  window { title: "Alias" size: 480, 320 min_size: 320, 240 }
  view {
    HStack(spacing: 8) {
      LottieView(preset: pulse, frame: 4) { Text("Pulse") }
      Meter(channels: 1) { Text("Mono") }
    }
  }
}
"##,
        );
        let ViewKind::Lottie { spec } = &tree.root.children[0].kind else {
            panic!("expected Lottie kind, got {:?}", tree.root.children[0].kind);
        };
        assert_eq!(spec.frame, Some(4.0));
        let alias: SpecAlias = spec.clone();
        assert_eq!(alias.frame, Some(4.0));
        assert!(matches!(
            tree.root.children[1].kind,
            ViewKind::LevelMeter { .. }
        ));
    }

    #[test]
    fn invalid_media_declarations_are_rejected() {
        let result = crate::lang::compile(
            "bad_media.ame",
            r##"
app BadMedia {
  window { title: "Bad" size: 200, 200 }
  view { Lottie(preset: missing) { Text("x") } }
}
"##,
        );
        assert!(result.is_err(), "unknown preset must fail compilation");
        let result = crate::lang::compile(
            "bad_meter.ame",
            r##"
app BadMeter {
  window { title: "Bad" size: 200, 200 }
  view { LevelMeter(channels: 2, levels: "0.1 0.2 0.3") { Text("x") } }
}
"##,
        );
        assert!(result.is_err(), "too many levels must fail compilation");
    }
}
