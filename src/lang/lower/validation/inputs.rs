use super::*;

pub(super) fn validate_inputs(
    widget: &Widget,
    ctx: &mut WidgetValidationCtx<'_>,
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
            tooltip,
            ..
        } => {
            validate_template(label, ctx.state_types)?;
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!("button refers to unknown action `{action}`"));
            }
            tone.check(ctx.state_types, "Button tone")?;
            size.check(ctx.state_types, "Button size")?;
            if let Some(disabled) = disabled
                && check_expression(disabled, ctx.state_types)? != AmeType::Bool
            {
                return Err("Button disabled expression must have type Bool".to_owned());
            }
            if let Some(loading) = loading
                && check_expression(loading, ctx.state_types)? != AmeType::Bool
            {
                return Err("Button loading expression must have type Bool".to_owned());
            }
            if let Some(icon_name) = icon_name
                && check_expression(icon_name, ctx.state_types)? != AmeType::String
            {
                return Err("Button icon expression must have type String".to_owned());
            }
            if let Some(content) = content {
                validate_widget(content, ctx)?;
            }
            if let Some(tooltip) = tooltip.as_deref() {
                validate_template(tooltip, ctx.state_types)?;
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
                    ctx.state_types,
                    ctx.bindings,
                )?;
            }
            validate_widget(child, ctx)?;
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
            leading_icon,
            auto_focus: _,
            select_all_on_focus: _,
            borderless: _,
        } => {
            validate_template(placeholder, ctx.state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextField",
                ctx.state_types,
                ctx.bindings,
            )?;
            if !is_implicit_binding_action(action)
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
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
                    ctx.host_action_types,
                    ctx.state_types,
                    ctx.component_stack,
                )?;
            }
            if let Some(submit_action) = submit_action
                && !known_action(
                    submit_action,
                    ctx.actions,
                    ctx.host_actions,
                    ctx.state_types,
                )
            {
                return Err(format!(
                    "TextField refers to unknown submit action `{submit_action}`"
                ));
            }
            if let Some(invalid) = invalid
                && check_expression(invalid, ctx.state_types)? != AmeType::Bool
            {
                return Err("TextField invalid expression must have type Bool".to_owned());
            }
            if let Some(disabled) = disabled
                && check_expression(disabled, ctx.state_types)? != AmeType::Bool
            {
                return Err("TextField disabled expression must have type Bool".to_owned());
            }
            if let Some(icon_name) = leading_icon
                && !crate::icons::names().any(|known| known == icon_name)
            {
                return Err(format!("unknown Ame icon `{icon_name}`"));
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
            validate_template(placeholder, ctx.state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextArea",
                ctx.state_types,
                ctx.bindings,
            )?;
            if !(48..=4096).contains(height) {
                return Err("TextArea height must be between 48 and 4096 logical pixels".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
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
                    ctx.host_action_types,
                    ctx.state_types,
                    ctx.component_stack,
                )?;
            }
            if let Some(submit_action) = submit_action
                && !known_action(
                    submit_action,
                    ctx.actions,
                    ctx.host_actions,
                    ctx.state_types,
                )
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
            validate_control_value_path(
                binding,
                AmeType::Bool,
                "Checkbox",
                ctx.state_types,
                ctx.bindings,
            )?;
            validate_template(label, ctx.state_types)?;
            if let Some(expression) = mixed
                && check_expression(expression, ctx.state_types)? != AmeType::Bool
            {
                return Err("Checkbox `mixed` expression must be Bool".to_owned());
            }
            if let Some(disabled) = disabled
                && check_expression(disabled, ctx.state_types)? != AmeType::Bool
            {
                return Err("Checkbox disabled expression must have type Bool".to_owned());
            }
            if let Some(strikethrough) = strikethrough
                && check_expression(strikethrough, ctx.state_types)? != AmeType::Bool
            {
                return Err("Checkbox strikethrough expression must have type Bool".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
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
                    ctx.host_action_types,
                    ctx.state_types,
                    ctx.component_stack,
                )?;
            }
        }
        Widget::Switch {
            label,
            binding,
            action,
        } => {
            validate_control_value_path(
                binding,
                AmeType::Bool,
                "Switch",
                ctx.state_types,
                ctx.bindings,
            )?;
            validate_template(label, ctx.state_types)?;
            if !is_implicit_binding_action(action)
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
            {
                return Err(format!("Switch requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(
                    action,
                    AmeType::Bool,
                    "Switch",
                    ctx.host_action_types,
                    ctx.state_types,
                    ctx.component_stack,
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
                ctx.state_types,
                ctx.bindings,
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
                validate_template(label, ctx.state_types)?;
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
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
            validate_control_value_path(
                binding,
                AmeType::Int,
                "Rating",
                ctx.state_types,
                ctx.bindings,
            )?;
            if !(1..=10).contains(max) {
                return Err("Rating max must be between 1 and 10".to_owned());
            }
            if !is_implicit_binding_action(action)
                && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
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
                    ctx.host_action_types,
                    ctx.state_types,
                    ctx.component_stack,
                )?;
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}
