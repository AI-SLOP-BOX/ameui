// Keep the shared validation context explicit at this module boundary.
#![allow(clippy::too_many_arguments)]

use super::*;

pub(super) fn validate_text_display(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    _host_action_types: &mut HashMap<String, (AmeType, &'static str)>,
    _bindings: &HashSet<String>,
    _components: &HashMap<String, Component>,
    _component_stack: &mut Vec<String>,
    _records: &HashMap<String, HashMap<String, AmeType>>,
    _collection_types: &HashMap<String, String>,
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
                validate_template(label, state_types)?;
                if let Some(expression) = selected
                    && check_expression(expression, state_types)? != AmeType::Bool
                {
                    return Err("Chip selected expression must have type Bool".to_owned());
                }
                if let Some(action) = on_select
                    && !actions.contains_key(action)
                    && !host_actions.contains(action)
                {
                    return Err(format!("Chip refers to unknown action `{action}`"));
                }
                if selected.is_some() && on_select.is_none() {
                    return Err("Chip `selected:` requires an `action:`".to_owned());
                }
                if let Some(action) = on_close {
                    if !actions.contains_key(action) && !host_actions.contains(action) {
                        return Err(format!("Chip on_close refers to unknown action `{action}`"));
                    }
                } else if *closable {
                    return Err("Chip `closable: true` requires an `on_close:` action".to_owned());
                }
            }
            WidgetMisc::Avatar { label, image, size } => {
                validate_template(label, state_types)?;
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
            validate_template(template, state_types)?;
        }
        Widget::SelectableTextExpression(expression) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("SelectableText expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextExpression(expression) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextExpressionSecondary(expression) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextExpressionAccent(expression) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
        }
        Widget::TextSecondary(template) => {
            validate_template(template, state_types)?;
        }
        Widget::TextAccent(template) => {
            validate_template(template, state_types)?;
        }
        Widget::TextSecondarySized(template, size) | Widget::TextAccentSized(template, size) => {
            validate_template(template, state_types)?;
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::TextExpressionSecondarySized(expression, size)
        | Widget::TextExpressionAccentSized(expression, size) => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::TextExpressionSized { expression, size } => {
            if check_expression(expression, state_types)? == AmeType::ListRecord {
                return Err("Text expression must produce a scalar value".to_owned());
            }
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }
        Widget::TextSized { template, size } => {
            validate_template(template, state_types)?;
            if !(1..=512).contains(size) {
                return Err("text size must be between 1 and 512 logical pixels".to_owned());
            }
        }

        _ => return Ok(false),
    }
    Ok(true)
}
