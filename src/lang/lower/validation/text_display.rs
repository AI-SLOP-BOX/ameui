// Keep the shared validation context explicit at this module boundary.
#![allow(clippy::too_many_arguments)]

use super::*;

pub(super) fn validate_text_display(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    _actions: &HashMap<String, Vec<ActionStatement>>,
    _host_actions: &HashSet<String>,
    _host_action_types: &mut HashMap<String, (AmeType, &'static str)>,
    _bindings: &HashSet<String>,
    _components: &HashMap<String, Component>,
    _component_stack: &mut Vec<String>,
    _records: &HashMap<String, HashMap<String, AmeType>>,
    _collection_types: &HashMap<String, String>,
) -> Result<bool, String> {
    match widget {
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
