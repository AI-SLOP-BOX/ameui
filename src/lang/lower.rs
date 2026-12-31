#[path = "lower/validation.rs"]
mod validation;
use super::*;
pub(crate) use validation::*;

/// REQ-632: whether `action` names something a widget may wire: a declared
/// app action, a host-registered action, or an `Action`-typed component
/// parameter visible in the current scope (component parameters shadow app
/// state by construction, so a hit here is unambiguous).
pub(crate) fn known_action(
    action: &str,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    state_types: &HashMap<String, AmeType>,
) -> bool {
    actions.contains_key(action)
        || host_actions.contains(action)
        || state_types.get(action) == Some(&AmeType::Action)
}

/// REQ-632: resolve a widget's `action:` string at lowering time. Inside a
/// component body a parameter name (`Button(label, action: on_press)`) must
/// become the call site's real action id; anything else passes through
/// untouched. The resolved id lives in the scoped state under
/// [`ACTION_PARAM_SCOPE_PREFIX`] — see the `ComponentCall` lowering.
pub(crate) fn resolve_action_id<'a>(
    states: &dyn StateLookup,
    action: &'a str,
) -> std::borrow::Cow<'a, str> {
    if let Some(Value::String(resolved)) =
        states.get(&format!("{ACTION_PARAM_SCOPE_PREFIX}{action}"))
    {
        std::borrow::Cow::Owned(resolved.clone())
    } else {
        std::borrow::Cow::Borrowed(action)
    }
}

pub(super) fn numeric_value(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Float(value)) => Some(*value),
        Some(Value::Int(value)) => Some(*value as f64),
        _ => None,
    }
}

/// Named argument of a built-in component call, as parsed into a
/// `Widget::ComponentCall`.
pub(super) fn argument<'a>(arguments: &'a [(String, Expr)], name: &str) -> Option<&'a Expr> {
    arguments
        .iter()
        .find(|(argument_name, _)| argument_name == name)
        .map(|(_, expression)| expression)
}

/// String argument that also accepts a bare identifier (`preset: bounce`,
/// `kind: glass`).
pub(super) fn literal_string(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Literal(Value::String(text)) => Some(text.clone()),
        Expr::Variable(name) | Expr::EnumCase { value: name, .. } => Some(name.clone()),
        _ => None,
    }
}

pub(super) fn literal_number(expression: &Expr) -> Option<f64> {
    match expression {
        Expr::Literal(Value::Int(value)) => Some(*value as f64),
        Expr::Literal(Value::Float(value)) => Some(*value),
        _ => None,
    }
}

pub(super) fn number_argument(
    arguments: &[(String, Expr)],
    name: &str,
    default: f64,
) -> Result<f64, String> {
    match argument(arguments, name) {
        None => Ok(default),
        Some(expression) => literal_number(expression).ok_or_else(|| {
            format!("`{name}` must be a numeric literal, not a binding or expression")
        }),
    }
}

const MAX_MARKDOWN_CHARACTERS: usize = 32_768;
const MAX_MARKDOWN_SPANS: usize = 2_048;

fn compare_table_values(left: Option<&Value>, right: Option<&Value>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (left, right) {
        (Some(Value::Int(left)), Some(Value::Int(right))) => left.cmp(right),
        (Some(Value::Float(left)), Some(Value::Float(right))) => left.total_cmp(right),
        (Some(Value::Bool(left)), Some(Value::Bool(right))) => left.cmp(right),
        (Some(Value::String(left)), Some(Value::String(right))) => left.cmp(right),
        (Some(Value::Optional(None)), Some(Value::Optional(None))) => Ordering::Equal,
        (Some(Value::Optional(None)), _) => Ordering::Less,
        (_, Some(Value::Optional(None))) => Ordering::Greater,
        (Some(Value::Optional(Some(left))), Some(Value::Optional(Some(right)))) => {
            compare_table_values(Some(left), Some(right))
        }
        (Some(left), Some(right)) => left.display().cmp(&right.display()),
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
    }
}

fn push_markdown_span(
    spans: &mut Vec<TextSpan>,
    text: String,
    style: TextSpanStyle,
    target: Option<String>,
) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    if let Some(previous) = spans.last_mut()
        && previous.style == style
        && previous.target == target
    {
        previous.text.push_str(&text);
        return Ok(());
    }
    if spans.len() >= MAX_MARKDOWN_SPANS {
        return Err(format!(
            "Markdown text exceeds the {MAX_MARKDOWN_SPANS}-span limit"
        ));
    }
    spans.push(TextSpan {
        text,
        style,
        role: None,
        target,
        letter_spacing: None,
        letter_spacing_milli: None,
        font_family: None,
        font_scale_per_mille: None,
        font_feature: None,
        color: None,
    });
    Ok(())
}

/// URL-scheme allowlist for Markdown link targets (REQ-499).
///
/// AmeUI hands a `TextSpanStyle::Link` target to the host as a URL to open, so
/// only explicit, hierarchical web schemes are permitted. Disallowed targets
/// are lowered to plain text (never a `Link` span), which makes it impossible
/// for the host to derive an open/navigation event from them.
///
/// Policy:
/// - Case-insensitive `https:` / `http:` with a non-empty `//` authority are
///   allowed (`HTTPS://Example.com` is fine: schemes are case-insensitive).
/// - Leading whitespace is *not* trimmed. A target must begin exactly with the
///   allowed scheme; `  https://x` and `https ://x` are rejected rather than
///   relying on a host-specific parser to normalise them.
/// - Relative (`docs/page.html`), protocol-relative (`//example.com`),
///   fragment-only (`#section`) and query-only (`?q=1`) targets are rejected.
///   A native app has no base URL to resolve these against, and resolution
///   could turn them into a local-file or other unsafe scheme.
/// - Every other scheme (`javascript:`, `file:`, `data:`, `vbscript:`, ...) is
///   rejected, including forms that contain a `//` authority.
pub(crate) fn is_allowed_link_target(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    if !rest.starts_with("//") || rest.len() <= 2 {
        return false;
    }
    scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
}

fn parse_markdown_spans(source: &str) -> Result<Vec<TextSpan>, String> {
    if source.chars().count() > MAX_MARKDOWN_CHARACTERS {
        return Err(format!(
            "Markdown text exceeds the {MAX_MARKDOWN_CHARACTERS}-character limit"
        ));
    }
    let mut spans: Vec<TextSpan> = Vec::new();
    let mut plain = String::new();
    let mut offset = 0;
    while offset < source.len() {
        let rest = &source[offset..];
        let marked = [
            ("**", "**", TextSpanStyle::Strong),
            ("*", "*", TextSpanStyle::Emphasis),
            ("`", "`", TextSpanStyle::Code),
        ]
        .into_iter()
        .find_map(|(open, close, style)| {
            if !rest.starts_with(open) {
                return None;
            }
            rest[open.len()..]
                .find(close)
                .filter(|end| *end > 0)
                .map(|end| (open.len(), end, close.len(), style))
        });
        if let Some((open, end, close, style)) = marked {
            if !plain.is_empty() {
                push_markdown_span(
                    &mut spans,
                    std::mem::take(&mut plain),
                    TextSpanStyle::Plain,
                    None,
                )?;
            }
            push_markdown_span(&mut spans, rest[open..open + end].to_owned(), style, None)?;
            offset += open + end + close;
        } else if let Some(after_open) = rest.strip_prefix('[') {
            if let Some(label_end) = after_open.find("](") {
                let target_start = label_end + 2;
                if let Some(target_end) = after_open[target_start..].find(')') {
                    let label = &after_open[..label_end];
                    let target = &after_open[target_start..target_start + target_end];
                    if !label.is_empty() && !target.is_empty() {
                        if !plain.is_empty() {
                            push_markdown_span(
                                &mut spans,
                                std::mem::take(&mut plain),
                                TextSpanStyle::Plain,
                                None,
                            )?;
                        }
                        let (style, link_target) = if is_allowed_link_target(target) {
                            (TextSpanStyle::Link, Some(target.to_owned()))
                        } else {
                            (TextSpanStyle::Plain, None)
                        };
                        push_markdown_span(&mut spans, label.to_owned(), style, link_target)?;
                        offset += 1 + target_start + target_end + 1;
                        continue;
                    }
                }
            }
            plain.push('[');
            offset += 1;
        } else {
            let Some(character) = rest.chars().next() else {
                return Err("invalid Markdown text boundary".to_owned());
            };
            plain.push(character);
            offset += character.len_utf8();
        }
    }
    if !plain.is_empty() {
        push_markdown_span(&mut spans, plain, TextSpanStyle::Plain, None)?;
    }
    Ok(spans)
}

#[path = "lower/widgets/collections.rs"]
mod collections;
#[path = "lower/widgets/containers.rs"]
mod containers;
#[path = "lower/widgets/containers_effects.rs"]
mod containers_effects;
#[path = "lower/widgets/containers_layout.rs"]
mod containers_layout;
#[path = "lower/widgets/drag_value_args.rs"]
mod drag_value_args;
#[path = "lower/widgets/dynamic.rs"]
mod dynamic;
#[path = "lower/widgets/inputs.rs"]
mod inputs;
#[path = "lower/media.rs"]
mod media;
#[path = "lower/widgets/menu_lowering.rs"]
mod menu_lowering;
#[path = "lower/widgets/modifiers.rs"]
mod modifiers;
#[path = "lower/paint_effect.rs"]
mod paint_effect;
#[path = "lower/widgets/pickers.rs"]
mod pickers;
#[path = "lower/widgets/text_display.rs"]
mod text_display;
#[path = "lower/widgets/timeline.rs"]
mod timeline;
#[path = "lower/widgets/virtual_list.rs"]
mod virtual_list;

pub(super) fn lower_widget(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<View, String> {
    if let Some(view) =
        paint_effect::lower_paint_effect(widget, states, components, component_stack)?
    {
        return Ok(view);
    }
    if let Some(view) = media::lower_media(widget, states, components, component_stack)? {
        return Ok(view);
    }
    if let Some(view) = containers::lower_containers(widget, states, components, component_stack)? {
        return Ok(view);
    }
    if let Some(view) =
        text_display::lower_text_display(widget, states, components, component_stack)?
    {
        return Ok(view);
    }
    if let Some(view) = timeline::lower_timeline(widget, states, components, component_stack)? {
        return Ok(view);
    }
    if let Some(view) = pickers::lower_pickers(widget, states, components, component_stack)? {
        return Ok(view);
    }
    if let Some(view) = inputs::lower_inputs(widget, states, components, component_stack)? {
        return Ok(view);
    }
    if let Some(view) = dynamic::lower_dynamic(widget, states, components, component_stack)? {
        return Ok(view);
    }
    if let Some(view) = collections::lower_collections(widget, states, components, component_stack)?
    {
        return Ok(view);
    }
    if let Some(view) = modifiers::lower_modifiers(widget, states, components, component_stack)? {
        return Ok(view);
    }
    if let Some(view) =
        virtual_list::lower_virtual_list(widget, states, components, component_stack)?
    {
        return Ok(view);
    }
    Err(format!("Unsupported or unknown widget: {widget:?}"))
}

fn stable_key(value: &Value) -> Result<StableKey, String> {
    match value {
        Value::String(value) => Ok(StableKey::from(value.clone())),
        Value::Int(value) => Ok(StableKey::from(*value)),
        _ => Err("ForEach keys must be String or Int record fields".to_owned()),
    }
}

#[cfg(test)]
#[path = "lower/link_target_tests.rs"]
mod link_target_tests;
#[cfg(test)]
#[path = "lower/media_dynamic_tests.rs"]
mod media_dynamic_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lower_button_and_tone_evaluates_correctly() {
        let runtime = crate::lang::compile(
            "test_lower.ame",
            r#"
app LowerTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action act;
  bind is_disabled: Bool = true;
  view {
    Button("Submit", action: act, tone: destructive, size: large, disabled: is_disabled)
  }
}
"#,
        )
        .expect("compiles successfully");

        let tree = runtime.view_tree().expect("lowers to view tree");
        assert_eq!(tree.version, ViewTree::CURRENT_VERSION);
    }

    #[test]
    fn int_bindings_are_accepted_on_float_valued_controls() {
        let runtime = crate::lang::compile(
            "int_bindings.ame",
            r#"
app IntBindings {
  window { title: "Int Bindings" size: 800, 600 min_size: 400, 300 }
  bind step_val: Int = 2;
  bind slider_val: Int = 5;
  bind value_slider_val: Int = 3;
  bind knob_val: Int = 50;
  bind split_ratio: Int = 1;
  bind playhead: Int = 4;
  bind pinch_val: Int = 1;
  action on_change;
  view {
    VStack(spacing: 8) {
      Stepper(step_val, step: 1, min: 0, max: 10)
      Slider(slider_val, min: 0.0, max: 10.0, action: on_change)
      ValueSlider(value_slider_val, min: 0.0, max: 10.0, unit: "%", precision: 0, action: on_change)
      Knob(knob_val, min: 0.0, max: 100.0, action: on_change)
      SplitPane(Horizontal, split_ratio, action: on_change) {
        Text("Left")
        Text("Right")
      }
      Timeline(playhead, duration: 10.0, action: on_change)
      GestureSurface(pinch: pinch_val) {
        Text("Pan/Pinch")
      }
    }
  }
}
"#,
        )
        .expect("Int bindings on numeric controls must compile");

        let tree = runtime.view_tree().expect("Int bindings must lower");
        assert_eq!(tree.version, ViewTree::CURRENT_VERSION);
        assert_eq!(
            crate::lang::runtime_app::action_value_to_binding(
                &crate::event::ActionValue::Number(4.6),
                Some(AmeType::Int),
            ),
            Some(Value::Int(5))
        );
        assert_eq!(
            crate::lang::runtime_app::action_value_to_binding(
                &crate::event::ActionValue::Number(4.4),
                Some(AmeType::Int),
            ),
            Some(Value::Int(4))
        );
    }

    #[test]
    fn shared_host_action_serves_multiple_control_kinds() {
        let mut runtime = crate::lang::compile(
            "shared_host_action.ame",
            r#"
app SharedHostAction {
  window { title: "Shared Action" size: 640, 480 min_size: 320, 240 }
  bind flag: Bool = false;
  bind amount: Float = 2.0;
  action mixed_change;
  view {
    VStack(spacing: 8) {
      Checkbox("flag", flag, action: mixed_change)
      Slider(amount, min: 0.0, max: 10.0, action: mixed_change)
    }
  }
}
"#,
        )
        .expect("shared host action across Bool and Float controls must compile");

        runtime
            .invoke_action_with_context(
                "mixed_change",
                Some(crate::event::ActionValue::Checked(true)),
                None,
                crate::event::KeyModifiers::default(),
            )
            .expect("Bool payload accepted");
        runtime
            .invoke_action_with_context(
                "mixed_change",
                Some(crate::event::ActionValue::Number(3.5)),
                None,
                crate::event::KeyModifiers::default(),
            )
            .expect("Float payload accepted");
        assert!(
            runtime
                .invoke_action_with_context(
                    "mixed_change",
                    Some(crate::event::ActionValue::Text("bad".to_owned())),
                    None,
                    crate::event::KeyModifiers::default(),
                )
                .is_err(),
            "unrelated String payload must still be rejected"
        );
        assert!(
            runtime.invoke_action("mixed_change").is_err(),
            "untyped call must still be rejected"
        );

        let ts = runtime.typescript_declarations();
        assert!(ts.contains("mixed_change: boolean | number;"), "{ts}");
        let py = runtime.python_declarations();
        assert!(py.contains("mixed_change: bool | float"), "{py}");
    }
}
