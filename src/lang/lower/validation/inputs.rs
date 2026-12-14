// Keep the shared validation context explicit at this module boundary.
#![allow(clippy::too_many_arguments)]

use super::*;

pub(super) fn validate_inputs(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, Vec<AmeType>>,
    bindings: &HashSet<String>,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<bool, String> {
    match widget {
        Widget::Button {
            label,
            action,
            tone,
            size,
            disabled,
            loading,
            icon_name,
            content,
            ..
        } => {
            validate_template(label, state_types)?;
            if !known_action(action, actions, host_actions, state_types) {
                return Err(format!("button refers to unknown action `{action}`"));
            }
            tone.check(state_types, "Button tone")?;
            size.check(state_types, "Button size")?;
            if let Some(disabled) = disabled
                && check_expression(disabled, state_types)? != AmeType::Bool
            {
                return Err("Button disabled expression must have type Bool".to_owned());
            }
            if let Some(loading) = loading
                && check_expression(loading, state_types)? != AmeType::Bool
            {
                return Err("Button loading expression must have type Bool".to_owned());
            }
            if let Some(icon_name) = icon_name
                && check_expression(icon_name, state_types)? != AmeType::String
            {
                return Err("Button icon expression must have type String".to_owned());
            }
            if let Some(content) = content {
                validate_widget(
                    content,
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
        Widget::FormField {
            error_binding,
            child,
            ..
        } => {
            if let Some(binding) = error_binding {
                validate_control_value_path(
                    binding,
                    AmeType::String,
                    "FormField error",
                    state_types,
                    bindings,
                )?;
            }
            validate_widget(
                child,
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
        Widget::TextField {
            binding,
            action,
            submit_action,
            invalid,
            placeholder,
            password: _,
            allow_reveal: _,
            secure: _,
            debounce_ms: _,
            disabled,
            read_only: _,
            select_stem: _,
        } => {
            validate_template(placeholder, state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextField",
                state_types,
                bindings,
            )?;
            if !is_implicit_binding_action(action)
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!(
                    "TextField requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(
                    action,
                    AmeType::String,
                    "TextField",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
            if let Some(submit_action) = submit_action
                && !known_action(submit_action, actions, host_actions, state_types)
            {
                return Err(format!(
                    "TextField refers to unknown submit action `{submit_action}`"
                ));
            }
            if let Some(invalid) = invalid
                && check_expression(invalid, state_types)? != AmeType::Bool
            {
                return Err("TextField invalid expression must have type Bool".to_owned());
            }
            if let Some(disabled) = disabled
                && check_expression(disabled, state_types)? != AmeType::Bool
            {
                return Err("TextField disabled expression must have type Bool".to_owned());
            }
        }
        Widget::TextArea {
            binding,
            action,
            submit_action,
            height,
            placeholder,
            read_only: _,
        } => {
            validate_template(placeholder, state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextArea",
                state_types,
                bindings,
            )?;
            if *height == 0 || *height > 16_384 {
                return Err("TextArea height must be between 1 and 16384 logical pixels".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!(
                    "TextArea requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(
                    action,
                    AmeType::String,
                    "TextArea",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
            if let Some(submit_action) = submit_action
                && !known_action(submit_action, actions, host_actions, state_types)
            {
                return Err(format!(
                    "TextArea refers to unknown submit action `{submit_action}`"
                ));
            }
        }
        Widget::Checkbox {
            label,
            binding,
            mixed,
            action,
            disabled,
            strikethrough,
        } => {
            validate_control_value_path(binding, AmeType::Bool, "Checkbox", state_types, bindings)?;
            validate_template(label, state_types)?;
            if let Some(expression) = mixed
                && check_expression(expression, state_types)? != AmeType::Bool
            {
                return Err("Checkbox `mixed` expression must be Bool".to_owned());
            }
            if let Some(disabled) = disabled
                && check_expression(disabled, state_types)? != AmeType::Bool
            {
                return Err("Checkbox disabled expression must have type Bool".to_owned());
            }
            if let Some(strikethrough) = strikethrough
                && check_expression(strikethrough, state_types)? != AmeType::Bool
            {
                return Err("Checkbox strikethrough expression must have type Bool".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!(
                    "Checkbox requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(
                    action,
                    AmeType::Bool,
                    "Checkbox",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
        }
        Widget::Switch {
            label,
            binding,
            action,
        } => {
            validate_control_value_path(binding, AmeType::Bool, "Switch", state_types, bindings)?;
            validate_template(label, state_types)?;
            if !is_implicit_binding_action(action)
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!("Switch requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(
                    action,
                    AmeType::Bool,
                    "Switch",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
        }
        Widget::RadioGroup {
            binding,
            action,
            options,
        } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "RadioGroup",
                state_types,
                bindings,
            )?;
            if options.is_empty() {
                return Err("RadioGroup requires at least one Radio".to_owned());
            }
            let mut seen = HashSet::new();
            for (id, label) in options {
                if id.is_empty() || !seen.insert(id.as_str()) {
                    return Err(format!(
                        "RadioGroup has an empty or repeated radio id `{id}`"
                    ));
                }
                validate_template(label, state_types)?;
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!(
                    "RadioGroup requires a declared host action `{action}`"
                ));
            }
        }
        Widget::Rating {
            binding,
            max,
            action,
        } => {
            validate_control_value_path(binding, AmeType::Int, "Rating", state_types, bindings)?;
            if !(1..=10).contains(max) {
                return Err("Rating max must be between 1 and 10".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, actions, host_actions, state_types)
            {
                return Err(format!("Rating requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                // Rating is rendered as ordinary star buttons whose established
                // action payload is text; only the implicit binding bridge parses
                // that payload back into the Int state value.
                register_host_action_type(
                    action,
                    AmeType::String,
                    "Rating",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}
