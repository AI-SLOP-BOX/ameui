use super::*;

pub(super) fn validate_dynamic(
    widget: &Widget,
    ctx: &mut WidgetValidationCtx<'_>,
) -> Result<bool, String> {
    match widget {
        Widget::If {
            condition,
            then_widget,
            else_widget,
        } => {
            if check_expression(condition, ctx.state_types)? != AmeType::Bool {
                return Err("If condition must evaluate to Bool".to_owned());
            }
            validate_widget(then_widget, ctx)?;
            if let Some(widget) = else_widget {
                validate_widget(widget, ctx)?;
            }
        }
        Widget::Responsive {
            narrow,
            regular,
            wide,
            ..
        } => {
            validate_widget(narrow, ctx)?;
            if let Some(regular) = regular.as_deref() {
                validate_widget(regular, ctx)?;
            }
            validate_widget(wide, ctx)?;
        }

        _ => return Ok(false),
    }
    Ok(true)
}
