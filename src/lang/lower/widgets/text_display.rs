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
        Widget::Misc(misc) => match misc.as_ref() {
            WidgetMisc::Chip {
                label,
                selected,
                closable,
                on_select,
                on_close,
            } => {
                let text = render_template(label, states)?;
                let is_selected = match selected {
                    Some(expression) => matches!(evaluate(expression, states)?, Value::Bool(true)),
                    None => false,
                };
                let mut select = crate::view::ButtonView::new(text.clone())
                    .small()
                    .secondary();
                if is_selected {
                    select = select.primary();
                }
                select.selected = is_selected;
                if selected.is_some() {
                    // Tree validation requires selection metadata on selected
                    // buttons; validation guarantees `on_select` in this case.
                    select.selection_group = Some("chip".to_owned());
                    select.selection_key = Some(text.clone());
                }
                select = select.action_value(text.clone());
                if let Some(action) = on_select {
                    select = select.action_id(resolve_action_id(states, action).into_owned());
                }
                let mut children = vec![View::Button(select)];
                if *closable {
                    let mut close = crate::view::ButtonView::new("\u{00d7}".to_owned())
                        .small()
                        .ghost()
                        .action_value(text.clone());
                    if let Some(action) = on_close {
                        close = close.action_id(resolve_action_id(states, action).into_owned());
                    }
                    children.push(View::Button(close));
                }
                View::accessible(
                    View::HStack(children),
                    crate::view::AccessibilityRole::Group,
                    "Chip",
                )
                .with_accessibility_description(if is_selected {
                    format!("{text}, selected")
                } else {
                    text
                })
            }
            WidgetMisc::Avatar { label, image, size } => {
                let initials = render_template(label, states)?;
                let leaf = match image {
                    Some(source) => View::Image {
                        source: source.clone(),
                        width: *size,
                        height: *size,
                        fit: crate::view::ImageFit::Contain,
                        corner_radius: None,
                        tint: None,
                    },
                    None => View::Text(initials.clone()),
                };
                View::accessible(
                    View::Center(vec![leaf]),
                    crate::view::AccessibilityRole::Image,
                    "Avatar",
                )
                .with_accessibility_description(initials)
            }
            _ => return Ok(None),
        },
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
                letter_spacing_milli: None,
                font_family,
                font_scale_per_mille: None,
                font_feature: None,
                color: None,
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
            decoration: None,
            text_overflow: None,
            max_lines: None,
            color: None,
        },
        Widget::TextExpressionSecondary(expression) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: 16,
            role: TextRole::Caption,
            line_height: None,
            decoration: None,
            text_overflow: None,
            max_lines: None,
            color: None,
        },
        Widget::TextAccent(template) => View::TextSized {
            text: render_template(template, states)?,
            size: 16,
            role: TextRole::Accent,
            line_height: None,
            decoration: None,
            text_overflow: None,
            max_lines: None,
            color: None,
        },
        Widget::TextExpressionAccent(expression) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: 16,
            role: TextRole::Accent,
            line_height: None,
            decoration: None,
            text_overflow: None,
            max_lines: None,
            color: None,
        },
        Widget::TextSecondarySized(template, size) => View::TextSized {
            text: render_template(template, states)?,
            size: *size,
            role: TextRole::Caption,
            line_height: None,
            decoration: None,
            text_overflow: None,
            max_lines: None,
            color: None,
        },
        Widget::TextExpressionSecondarySized(expression, size) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: *size,
            role: TextRole::Caption,
            line_height: None,
            decoration: None,
            text_overflow: None,
            max_lines: None,
            color: None,
        },
        Widget::TextAccentSized(template, size) => View::TextSized {
            text: render_template(template, states)?,
            size: *size,
            role: TextRole::Accent,
            line_height: None,
            decoration: None,
            text_overflow: None,
            max_lines: None,
            color: None,
        },
        Widget::TextExpressionAccentSized(expression, size) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: *size,
            role: TextRole::Accent,
            line_height: None,
            decoration: None,
            text_overflow: None,
            max_lines: None,
            color: None,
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
        Widget::Decorate { spec, child } => {
            lower_widget(child, states, components, component_stack)?.decorated(spec.clone())
        }
        Widget::LineHeight { height, child } => {
            lower_widget(child, states, components, component_stack)?.line_height(*height)
        }
        Widget::TextContrast { contrast, child } => {
            lower_widget(child, states, components, component_stack)?.contrast(*contrast)
        }
        Widget::TextColor { color, child } => {
            lower_widget(child, states, components, component_stack)?.text_color(color.clone())
        }
        Widget::Title(template) => View::Title(render_template(template, states)?),
        Widget::Caption(template) => View::Caption(render_template(template, states)?),
        Widget::ProgressBar(value) => View::ProgressBar(match value {
            ProgressBarValue::Literal(value) => *value,
            ProgressBarValue::Binding(name) => match states.get(name) {
                Some(Value::Int(value)) => (*value).clamp(0, 100) as u8,
                Some(Value::Float(value)) if value.is_finite() => {
                    (value.clamp(0.0, 1.0) * 100.0).round() as u8
                }
                _ => {
                    return Err(format!(
                        "progress binding `{name}` must be an Int (0..=100) or Float (0.0..=1.0)"
                    ));
                }
            },
        }),

        _ => return Ok(None),
    };
    Ok(Some(view))
}
