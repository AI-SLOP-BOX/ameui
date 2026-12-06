// Keep the shared validation context explicit at this module boundary.
#![allow(clippy::too_many_arguments)]

use super::*;

#[path = "knob_args.rs"]
mod knob_args;

/// Clamp the value fed to a lowered `View::Slider`.
///
/// A stale config value or a host write mid-animation can hand a host-owned
/// `Float` binding a value outside `[min, max]` (or a non-finite value). Lowering
/// must sanitize that value instead of letting the whole tree fail validation;
/// the binding itself is intentionally left untouched so the host still sees
/// the value it wrote. Non-finite values fall back to the range midpoint,
/// computed in `f64` so wide `f32` bounds cannot overflow.
pub(crate) fn clamp_slider_value(value: f64, min: f64, max: f64) -> f32 {
    let (lo, hi) = (min.min(max) as f32, min.max(max) as f32);
    if !lo.is_finite() || !hi.is_finite() {
        return if lo.is_finite() { lo } else { 0.0 };
    }
    let value = value as f32;
    if !value.is_finite() {
        let mid = ((f64::from(lo) + f64::from(hi)) * 0.5) as f32;
        return if mid.is_finite() { mid.clamp(lo, hi) } else { lo };
    }
    value.clamp(lo, hi)
}

pub(super) fn validate_pickers(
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
    match widget {
        Widget::Stepper {
            binding,
            step,
            min,
            max,
            ..
        } => {
            match state_types.get(binding) {
                Some(AmeType::Float) => {}
                Some(other) => {
                    return Err(format!(
                        "Stepper binding `{binding}` must be Float, got {other:?}"
                    ));
                }
                None if bindings.contains(binding) => {}
                None => return Err(format!("unknown Stepper binding `{binding}`")),
            }
            if *step <= 0.0 || !step.is_finite() {
                return Err("Stepper step must be a positive number".to_owned());
            }
            if !min.is_finite() || !max.is_finite() || min > max {
                return Err("Stepper bounds must be finite with min <= max".to_owned());
            }
        }
        Widget::ColorPicker { binding, .. } => match state_types.get(binding) {
            Some(AmeType::String) => {}
            Some(other) => {
                return Err(format!(
                    "ColorPicker binding `{binding}` must be String, got {other:?}"
                ));
            }
            None if bindings.contains(binding) => {}
            None => {
                return Err(format!("unknown ColorPicker binding `{binding}`"));
            }
        },
        Widget::Slider {
            binding,
            min,
            max,
            action,
            disabled,
            ..
        } => {
            validate_control_value_path(binding, AmeType::Float, "Slider", state_types, bindings)?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err("Slider bounds must be finite f32 values with min < max".to_owned());
            }
            if let Some(disabled) = disabled
                && check_expression(disabled, state_types)? != AmeType::Bool
            {
                return Err("Slider disabled expression must have type Bool".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!("Slider requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::Float, "Slider", host_action_types, state_types, component_stack)?;
            }
        }
        Widget::ValueSlider {
            binding,
            min,
            max,
            unit,
            precision,
            action,
        } => {
            validate_control_value_path(
                binding,
                AmeType::Float,
                "ValueSlider",
                state_types,
                bindings,
            )?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err(
                    "ValueSlider bounds must be finite f32 values with min < max".to_owned(),
                );
            }
            if unit.chars().count() > 16 || *precision > 3 {
                return Err("ValueSlider unit or precision is invalid".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!(
                    "ValueSlider requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(
                    action,
                    AmeType::Float,
                    "ValueSlider",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
        }
        Widget::DragValue {
            binding,
            min,
            max,
            action,
            compact,
            fine_step,
            default,
            precision,
            ..
        } => {
            validate_control_value_path(
                binding,
                AmeType::Float,
                "DragValue",
                state_types,
                bindings,
            )?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err("DragValue bounds must be finite f32 values with min < max".to_owned());
            }
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!("DragValue requires a declared action `{action}`"));
            }
            // REQ-542: reject malformed compact-mode options with an honest
            // diagnostic instead of silently ignoring them at lowering time.
            if let Some(compact) = compact
                && check_expression(compact, state_types)? != AmeType::Bool
            {
                return Err("DragValue compact expression must be Bool".to_owned());
            }
            for (name, expression) in [
                ("fine_step", fine_step.as_ref()),
                ("default", default.as_ref()),
            ] {
                if let Some(expression) = expression
                    && !matches!(
                        check_expression(expression, state_types)?,
                        AmeType::Float | AmeType::Int
                    )
                {
                    return Err(format!("DragValue {name} expression must be numeric"));
                }
            }
            if let Some(precision) = precision
                && check_expression(precision, state_types)? != AmeType::Int
            {
                return Err("DragValue precision expression must be Int 0..=6".to_owned());
            }
            register_host_action_type(action, AmeType::Float, "DragValue", host_action_types, state_types, component_stack)?;
        }
        Widget::Knob { .. } => knob_args::validate_knob(
            widget,
            state_types,
            actions,
            host_actions,
            host_action_types,
            bindings,
            component_stack,
        )?,
        Widget::NodeGraph {
            nodes,
            on_move,
            on_connect,
        } => {
            validate_control_value_path(
                nodes,
                AmeType::ListRecord,
                "NodeGraph",
                state_types,
                bindings,
            )?;
            for action in [on_move, on_connect] {
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!("NodeGraph requires a declared action `{action}`"));
                }
            }
        }
        Widget::Vec2Pad {
            x_binding,
            y_binding,
            action,
            ..
        }
        | Widget::ColorWheel {
            x_binding,
            y_binding,
            action,
            ..
        } => {
            validate_control_value_path(
                x_binding,
                AmeType::Float,
                "Vec2Pad",
                state_types,
                bindings,
            )?;
            validate_control_value_path(
                y_binding,
                AmeType::Float,
                "Vec2Pad",
                state_types,
                bindings,
            )?;
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!("2D widget requires a declared action `{action}`"));
            }
            register_host_action_type(action, AmeType::Float, "Vec2Pad", host_action_types, state_types, component_stack)?;
        }
        Widget::UnitPicker {
            value_binding,
            unit_binding,
            min,
            max,
            value_action,
            unit_action,
            options,
        } => {
            validate_control_value_path(
                value_binding,
                AmeType::Float,
                "UnitPicker value",
                state_types,
                bindings,
            )?;
            validate_control_value_path(
                unit_binding,
                AmeType::String,
                "UnitPicker unit",
                state_types,
                bindings,
            )?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err("UnitPicker bounds must be finite f32 values with min < max".to_owned());
            }
            if !known_action(value_action, actions, host_actions, state_types) {
                return Err(format!(
                    "UnitPicker requires a declared value action `{value_action}`"
                ));
            }
            if !known_action(unit_action, actions, host_actions, state_types) {
                return Err(format!(
                    "UnitPicker requires a declared unit action `{unit_action}`"
                ));
            }
            register_host_action_type(
                value_action,
                AmeType::Float,
                "UnitPicker",
                host_action_types,
                state_types,
                component_stack,
            )?;
            register_host_action_type(
                unit_action,
                AmeType::String,
                "UnitPicker",
                host_action_types,
                state_types,
                component_stack,
            )?;
            if options.is_empty() || options.len() > 64 {
                return Err("UnitPicker must contain 1–64 unit options".to_owned());
            }
            if options
                .iter()
                .any(|option| option.label.trim().is_empty() || option.label.chars().count() > 1024)
            {
                return Err("UnitPicker labels must contain 1–1024 characters".to_owned());
            }
            for option in options {
                validate_template(&option.label, state_types)?;
            }
        }
        Widget::ColorSwatches { binding, colors } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "ColorSwatches",
                state_types,
                bindings,
            )?;
            if colors.is_empty() || colors.len() > 32 {
                return Err("ColorSwatches must contain 1–32 colors".to_owned());
            }
            let mut seen = HashSet::new();
            for color in colors {
                let Some(hex) = color.strip_prefix('#') else {
                    return Err("ColorSwatches colors must use #RRGGBB".to_owned());
                };
                if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return Err("ColorSwatches colors must use #RRGGBB".to_owned());
                }
                if !seen.insert(color.to_ascii_uppercase()) {
                    return Err("ColorSwatches cannot contain duplicate colors".to_owned());
                }
            }
        }
        Widget::ShortcutEditor {
            category_binding,
            search_binding,
            reset_action,
            import_action,
            export_action,
            categories,
        } => {
            validate_control_value_path(
                category_binding,
                AmeType::String,
                "ShortcutEditor category",
                state_types,
                bindings,
            )?;
            validate_control_value_path(
                search_binding,
                AmeType::String,
                "ShortcutEditor search",
                state_types,
                bindings,
            )?;
            for action in [reset_action, import_action, export_action] {
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!(
                        "ShortcutEditor requires declared action `{action}`"
                    ));
                }
            }
            if categories.is_empty() || categories.len() > 64 {
                return Err("ShortcutEditor must contain 1–64 categories".to_owned());
            }
            let mut category_ids = HashSet::new();
            let mut binding_ids = HashSet::new();
            for category in categories {
                if category.id == "all"
                    || category.label.trim().is_empty()
                    || !category_ids.insert(&category.id)
                    || category.groups.is_empty()
                {
                    return Err("ShortcutEditor category metadata is invalid".to_owned());
                }
                for group in &category.groups {
                    if group.title.trim().is_empty() || group.bindings.is_empty() {
                        return Err(
                            "ShortcutEditor groups need a title and at least one keybinding"
                                .to_owned(),
                        );
                    }
                    for item in &group.bindings {
                        if item.id.trim().is_empty()
                            || item.label.trim().is_empty()
                            || !binding_ids.insert(&item.id)
                        {
                            return Err("ShortcutEditor keybinding metadata is invalid".to_owned());
                        }
                        validate_control_value_path(
                            &item.binding,
                            AmeType::String,
                            "ShortcutEditor keybinding",
                            state_types,
                            bindings,
                        )?;
                        if !known_action(&item.record_action, actions, host_actions, state_types) {
                            return Err(format!(
                                "ShortcutEditor requires declared recording action `{}`",
                                item.record_action
                            ));
                        }
                    }
                }
            }
        }
        Widget::AdaptiveLabel {
            full_label,
            compact_label,
            breakpoint,
        } => {
            if full_label.trim().is_empty()
                || compact_label.trim().is_empty()
                || full_label.chars().count() > 256
                || compact_label.chars().count() > 256
            {
                return Err("AdaptiveLabel labels must contain 1–256 characters".to_owned());
            }
            if !(96..=2048).contains(breakpoint) {
                return Err("AdaptiveLabel breakpoint must be between 96 and 2048".to_owned());
            }
        }
        Widget::Tabs {
            binding,
            action,
            keep_alive: _,
            tabs,
        } => {
            validate_control_value_path(binding, AmeType::String, "Tabs", state_types, bindings)?;
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!("Tabs requires a declared action `{action}`"));
            }
            register_host_action_type(action, AmeType::String, "Tabs", host_action_types, state_types, component_stack)?;
            for tab in tabs {
                validate_template(&tab.label, state_types)?;
                validate_widget(
                    &tab.content,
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
        }
        Widget::Select {
            binding,
            action,
            options,
            searchable: _,
            disabled,
        } => {
            validate_control_value_path(binding, AmeType::String, "Select", state_types, bindings)?;
            for option in options {
                validate_template(&option.label, state_types)?;
            }
            if let Some(disabled) = disabled
                && check_expression(disabled, state_types)? != AmeType::Bool
            {
                return Err("Select disabled expression must have type Bool".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!("Select requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::String, "Select", host_action_types, state_types, component_stack)?;
            }
            if options
                .iter()
                .any(|option| option.label.trim().is_empty() || option.label.chars().count() > 1024)
            {
                return Err("Select option labels must contain 1–1024 characters".to_owned());
            }
        }
        Widget::CurveEditor { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "CurveEditor",
                state_types,
                bindings,
            )?;
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!("CurveEditor requires a declared action `{action}`"));
            }
            register_host_action_type(action, AmeType::String, "CurveEditor", host_action_types, state_types, component_stack)?;
        }
        Widget::GradientPicker { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "GradientPicker",
                state_types,
                bindings,
            )?;
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!(
                    "GradientPicker requires a declared action `{action}`"
                ));
            }
            register_host_action_type(
                action,
                AmeType::String,
                "GradientPicker",
                host_action_types,
                state_types,
                component_stack,
            )?;
        }
        Widget::FontPicker { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "FontPicker",
                state_types,
                bindings,
            )?;
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!("FontPicker requires a declared action `{action}`"));
            }
            register_host_action_type(action, AmeType::String, "FontPicker", host_action_types, state_types, component_stack)?;
        }
        Widget::Diff { old, new, mode: _ } => match (old, new) {
            (DiffSource::Template(old), DiffSource::Template(new)) => {
                validate_template(old, state_types)?;
                validate_template(new, state_types)?;
            }
            (DiffSource::Expression(old), DiffSource::Expression(new)) => {
                for expression in [old, new] {
                    if check_expression(expression, state_types)? == AmeType::ListRecord {
                        return Err("Diff expressions must produce scalar values".to_owned());
                    }
                }
            }
            _ => {
                return Err("Diff sides must both be templates or both be expressions".to_owned());
            }
        },
        Widget::CommandPalette {
            commands,
            action,
            placeholder,
        } => {
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!(
                    "CommandPalette requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(
                action,
                AmeType::String,
                "CommandPalette",
                host_action_types,
                state_types,
                component_stack,
            )?;
            if commands.is_empty() || commands.len() > 1024 {
                return Err("CommandPalette must contain between 1 and 1024 commands".to_owned());
            }
            let mut ids = HashSet::new();
            for command in commands {
                if command.id.trim().is_empty() || command.id.chars().count() > 256 {
                    return Err(format!(
                        "Command `{}` IDs must contain 1–256 characters",
                        command.id
                    ));
                }
                if command.label.trim().is_empty() || command.label.chars().count() > 1024 {
                    return Err(format!(
                        "Command `{}` labels must contain 1–1024 characters",
                        command.id
                    ));
                }
                if command
                    .hint
                    .as_ref()
                    .is_some_and(|hint| hint.trim().is_empty() || hint.chars().count() > 256)
                {
                    return Err(format!(
                        "Command `{}` hints must contain 1–256 characters",
                        command.id
                    ));
                }
                if !ids.insert(command.id.clone()) {
                    return Err(format!(
                        "CommandPalette has a duplicate command ID `{}`",
                        command.id
                    ));
                }
            }
            if let Some(placeholder) = placeholder
                && placeholder.chars().count() > 256
            {
                return Err(
                    "CommandPalette placeholders must contain at most 256 characters".to_owned(),
                );
            }
        }

        _ => return Ok(false),
    }
    Ok(true)
}

/// Returns true when `css` uses CSS's `#RRGGBB <pos>%` stop order instead of
/// the DSL's canonical `<pos>% #RRGGBB` order.
fn is_ambiguous_gradient_css(css: &str) -> bool {
    // A string the canonical parser accepts needs no diagnosis.
    if crate::view::parse_gradient_css(css).is_some() {
        return false;
    }
    let Some(inner) = css
        .trim()
        .strip_prefix("linear-gradient(")
        .and_then(|text| text.strip_suffix(')'))
    else {
        return false;
    };
    let Some((angle, stops_text)) = inner.split_once(',') else {
        return false;
    };
    if !angle.trim().ends_with("deg") {
        return false;
    }
    stops_text.split(',').any(|stop| {
        let mut fields = stop.trim().split_whitespace();
        let (Some(color), Some(position), None) = (fields.next(), fields.next(), fields.next())
        else {
            return false;
        };
        let color_is_hex = color.starts_with('#')
            && (color.len() == 7 || color.len() == 9)
            && color.bytes().skip(1).all(|byte| byte.is_ascii_hexdigit());
        let position_is_percent = position
            .strip_suffix('%')
            .is_some_and(|value| value.trim().parse::<f32>().is_ok());
        color_is_hex && position_is_percent
    })
}

/// REQ-471: a static `state`/`bind` initializer handed to a `GradientPicker`
/// must be diagnosed at check time when it uses the ambiguous CSS-like
/// `#RRGGBB <pos>%` stop order, instead of failing later during headless
/// layout. Canonical `linear-gradient(<angle>deg, <pos>% #RRGGBB, ...)` values
/// (and non-gradient strings) are left untouched.
pub(crate) fn validate_gradient_picker_literals(
    widget: &Widget,
    states: &HashMap<String, Value>,
) -> Result<(), String> {
    if let Widget::GradientPicker { binding, .. } = widget
        && let Some(Value::String(css)) = states.get(binding)
        && is_ambiguous_gradient_css(css)
    {
        return Err(format!(
            "GradientPicker binding `{binding}` uses ambiguous CSS-style stop order in `{css}`; expected `linear-gradient(<angle>deg, <pos>% #RRGGBB, ...)`, e.g. `linear-gradient(90deg, 0% #ff0000, 100% #0000ff)`"
        ));
    }
    for child in crate::lang::parser::validation_children(widget) {
        validate_gradient_picker_literals(child, states)?;
    }
    Ok(())
}

/// REQ-491: recognize the tempting but wrong semicolon-separated shorthand
/// `x,y;x,y;...` for curve points. The canonical binding is a JSON array of
/// pairs; semicolon pairs parse as neither JSON nor a number and would
/// otherwise only be rejected when the view tree is first lowered.
fn is_semicolon_curve_literal(text: &str) -> bool {
    let mut segments = text.trim().split(';');
    let Some(first) = segments.next() else {
        return false;
    };
    let mut count = 0usize;
    let mut all_pairs = true;
    for segment in std::iter::once(first).chain(segments) {
        count += 1;
        let Some((x, y)) = segment.trim().split_once(',') else {
            all_pairs = false;
            break;
        };
        if x.trim().parse::<f64>().is_err() || y.trim().parse::<f64>().is_err() {
            all_pairs = false;
            break;
        }
    }
    count >= 2 && all_pairs
}

/// REQ-491: a static `state`/`bind` initializer handed to a `CurveEditor` must
/// be diagnosed at check time when it uses the semicolon-separated
/// `x,y;x,y;...` shorthand, instead of failing later when the view tree is
/// lowered. Canonical `[[x, y], ...]` JSON (and non-curve strings) are left
/// untouched.
pub(crate) fn validate_curve_editor_literals(
    widget: &Widget,
    states: &HashMap<String, Value>,
) -> Result<(), String> {
    if let Widget::CurveEditor { binding, .. } = widget
        && let Some(Value::String(points)) = states.get(binding)
        && crate::view::parse_curve_json(points).is_none()
        && is_semicolon_curve_literal(points)
    {
        return Err(format!(
            "CurveEditor binding `{binding}` uses semicolon-separated `x,y;x,y;...` points in `{points}`; expected canonical [[x, y], ...] JSON, e.g. [[0,0],[0.3,0.9],[0.7,0.1],[1,1]]"
        ));
    }
    for child in crate::lang::parser::validation_children(widget) {
        validate_curve_editor_literals(child, states)?;
    }
    Ok(())
}
