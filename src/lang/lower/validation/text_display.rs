use super::*;

pub(super) fn validate_text_display(
    widget: &Widget,
    ctx: &mut WidgetValidationCtx<'_>,
) -> Result<bool, String> {
    match widget {
        Widget::Misc(misc) => match misc.as_ref() {
            WidgetMisc::Chip {
                label,
                selected,
                closable,
                on_select,
                on_close,
            } => {
                validate_template(label, ctx.state_types)?;
                if let Some(expression) = selected
                    && check_expression(expression, ctx.state_types)? != AmeType::Bool
                {
                    return Err("Chip selected expression must have type Bool".to_owned());
                }
                if let Some(action) = on_select
                    && !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types)
                {
                    return Err(format!("Chip refers to unknown action `{action}`"));
                }
                if selected.is_some() && on_select.is_none() {
                    return Err("Chip `selected:` requires an `action:`".to_owned());
                }
                if let Some(action) = on_close {
                    if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                        return Err(format!("Chip on_close refers to unknown action `{action}`"));
                    }
                } else if *closable {
                    return Err("Chip `closable: true` requires an `on_close:` action".to_owned());
                }
            }
            WidgetMisc::Avatar { label, image, size } => {
                validate_template(label, ctx.state_types)?;
                if !(8..=256).contains(size) {
                    return Err("Avatar size must be between 8 and 256 logical pixels".to_owned());
                }
                if let Some(source) = image
                    && source.trim().is_empty()
                {
                    return Err("Avatar image source cannot be empty".to_owned());
                }
            }
            _ => return Ok(true),
        },
        Widget::Text(template)
        | Widget::Badge { template, .. }
        | Widget::SelectableText(template)
        | Widget::Markdown(template)
        | Widget::Title(template)
        | Widget::Caption(template) => {
            validate_template(template, ctx.state_types)?;
        }
        Widget::SelectableTextExpression(expression) => {
            if matches!(
                check_expression(expression, ctx.state_types)?,
                AmeType::ListRecord | AmeType::Record(_)
            ) {
                return Err("SelectableText expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextExpression(expression) => {
            if matches!(
                check_expression(expression, ctx.state_types)?,
                AmeType::ListRecord | AmeType::Record(_)
            ) {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextExpressionSecondary(expression) => {
            if matches!(
                check_expression(expression, ctx.state_types)?,
                AmeType::ListRecord | AmeType::Record(_)
            ) {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextExpressionAccent(expression) => {
            if matches!(
                check_expression(expression, ctx.state_types)?,
                AmeType::ListRecord | AmeType::Record(_)
            ) {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextSecondary(template) => {
            validate_template(template, ctx.state_types)?;
        }
        Widget::TextAccent(template) => {
            validate_template(template, ctx.state_types)?;
        }
        Widget::TextSecondarySized(template, size) | Widget::TextAccentSized(template, size) => {
            validate_template(template, ctx.state_types)?;
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::TextExpressionSecondarySized(expression, size)
        | Widget::TextExpressionAccentSized(expression, size) => {
            if matches!(
                check_expression(expression, ctx.state_types)?,
                AmeType::ListRecord | AmeType::Record(_)
            ) {
                return Err("Text expression must produce a scalar value".to_owned());
            }
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::TextExpressionSized { expression, size } => {
            if matches!(
                check_expression(expression, ctx.state_types)?,
                AmeType::ListRecord | AmeType::Record(_)
            ) {
                return Err("Text expression must produce a scalar value".to_owned());
            }
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::TextSized { template, size } => {
            validate_template(template, ctx.state_types)?;
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }

        _ => return Ok(false),
    }
    Ok(true)
}
