use super::*;

pub(super) fn lower_control_widget(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    Ok(match widget {
        Widget::Divider {
            vertical,
            thickness,
        } => Some(View::Divider(if *vertical {
            DividerView::vertical(*thickness)
        } else {
            DividerView::new(*thickness)
        })),
        Widget::Spacer => Some(View::Spacer),
        Widget::Text(template) => Some(View::Text(render_template(template, states)?)),
        Widget::Markdown(template) => Some(View::Markdown(parse_markdown_spans(
            &render_template(template, states)?,
        )?)),
        Widget::TextBold(template) => Some(View::Markdown(vec![TextSpan {
            text: render_template(template, states)?,
            style: TextSpanStyle::Strong,
            target: None,
        }])),
        Widget::TextBoldExpression(expression) => Some(View::Markdown(vec![TextSpan {
            text: evaluate(expression, states)?.display(),
            style: TextSpanStyle::Strong,
            target: None,
        }])),
        Widget::CodeText(template) => {
            Some(View::monospace_text(render_template(template, states)?))
        }
        Widget::SelectableText(template) => {
            Some(View::SelectableText(render_template(template, states)?))
        }
        Widget::SelectableTextExpression(expression) => Some(View::SelectableText(
            evaluate(expression, states)?.display(),
        )),
        Widget::TextExpression(expression) => {
            Some(View::Text(evaluate(expression, states)?.display()))
        }
        Widget::TextSecondary(template) => Some(View::TextSized {
            text: render_template(template, states)?,
            size: 16,
            role: TextRole::Caption,
        }),
        Widget::TextExpressionSecondary(expression) => Some(View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: 16,
            role: TextRole::Caption,
        }),
        Widget::TextAccent(template) => Some(View::TextSized {
            text: render_template(template, states)?,
            size: 16,
            role: TextRole::Accent,
        }),
        Widget::TextExpressionAccent(expression) => Some(View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: 16,
            role: TextRole::Accent,
        }),
        Widget::TextSecondarySized(template, size) => Some(View::TextSized {
            text: render_template(template, states)?,
            size: *size,
            role: TextRole::Caption,
        }),
        Widget::TextExpressionSecondarySized(expression, size) => Some(View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: *size,
            role: TextRole::Caption,
        }),
        Widget::TextAccentSized(template, size) => Some(View::TextSized {
            text: render_template(template, states)?,
            size: *size,
            role: TextRole::Accent,
        }),
        Widget::TextExpressionAccentSized(expression, size) => Some(View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: *size,
            role: TextRole::Accent,
        }),
        Widget::TextExpressionSized { expression, size } => {
            Some(View::Text(evaluate(expression, states)?.display()).font_size(*size))
        }
        Widget::TextSized { template, size } => {
            Some(View::Text(render_template(template, states)?).font_size(*size))
        }
        Widget::Title(template) => Some(View::Title(render_template(template, states)?)),
        Widget::Caption(template) => Some(View::Caption(render_template(template, states)?)),
        Widget::ProgressBar(value) => Some(View::ProgressBar(match value {
            ProgressBarValue::Literal(value) => *value,
            ProgressBarValue::Binding(name) => match states.get(name) {
                Some(Value::Int(value)) => (*value).clamp(0, 100) as u8,
                _ => return Err(format!("progress binding `{name}` must be an Int")),
            },
        })),
        Widget::Spinner(size) => Some(View::Spinner(*size)),
        Widget::Rating {
            binding,
            max,
            action,
        } => Some({
            let Some(Value::Int(value)) = states.get(binding) else {
                return Err(format!("Rating binding `{binding}` must be Int"));
            };
            if *value < 0 || *value > i64::from(*max) {
                return Err(format!(
                    "Rating value `{value}` must be between 0 and {max}"
                ));
            }
            crate::view::Rating(*value as u8, *max, action.clone())
        }),
        Widget::Slider {
            binding,
            min,
            max,
            step,
            action,
        } => Some({
            let Some(Value::Float(value)) = states.get(binding) else {
                return Err(format!("Slider binding `{binding}` must be Float"));
            };
            if !value.is_finite() || *value < *min || *value > *max {
                return Err(format!(
                    "Slider binding `{binding}` must be finite and within [{min}, {max}]"
                ));
            }
            let mut slider = SliderView::new(*value as f32, *min as f32, *max as f32);
            if let Some(step) = step {
                slider = slider.step(*step as f32);
            }
            View::Slider(slider.action_id(action))
        }),
        Widget::DragValue {
            binding,
            min,
            max,
            action,
        } => Some({
            let Some(Value::Float(value)) = states.get(binding) else {
                return Err(format!("DragValue binding `{binding}` must be Float"));
            };
            if !value.is_finite() || *value < *min || *value > *max {
                return Err(format!(
                    "DragValue binding `{binding}` must be finite and within [{min}, {max}]"
                ));
            }
            DragValueView::new(*value as f32, *min as f32, *max as f32)
                .action_id(action)
                .into()
        }),
        Widget::Select {
            binding,
            action,
            options,
            searchable,
        } => Some({
            let Some(Value::String(selected)) = states.get(binding) else {
                return Err(format!("Select binding `{binding}` must be String"));
            };
            if !options.iter().any(|option| option.id == *selected) {
                return Err(format!(
                    "Select value `{selected}` does not match any option ID"
                ));
            }
            let localized_options = options
                .iter()
                .map(|option| {
                    Ok(crate::view::SelectOption::new(
                        &option.id,
                        render_template(&option.label, states)?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            View::Select(
                SelectView::new(selected.clone(), localized_options)
                    .action_id(action)
                    .searchable(*searchable),
            )
        }),
        Widget::RadioGroup {
            binding,
            action,
            options,
        } => Some({
            let Some(Value::String(selected)) = states.get(binding) else {
                return Err(format!("RadioGroup binding `{binding}` must be String"));
            };
            if !options.iter().any(|option| option.id == *selected) {
                return Err(format!(
                    "RadioGroup value `{selected}` does not match any option ID"
                ));
            }
            let group = format!("ame.radio.{binding}");
            View::VStack(
                options
                    .iter()
                    .map(|option| {
                        Ok(View::radio_button(
                            &group,
                            &option.id,
                            render_template(&option.label, states)?,
                            option.id == *selected,
                            action,
                        ))
                    })
                    .collect::<Result<Vec<_>, String>>()?,
            )
        }),
        Widget::Tabs {
            binding,
            action,
            tabs,
        } => Some({
            let Some(Value::String(selected)) = states.get(binding) else {
                return Err(format!("Tabs selection `{binding}` must be String"));
            };
            let active = tabs
                .iter()
                .find(|tab| &tab.id == selected)
                .ok_or_else(|| format!("Tabs selection `{selected}` does not match any tab ID"))?;
            let buttons = tabs
                .iter()
                .map(|tab| {
                    let button = ButtonView::new(render_template(&tab.label, states)?)
                        .small()
                        .action_id(action)
                        .action_value(&tab.id);
                    Ok(View::Button(if tab.id == *selected {
                        button.primary()
                    } else {
                        button.secondary()
                    }))
                })
                .collect::<Result<Vec<_>, String>>()?;
            View::Stack {
                axis: StackAxis::Vertical,
                spacing: 12,
                children: vec![
                    View::Stack {
                        axis: StackAxis::Horizontal,
                        spacing: 6,
                        children: buttons,
                    },
                    View::ForEach(vec![(
                        StableKey::String(selected.clone()),
                        lower_widget(&active.content, states, components, component_stack)?,
                    )]),
                ],
            }
        }),
        Widget::DockSpace {
            layout_binding,
            action,
            initial_layout,
            panels,
        } => Some({
            let Some(Value::String(serialized_layout)) = states.get(layout_binding) else {
                return Err(format!(
                    "DockSpace layout `{layout_binding}` must be a String containing a DockLayout JSON document"
                ));
            };
            let layout = if serialized_layout.trim().is_empty() {
                initial_layout.clone().ok_or_else(|| {
                    format!(
                        "DockSpace layout `{layout_binding}` is empty and has no inline `initial` layout"
                    )
                })?
            } else {
                crate::docking::DockLayout::from_json(serialized_layout)
                    .map_err(|error| format!("DockSpace layout `{layout_binding}`: {error}"))?
            };
            let panel_views = panels
                .iter()
                .map(|panel| {
                    Ok((
                        panel.id.clone(),
                        crate::docking::DockPanel::new(
                            render_template(&panel.title, states)?,
                            lower_widget(&panel.content, states, components, component_stack)?,
                        ),
                    ))
                })
                .collect::<Result<HashMap<_, _>, String>>()?;
            layout
                .to_action_view(panel_views, layout_binding, action)
                .map_err(|error| format!("DockSpace `{layout_binding}`: {error}"))?
        }),
        Widget::Button {
            label,
            icon_name,
            icon_stroke_width,
            icon_gap,
            padding_x,
            padding_y,
            corner_radius,
            border_width,
            bold,
            icon_placement,
            action,
            tone,
            size,
            tooltip,
            disabled,
            loading,
        } => Some({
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
            let mut button = ButtonView::new(render_template(label, states)?);
            if let Some(icon_name) = icon_name {
                button = button.icon(icon_name);
            }
            if let Some(stroke_width) = icon_stroke_width {
                button = button.icon_stroke_width(*stroke_width);
            }
            if let Some(gap) = icon_gap {
                button = button.icon_gap(*gap);
            }
            if let Some(padding) = padding_x {
                button = button.content_padding_x(*padding);
            }
            if let Some(padding) = padding_y {
                button = button.content_padding_y(*padding);
            }
            if let Some(radius) = corner_radius {
                button = button.corner_radius(*radius);
            }
            if let Some(width) = border_width {
                button = button.border_width(*width);
            }
            if *bold {
                button = button.bold();
            }
            if *icon_placement == crate::view::ButtonIconPlacement::Trailing {
                button = button.trailing_icon();
            }
            let button = button
                .action_id(action)
                .disabled(is_disabled)
                .loading(is_loading);
            let button = if let Some(tooltip) = tooltip {
                button.tooltip(tooltip)
            } else {
                button
            };
            let button = match tone {
                ButtonTone::Primary => button.primary(),
                ButtonTone::Secondary => button.secondary(),
                ButtonTone::Destructive => button.destructive(),
                ButtonTone::Ghost => button.ghost(),
                ButtonTone::Overlay => button.overlay(),
            };
            let button = match size {
                ButtonSize::Small => button.small(),
                ButtonSize::Regular => button,
                ButtonSize::Large => button.large(),
            };
            View::Button(button)
        }),
        Widget::NavigationItem {
            label,
            width,
            compact_width,
            collapse_breakpoint,
            selected,
            group,
            key,
            action,
            gap,
            padding_x,
            padding_y,
            icon,
        } => Some({
            let width = match evaluate(width, states)? {
                Value::Int(width) if (1..=32_768).contains(&width) => width as u32,
                _ => {
                    return Err(
                        "NavigationItem width must evaluate to an Int from 1 to 32768".to_owned(),
                    );
                }
            };
            let selected = match evaluate(selected, states)? {
                Value::Bool(selected) => selected,
                _ => return Err("NavigationItem selected expression must be Bool".to_owned()),
            };
            let key = match evaluate(key, states)? {
                Value::String(key) if !key.trim().is_empty() && key.chars().count() <= 128 => key,
                Value::Int(key) => key.to_string(),
                _ => return Err("NavigationItem key must evaluate to a non-empty String or Int (up to 128 characters)".to_owned()),
            };
            let label = render_template(label, states)?;
            let icon_view = lower_widget(icon, states, components, component_stack)?;
            let wide = View::navigation_item_with_layout(
                label.clone(),
                icon_view,
                crate::view::NavigationItemLayout {
                    width,
                    selected,
                    group: group.clone(),
                    key: key.clone(),
                    action_id: action.clone(),
                    gap: gap.unwrap_or(12),
                    padding_x: padding_x.unwrap_or(15),
                    padding_y: padding_y.unwrap_or(0),
                },
            );
            match (*compact_width, *collapse_breakpoint) {
                (Some(compact_width), Some(breakpoint)) => {
                    // A navigation row keeps a fixed rail width, so choose its
                    // variant from the window viewport rather than the row's
                    // own measured width.
                    let compact = states
                        .viewport_width()
                        .is_some_and(|viewport_width| viewport_width <= breakpoint);
                    if compact {
                        let compact_icon = lower_widget(icon, states, components, component_stack)?;
                        let compact_row = View::Frame {
                            width: Some(compact_width),
                            height: Some(24),
                            child: Box::new(View::selection_item(
                                View::Center(vec![compact_icon]),
                                group,
                                key,
                                action,
                                selected,
                            )),
                        };
                        View::tooltip(label, 500, compact_row)
                    } else {
                        wide
                    }
                }
                (None, None) => wide,
                _ => {
                    return Err(
                        "NavigationItem compact width and breakpoint must be specified together"
                            .to_owned(),
                    );
                }
            }
        }),
        Widget::TextField {
            binding,
            placeholder,
            prefix,
            suffix,
            clearable,
            action,
            submit_action,
            invalid,
            password,
            allow_reveal,
            underline,
        } => Some({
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
            let mut field = TextFieldView::new(value, render_template(placeholder, states)?)
                .change_action_id(action)
                .invalid(invalid)
                .password(*password)
                .allow_reveal(*allow_reveal)
                .underline(*underline)
                .clearable(*clearable);
            if let Some(prefix) = prefix {
                field = field.prefix(prefix.clone());
            }
            if let Some(suffix) = suffix {
                field = field.suffix(suffix.clone());
            }
            if let Some(submit_action) = submit_action {
                field = field.submit_action_id(submit_action.clone());
            }
            View::TextField(field)
        }),
        Widget::TextArea {
            binding,
            placeholder,
            height,
            action,
            submit_action,
        } => Some({
            let value = states
                .get(binding)
                .ok_or_else(|| format!("unknown binding `{binding}`"))?;
            let Value::String(value) = value else {
                return Err(format!("TextArea binding `{binding}` must be String"));
            };
            let mut area = TextAreaView::new(value, render_template(placeholder, states)?)
                .height(*height)
                .change_action_id(action);
            if let Some(submit_action) = submit_action {
                area = area.submit_action_id(submit_action.clone());
            }
            View::TextArea(area)
        }),
        Widget::Svg {
            source,
            width,
            height,
        } => Some(View::Svg {
            // SVG markup can use the same bounded state and translation
            // templates as text, so repeated artwork can reflect live values.
            source: render_template(source, states)?,
            width: *width,
            height: *height,
            fit: ImageFit::Contain,
        }),
        Widget::Icon {
            name,
            size,
            stroke_width,
        } => Some(View::Svg {
            source: crate::icons::svg_with_stroke(
                name,
                *size,
                stroke_width.unwrap_or(crate::icons::DEFAULT_STROKE_WIDTH),
            )
            .ok_or_else(|| format!("unknown Ame icon `{name}`"))?,
            width: *size,
            height: *size,
            fit: ImageFit::Contain,
        }),
        Widget::Image {
            source,
            width,
            height,
        } => Some(View::Image {
            source: match evaluate(source, states)? {
                Value::String(source) => source,
                _ => return Err("Image source must evaluate to String".to_owned()),
            },
            width: *width,
            height: *height,
            fit: ImageFit::Cover,
        }),
        Widget::AssetImage {
            asset_id,
            revision,
            width,
            height,
        } => Some({
            let asset_id = match evaluate(asset_id, states)? {
                Value::String(asset_id) => asset_id,
                _ => return Err("AssetImage ID must evaluate to String".to_owned()),
            };
            let revision = match evaluate(revision, states)? {
                Value::Int(revision)
                    if (0..=crate::asset::MAX_SAFE_ASSET_REVISION as i64).contains(&revision) =>
                {
                    revision as u64
                }
                _ => {
                    return Err(
                        "AssetImage revision must evaluate to a non-negative safe Int".to_owned(),
                    );
                }
            };
            if asset_id.is_empty() || asset_id.chars().count() > 1024 {
                return Err("AssetImage ID must contain 1–1024 characters".to_owned());
            }
            let evaluate_dimension = |expression: &Expr| match evaluate(expression, states)? {
                Value::Int(value) if (1..=4096).contains(&value) => Ok(value as u32),
                Value::Int(_) => Err(
                    "AssetImage dimensions must be between 1 and 4096 logical pixels".to_owned(),
                ),
                _ => Err("AssetImage dimensions must evaluate to Int".to_owned()),
            };
            View::AssetImage {
                asset_id,
                revision,
                width: evaluate_dimension(width)?,
                height: evaluate_dimension(height)?,
                fit: ImageFit::Cover,
            }
        }),
        Widget::Checkbox {
            label,
            binding,
            mixed,
            action,
        } => Some({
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
            View::Checkbox(
                CheckboxView::new(render_template(label, states)?, *value)
                    .indeterminate(indeterminate)
                    .action_id(action),
            )
        }),
        Widget::Switch {
            binding,
            action,
            disabled,
        } => Some({
            let Some(Value::Bool(checked)) = states.get(binding) else {
                return Err(format!("Switch binding `{binding}` must be Bool"));
            };
            let disabled = disabled
                .as_ref()
                .map(|expression| evaluate(expression, states))
                .transpose()?
                .map(|value| match value {
                    Value::Bool(value) => Ok(value),
                    _ => Err("Switch `disabled` expression must be Bool".to_owned()),
                })
                .transpose()?
                .unwrap_or(false);
            View::Switch(
                crate::view::SwitchView::new(*checked)
                    .disabled(disabled)
                    .action_id(action),
            )
        }),
        Widget::Badge { label, child } => Some(crate::view::Badge(
            lower_widget(child, states, components, component_stack)?,
            render_template(label, states)?,
        )),
        Widget::Chip { label } => Some(crate::view::Chip(render_template(label, states)?)),
        Widget::Stepper {
            value,
            min,
            max,
            step,
            action,
        } => {
            let Value::Int(value) = evaluate(value, states)? else {
                return Err("Stepper value must evaluate to Int".to_owned());
            };
            Some(crate::view::Stepper(value, *min, *max, *step, action))
        }
        Widget::Breadcrumb { items, action } => Some(crate::view::Breadcrumb(
            items
                .iter()
                .map(|(label, target)| crate::view::BreadcrumbItem::new(label, target))
                .collect::<Vec<_>>(),
            action,
        )),
        Widget::Pagination {
            current_page,
            page_count,
            action,
        } => {
            let Value::Int(current_page) = evaluate(current_page, states)? else {
                return Err("Pagination current page must evaluate to Int".to_owned());
            };
            let Value::Int(page_count) = evaluate(page_count, states)? else {
                return Err("Pagination page count must evaluate to Int".to_owned());
            };
            Some(crate::view::Pagination(
                current_page.clamp(0, u32::MAX as i64) as u32,
                page_count.clamp(0, u32::MAX as i64) as u32,
                action,
            ))
        }
        Widget::CollapsibleSection {
            title,
            expanded,
            action,
            child,
        } => {
            let Value::Bool(expanded) = evaluate(expanded, states)? else {
                return Err("CollapsibleSection expanded value must be Bool".to_owned());
            };
            Some(crate::view::CollapsibleSection(
                render_template(title, states)?,
                expanded,
                action,
                lower_widget(child, states, components, component_stack)?,
            ))
        }
        _ => None,
    })
}
