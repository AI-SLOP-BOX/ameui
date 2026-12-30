use super::*;
use crate::view::SwitchView;

fn evaluate_number(expr: &Expr, states: &dyn StateLookup, label: &str) -> Result<f32, String> {
    let value = match evaluate(expr, states)? {
        Value::Int(value) => value as f64,
        Value::Float(value) => value,
        _ => return Err(format!("{label} must be a number")),
    };
    if !value.is_finite() || value < 0.0 || value > 4096.0 {
        return Err(format!("{label} must be a finite non-negative number"));
    }
    Ok(value as f32)
}

fn evaluate_string(expr: &Expr, states: &dyn StateLookup, label: &str) -> Result<String, String> {
    match evaluate(expr, states)? {
        Value::String(value) => Ok(value),
        _ => Err(format!("{label} must be a string")),
    }
}

pub(super) fn lower_inputs(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::Button {
            label,
            action,
            tone,
            size,
            tooltip,
            disabled,
            loading,
            icon_name,
            content,
            radius,
            padding,
            background,
            border,
            text_color,
        } => {
            let is_disabled = match disabled {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("Button disabled expression must be Bool".to_owned()),
                },
                None => false,
            };
            let is_loading = match loading {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("Button loading expression must be Bool".to_owned()),
                },
                None => false,
            };
            let resolved_icon = match icon_name {
                Some(expr) => match evaluate(expr, states)? {
                    Value::String(name) => {
                        let name = if name.contains('{') && name.contains('}') {
                            render_template(&name, states)?
                        } else {
                            name
                        };
                        if !crate::icons::names().any(|known| known == name) {
                            return Err(format!("unknown Ame icon `{name}`"));
                        }
                        Some(name)
                    }
                    _ => return Err("Button icon expression must be String".to_owned()),
                },
                None => None,
            };
            let resolved_label = if label.is_empty() {
                resolved_icon.clone().unwrap_or_default()
            } else {
                render_template(label, states)?
            };
            let mut button = ButtonView::new(resolved_label)
                .action_id(resolve_action_id(states, action))
                .disabled(is_disabled)
                .loading(is_loading);
            if let Some(icon_name) = resolved_icon {
                button = button.icon(icon_name);
            }
            let button = button;
            let button = if let Some(content) = content {
                button.content(lower_widget(content, states, components, component_stack)?)
            } else {
                button
            };
            let button = if let Some(tooltip) = tooltip {
                button.tooltip(render_template(tooltip, states)?)
            } else {
                button
            };
            let tone = tone.evaluate(states, "Button tone")?;
            let size = size.evaluate(states, "Button size")?;
            let button = match tone {
                ButtonTone::Primary => button.primary(),
                ButtonTone::Secondary => button.secondary(),
                ButtonTone::Destructive => button.destructive(),
                ButtonTone::Ghost => button.ghost(),
                ButtonTone::Overlay => button.overlay(),
            };
            let mut button = match size {
                ButtonSize::Small => button.small(),
                ButtonSize::Regular => button,
                ButtonSize::Large => button.large(),
            };
            if let Some(expr) = radius {
                button.custom_radius = Some(evaluate_number(expr, states, "Button radius")?);
            }
            if let Some(expr) = padding {
                button.custom_padding = Some(evaluate_number(expr, states, "Button padding")?);
            }
            if let Some(expr) = background {
                button.custom_background =
                    Some(evaluate_string(expr, states, "Button background")?);
            }
            if let Some(expr) = border {
                button.custom_border = Some(evaluate_string(expr, states, "Button border")?);
            }
            if let Some(expr) = text_color {
                button.custom_text_color =
                    Some(evaluate_string(expr, states, "Button text_color")?);
            }
            View::Button(button)
        }
        Widget::TextField {
            binding,
            placeholder,
            action,
            submit_action,
            invalid,
            password,
            allow_reveal,
            secure,
            debounce_ms,
            disabled,
            read_only,
            select_stem,
            leading_icon,
            auto_focus,
            select_all_on_focus,
            borderless,
        } => {
            let value = states
                .get(binding)
                .ok_or_else(|| format!("unknown binding `{binding}`"))?;
            let Value::String(value) = value else {
                return Err(format!("TextField binding `{binding}` must be String"));
            };
            let invalid = match invalid {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("TextField invalid expression must be Bool".to_owned()),
                },
                None => false,
            };
            let password = match password {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("TextField password option must be Bool".to_owned()),
                },
                None => false,
            };
            let allow_reveal = match allow_reveal {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("TextField allow_reveal option must be Bool".to_owned()),
                },
                None => false,
            };
            // REQ-475: `secure: true` is shorthand for a masked field with the
            // built-in show/hide control; the bound String stays plaintext.
            let secure = secure.unwrap_or(false);
            let password = secure || password;
            let allow_reveal = secure || allow_reveal;
            if allow_reveal && !password {
                return Err("TextField allow_reveal requires password: true".to_owned());
            }
            let disabled = match disabled {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("TextField disabled expression must be Bool".to_owned()),
                },
                None => false,
            };
            let mut field = TextFieldView::new(value, render_template(placeholder, states)?)
                .change_action_id(resolve_action_id(states, action))
                .invalid(invalid)
                .password(password)
                .allow_reveal(allow_reveal)
                .disabled(disabled)
                .read_only(read_only.unwrap_or(false))
                .select_stem(select_stem.unwrap_or(false))
                .autofocus(auto_focus.unwrap_or(false))
                .select_all_on_focus(select_all_on_focus.unwrap_or(false))
                .borderless(borderless.unwrap_or(false));
            if let Some(submit_action) = submit_action {
                field =
                    field.submit_action_id(resolve_action_id(states, submit_action).into_owned());
            }
            if let Some(ms) = debounce_ms {
                field = field.with_debounce_ms(*ms);
            }
            if let Some(icon_name) = leading_icon {
                field = field.leading_icon(icon_name.clone());
            }
            View::TextField(field)
        }
        Widget::FormField {
            label,
            error_binding,
            child,
            ..
        } => {
            let mut children = vec![
                View::Caption(label.clone()),
                lower_widget(child, states, components, component_stack)?,
            ];
            if let Some(binding) = error_binding {
                match states.get(binding) {
                    Some(Value::String(message)) if !message.trim().is_empty() => {
                        children.push(View::Caption(message.clone()));
                    }
                    Some(Value::String(_)) => {}
                    Some(_) => {
                        return Err(format!(
                            "FormField error binding `{binding}` must be String"
                        ));
                    }
                    None => {
                        return Err(format!("FormField error binding `{binding}` is missing"));
                    }
                }
            }
            View::VStack(children)
        }
        Widget::TextArea {
            binding,
            placeholder,
            height,
            action,
            submit_action,
            read_only,
        } => {
            let value = states
                .get(binding)
                .ok_or_else(|| format!("unknown binding `{binding}`"))?;
            let Value::String(value) = value else {
                return Err(format!("TextArea binding `{binding}` must be String"));
            };
            let mut area = TextAreaView::new(value, render_template(placeholder, states)?)
                .height(*height)
                .change_action_id(resolve_action_id(states, action))
                .read_only(read_only.unwrap_or(false));
            if let Some(submit_action) = submit_action {
                area = area.submit_action_id(resolve_action_id(states, submit_action).into_owned());
            }
            View::TextArea(area)
        }
        Widget::Svg {
            source,
            width,
            height,
            primary,
            secondary,
        } => View::Svg {
            source: source.clone(),
            width: *width,
            height: *height,
            fit: ImageFit::Contain,
            // REQ-458: resolve the duotone bindings per lowering so a changed
            // primary value produces a different raster on the next frame.
            primary: primary
                .as_ref()
                .map(|expression| evaluate(expression, states).map(|value| value.display()))
                .transpose()?,
            secondary: secondary
                .as_ref()
                .map(|expression| evaluate(expression, states).map(|value| value.display()))
                .transpose()?,
        },
        Widget::Icon {
            name,
            size,
            color,
            spin_ms,
        } => {
            let resolved_name = match evaluate(name, states)? {
                Value::String(s) if s.contains('{') && s.contains('}') => {
                    render_template(&s, states)?
                }
                Value::String(s) => s,
                _ => return Err("Icon name expression must be String".to_owned()),
            };
            let icon = View::Svg {
                source: if let Some(color) = color {
                    crate::icons::svg_with_color(&resolved_name, *size, color)?
                } else {
                    crate::icons::svg(&resolved_name, *size)
                        .ok_or_else(|| format!("unknown Ame icon `{resolved_name}`"))?
                },
                width: *size,
                height: *size,
                fit: ImageFit::Contain,
                primary: None,
                secondary: None,
            };
            match spin_ms {
                Some(duration_ms) => View::Spin {
                    duration_ms: *duration_ms,
                    child: Box::new(icon),
                },
                None => icon,
            }
        }
        Widget::Image {
            source,
            width,
            height,
            fit,
            corner_radius,
        } => View::Image {
            source: source.clone(),
            width: *width,
            height: *height,
            fit: fit.unwrap_or(ImageFit::Cover),
            corner_radius: *corner_radius,
            tint: None,
        },
        Widget::Bitmap {
            asset_id,
            revision,
            width,
            height,
            fit,
        } => {
            let resolved_id = match evaluate(asset_id, states)? {
                Value::String(s) if s.contains('{') && s.contains('}') => {
                    render_template(&s, states)?
                }
                Value::String(s) => s,
                _ => return Err("Bitmap ID expression must be String".to_owned()),
            };
            if resolved_id.is_empty() || resolved_id.chars().count() > 1024 {
                return Err("Bitmap ID must be between 1 and 1024 characters".to_owned());
            }
            View::AssetImage {
                asset_id: resolved_id,
                revision: *revision,
                width: *width,
                height: *height,
                fit: fit.unwrap_or(ImageFit::Cover),
            }
        }
        Widget::AssetImage {
            asset_id,
            revision,
            width,
            height,
        } => {
            let resolved_id = match evaluate(asset_id, states)? {
                Value::String(s) if s.contains('{') && s.contains('}') => {
                    render_template(&s, states)?
                }
                Value::String(s) => s,
                _ => return Err("AssetImage ID expression must be String".to_owned()),
            };
            if resolved_id.is_empty() || resolved_id.chars().count() > 1024 {
                return Err("AssetImage ID must be between 1 and 1024 characters".to_owned());
            }
            View::AssetImage {
                asset_id: resolved_id,
                revision: *revision,
                width: *width,
                height: *height,
                fit: ImageFit::Cover,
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
            let value = states
                .get(binding)
                .ok_or_else(|| format!("unknown binding `{binding}`"))?;
            let Value::Bool(value) = value else {
                return Err(format!("Checkbox binding `{binding}` must be Bool"));
            };
            let indeterminate = mixed
                .as_ref()
                .map(|expression| evaluate(expression, states))
                .transpose()?
                .map(|value| match value {
                    Value::Bool(value) => Ok(value),
                    _ => Err("Checkbox `mixed` expression must be Bool".to_owned()),
                })
                .transpose()?
                .unwrap_or(false);
            let disabled = match disabled {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("Checkbox disabled expression must be Bool".to_owned()),
                },
                None => false,
            };
            let strikethrough = match strikethrough {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("Checkbox strikethrough expression must be Bool".to_owned()),
                },
                None => true,
            };
            let rendered_label = render_template(label, states)?;
            let fallback = rendered_label
                .trim()
                .is_empty()
                .then(|| binding.replace(['_', '.'], " "));
            let mut view = View::Checkbox(
                CheckboxView::new(rendered_label, *value)
                    .indeterminate(indeterminate)
                    .action_id(resolve_action_id(states, action))
                    .disabled(disabled)
                    .strikethrough(strikethrough),
            );
            if let Some(fallback) = fallback {
                view = view.with_fallback_accessibility_name(fallback);
            }
            view
        }
        Widget::Switch {
            label,
            binding,
            action,
        } => {
            let value = states
                .get(binding)
                .ok_or_else(|| format!("unknown binding `{binding}`"))?;
            let Value::Bool(value) = value else {
                return Err(format!("Switch binding `{binding}` must be Bool"));
            };
            let rendered_label = render_template(label, states)?;
            let fallback = rendered_label
                .trim()
                .is_empty()
                .then(|| binding.replace(['_', '.'], " "));
            let mut view = View::Switch(
                SwitchView::new(rendered_label, *value)
                    .action_id(resolve_action_id(states, action)),
            );
            if let Some(fallback) = fallback {
                view = view.with_fallback_accessibility_name(fallback);
            }
            view
        }
        Widget::RadioGroup {
            binding,
            action,
            options,
        } => {
            let selected = states
                .get(binding)
                .ok_or_else(|| format!("unknown binding `{binding}`"))?;
            let Value::String(selected) = selected else {
                return Err(format!("RadioGroup binding `{binding}` must be String"));
            };
            let group = format!("radio:{}", binding);
            let mut buttons = Vec::with_capacity(options.len());
            for (id, label) in options {
                let is_selected = id == selected;
                let rendered_label = render_template(label, states)?;
                let button = ButtonView::new(rendered_label.clone())
                    .action_id(resolve_action_id(states, action))
                    .action_value(id)
                    // REQ-476: make each radio a keyboard-navigable, exclusive
                    // selection target; arrow keys move within the group and
                    // the action carries the newly selected id.
                    .selectable(group.clone(), id, is_selected);
                buttons.push(View::accessible(
                    View::Button(button),
                    crate::view::AccessibilityRole::RadioButton,
                    rendered_label,
                ));
            }
            View::accessible(
                View::VStack(buttons),
                crate::view::AccessibilityRole::RadioGroup,
                binding.replace(['_', '.'], " "),
            )
        }
        Widget::Rating {
            binding,
            max,
            action,
        } => {
            let value = states
                .get(binding)
                .ok_or_else(|| format!("unknown binding `{binding}`"))?;
            let Value::Int(value) = value else {
                return Err(format!("Rating binding `{binding}` must be Int"));
            };
            if !(0..=i64::from(*max)).contains(value) {
                return Err(format!(
                    "Rating binding `{binding}` must be between 0 and {max}"
                ));
            }
            crate::view::Rating(*value as u8, *max, action.clone())
        }

        _ => return Ok(None),
    };
    Ok(Some(view))
}
