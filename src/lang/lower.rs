use super::*;

const MAX_MARKDOWN_CHARACTERS: usize = 32_768;
const MAX_MARKDOWN_SPANS: usize = 2_048;

fn push_markdown_span(
    spans: &mut Vec<TextSpan>,
    text: String,
    style: TextSpanStyle,
    target: Option<String>,
) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    if let Some(previous) = spans.last_mut()
        && previous.style == style
        && previous.target == target
    {
        previous.text.push_str(&text);
        return Ok(());
    }
    if spans.len() >= MAX_MARKDOWN_SPANS {
        return Err(format!(
            "Markdown text exceeds the {MAX_MARKDOWN_SPANS}-span limit"
        ));
    }
    spans.push(TextSpan {
        text,
        style,
        target,
    });
    Ok(())
}

fn parse_markdown_spans(source: &str) -> Result<Vec<TextSpan>, String> {
    if source.chars().count() > MAX_MARKDOWN_CHARACTERS {
        return Err(format!(
            "Markdown text exceeds the {MAX_MARKDOWN_CHARACTERS}-character limit"
        ));
    }
    let mut spans: Vec<TextSpan> = Vec::new();
    let mut plain = String::new();
    let mut offset = 0;
    while offset < source.len() {
        let rest = &source[offset..];
        let marked = [
            ("**", "**", TextSpanStyle::Strong),
            ("*", "*", TextSpanStyle::Emphasis),
            ("`", "`", TextSpanStyle::Code),
        ]
        .into_iter()
        .find_map(|(open, close, style)| {
            if !rest.starts_with(open) {
                return None;
            }
            rest[open.len()..]
                .find(close)
                .filter(|end| *end > 0)
                .map(|end| (open.len(), end, close.len(), style))
        });
        if let Some((open, end, close, style)) = marked {
            if !plain.is_empty() {
                push_markdown_span(
                    &mut spans,
                    std::mem::take(&mut plain),
                    TextSpanStyle::Plain,
                    None,
                )?;
            }
            push_markdown_span(&mut spans, rest[open..open + end].to_owned(), style, None)?;
            offset += open + end + close;
        } else if let Some(after_open) = rest.strip_prefix('[') {
            if let Some(label_end) = after_open.find("](") {
                let target_start = label_end + 2;
                if let Some(target_end) = after_open[target_start..].find(')') {
                    let label = &after_open[..label_end];
                    let target = &after_open[target_start..target_start + target_end];
                    if !label.is_empty() && !target.is_empty() {
                        if !plain.is_empty() {
                            push_markdown_span(
                                &mut spans,
                                std::mem::take(&mut plain),
                                TextSpanStyle::Plain,
                                None,
                            )?;
                        }
                        push_markdown_span(
                            &mut spans,
                            label.to_owned(),
                            TextSpanStyle::Link,
                            Some(target.to_owned()),
                        )?;
                        offset += 1 + target_start + target_end + 1;
                        continue;
                    }
                }
            }
            plain.push('[');
            offset += 1;
        } else {
            let Some(character) = rest.chars().next() else {
                return Err("invalid Markdown text boundary".to_owned());
            };
            plain.push(character);
            offset += character.len_utf8();
        }
    }
    if !plain.is_empty() {
        push_markdown_span(&mut spans, plain, TextSpanStyle::Plain, None)?;
    }
    Ok(spans)
}

pub(super) fn lower_widget(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<View, String> {
    Ok(match widget {
        Widget::Canvas(canvas_id) => View::canvas(canvas_id.clone()),
        Widget::Slot => {
            let (slot, slot_states) = states.slot_binding().ok_or_else(|| {
                "`slot` is only valid inside a component with children".to_owned()
            })?;
            lower_widget(slot, slot_states, components, component_stack)?
        }
        Widget::Stack {
            axis,
            spacing,
            align_items,
            children,
        } => {
            let children = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?;
            if let Some(align_items) = align_items {
                View::AlignedStack {
                    axis: *axis,
                    spacing: *spacing,
                    align_items: *align_items,
                    children,
                }
            } else {
                View::Stack { axis: *axis, spacing: *spacing, children }
            }
        }
        Widget::Wrap {
            item_spacing,
            line_spacing,
            children,
        } => View::Wrap {
            item_spacing: *item_spacing,
            line_spacing: *line_spacing,
            children: children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        },
        Widget::ZStack(children) => View::ZStack(
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        ),
        Widget::Positioned {
            top,
            right,
            bottom,
            left,
            child,
        } => View::Positioned {
            top: *top,
            right: *right,
            bottom: *bottom,
            left: *left,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::SplitPane {
            axis,
            binding,
            action,
            animation,
            first,
            second,
        } => {
            let Some(Value::Float(ratio)) = states.get(binding) else {
                return Err(format!("SplitPane ratio binding `{binding}` must be Float"));
            };
            View::SplitPane {
                axis: *axis,
                ratio: *ratio as f32,
                animation: *animation,
                action_id: Some(action.clone()),
                on_change: None,
                first: Box::new(lower_widget(first, states, components, component_stack)?),
                second: Box::new(lower_widget(second, states, components, component_stack)?),
            }
        }
        Widget::Opacity {
            binding,
            animation,
            child,
        } => {
            let Some(Value::Float(opacity)) = states.get(binding) else {
                return Err(format!("opacity binding `{binding}` must be Float"));
            };
            View::Opacity {
                opacity: *opacity as f32,
                animation: *animation,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Grid {
            columns,
            spacing,
            children,
        } => View::grid(
            *columns,
            *spacing,
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Widget::GridSpan {
            column,
            row,
            columns,
            rows,
            child,
        } => View::grid_item(
            *column,
            *row,
            *columns,
            *rows,
            lower_widget(child, states, components, component_stack)?,
        ),
        Widget::Center(children) => View::Center(
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        ),
        Widget::Card(children) => View::Card(
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        ),
        Widget::Overlay {
            children,
            dismiss_action,
        } => {
            if children.len() != 2 {
                return Err("Overlay requires exactly two children: base and foreground".to_owned());
            }
            let base = lower_widget(&children[0], states, components, component_stack)?;
            let foreground = lower_widget(&children[1], states, components, component_stack)?;
            match dismiss_action {
                Some(action) => View::overlay_with_dismissal(base, foreground, action),
                None => View::overlay(base, foreground),
            }
        }
        Widget::PaddingXY {
            horizontal,
            vertical,
            child,
        } => View::Padding {
            insets: EdgeInsets::vertical_horizontal(*vertical, *horizontal),
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Indent { depth, child } => {
            let Value::Int(depth) = evaluate(depth, states)? else {
                return Err("Indent depth must evaluate to Int".to_owned());
            };
            let left = depth.clamp(0, 64) as u32 * 16;
            View::Padding {
                insets: EdgeInsets {
                    left,
                    ..EdgeInsets::default()
                },
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::MaxWidth { width, child } => View::MaxWidth {
            width: *width,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Frame {
            width,
            height,
            child,
        } => View::frame(
            lower_widget(child, states, components, component_stack)?,
            *width,
            *height,
        ),
        Widget::MinWidth { width, child } => View::LayoutLimits {
            min_width: Some(*width),
            max_width: None,
            min_height: None,
            max_height: None,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Grow { weight, child } => View::Grow {
            weight: *weight,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Align { alignment, child } => View::Aligned {
            alignment: *alignment,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Dialog {
            open,
            action,
            base,
            content,
        } => {
            let base = lower_widget(base, states, components, component_stack)?;
            match evaluate(open, states)? {
                Value::Bool(false) => base,
                Value::Bool(true) => {
                    let content = lower_widget(content, states, components, component_stack)?;
                    View::overlay_with_dismissal(base, content, action)
                }
                _ => return Err("Dialog open condition must evaluate to Bool".to_owned()),
            }
        }
        Widget::ScrollView {
            height,
            follow_binding,
            scroll_binding,
            children,
        } => {
            let follow_bottom = match follow_binding.as_ref().and_then(|name| states.get(name)) {
                Some(Value::Bool(value)) => *value,
                Some(_) => return Err("ScrollView follow binding must be Bool".to_owned()),
                None if follow_binding.is_some() => {
                    return Err("ScrollView follow binding is missing".to_owned());
                }
                None => false,
            };
            let scroll_to = match scroll_binding.as_ref().and_then(|name| states.get(name)) {
                Some(Value::Int(value)) => Some(*value),
                Some(_) => return Err("ScrollView scroll_to binding must be Int".to_owned()),
                None if scroll_binding.is_some() => {
                    return Err("ScrollView scroll_to binding is missing".to_owned());
                }
                None => None,
            };
            let lowered_children = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?;
            crate::view::controlled_scroll_view(*height, follow_bottom, scroll_to, lowered_children)
        }
        Widget::HorizontalScrollView { width, children } => View::HorizontalScrollView {
            width: *width,
            children: children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        },
        Widget::Spacer => View::Spacer,
        Widget::Text(template) => View::Text(render_template(template, states)?),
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
        },
        Widget::TextExpressionSecondary(expression) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: 16,
            role: TextRole::Caption,
        },
        Widget::TextAccent(template) => View::TextSized {
            text: render_template(template, states)?,
            size: 16,
            role: TextRole::Accent,
        },
        Widget::TextExpressionAccent(expression) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: 16,
            role: TextRole::Accent,
        },
        Widget::TextSecondarySized(template, size) => View::TextSized {
            text: render_template(template, states)?,
            size: *size,
            role: TextRole::Caption,
        },
        Widget::TextExpressionSecondarySized(expression, size) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: *size,
            role: TextRole::Caption,
        },
        Widget::TextAccentSized(template, size) => View::TextSized {
            text: render_template(template, states)?,
            size: *size,
            role: TextRole::Accent,
        },
        Widget::TextExpressionAccentSized(expression, size) => View::TextSized {
            text: evaluate(expression, states)?.display(),
            size: *size,
            role: TextRole::Accent,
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
        Widget::Slider {
            binding,
            min,
            max,
            action,
        } => {
            let Some(Value::Float(value)) = states.get(binding) else {
                return Err(format!("Slider binding `{binding}` must be Float"));
            };
            if !value.is_finite() || *value < *min || *value > *max {
                return Err(format!(
                    "Slider binding `{binding}` must be finite and within [{min}, {max}]"
                ));
            }
            View::Slider(SliderView::new(*value as f32, *min as f32, *max as f32).action_id(action))
        }
        Widget::DragValue {
            binding,
            min,
            max,
            action,
        } => {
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
        }
        Widget::Select {
            binding,
            action,
            options,
        } => {
            let Some(Value::String(selected)) = states.get(binding) else {
                return Err(format!("Select binding `{binding}` must be String"));
            };
            let localized_options = options
                .iter()
                .map(|option| {
                    Ok(crate::view::SelectOption::new(
                        &option.id,
                        render_template(&option.label, states)?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            // IDs remain canonical because actions return IDs. For projects
            // whose initial state stores the visible label, accept only one
            // exact label match rather than silently picking among duplicates.
            let selected_id = if options.iter().any(|option| option.id == *selected) {
                selected.clone()
            } else {
                let label_matches = localized_options
                    .iter()
                    .filter(|option| option.label == *selected)
                    .collect::<Vec<_>>();
                match label_matches.as_slice() {
                    [option] => option.id.clone(),
                    [] => {
                        return Err(format!(
                            "Select value `{selected}` matches neither an option ID nor a label"
                        ));
                    }
                    _ => {
                        return Err(format!(
                            "Select label `{selected}` is ambiguous; initialize the binding with an option ID"
                        ));
                    }
                }
            };
            View::Select(SelectView::new(selected_id, localized_options).action_id(action))
        }
        Widget::Tabs {
            binding,
            action,
            tabs,
        } => {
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
        }
        Widget::Button {
            label,
            action,
            tone,
            size,
            tooltip,
            disabled,
        } => {
            let is_disabled = match disabled {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("Button disabled expression must be Bool".to_owned()),
                },
                None => false,
            };
            let button = ButtonView::new(render_template(label, states)?)
                .action_id(action)
                .disabled(is_disabled);
            let button = if let Some(tooltip) = tooltip {
                button.tooltip(tooltip)
            } else {
                button
            };
            let button = match tone {
                ButtonTone::Primary => button.primary(),
                ButtonTone::Secondary => button.secondary(),
                ButtonTone::Destructive => button.destructive(),
            };
            let button = match size {
                ButtonSize::Small => button.small(),
                ButtonSize::Regular => button,
                ButtonSize::Large => button.large(),
            };
            View::Button(button)
        }
        Widget::TextField {
            binding,
            placeholder,
            action,
            submit_action,
            invalid,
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
            let mut field = TextFieldView::new(value, render_template(placeholder, states)?)
                .change_action_id(action)
                .invalid(invalid);
            if let Some(submit_action) = submit_action {
                field = field.submit_action_id(submit_action.clone());
            }
            View::TextField(field)
        }
        Widget::TextArea {
            binding,
            placeholder,
            height,
            action,
            submit_action,
        } => {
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
        }
        Widget::Svg {
            source,
            width,
            height,
        } => View::Svg {
            source: source.clone(),
            width: *width,
            height: *height,
            fit: ImageFit::Contain,
        },
        Widget::Icon { name, size } => View::Svg {
            source: crate::icons::svg(name, *size)
                .ok_or_else(|| format!("unknown Ame icon `{name}`"))?,
            width: *size,
            height: *size,
            fit: ImageFit::Contain,
        },
        Widget::Image {
            source,
            width,
            height,
        } => View::Image {
            source: source.clone(),
            width: *width,
            height: *height,
            fit: ImageFit::Cover,
        },
        Widget::AssetImage {
            asset_id,
            revision,
            width,
            height,
        } => View::AssetImage {
            asset_id: asset_id.clone(),
            revision: *revision,
            width: *width,
            height: *height,
            fit: ImageFit::Cover,
        },
        Widget::Checkbox {
            label,
            binding,
            mixed,
            action,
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
            View::Checkbox(
                CheckboxView::new(render_template(label, states)?, *value)
                    .indeterminate(indeterminate)
                    .action_id(action),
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
                return Err(format!("Rating binding `{binding}` must be between 0 and {max}"));
            }
            crate::view::Rating(*value as u8, *max, action.clone())
        }
        Widget::If {
            condition,
            then_widget,
            else_widget,
        } => {
            let value = evaluate(condition, states)?;
            let Value::Bool(condition_value) = value else {
                return Err("If condition must evaluate to Bool".to_owned());
            };
            View::If {
                condition: condition_value,
                then_view: Box::new(lower_widget(
                    then_widget,
                    states,
                    components,
                    component_stack,
                )?),
                else_view: else_widget
                    .as_ref()
                    .map(|widget| {
                        lower_widget(widget, states, components, component_stack).map(Box::new)
                    })
                    .transpose()?,
            }
        }
        Widget::Responsive {
            breakpoint: _,
            narrow: _,
            wide,
        } => {
            // For initial tree lowering without dynamic window width, lower wide branch default
            lower_widget(wide, states, components, component_stack)?
        }
        Widget::ComponentCall {
            name,
            arguments,
            children,
        } => {
            let component = components
                .get(name)
                .ok_or_else(|| format!("unknown component `{name}`"))?;
            if component_stack.contains(name) {
                return Err(format!("recursive component expansion involving `{name}`"));
            }
            let mut local_states = ScopedState::new(states);
            local_states.slot = children.as_deref().map(|widget| {
                if matches!(widget, Widget::Slot) {
                    states.slot_binding().unwrap_or((widget, states))
                } else {
                    (widget, states)
                }
            });
            let argument_map: HashMap<_, _> = arguments
                .iter()
                .map(|(argument_name, expression)| (argument_name.as_str(), expression))
                .collect();
            for parameter in &component.parameters {
                let expression = argument_map.get(parameter.name.as_str()).ok_or_else(|| {
                    format!("component `{name}` missing argument `{}`", parameter.name)
                })?;
                local_states.insert(
                    &parameter.name,
                    super::optionalize(parameter.ty, evaluate(expression, states)?),
                );
            }
            component_stack.push(name.clone());
            let result = lower_widget(&component.body, &local_states, components, component_stack);
            component_stack.pop();
            result?
        }
        Widget::ForEach {
            collection,
            item_name,
            key_field,
            filter,
            sort_by,
            sort_descending,
            height,
            row_height,
            overscan,
            source_id,
            body,
        } => {
            let value = states
                .get(collection)
                .ok_or_else(|| format!("unknown list binding `{collection}`"))?;
            let Value::List(items) = value else {
                return Err(format!(
                    "ForEach source `{collection}` is not a List<Record> binding"
                ));
            };
            let selected_indices = states.foreach_selection(
                items,
                ForEachSelectionSpec {
                    source_id,
                    collection,
                    item_name,
                    key_field,
                    filter: filter.as_ref(),
                    sort_by: sort_by.as_deref(),
                    sort_descending: *sort_descending,
                    validate_keys: height.is_some(),
                },
            )?;
            let total_count = selected_indices.len();
            let window = match (height, row_height, overscan) {
                (Some(height), Some(row_height), Some(overscan)) => {
                    let initial_count = ((*height as usize).div_ceil(*row_height as usize))
                        .saturating_add(*overscan as usize)
                        .max(1)
                        .min(total_count);
                    let requested = states
                        .virtual_list_range(source_id)
                        .unwrap_or(0..initial_count);
                    let start = requested.start.min(total_count);
                    let end = requested.end.max(start).min(total_count);
                    Some((*height, *row_height, *overscan, start, end))
                }
                (None, None, None) => None,
                _ => return Err("ForEach window configuration is incomplete".to_owned()),
            };
            let (start, end) = window
                .map(|(_, _, _, start, end)| (start, end))
                .unwrap_or((0, total_count));
            let mut rows = Vec::with_capacity(end - start);
            for index in &selected_indices[start..end] {
                let item = items
                    .get(*index)
                    .ok_or_else(|| "ForEach selection index is out of range".to_owned())?;
                let Value::Record(fields) = item else {
                    return Err(format!(
                        "ForEach source `{collection}` contains a non-record item"
                    ));
                };
                let key_value = fields.get(key_field).ok_or_else(|| {
                    format!("ForEach key field `{key_field}` is missing from an item")
                })?;
                let key = stable_key(key_value)?;
                let row_states = RecordScope::new(states, item_name, item);
                rows.push((
                    key,
                    lower_widget(body, &row_states, components, component_stack)?,
                ));
            }
            if let Some((height, row_height, overscan, start, _)) = window {
                View::virtual_list_windowed(
                    height,
                    row_height,
                    overscan,
                    total_count,
                    start,
                    source_id.clone(),
                    rows,
                )
            } else {
                View::ForEach(rows)
            }
        }
        Widget::Tree {
            collection,
            height,
            row_height,
            overscan,
            source_id,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
            select_action,
            toggle_action,
            ..
        } => {
            let Some(Value::List(items)) = states.get(collection) else {
                return Err(format!("Tree source `{collection}` is not a List<Record>"));
            };
            let visible_items = states.tree_visible_indices(
                source_id,
                collection,
                items,
                key_field,
                depth_field,
                label_field,
                has_children_field,
                expanded_field,
                selected_field,
            )?;
            let total_count = visible_items.len();
            let initial_count = ((*height as usize).div_ceil(*row_height as usize))
                .saturating_add(*overscan as usize)
                .max(1)
                .min(total_count);
            let requested = states
                .virtual_list_range(source_id)
                .unwrap_or(0..initial_count);
            let start_index = requested.start.min(total_count);
            let end_index = requested.end.max(start_index).min(total_count);
            let mut rows = Vec::with_capacity(end_index - start_index);
            for index in &visible_items[start_index..end_index] {
                let Value::Record(fields) = &items[*index] else {
                    continue;
                };
                let key_value = fields
                    .get(key_field)
                    .ok_or_else(|| format!("Tree row is missing key field `{key_field}`"))?;
                let key = stable_key(key_value)?;
                let depth = match fields.get(depth_field) {
                    Some(Value::Int(depth)) => *depth as usize,
                    _ => return Err(format!("Tree depth field `{depth_field}` must be Int")),
                };
                let label = match fields.get(label_field) {
                    Some(Value::String(label)) => label,
                    _ => return Err(format!("Tree label field `{label_field}` must be String")),
                };
                let read_bool = |field: &str| -> Result<bool, String> {
                    match fields.get(field) {
                        Some(Value::Bool(value)) => Ok(*value),
                        Some(_) => Err(format!("Tree field `{field}` must be Bool")),
                        None => Err(format!("Tree row is missing field `{field}`")),
                    }
                };
                let has_children = read_bool(has_children_field)?;
                let expanded = read_bool(expanded_field)?;
                let selected = read_bool(selected_field)?;

                let action_value = match key_value {
                    Value::String(value) => value.clone(),
                    Value::Int(value) => value.to_string(),
                    _ => return Err("Tree keys must be String or Int".to_owned()),
                };
                let disclosure = if has_children {
                    View::accessible(
                        View::Button(
                            ButtonView::new(if expanded { "⌄" } else { "›" })
                                .small()
                                .secondary()
                                .action_id(toggle_action)
                                .action_value(action_value.clone()),
                        ),
                        crate::view::AccessibilityRole::Button,
                        format!("{} {label}", if expanded { "Collapse" } else { "Expand" }),
                    )
                } else {
                    View::Frame {
                        width: Some(28),
                        height: Some(28),
                        child: Box::new(View::Text(String::new())),
                    }
                };
                let label_button = ButtonView::new(label)
                    .small()
                    .action_id(select_action)
                    .action_value(action_value.clone())
                    .selectable(source_id.clone(), action_value, selected);
                let label_button = if selected {
                    label_button.primary()
                } else {
                    label_button.secondary()
                };
                let label_button = View::accessible(
                    View::Button(label_button),
                    crate::view::AccessibilityRole::Button,
                    label.clone(),
                );
                let row = View::HStack(vec![disclosure, label_button]);
                rows.push((
                    key,
                    View::Frame {
                        width: None,
                        height: Some(*row_height),
                        child: Box::new(View::Padding {
                            insets: EdgeInsets {
                                left: depth as u32 * 16,
                                ..EdgeInsets::default()
                            },
                            child: Box::new(row),
                        }),
                    },
                ));
            }
            View::virtual_list_windowed(
                *height,
                *row_height,
                *overscan,
                total_count,
                start_index,
                source_id.clone(),
                rows,
            )
        }
        Widget::Table {
            collection,
            key_field,
            height,
            row_height,
            overscan,
            source_id,
            sort_action,
            selected_field,
            select_action,
            columns,
        } => {
            let Some(Value::List(items)) = states.get(collection) else {
                return Err(format!("Table source `{collection}` is not a List<Record>"));
            };
            const MAX_TABLE_ROWS: usize = 1_000_000;
            if items.len() > MAX_TABLE_ROWS {
                return Err(format!(
                    "Table source `{collection}` exceeds the {MAX_TABLE_ROWS} row safety limit"
                ));
            }
            if !states.virtual_list_keys_validated(collection, key_field) {
                let mut seen_keys = HashSet::with_capacity(items.len().min(4096));
                for item in items {
                    let Value::Record(fields) = item else {
                        return Err(format!(
                            "Table source `{collection}` contains a non-record item"
                        ));
                    };
                    let key = stable_key(fields.get(key_field).ok_or_else(|| {
                        format!("Table key field `{key_field}` is missing from a row")
                    })?)?;
                    if !seen_keys.insert(key.clone()) {
                        return Err(format!("Table contains duplicate row key `{key:?}`"));
                    }
                }
            }
            let first_visible = states.virtual_list_range(source_id).unwrap_or_else(|| {
                0..((*height as usize - *row_height as usize).div_ceil(*row_height as usize)
                    + *overscan as usize)
                    .min(items.len())
            });
            let start_index = first_visible.start.min(items.len());
            let end_index = first_visible.end.max(start_index).min(items.len());
            let mut rows = Vec::with_capacity(end_index - start_index);
            for item in &items[start_index..end_index] {
                let Value::Record(fields) = item else {
                    return Err(format!(
                        "Table source `{collection}` contains a non-record item"
                    ));
                };
                let key = stable_key(fields.get(key_field).ok_or_else(|| {
                    format!("Table key field `{key_field}` is missing from a row")
                })?)?;
                let key_text = match fields.get(key_field) {
                    Some(Value::String(value)) => value.clone(),
                    Some(Value::Int(value)) => value.to_string(),
                    _ => return Err("Table keys must be String or Int".to_owned()),
                };
                let selected =
                    selected_field
                        .as_ref()
                        .map_or(Ok(false), |field| match fields.get(field) {
                            Some(Value::Bool(value)) => Ok(*value),
                            Some(_) => Err(format!("Table selected field `{field}` must be Bool")),
                            None => Err(format!("Table row is missing selected field `{field}`")),
                        })?;
                let cells = columns
                    .iter()
                    .map(|column| {
                        let value = fields.get(&column.field).ok_or_else(|| {
                            format!("Table row is missing field `{}`", column.field)
                        })?;
                        Ok(View::Text(value.display()))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let row = View::Frame {
                    width: None,
                    height: Some(*row_height),
                    child: Box::new(View::grid(columns.len() as u32, 8, cells)),
                };
                let row = if let Some(action) = select_action {
                    View::selection_item(row, source_id.clone(), key_text, action.clone(), selected)
                } else {
                    row
                };
                rows.push((key, row));
            }
            let localized_columns = columns
                .iter()
                .map(|column| Ok((column, render_template(&column.label, states)?)))
                .collect::<Result<Vec<_>, String>>()?;
            let header_cells = localized_columns
                .iter()
                .map(|(column, label)| {
                    if let Some(action) = sort_action {
                        View::accessible(
                            View::Button(
                                ButtonView::new(label)
                                    .small()
                                    .secondary()
                                    .action_id(action)
                                    .action_value(&column.field),
                            ),
                            crate::view::AccessibilityRole::Button,
                            format!("Sort by {label}"),
                        )
                    } else {
                        View::Caption(label.clone())
                    }
                })
                .collect::<Vec<_>>();
            let header = View::Frame {
                width: None,
                height: Some(*row_height),
                child: Box::new(View::grid(columns.len() as u32, 8, header_cells)),
            };
            let list = View::virtual_list_windowed(
                height.saturating_sub(*row_height).max(1),
                *row_height,
                *overscan,
                items.len(),
                start_index,
                source_id.clone(),
                rows,
            );
            View::accessible(
                View::VStack(vec![header, list]),
                crate::view::AccessibilityRole::Group,
                "Table".to_owned(),
            )
        }
        Widget::DragSource {
            payload,
            action,
            child,
        } => {
            let payload = super::evaluate(payload, states)?;
            if !matches!(payload, Value::String(_) | Value::Int(_)) {
                return Err("DragSource payload must be String or Int".to_owned());
            }
            View::drag_source(
                action.clone(),
                payload.display(),
                lower_widget(child, states, components, component_stack)?,
            )
        }
        Widget::DropTarget { action, child, .. } => View::drop_target(
            action.clone(),
            lower_widget(child, states, components, component_stack)?,
        ),
        Widget::ContextMenu { items, child } => View::context_menu(
            lower_widget(child, states, components, component_stack)?,
            items
                .iter()
                .map(|(label, action)| {
                    Ok(crate::view::ContextMenuItem::new(
                        action,
                        render_template(label, states)?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?,
        ),
        Widget::Tooltip { child, .. }
        | Widget::FocusScope { child, .. }
        | Widget::SharedElement { child, .. }
        | Widget::Material { child, .. }
        | Widget::PointerLighting { child, .. }
        | Widget::SyncScroll { child, .. }
        | Widget::Transformable { child, .. }
        | Widget::NotificationToast { child, .. } => {
            lower_widget(child, states, components, component_stack)?
        }
        Widget::ManagedOverlay { id, base, overlay, .. } => {
            let is_active = match states.get(id) {
                Some(Value::Bool(b)) => *b,
                _ => match states.get(&format!("show_{id}")) {
                    Some(Value::Bool(b)) => *b,
                    _ => false,
                },
            };
            let base_view = lower_widget(base, states, components, component_stack)?;
            if is_active {
                View::overlay(
                    base_view,
                    lower_widget(overlay, states, components, component_stack)?,
                )
            } else {
                base_view
            }
        }
        Widget::CompositeInput { label, children } => {
            let mut views = Vec::with_capacity(children.len() + 1);
            if !label.is_empty() {
                views.push(View::Text(label.clone()));
            }
            for c in children {
                views.push(lower_widget(c, states, components, component_stack)?);
            }
            View::HStack(views)
        }
        Widget::EmptyState { collection, on_empty, content } => {
            let is_empty = match states.get(collection) {
                Some(Value::List(items)) => items.is_empty(),
                _ => false,
            };
            if is_empty {
                lower_widget(on_empty, states, components, component_stack)?
            } else {
                lower_widget(content, states, components, component_stack)?
            }
        }
        Widget::EditableText {
            binding,
            action,
            ..
        } => {
            let current = states.get(binding).map(|v| v.display()).unwrap_or_default();
            View::TextField(crate::view::TextFieldView::new(binding, current).change_action_id(action))
        }
        Widget::AsyncBoundary {
            binding,
            loading,
            error,
            content,
        } => {
            // Evaluates loading/error/content based on status binding if present
            if let Some(val) = states.get(binding) {
                let status_str = val.display();
                if status_str == "loading" {
                    lower_widget(loading, states, components, component_stack)?
                } else if status_str == "error" && error.is_some() {
                    lower_widget(error.as_ref().unwrap(), states, components, component_stack)?
                } else {
                    lower_widget(content, states, components, component_stack)?
                }
            } else {
                lower_widget(content, states, components, component_stack)?
            }
        }
        Widget::VirtualList {
            collection,
            item_name,
            key_field,
            height,
            row_height,
            overscan,
            body,
        } => {
            let Some(Value::List(items)) = states.get(collection) else {
                return Err(format!(
                    "VirtualList source `{collection}` is not a List<Record>"
                ));
            };
            let total_count = items.len();
            let initial_count = ((*height as usize).div_ceil(*row_height as usize))
                .saturating_add(*overscan as usize)
                .max(1)
                .min(total_count);
            let requested = states
                .virtual_list_range(collection)
                .unwrap_or(0..initial_count);
            let start_index = requested.start.min(total_count);
            let end_index = requested.end.max(start_index).min(total_count);
            let mut rows = Vec::with_capacity(end_index - start_index);
            if !states.virtual_list_keys_validated(collection, key_field) {
                let mut seen_keys = HashSet::with_capacity(total_count.min(4096));
                for item in items {
                    let Value::Record(fields) = item else {
                        return Err(format!(
                            "VirtualList source `{collection}` contains a non-record item"
                        ));
                    };
                    let key = stable_key(fields.get(key_field).ok_or_else(|| {
                        format!("VirtualList key field `{key_field}` is missing from an item")
                    })?)?;
                    if !seen_keys.insert(key.clone()) {
                        return Err(format!("VirtualList contains duplicate key `{key:?}`"));
                    }
                }
            }
            for item in &items[start_index..end_index] {
                let Value::Record(fields) = item else {
                    continue;
                };
                let key = stable_key(fields.get(key_field).ok_or_else(|| {
                    format!("VirtualList key field `{key_field}` is missing from an item")
                })?)?;
                let row_states = RecordScope::new(states, item_name, item);
                rows.push((
                    key,
                    lower_widget(body, &row_states, components, component_stack)?,
                ));
            }
            View::virtual_list_windowed(
                *height,
                *row_height,
                *overscan,
                total_count,
                start_index,
                collection.clone(),
                rows,
            )
        }
    })
}

fn stable_key(value: &Value) -> Result<StableKey, String> {
    match value {
        Value::String(value) => Ok(StableKey::from(value.clone())),
        Value::Int(value) => Ok(StableKey::from(*value)),
        _ => Err("ForEach keys must be String or Int record fields".to_owned()),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_widget(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<Assignment>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, AmeType>,
    bindings: &HashSet<String>,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<(), String> {
    match widget {
        Widget::Canvas(_) | Widget::Slot => {}
        Widget::Center(children) | Widget::Card(children) => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Overlay {
            children,
            dismiss_action,
        } => {
            if children.len() != 2 {
                return Err("Overlay requires exactly two children: base and foreground".to_owned());
            }
            if let Some(action) = dismiss_action
                && !actions.contains_key(action)
                && !host_actions.contains(action)
            {
                return Err(format!(
                    "overlay refers to unknown dismissal action `{action}`"
                ));
            }
            if let Some(action) = dismiss_action
                && host_action_types.contains_key(action)
            {
                return Err(format!(
                    "overlay dismissal action `{action}` cannot require a value"
                ));
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Indent { depth, child } => {
            if check_expression(depth, state_types)? != AmeType::Int {
                return Err("Indent depth expression must have type Int".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::PaddingXY {
            horizontal,
            vertical,
            child,
        } => {
            if *horizontal > 16_384 || *vertical > 16_384 {
                return Err("Padding must not exceed 16384 logical pixels".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::MaxWidth { width, child } => {
            if *width == 0 || *width > 16_384 {
                return Err("MaxWidth must be between 1 and 16384 logical pixels".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Frame {
            width,
            height,
            child,
        } => {
            if [width, height]
                .into_iter()
                .flatten()
                .any(|dimension| !(1..=16_384).contains(dimension))
            {
                return Err(
                    "Frame dimensions must be between 1 and 16384 logical pixels".to_owned(),
                );
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::MinWidth { width, child } => {
            if *width == 0 || *width > 16_384 {
                return Err("MinWidth must be between 1 and 16384 logical pixels".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Grow { weight, child } => {
            if !(1..=64).contains(weight) {
                return Err("Grow weight must be between 1 and 64".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Align { child, .. } => {
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Dialog {
            open,
            action,
            base,
            content,
        } => {
            if check_expression(open, state_types)? != AmeType::Bool {
                return Err("Dialog open condition must be Bool".to_owned());
            }
            if !actions.contains_key(action) {
                return Err(format!(
                    "Dialog refers to unknown dismissal action `{action}`"
                ));
            }
            if host_action_types.contains_key(action) {
                return Err(format!(
                    "Dialog dismissal action `{action}` cannot require a value"
                ));
            }
            validate_widget(
                base,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            validate_widget(
                content,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::ScrollView {
            height,
            follow_binding,
            scroll_binding,
            children,
        } => {
            if *height == 0 || *height > 16_384 {
                return Err(
                    "ScrollView height must be between 1 and 16384 logical pixels".to_owned(),
                );
            }
            if let Some(binding) = follow_binding
                && state_types.get(binding) != Some(&AmeType::Bool)
            {
                return Err(format!(
                    "ScrollView follow binding `{binding}` must be Bool"
                ));
            }
            if let Some(binding) = scroll_binding
                && state_types.get(binding) != Some(&AmeType::Int)
            {
                return Err(format!(
                    "ScrollView scroll_to binding `{binding}` must be Int"
                ));
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::HorizontalScrollView { width, children } => {
            if *width == 0 || *width > 32768 {
                return Err("HorizontalScrollView width must be between 1 and 32768".to_owned());
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Spacer => {}
        Widget::Svg { width, height, .. } => {
            if *width == 0 || *height == 0 || *width > 16_384 || *height > 16_384 {
                return Err("Svg dimensions must be between 1 and 16384 logical pixels".to_owned());
            }
        }
        Widget::Icon { name, size } => {
            if !(8..=256).contains(size) || crate::icons::svg(name, *size).is_none() {
                return Err(format!("invalid Ame icon `{name}` or icon size `{size}`"));
            }
        }
        Widget::Image { width, height, .. } => {
            if *width == 0 || *height == 0 || *width > 4096 || *height > 4096 {
                return Err("Image dimensions must be between 1 and 4096 logical pixels".to_owned());
            }
        }
        Widget::AssetImage {
            asset_id,
            revision,
            width,
            height,
        } => {
            if asset_id.is_empty()
                || asset_id.chars().count() > 1024
                || *revision > crate::asset::MAX_SAFE_ASSET_REVISION
                || *width == 0
                || *height == 0
                || *width > 4096
                || *height > 4096
            {
                return Err(
                    "AssetImage ID, revision, or dimensions are outside the supported range"
                        .to_owned(),
                );
            }
        }
        Widget::Stack { children, .. }
        | Widget::Wrap { children, .. }
        | Widget::ZStack(children) => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Positioned {
            top,
            right,
            bottom,
            left,
            child,
        } => {
            if [top, right, bottom, left]
                .into_iter()
                .flatten()
                .any(|offset| *offset > 32768)
            {
                return Err("Positioned offsets must be at most 32768 logical pixels".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::SplitPane {
            binding,
            action,
            first,
            second,
            ..
        } => {
            validate_control_value_path(
                binding,
                AmeType::Float,
                "SplitPane",
                state_types,
                bindings,
            )?;
            if !host_actions.contains(action) {
                return Err(format!(
                    "SplitPane requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::Float, host_action_types)?;
            for child in [first.as_ref(), second.as_ref()] {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::TextWeight { child, .. } | Widget::TextContrast { child, .. } => validate_widget(
            child,
            state_types,
            actions,
            host_actions,
            host_action_types,
            bindings,
            components,
            component_stack,
            records,
            collection_types,
        )?,
        Widget::Opacity { binding, child, .. } => {
            validate_control_value_path(binding, AmeType::Float, "Opacity", state_types, bindings)?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Grid {
            columns,
            spacing,
            children,
        } => {
            if !(1..=16).contains(columns) || *spacing > 256 {
                return Err("Grid columns must be 1–16 and spacing at most 256".to_owned());
            }
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::GridSpan {
            column,
            row,
            columns,
            rows,
            child,
        } => {
            if !(1..=16).contains(columns)
                || !(1..=256).contains(rows)
                || column.is_some_and(|value| !(1..=16).contains(&value))
                || row.is_some_and(|value| !(1..=256).contains(&value))
            {
                return Err("GridSpan columns must be 1–16 and rows 1–256".to_owned());
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::If {
            condition,
            then_widget,
            else_widget,
        } => {
            if check_expression(condition, state_types)? != AmeType::Bool {
                return Err("If condition must evaluate to Bool".to_owned());
            }
            validate_widget(
                then_widget,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            if let Some(widget) = else_widget {
                validate_widget(
                    widget,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Responsive {
            narrow,
            wide,
            ..
        } => {
            validate_widget(
                narrow,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            validate_widget(
                wide,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::ProgressBar(ProgressBarValue::Binding(name)) => {
            validate_control_value_path(name, AmeType::Int, "ProgressBar", state_types, bindings)?
        }
        Widget::ProgressBar(ProgressBarValue::Literal(_)) => {}
        Widget::Slider {
            binding,
            min,
            max,
            action,
        } => {
            validate_control_value_path(binding, AmeType::Float, "Slider", state_types, bindings)?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err("Slider bounds must be finite f32 values with min < max".to_owned());
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!("Slider requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::Float, host_action_types)?;
            }
        }
        Widget::DragValue {
            binding,
            min,
            max,
            action,
        } => {
            validate_control_value_path(
                binding,
                AmeType::Float,
                "DragValue",
                state_types,
                bindings,
            )?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err("DragValue bounds must be finite f32 values with min < max".to_owned());
            }
            if !host_actions.contains(action) {
                return Err(format!(
                    "DragValue requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::Float, host_action_types)?;
        }
        Widget::Tabs {
            binding,
            action,
            tabs,
        } => {
            validate_control_value_path(binding, AmeType::String, "Tabs", state_types, bindings)?;
            if !host_actions.contains(action) {
                return Err(format!("Tabs requires a declared host action `{action}`"));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
            for tab in tabs {
                validate_template(&tab.label, state_types)?;
                validate_widget(
                    &tab.content,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::Select {
            binding,
            action,
            options,
        } => {
            validate_control_value_path(binding, AmeType::String, "Select", state_types, bindings)?;
            for option in options {
                validate_template(&option.label, state_types)?;
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!("Select requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if options
                .iter()
                .any(|option| option.label.trim().is_empty() || option.label.chars().count() > 1024)
            {
                return Err("Select option labels must contain 1–1024 characters".to_owned());
            }
        }
        Widget::Tree {
            collection,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
            select_action,
            toggle_action,
            ..
        } => {
            if !bindings.contains(collection)
                || state_types.get(collection) != Some(&AmeType::ListRecord)
            {
                return Err(format!(
                    "Tree source `{collection}` must be a List<Record> binding"
                ));
            }
            let record_name = collection_types
                .get(collection)
                .ok_or_else(|| format!("Tree source `{collection}` has no record type"))?;
            let fields = records
                .get(record_name)
                .ok_or_else(|| format!("unknown Tree record type `{record_name}`"))?;
            let require_field = |name: &str, expected: AmeType| -> Result<(), String> {
                match fields.get(name) {
                    Some(actual) if *actual == expected => Ok(()),
                    Some(actual) => Err(format!(
                        "Tree field `{name}` must be {expected:?}, got {actual:?}"
                    )),
                    None => Err(format!("Tree record `{record_name}` has no field `{name}`")),
                }
            };
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("Tree record `{record_name}` has no key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err("Tree key field must be Int or String".to_owned());
            }
            require_field(depth_field, AmeType::Int)?;
            require_field(label_field, AmeType::String)?;
            require_field(has_children_field, AmeType::Bool)?;
            require_field(expanded_field, AmeType::Bool)?;
            require_field(selected_field, AmeType::Bool)?;
            for action in [select_action, toggle_action] {
                if !host_actions.contains(action) {
                    return Err(format!("Tree requires declared host action `{action}`"));
                }
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
        }
        Widget::Table {
            collection,
            key_field,
            height,
            row_height,
            overscan,
            sort_action,
            selected_field,
            select_action,
            columns,
            ..
        } => {
            if !bindings.contains(collection)
                || state_types.get(collection) != Some(&AmeType::ListRecord)
            {
                return Err(format!(
                    "Table source `{collection}` must be a List<Record> binding"
                ));
            }
            if *height <= *row_height || *row_height == 0 || *overscan > 64 {
                return Err("Table height must exceed row_height; row_height must be positive and overscan 0–64".to_owned());
            }
            let record_name = collection_types
                .get(collection)
                .ok_or_else(|| format!("Table source `{collection}` has no record type"))?;
            let fields = records
                .get(record_name)
                .ok_or_else(|| format!("unknown Table record type `{record_name}`"))?;
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("Table record `{record_name}` has no key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err("Table key field must be Int or String".to_owned());
            }
            if selected_field.is_some() != select_action.is_some() {
                return Err(
                    "Table selection requires both `selected: field` and `select_action: action`"
                        .to_owned(),
                );
            }
            if let Some(field) = selected_field
                && fields.get(field) != Some(&AmeType::Bool)
            {
                return Err(format!("Table selected field `{field}` must be Bool"));
            }
            for column in columns {
                validate_template(&column.label, state_types)?;
                let ty = fields.get(&column.field).ok_or_else(|| {
                    format!(
                        "Table record `{record_name}` has no column field `{}`",
                        column.field
                    )
                })?;
                if !matches!(
                    ty,
                    AmeType::Int
                        | AmeType::Float
                        | AmeType::Bool
                        | AmeType::String
                        | AmeType::Optional(_)
                ) {
                    return Err(format!(
                        "Table column `{}` must be a scalar field",
                        column.field
                    ));
                }
            }
            if let Some(action) = sort_action {
                if !host_actions.contains(action) {
                    return Err(format!("Table requires a declared sort action `{action}`"));
                }
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if let Some(action) = select_action {
                if !host_actions.contains(action) {
                    return Err(format!(
                        "Table requires a declared selection action `{action}`"
                    ));
                }
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
        }
        Widget::DragSource {
            payload,
            action,
            child,
        } => {
            if !matches!(
                check_expression(payload, state_types)?,
                AmeType::String | AmeType::Int
            ) {
                return Err("DragSource payload expression must produce String or Int".to_owned());
            }
            if !host_actions.contains(action) {
                return Err(format!(
                    "DragSource requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::DropTarget { action, child, .. } => {
            if !host_actions.contains(action) {
                return Err(format!(
                    "DropTarget requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::ContextMenu { items, child } => {
            for (label, action) in items {
                validate_template(label, state_types)?;
                if !host_actions.contains(action) {
                    return Err(format!(
                        "ContextMenu requires declared host action `{action}`"
                    ));
                }
            }
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Tooltip { child, .. }
        | Widget::FocusScope { child, .. }
        | Widget::SharedElement { child, .. }
        | Widget::Material { child, .. }
        | Widget::PointerLighting { child, .. }
        | Widget::SyncScroll { child, .. }
        | Widget::Transformable { child, .. }
        | Widget::NotificationToast { child, .. } => {
            validate_widget(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::CompositeInput { children, .. } => {
            for child in children {
                validate_widget(
                    child,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
        }
        Widget::ManagedOverlay { base, overlay, .. } => {
            validate_widget(
                base,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            validate_widget(
                overlay,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::EmptyState { collection, on_empty, content } => {
            if !state_types.contains_key(collection) && !bindings.contains(collection) {
                return Err(format!("unknown collection `{collection}` in EmptyState"));
            }
            validate_widget(
                on_empty,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            validate_widget(
                content,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::EditableText {
            binding,
            action,
            cancel_action,
            ..
        } => {
            if !state_types.contains_key(binding) && !bindings.contains(binding) {
                return Err(format!("unknown editable text binding `{binding}`"));
            }
            if !host_actions.contains(action) && !actions.contains_key(action) {
                return Err(format!("unknown editable text action `{action}`"));
            }
            if let Some(cancel) = cancel_action
                && !host_actions.contains(cancel)
                && !actions.contains_key(cancel)
            {
                return Err(format!("unknown editable text cancel action `{cancel}`"));
            }
        }
        Widget::AsyncBoundary {
            binding,
            loading,
            error,
            content,
        } => {
            if !state_types.contains_key(binding) && !bindings.contains(binding) {
                return Err(format!("unknown async status binding `{binding}`"));
            }
            validate_widget(
                loading,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
            if let Some(err_widget) = error {
                validate_widget(
                    err_widget,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
            validate_widget(
                content,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Text(template)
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
        Widget::ComponentCall {
            name,
            arguments,
            children,
        } => {
            let component = components
                .get(name)
                .ok_or_else(|| format!("unknown component `{name}`"))?;
            if component_stack.contains(name) {
                return Err(format!("recursive component definition involving `{name}`"));
            }
            if component.has_children_slot != children.is_some() {
                return Err(if component.has_children_slot {
                    format!("component `{name}` requires child content for its `slot`")
                } else {
                    format!("component `{name}` does not declare a `slot`")
                });
            }
            if arguments.len() != component.parameters.len() {
                return Err(format!(
                    "component `{name}` expects {} arguments, got {}",
                    component.parameters.len(),
                    arguments.len()
                ));
            }
            let mut argument_values = HashMap::new();
            for (argument_name, expression) in arguments {
                if argument_values
                    .insert(argument_name.as_str(), expression)
                    .is_some()
                {
                    return Err(format!(
                        "duplicate argument `{argument_name}` for component `{name}`"
                    ));
                }
            }
            if let Some(children) = children {
                validate_widget(
                    children,
                    state_types,
                    actions,
                    host_actions,
                    host_action_types,
                    bindings,
                    components,
                    component_stack,
                    records,
                    collection_types,
                )?;
            }
            let mut scoped_types = state_types.clone();
            for parameter in &component.parameters {
                let expression = argument_values
                    .get(parameter.name.as_str())
                    .ok_or_else(|| {
                        format!(
                            "component `{name}` is missing argument `{}`",
                            parameter.name
                        )
                    })?;
                let actual = check_expression(expression, state_types)?;
                let optional_promotion = matches!(
                    (parameter.ty, actual),
                    (AmeType::Optional(ScalarType::Int), AmeType::Int)
                        | (AmeType::Optional(ScalarType::Float), AmeType::Float)
                        | (AmeType::Optional(ScalarType::Bool), AmeType::Bool)
                        | (AmeType::Optional(ScalarType::String), AmeType::String)
                );
                if actual != parameter.ty
                    && !optional_promotion
                    && !(matches!(parameter.ty, AmeType::Optional(_))
                        && is_null_literal(expression))
                {
                    return Err(format!(
                        "component `{name}` argument `{}` expects {}, got {}",
                        parameter.name,
                        parameter.ty.name(),
                        actual.name()
                    ));
                }
                // A nested component's lexical parameters may shadow its
                // caller's parameters; only parameters colliding with app
                // state are rejected when the component is declared.
                scoped_types.insert(parameter.name.clone(), parameter.ty);
            }
            component_stack.push(name.clone());
            let result = validate_widget(
                &component.body,
                &scoped_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            );
            component_stack.pop();
            result?;
        }
        Widget::ForEach {
            collection,
            item_name,
            key_field,
            body,
            ..
        }
        | Widget::VirtualList {
            collection,
            item_name,
            key_field,
            body,
            ..
        } => {
            let label = if matches!(widget, Widget::VirtualList { .. }) {
                "VirtualList"
            } else {
                "ForEach"
            };
            if let Widget::VirtualList {
                height,
                row_height,
                overscan,
                ..
            } = widget
                && (*height == 0
                    || *height > 16_384
                    || *row_height == 0
                    || *row_height > 4096
                    || *overscan > 64)
            {
                return Err("VirtualList height must be 1–16384, row_height 1–4096, and overscan at most 64".to_owned());
            }
            if let Widget::ForEach {
                height,
                row_height,
                overscan,
                ..
            } = widget
            {
                match (height, row_height, overscan) {
                    (None, None, None) => {}
                    (Some(height), Some(row_height), Some(overscan))
                        if (1..=16_384).contains(height)
                            && (1..=4096).contains(row_height)
                            && *overscan <= 64 => {}
                    (Some(_), Some(_), Some(_)) => {
                        return Err("ForEach height must be 1–16384, row_height 1–4096, and overscan at most 64".to_owned());
                    }
                    _ => {
                        return Err("ForEach window configuration requires height, row_height, and overscan together".to_owned());
                    }
                }
            }
            if !bindings.contains(collection) {
                return Err(format!(
                    "{label} requires an app-level list `bind`, got `{collection}`"
                ));
            }
            if state_types.get(collection) != Some(&AmeType::ListRecord) {
                return Err(format!(
                    "{label} source `{collection}` must have type List<Record>"
                ));
            }
            let record_name = collection_types
                .get(collection)
                .ok_or_else(|| format!("{label} source `{collection}` has no record type"))?;
            let fields = records
                .get(record_name)
                .ok_or_else(|| format!("unknown record type `{record_name}`"))?;
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("record `{record_name}` has no stable key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err(format!("{label} key `{key_field}` must be Int or String"));
            }
            if state_types.contains_key(item_name) {
                return Err(format!("{label} item name `{item_name}` shadows app state"));
            }
            let mut item_types = state_types.clone();
            item_types.insert(item_name.clone(), AmeType::ListRecord);
            for (field, ty) in fields {
                let path = format!("{item_name}.{field}");
                item_types.insert(path.clone(), *ty);
                super::parser::insert_record_path_types(&path, *ty, records, &mut item_types);
            }
            if let Widget::ForEach {
                filter: Some(filter),
                ..
            } = widget
                && check_expression(filter, &item_types)? != AmeType::Bool
            {
                return Err("ForEach where condition must be Bool".to_owned());
            }
            if let Widget::ForEach {
                sort_by: Some(sort_by),
                ..
            } = widget
            {
                let Some(sort_type) = fields.get(sort_by) else {
                    return Err(format!(
                        "record `{record_name}` has no sort field `{sort_by}`"
                    ));
                };
                if !matches!(
                    sort_type,
                    AmeType::Int | AmeType::Float | AmeType::Bool | AmeType::String
                ) {
                    return Err(format!("ForEach sort field `{sort_by}` must be scalar"));
                }
            }
            validate_widget(
                body,
                &item_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                component_stack,
                records,
                collection_types,
            )?;
        }
        Widget::Button {
            label,
            action,
            disabled,
            ..
        } => {
            validate_template(label, state_types)?;
            if !actions.contains_key(action) {
                return Err(format!("button refers to unknown action `{action}`"));
            }
            if let Some(disabled) = disabled
                && check_expression(disabled, state_types)? != AmeType::Bool
            {
                return Err("Button disabled expression must have type Bool".to_owned());
            }
        }
        Widget::TextField {
            binding,
            action,
            submit_action,
            invalid,
            placeholder,
        } => {
            validate_template(placeholder, state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextField",
                state_types,
                bindings,
            )?;
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!(
                    "TextField requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if let Some(submit_action) = submit_action
                && !actions.contains_key(submit_action)
            {
                return Err(format!(
                    "TextField refers to unknown submit action `{submit_action}`"
                ));
            }
            if let Some(invalid) = invalid
                && check_expression(invalid, state_types)? != AmeType::Bool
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
            validate_template(placeholder, state_types)?;
            validate_control_value_path(
                binding,
                AmeType::String,
                "TextArea",
                state_types,
                bindings,
            )?;
            if *height == 0 || *height > 16_384 {
                return Err("TextArea height must be between 1 and 16384 logical pixels".to_owned());
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!(
                    "TextArea requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if let Some(submit_action) = submit_action
                && !actions.contains_key(submit_action)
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
            validate_control_value_path(binding, AmeType::Bool, "Checkbox", state_types, bindings)?;
            validate_template(label, state_types)?;
            if let Some(expression) = mixed
                && check_expression(expression, state_types)? != AmeType::Bool
            {
                return Err("Checkbox `mixed` expression must be Bool".to_owned());
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!(
                    "Checkbox requires a declared host action `{action}`"
                ));
            }
            if !is_implicit_binding_action(action) {
                register_host_action_type(action, AmeType::Bool, host_action_types)?;
            }
        }
        Widget::Rating {
            binding,
            max,
            action,
        } => {
            validate_control_value_path(binding, AmeType::Int, "Rating", state_types, bindings)?;
            if !(1..=10).contains(max) {
                return Err("Rating max must be between 1 and 10".to_owned());
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!("Rating requires a declared host action `{action}`"));
            }
            if !is_implicit_binding_action(action) {
                // Rating is rendered as ordinary star buttons whose established
                // action payload is text; only the implicit binding bridge parses
                // that payload back into the Int state value.
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
        }
    }
    Ok(())
}

fn is_implicit_binding_action(action: &str) -> bool {
    action.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX)
}

fn register_host_action_type(
    action: &str,
    value_type: AmeType,
    action_types: &mut HashMap<String, AmeType>,
) -> Result<(), String> {
    if let Some(previous) = action_types.insert(action.to_owned(), value_type)
        && previous != value_type
    {
        return Err(format!(
            "host action `{action}` is used with incompatible value types {} and {}",
            previous.name(),
            value_type.name()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lower_button_and_tone_evaluates_correctly() {
        let runtime = crate::lang::compile(
            "test_lower.ame",
            r#"
app LowerTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action act;
  bind is_disabled: Bool = true;
  view {
    Button("Submit", action: act, tone: destructive, size: large, disabled: is_disabled)
  }
}
"#,
        )
        .expect("compiles successfully");

        let tree = runtime.view_tree().expect("lowers to view tree");
        assert_eq!(tree.version, ViewTree::CURRENT_VERSION);
    }
}
