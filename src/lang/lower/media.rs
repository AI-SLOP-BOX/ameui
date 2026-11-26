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
        "bounce" | "dot" => Some(
            r#"{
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
        }"#,
        ),
        "pulse" | "square" => Some(
            r#"{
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
        }"#,
        ),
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

/// Strict string-literal check. Unlike [`literal_string`], a bare identifier is
/// *not* a string here: `levels: meter_levels` is a binding, not the text
/// "meter_levels".
fn string_literal(expression: &Expr) -> Option<&str> {
    match expression {
        Expr::Literal(Value::String(text)) => Some(text),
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

/// Binding name carried by a plain `.ame` identifier argument. General
/// expressions are resolved by [`numeric_value`] / [`levels_value`] but have no
/// single name to record, so they keep the literal fallback only.
fn binding_name(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Variable(name) => Some(name.clone()),
        _ => None,
    }
}

fn number_argument(arguments: &[(String, Expr)], name: &str, default: f64) -> Result<f64, String> {
    match argument(arguments, name) {
        None => Ok(default),
        Some(expression) => literal_number(expression).ok_or_else(|| {
            format!("`{name}` must be a numeric literal, not a binding or expression")
        }),
    }
}

/// Resolve a dynamic numeric argument at lowering time, exactly like other
/// bound widgets: `Slider` / `TextField` read the binding's current value with
/// `states.get(..)` while lowering. Here `evaluate` does the same for an
/// arbitrary expression. Non-finite values and null optionals yield `None`,
/// which callers turn into the declared literal fallback.
fn numeric_value(expression: &Expr, states: &dyn StateLookup) -> Option<f64> {
    fn finite_number(value: &Value) -> Option<f64> {
        match value {
            Value::Float(value) if value.is_finite() => Some(*value),
            Value::Int(value) => Some(*value as f64),
            Value::Optional(Some(inner)) => finite_number(inner),
            _ => None,
        }
    }
    if let Some(value) = literal_number(expression) {
        return Some(value);
    }
    evaluate(expression, states)
        .ok()
        .and_then(|value| finite_number(&value))
}

/// Static (compile-time) type check for a dynamic numeric argument. Validation
/// has no live values, so it checks the expression's type instead of resolving
/// it; lowering does the real resolution against `states`.
fn require_numeric_expr(
    expression: &Expr,
    state_types: &HashMap<String, AmeType>,
    name: &str,
) -> Result<(), String> {
    if literal_number(expression).is_some() {
        return Ok(());
    }
    match check_expression(expression, state_types) {
        Ok(AmeType::Int | AmeType::Float)
        | Ok(AmeType::Optional(ScalarType::Int) | AmeType::Optional(ScalarType::Float)) => Ok(()),
        Ok(other) => Err(format!(
            "`{name}` must be a Float/Int literal or binding, got {}",
            other.name()
        )),
        Err(error) => Err(format!("`{name}`: {error}")),
    }
}

fn u64_argument(arguments: &[(String, Expr)], name: &str, default: u64) -> Result<u64, String> {
    let value = number_argument(arguments, name, default as f64)?;
    if value < 0.0 || value.fract() != 0.0 {
        return Err(format!("`{name}` must be a non-negative integer"));
    }
    Ok(value as u64)
}

/// Parse the wire-safe `levels` text: whitespace/comma separated numbers,
/// e.g. `"0.4 0.8"`. Component-call arguments go through `parse_expression`,
/// which has no list-literal grammar, so a string is the stable wire form.
fn parse_levels_text(text: &str) -> Result<Vec<f32>, String> {
    text.split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry
                .parse::<f32>()
                .map_err(|_| format!("`levels` contains a non-numeric entry `{entry}`"))
        })
        .collect()
}

/// Resolve `levels` at lowering time. A literal string, a String binding
/// holding the same text, a numeric list binding, or a single numeric binding
/// are all accepted. `None` means "no value yet" (e.g. a null optional), which
/// callers turn into the empty fallback.
fn levels_value(expression: &Expr, states: &dyn StateLookup) -> Result<Option<Vec<f32>>, String> {
    if let Some(text) = string_literal(expression) {
        return parse_levels_text(text).map(Some);
    }
    let Ok(value) = evaluate(expression, states) else {
        return Ok(None);
    };
    let levels = match value {
        Value::String(text) => parse_levels_text(&text)?,
        Value::List(items) => items
            .iter()
            .map(|item| match item {
                Value::Float(value) if value.is_finite() => Ok(*value as f32),
                Value::Int(value) => Ok(*value as f32),
                _ => Err("`levels` list entries must be finite numbers".to_owned()),
            })
            .collect::<Result<Vec<_>, String>>()?,
        Value::Float(value) if value.is_finite() => vec![value as f32],
        Value::Int(value) => vec![value as f32],
        Value::Optional(Some(inner)) => match *inner {
            Value::String(text) => parse_levels_text(&text)?,
            Value::List(items) => items
                .iter()
                .map(|item| match item {
                    Value::Float(value) if value.is_finite() => Ok(*value as f32),
                    Value::Int(value) => Ok(*value as f32),
                    _ => Err("`levels` list entries must be finite numbers".to_owned()),
                })
                .collect::<Result<Vec<_>, String>>()?,
            Value::Float(value) if value.is_finite() => vec![value as f32],
            Value::Int(value) => vec![value as f32],
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(Some(levels))
}

/// Translate a built-in call into a wire-safe Lottie spec. Dynamic arguments
/// are resolved against `states` (the same mechanism `Slider`/`Text` use) and
/// their binding names are recorded on the spec for per-frame re-resolution.
pub(super) fn lottie_spec_from_arguments(
    name: &str,
    arguments: &[(String, Expr)],
    states: &dyn StateLookup,
) -> Result<LottieSpec, String> {
    let document = if let Some(document) = argument(arguments, "document").and_then(literal_string)
    {
        document
    } else if let Some(preset) = argument(arguments, "preset").and_then(literal_string) {
        preset_document(&preset.to_ascii_lowercase())
            .ok_or_else(|| {
                format!("unknown Lottie preset `{preset}` (expected `bounce` or `pulse`)")
            })?
            .to_owned()
    } else {
        return Err(format!("{name} requires `document` or `preset`"));
    };

    let progress_expression = argument(arguments, "progress");
    // A live binding may briefly overshoot; clamp like other bound controls
    // instead of letting a transient value invalidate the whole view tree.
    let progress = progress_expression
        .and_then(|expression| numeric_value(expression, states))
        .unwrap_or(0.5)
        .clamp(0.0, 1.0);
    let mut spec = match progress_expression.and_then(binding_name) {
        Some(binding) => LottieSpec::new(document).with_progress_binding(binding, progress as f32),
        None => LottieSpec::new(document).with_progress(progress as f32),
    };

    if let Some(expression) = argument(arguments, "frame") {
        let binding = binding_name(expression);
        match numeric_value(expression, states) {
            Some(frame) => {
                spec = match binding {
                    Some(name) => spec.with_frame_binding(name, frame as f32),
                    None => spec.with_frame(frame as f32),
                };
            }
            None if binding.is_some() => {
                // Bound but not populated yet (e.g. `Float? = null`): keep the
                // progress fallback and let the resolver fill `frame` later.
                spec.frame_binding = binding;
            }
            None => {
                return Err("`frame` must be a finite numeric literal or binding".to_owned());
            }
        }
    }
    spec.validate()?;
    Ok(spec)
}

/// Translate a built-in call into a wire-safe level-meter spec.
pub(super) fn meter_spec_from_arguments(
    arguments: &[(String, Expr)],
    states: &dyn StateLookup,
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

    let levels_expression = argument(arguments, "levels");
    let levels = match levels_expression {
        Some(expression) => levels_value(expression, states)?.unwrap_or_default(),
        None => Vec::new(),
    };
    // A live binding may supply fewer or more entries than the declared
    // channels; keep the declared shape so validation never blanks the view.
    let levels: Vec<f32> = levels
        .into_iter()
        .take(channels as usize)
        .map(|level| {
            if level.is_finite() && level >= 0.0 {
                level
            } else {
                0.0
            }
        })
        .collect();
    spec = match levels_expression.and_then(binding_name) {
        Some(binding) => spec.with_levels_binding(binding, levels),
        None => spec.with_levels(levels),
    };

    if let Some(expression) = argument(arguments, "now") {
        let binding = binding_name(expression);
        match numeric_value(expression, states) {
            Some(value) if value < 0.0 || value.fract() != 0.0 => {
                return Err("`now` must be a non-negative integer (milliseconds)".to_owned());
            }
            Some(value) => {
                spec = match binding {
                    Some(name) => spec.with_now_binding(name, value as u64),
                    None => {
                        spec.now = Some(value as u64);
                        spec
                    }
                };
            }
            None if binding.is_some() => {
                // Null optional binding: keep the value unresolved for now.
                spec.now_binding = binding;
            }
            None => return Err("`now` must be an integer literal or numeric binding".to_owned()),
        }
    }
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
        View::level_meter(meter_spec_from_arguments(arguments, states)?, child)
    } else {
        View::lottie(lottie_spec_from_arguments(name, arguments, states)?, child)
    };
    Ok(Some(view))
}

/// Static Lottie validation. Structural arguments (`document` / `preset`) must
/// still be literals, while `progress` / `frame` may be any numeric expression
/// whose type can be checked now and whose value is resolved during lowering.
fn validate_lottie_arguments(
    name: &str,
    arguments: &[(String, Expr)],
    state_types: &HashMap<String, AmeType>,
) -> Result<(), String> {
    let document = if let Some(document) = argument(arguments, "document").and_then(literal_string)
    {
        document
    } else if let Some(preset) = argument(arguments, "preset").and_then(literal_string) {
        preset_document(&preset.to_ascii_lowercase())
            .ok_or_else(|| {
                format!("unknown Lottie preset `{preset}` (expected `bounce` or `pulse`)")
            })?
            .to_owned()
    } else {
        return Err(format!("{name} requires `document` or `preset`"));
    };
    // Validates the document plus the safe default instant.
    LottieSpec::new(document).validate()?;

    if let Some(expression) = argument(arguments, "progress") {
        require_numeric_expr(expression, state_types, "progress")?;
        if let Some(progress) = literal_number(expression)
            && !(0.0..=1.0).contains(&progress)
        {
            return Err("lottie progress must be in 0..=1".to_owned());
        }
    }
    if let Some(expression) = argument(arguments, "frame") {
        require_numeric_expr(expression, state_types, "frame")?;
        if let Some(frame) = literal_number(expression)
            && !frame.is_finite()
        {
            return Err("lottie frame must be finite".to_owned());
        }
    }
    Ok(())
}

/// Static level-meter validation; dynamic `levels` / `now` are type-checked
/// here and value-checked when lowering resolves them against live state.
fn validate_meter_arguments(
    arguments: &[(String, Expr)],
    state_types: &HashMap<String, AmeType>,
) -> Result<(), String> {
    let channels = number_argument(arguments, "channels", 2.0)?;
    if channels < 1.0 || channels > 32.0 || channels.fract() != 0.0 {
        return Err("`channels` must be an integer in 1..=32".to_owned());
    }
    match argument(arguments, "orientation")
        .and_then(literal_string)
        .unwrap_or_else(|| "vertical".to_owned())
        .to_ascii_lowercase()
        .as_str()
    {
        "horizontal" | "h" | "vertical" | "v" => {}
        other => return Err(format!("unknown meter orientation `{other}`")),
    }
    let ticks = u64_argument(arguments, "ticks", crate::level_meter::DEFAULT_TICKS as u64)?;
    if ticks > 128 {
        return Err("level meter ticks must be in 0..=128".to_owned());
    }
    let hold_ms = u64_argument(arguments, "hold_ms", crate::level_meter::DEFAULT_HOLD_MS)?;
    if hold_ms > 3_600_000 {
        return Err("level meter hold_ms must be in 0..=3600000".to_owned());
    }
    let ceiling = number_argument(
        arguments,
        "ceiling",
        crate::level_meter::DEFAULT_CEILING as f64,
    )?;
    if !ceiling.is_finite() || ceiling <= 0.0 {
        return Err("level meter ceiling must be finite and positive".to_owned());
    }

    if let Some(expression) = argument(arguments, "levels") {
        if let Some(text) = string_literal(expression) {
            let levels = parse_levels_text(text)?;
            if levels.len() > channels as usize {
                return Err("level meter has more levels than channels".to_owned());
            }
            if levels
                .iter()
                .any(|level| !level.is_finite() || *level < 0.0)
            {
                return Err("level meter levels must be finite and non-negative".to_owned());
            }
        } else {
            match check_expression(expression, state_types) {
                Ok(
                    AmeType::String
                    | AmeType::ListRecord
                    | AmeType::Int
                    | AmeType::Float
                    | AmeType::Optional(ScalarType::String)
                    | AmeType::Optional(ScalarType::Int)
                    | AmeType::Optional(ScalarType::Float),
                ) => {}
                Ok(other) => {
                    return Err(format!(
                        "`levels` must be a String literal or a String/numeric/List binding, got {}",
                        other.name()
                    ));
                }
                Err(error) => return Err(format!("`levels`: {error}")),
            }
        }
    }
    if let Some(expression) = argument(arguments, "now") {
        require_numeric_expr(expression, state_types, "now")?;
        if let Some(value) = literal_number(expression)
            && (value < 0.0 || value.fract() != 0.0)
        {
            return Err("`now` must be a non-negative integer (milliseconds)".to_owned());
        }
    }
    Ok(())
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
        validate_meter_arguments(arguments, state_types)?;
    } else {
        validate_lottie_arguments(name, arguments, state_types)?;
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
    use crate::widgets::draw_pipeline::media_dispatch::{MediaAdapter, declarative_media_adapters};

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
