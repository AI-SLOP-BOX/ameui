use super::*;

pub(super) fn validate_input_control(
    widget: &Widget,
    context: &mut ValidationContext<'_>,
) -> Result<(), String> {
    match widget {
        Widget::TextField {
            binding,
            action,
            submit_action,
            invalid,
            placeholder,
            prefix,
            suffix,
            ..
        } => {
            validate_template(placeholder, context.state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextField",
                context.state_types,
                context.bindings,
            )?;
            validate_change_action(action, "TextField", AmeType::String, context)?;
            if prefix
                .as_ref()
                .is_some_and(|text| text.is_empty() || text.chars().count() > 128)
                || suffix
                    .as_ref()
                    .is_some_and(|text| text.is_empty() || text.chars().count() > 128)
            {
                return Err("TextField prefix and suffix must contain 1–128 characters".to_owned());
            }
            if let Some(submit_action) = submit_action
                && !context.actions.contains_key(submit_action)
            {
                return Err(format!(
                    "TextField refers to unknown submit action `{submit_action}`"
                ));
            }
            if let Some(invalid) = invalid
                && check_expression(invalid, context.state_types)? != AmeType::Bool
            {
                return Err("TextField invalid expression must have type Bool".to_owned());
            }
        }
        Widget::TextArea {
            binding,
            action,
            submit_action,
            height,
            placeholder,
        } => {
            validate_template(placeholder, context.state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextArea",
                context.state_types,
                context.bindings,
            )?;
            if *height == 0 || *height > 16_384 {
                return Err("TextArea height must be between 1 and 16384 logical pixels".to_owned());
            }
            validate_change_action(action, "TextArea", AmeType::String, context)?;
            if let Some(submit_action) = submit_action
                && !context.actions.contains_key(submit_action)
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
        } => {
            validate_toggle_binding(binding, AmeType::Bool, "Checkbox", action, context)?;
            validate_template(label, context.state_types)?;
            if let Some(expression) = mixed
                && check_expression(expression, context.state_types)? != AmeType::Bool
            {
                return Err("Checkbox `mixed` expression must be Bool".to_owned());
            }
            validate_toggle_action(action, binding, "Checkbox", AmeType::Bool, context)?;
        }
        Widget::Switch {
            binding,
            action,
            disabled,
        } => {
            validate_toggle_binding(binding, AmeType::Bool, "Switch", action, context)?;
            validate_toggle_action(action, binding, "Switch", AmeType::Bool, context)?;
            if let Some(disabled) = disabled
                && check_expression(disabled, context.state_types)? != AmeType::Bool
            {
                return Err("Switch `disabled` expression must have type Bool".to_owned());
            }
        }
        _ => {
            return Err(
                "expected a text, checkbox, or switch control during validation".to_owned(),
            );
        }
    }
    Ok(())
}

fn validate_toggle_binding(
    binding: &str,
    expected: AmeType,
    control: &str,
    action: &str,
    context: &ValidationContext<'_>,
) -> Result<(), String> {
    if context.state_types.get(binding) != Some(&expected) {
        return validate_control_value_path(
            binding,
            expected,
            control,
            context.state_types,
            context.bindings,
        )
        .map_err(Into::into);
    }

    // `bind` is for values owned by the host. A local `state` is also a valid
    // toggle source when its local action actually updates that same state.
    let writes_local_state = context.actions.get(action).is_some_and(|assignments| {
        assignments
            .iter()
            .any(|assignment| assignment.name == binding)
    });
    if context.bindings.contains(binding) || binding.contains('.') || writes_local_state {
        Ok(())
    } else {
        Err(format!(
            "{control} requires an app-level `bind`, a field in ForEach, or a local action that updates state `{binding}`"
        ))
    }
}

fn validate_toggle_action(
    action: &str,
    binding: &str,
    control: &str,
    value_type: AmeType,
    context: &mut ValidationContext<'_>,
) -> Result<(), String> {
    if is_implicit_binding_action(action) || context.host_actions.contains(action) {
        return validate_change_action(action, control, value_type, context);
    }
    let updates_binding = context.actions.get(action).is_some_and(|assignments| {
        assignments
            .iter()
            .any(|assignment| assignment.name == binding)
    });
    if updates_binding {
        Ok(())
    } else {
        Err(format!(
            "{control} action `{action}` must be a declared host action or update `{binding}`"
        ))
    }
}

fn validate_change_action(
    action: &str,
    control: &str,
    value_type: AmeType,
    context: &mut ValidationContext<'_>,
) -> Result<(), String> {
    if !is_implicit_binding_action(action) && !context.host_actions.contains(action) {
        return Err(format!(
            "{control} requires a declared host action `{action}`"
        ));
    }
    if !is_implicit_binding_action(action) {
        register_host_action_type(action, value_type, context.host_action_types)?;
    }
    Ok(())
}
