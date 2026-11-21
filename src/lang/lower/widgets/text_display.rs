use super::*;

pub(super) fn lower_text_display(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::Text(template) => View::Text(render_template(template, states)?),
        Widget::Badge { template, tone } => {
            View::Badge(crate::view::BadgeView::new(render_template(template, states)?).tone(*tone))
        }
        Widget::Skeleton {
            width,
            height,
            radius,
        } => View::Skeleton {
            width: *width,
            height: *height,
            radius: *radius,
        },
        Widget::TextDecoration { .. } => {
            let mut current = widget;
            let mut style = crate::view::TextSpanStyle::Plain;
            let mut letter_spacing = None;
            let mut font_family = None;
            let mut role = None;
            let text = loop {
                match current {
                    Widget::Text(template) => break render_template(template, states)?,
                    Widget::TextExpression(expression) => {
                        break evaluate(expression, states)?.display();
                    }
                    Widget::Title(template) => {
                        role = Some(crate::view::TextRole::Title);
                        break render_template(template, states)?;
                    }
                    Widget::Caption(template) => {
                        role = Some(crate::view::TextRole::Caption);
                        break render_template(template, states)?;
                    }
                    Widget::TextSecondary(template) => {
                        role = Some(crate::view::TextRole::Caption);
                        break render_template(template, states)?;
                    }
                    Widget::TextExpressionSecondary(expression) => {
                        role = Some(crate::view::TextRole::Caption);
                        break evaluate(expression, states)?.display();
                    }
                    Widget::TextAccent(template) => {
                        role = Some(crate::view::TextRole::Accent);
                        break render_template(template, states)?;
                    }
                    Widget::TextExpressionAccent(expression) => {
                        role = Some(crate::view::TextRole::Accent);
                        break evaluate(expression, states)?.display();
                    }
                    Widget::TextDecoration {
                        style: decoration,
                        letter_spacing: spacing,
                        font_family: family,
                        role: decoration_role,
                        child,
                    } => {
                        if let Some(decoration) = decoration {
                            style = *decoration;
                        }
                        if spacing.is_some() {
                            letter_spacing = *spacing;
                        }
                        if family.is_some() {
                            font_family.clone_from(family);
                        }
                        if decoration_role.is_some() {
                            role = *decoration_role;
                        }
                        current = child.as_ref();
                    }
                    _ => return Err("text modifiers can only wrap plain Text".to_owned()),
                }
            };
            View::Markdown(vec![crate::view::TextSpan {
                text,
                style,
                role,
                target: None,
                letter_spacing,
                font_family,
                font_scale_per_mille: None,
            }])
        }
        Widget::Markdown(template) => {
            View::Markdown(parse_markdown_spans(&render_template(template, states)?)?)
        }
        Widget::SelectableText(template) => {
            View::SelectableText(render_template(template, states)?)
        }
        Widget::SelectableTextExpression(expression) => {
            View::SelectableText(evaluate(expression, states)?.display())
        }
        Widget::TextExpression(expression) => View::Text(evaluate(expression, states)?.display()),
        Widget::TextSecondary(template) => View::TextSized {
            text: render_template(template, states)?,
            size: 16,
            role: TextRole::Caption,
            line_height: None,
        },
        Widget::TextExpressionSecondary(expression) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: 16,
            role: TextRole::Caption,
            line_height: None,
        },
        Widget::TextAccent(template) => View::TextSized {
            text: render_template(template, states)?,
            size: 16,
            role: TextRole::Accent,
            line_height: None,
        },
        Widget::TextExpressionAccent(expression) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: 16,
            role: TextRole::Accent,
            line_height: None,
        },
        Widget::TextSecondarySized(template, size) => View::TextSized {
            text: render_template(template, states)?,
            size: *size,
            role: TextRole::Caption,
            line_height: None,
        },
        Widget::TextExpressionSecondarySized(expression, size) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: *size,
            role: TextRole::Caption,
            line_height: None,
        },
        Widget::TextAccentSized(template, size) => View::TextSized {
            text: render_template(template, states)?,
            size: *size,
            role: TextRole::Accent,
            line_height: None,
        },
        Widget::TextExpressionAccentSized(expression, size) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: *size,
            role: TextRole::Accent,
            line_height: None,
        },
        Widget::TextExpressionSized { expression, size } => {
            View::Text(evaluate(expression, states)?.display()).font_size(*size)
        }
        Widget::TextSized { template, size } => {
            View::Text(render_template(template, states)?).font_size(*size)
        }
        Widget::TextWeight { weight, child } => {
            lower_widget(child, states, components, component_stack)?.weight(*weight)
        }
        Widget::LineHeight { height, child } => {
            lower_widget(child, states, components, component_stack)?.line_height(*height)
        }
        Widget::TextContrast { contrast, child } => {
            lower_widget(child, states, components, component_stack)?.contrast(*contrast)
        }
        Widget::Title(template) => View::Title(render_template(template, states)?),
        Widget::Caption(template) => View::Caption(render_template(template, states)?),
        Widget::ProgressBar(value) => View::ProgressBar(match value {
            ProgressBarValue::Literal(value) => *value,
            ProgressBarValue::Binding(name) => match states.get(name) {
                Some(Value::Int(value)) => (*value).clamp(0, 100) as u8,
                _ => return Err(format!("progress binding `{name}` must be an Int")),
            },
        }),

        _ => return Ok(None),
    };
    Ok(Some(view))
}
