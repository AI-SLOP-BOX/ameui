use super::*;

const MAX_MARKDOWN_CHARACTERS: usize = 32_768;
const MAX_MARKDOWN_SPANS: usize = 2_048;

fn compare_table_values(left: Option<&Value>, right: Option<&Value>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (left, right) {
        (Some(Value::Int(left)), Some(Value::Int(right))) => left.cmp(right),
        (Some(Value::Float(left)), Some(Value::Float(right))) => left.total_cmp(right),
        (Some(Value::Bool(left)), Some(Value::Bool(right))) => left.cmp(right),
        (Some(Value::String(left)), Some(Value::String(right))) => left.cmp(right),
        (Some(Value::Optional(None)), Some(Value::Optional(None))) => Ordering::Equal,
        (Some(Value::Optional(None)), _) => Ordering::Less,
        (_, Some(Value::Optional(None))) => Ordering::Greater,
        (Some(Value::Optional(Some(left))), Some(Value::Optional(Some(right)))) => {
            compare_table_values(Some(left), Some(right))
        }
        (Some(left), Some(right)) => left.display().cmp(&right.display()),
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
    }
}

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
        role: None,
        target,
        letter_spacing: None,
        font_family: None,
        font_scale_per_mille: None,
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
                View::Stack {
                    axis: *axis,
                    spacing: *spacing,
                    children,
                }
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
        Widget::MultiSplit {
            axis,
            action,
            ratio_bindings,
            children,
        } => {
            let mut weights = Vec::with_capacity(children.len());
            let mut remaining = 1.0_f64;
            for binding in ratio_bindings {
                let Some(Value::Float(ratio)) = states.get(binding) else {
                    return Err(format!(
                        "MultiSplit divider binding `{binding}` must be Float"
                    ));
                };
                if !ratio.is_finite() || !(0.05..=0.95).contains(ratio) {
                    return Err(format!(
                        "MultiSplit divider binding `{binding}` must be between 0.05 and 0.95"
                    ));
                }
                weights.push((remaining * ratio) as f32);
                remaining *= 1.0 - ratio;
            }
            weights.push(remaining as f32);
            let panes = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?;
            crate::view::multi_split_pane_with_action(
                *axis,
                panes,
                weights.clone(),
                Some(action.clone()),
                |_, _| {},
            )
            .map_err(|error| format!("invalid MultiSplit: {error}"))?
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
        Widget::Scale {
            factor,
            animation,
            child,
        } => {
            let Value::Float(factor) = evaluate(factor, states)? else {
                return Err("Scale factor must evaluate to Float".to_owned());
            };
            if !factor.is_finite() || !(0.01..=100.0).contains(&factor) {
                return Err("Scale factor must be finite and between 0.01 and 100".to_owned());
            }
            View::Scale {
                factor: factor as f32,
                animation: *animation,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::AdaptiveGrid {
            min_item_width,
            max_item_width,
            max_columns,
            spacing,
            children,
        } => {
            let spacing = match evaluate(spacing, states)? {
                Value::Int(value) => value as u32,
                Value::Float(value) if value.is_finite() && (0.0..=256.0).contains(&value) => {
                    value as u32
                }
                _ => return Err("AdaptiveGrid spacing must be a number 0-256".to_owned()),
            };
            let spec = crate::view::AdaptiveGridSpec {
                min_item_width: *min_item_width,
                max_item_width: *max_item_width,
                max_columns: *max_columns,
                spacing,
            };
            if !spec.is_valid() {
                return Err("AdaptiveGrid parameters are outside the supported ranges".to_owned());
            }
            View::adaptive_grid(
                spec,
                children
                    .iter()
                    .map(|child| lower_widget(child, states, components, component_stack))
                    .collect::<Result<Vec<_>, _>>()?,
            )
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
        Widget::SettingsRow {
            label,
            label_width,
            children,
        } => {
            let controls = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?;
            // One shared label track aligns controls across sibling settings
            // rows, while Grow lets each control area use the remaining width.
            View::HStack(vec![
                View::Text(label.clone()).frame(Some(*label_width), None),
                View::HStack(controls).grow(1),
            ])
        }
        Widget::SettingsSection { title, children } => {
            let mut section = vec![View::Caption(title.clone())];
            for child in children {
                section.push(
                    lower_widget(child, states, components, component_stack)?.padding_insets(
                        crate::view::EdgeInsets {
                            top: 0,
                            right: 0,
                            bottom: 0,
                            left: 12,
                        },
                    ),
                );
            }
            View::VStack(section)
        }
        Widget::AttachedButton {
            label,
            action,
            child,
        } => {
            let input = lower_widget(child, states, components, component_stack)?.grow(1);
            let button = View::Button(ButtonView::new(label).action_id(action).secondary());
            // A zero-gap horizontal group keeps the trailing browse action
            // adjacent to its field while preserving normal focus and input nodes.
            View::Stack {
                axis: StackAxis::Horizontal,
                spacing: 0,
                children: vec![input, button],
            }
        }
        Widget::SettingsCard { title, children } => {
            let mut content = Vec::with_capacity(children.len() + 1);
            content.push(View::Caption(title.clone()));
            for child in children {
                content.push(lower_widget(child, states, components, component_stack)?);
            }
            View::CardStyled {
                children: vec![View::Stack {
                    axis: StackAxis::Vertical,
                    spacing: 12,
                    children: content,
                }],
                padding: Some(16),
                spacing: Some(12),
                hover_color: None,
                hover_border_color: None,
                hover_duration_ms: None,
                hover_easing: None,
                hover_elevation: None,
                hover_strength: None,
                hover_scale: None,
                background_color: None,
                border_color: None,
                radius: None,
                border: None,
            }
        }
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
        Widget::CardStyled {
            children,
            padding,
            spacing,
            hover_color,
            hover_border_color,
            hover_duration_ms,
            hover_easing,
            hover_elevation,
            hover_strength,
            hover_scale,
            background_color,
            border_color,
            radius,
            border,
        } => View::CardStyled {
            children: children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
            padding: *padding,
            spacing: *spacing,
            hover_color: hover_color.clone(),
            hover_border_color: hover_border_color.clone(),
            hover_duration_ms: *hover_duration_ms,
            hover_easing: *hover_easing,
            hover_elevation: *hover_elevation,
            hover_strength: *hover_strength,
            hover_scale: *hover_scale,
            background_color: background_color.clone(),
            border_color: border_color.clone(),
            radius: *radius,
            border: *border,
        },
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
            animation,
            child,
        } => View::Frame {
            width: *width,
            height: *height,
            animation: *animation,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::RelativeFrame {
            height,
            min_height,
            max_height,
            child,
        } => {
            let height = match evaluate(height, states)? {
                Value::Int(value) => value as f32,
                Value::Float(value) => value as f32,
                _ => return Err("RelativeFrame height must evaluate to a number".to_owned()),
            };
            if !height.is_finite() || !(0.0..=4.0).contains(&height) {
                return Err("RelativeFrame height must be a finite fraction from 0 to 4".to_owned());
            }
            View::relative_height(
                lower_widget(child, states, components, component_stack)?,
                height,
                *min_height,
                *max_height,
            )
        }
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
        Widget::DatePicker { binding, action } => {
            let Some(Value::String(date)) = states.get(binding) else {
                return Err(format!("DatePicker binding `{binding}` must be String"));
            };
            if crate::view::parse_iso_date(date).is_none() {
                return Err(format!(
                    "DatePicker binding `{binding}` must use a valid YYYY-MM-DD date"
                ));
            }
            let action = action
                .clone()
                .unwrap_or_else(|| format!("{IMPLICIT_BINDING_ACTION_PREFIX}{binding}"));
            View::DatePicker(crate::view::DatePickerView::new(date.clone()).action_id(action))
        }
        Widget::Accordion {
            header,
            expanded,
            body,
        } => {
            let expanded = match expanded {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("Accordion expanded must be Bool".to_owned()),
                },
                None => false,
            };
            View::Accordion(
                crate::view::AccordionView::new(
                    render_template(header, states)?,
                    lower_widget(body, states, components, component_stack)?,
                )
                .expanded(expanded),
            )
        }
        Widget::Pagination {
            page,
            total_pages,
            action,
        } => {
            let read_page = |name: &str| -> Result<i64, String> {
                match states.get(name) {
                    Some(Value::Int(value)) => Ok(*value),
                    _ => Err(format!("Pagination binding `{name}` must be Int")),
                }
            };
            let current = read_page(page)?;
            let total = read_page(total_pages)?;
            if current < 1 || current > total.max(1) || total < 1 {
                return Err(format!(
                    "Pagination page {current} must be within 1..={}",
                    total.max(1)
                ));
            }
            let action = action
                .clone()
                .unwrap_or_else(|| format!("{IMPLICIT_BINDING_ACTION_PREFIX}{page}"));
            View::Pagination(
                crate::view::PaginationView::new(current, total.max(1)).action_id(action),
            )
        }
        Widget::Timeline {
            binding,
            duration,
            height,
            ruler_height,
            header_indent,
            bpm,
            time_signature,
            beats_domain,
            zoom,
            offset,
            markers,
            loop_start,
            loop_end,
            selection_start,
            selection_end,
            action,
        } => {
            let Some(Value::Float(playhead)) = states.get(binding) else {
                return Err(format!("Timeline binding `{binding}` must be Float"));
            };
            if !duration.is_finite() || *duration < 0.0 {
                return Err(format!(
                    "Timeline duration must be finite and >= 0, got {duration}"
                ));
            }
            if let Some(height) = height
                && (*height < 32 || *height > 4096)
            {
                return Err(format!(
                    "Timeline height must be within 32..=4096, got {height}"
                ));
            }
            if let Some(ruler_height) = ruler_height
                && (*ruler_height < 16 || *ruler_height > 96)
            {
                return Err(format!(
                    "Timeline ruler_height must be within 16..=96, got {ruler_height}"
                ));
            }
            let zoom = match zoom {
                Some(zoom) => {
                    if !zoom.is_finite() || !(0.1..=20_000.0).contains(zoom) {
                        return Err(format!(
                            "Timeline zoom must be within 0.1..=20000 px/s, got {zoom}"
                        ));
                    }
                    Some(*zoom as f32)
                }
                None => None,
            };
            let offset_val = match offset {
                Some(name) => match states.get(name) {
                    Some(Value::Float(offset_f)) => {
                        if !offset_f.is_finite() || *offset_f < 0.0 {
                            return Err(format!(
                                "Timeline offset must be finite and >= 0, got {offset_f}"
                            ));
                        }
                        Some(*offset_f)
                    }
                    Some(Value::Optional(None)) => None,
                    Some(Value::Optional(Some(boxed))) => match boxed.as_ref() {
                        Value::Float(offset_f) => {
                            if !offset_f.is_finite() || *offset_f < 0.0 {
                                return Err(format!(
                                    "Timeline offset must be finite and >= 0, got {offset_f}"
                                ));
                            }
                            Some(*offset_f)
                        }
                        other => {
                            return Err(format!(
                                "Timeline offset binding `{name}` must contain Float, got {other:?}"
                            ));
                        }
                    },
                    Some(other) => {
                        return Err(format!(
                            "Timeline offset binding `{name}` must be Float or Optional<Float>, got {other:?}"
                        ));
                    }
                    None => None,
                },
                None => None,
            };
            let timeline_markers = match markers {
                Some(name) => {
                    let Some(Value::List(items)) = states.get(name) else {
                        return Err(format!(
                            "Timeline markers source `{name}` is not a List<Record> binding"
                        ));
                    };
                    let mut resolved = Vec::with_capacity(items.len().min(1024));
                    for item in items {
                        let Value::Record(fields) = item else {
                            return Err(format!(
                                "Timeline markers source `{name}` contains a non-record item"
                            ));
                        };
                        let time = match fields.get("time") {
                            Some(Value::Int(value)) => *value as f64,
                            Some(Value::Float(value)) if value.is_finite() => *value,
                            other => {
                                return Err(format!(
                                    "Timeline marker time must be a finite number, got {other:?}"
                                ));
                            }
                        };
                        if !(0.0..=*duration).contains(&time) {
                            return Err(format!(
                                "Timeline marker time {time} must stay within 0..={duration}"
                            ));
                        }
                        let Some(Value::String(label)) = fields.get("label") else {
                            return Err(format!(
                                "Timeline marker label must be a String, got {:?}",
                                fields.get("label")
                            ));
                        };
                        if label.trim().is_empty() || label.chars().count() > 256 {
                            return Err(
                                "Timeline marker labels must contain 1–256 characters".to_owned()
                            );
                        }
                        resolved.push(crate::view::TimelineMarker::new(time, label.clone()));
                    }
                    resolved
                }
                None => Vec::new(),
            };
            let read_region = |start: &Option<String>,
                               end: &Option<String>|
             -> Result<Option<(f64, f64)>, String> {
                let read_bound = |name: &Option<String>| -> Result<Option<f64>, String> {
                    let Some(name) = name else { return Ok(None) };
                    match states.get(name) {
                        Some(Value::Float(value)) if value.is_finite() => Ok(Some(*value)),
                        Some(Value::Int(value)) if *value >= 0 => Ok(Some(*value as f64)),
                        Some(Value::Optional(None)) => Ok(None),
                        Some(Value::Optional(Some(boxed))) => match boxed.as_ref() {
                            Value::Float(value) if value.is_finite() => Ok(Some(*value)),
                            _ => Err(format!(
                                "Timeline region bound `{name:?}` must be a finite number, got {boxed:?}"
                            )),
                        },
                        other => Err(format!(
                            "Timeline region bound `{name:?}` must be a finite number or an Optional number, got {other:?}"
                        )),
                    }
                };
                match (read_bound(start)?, read_bound(end)?) {
                    (Some(start), Some(end)) if start.is_finite() && end.is_finite() => {
                        if start < 0.0 || end > *duration {
                            return Err(format!(
                                "Timeline region {start}..{end} must stay within 0..={duration}"
                            ));
                        }
                        Ok(Some((start.min(end), end.max(start))))
                    }
                    _ => Ok(None),
                }
            };
            let loop_region = read_region(loop_start, loop_end)?;
            let selection = read_region(selection_start, selection_end)?;
            let action = action
                .clone()
                .unwrap_or_else(|| format!("{IMPLICIT_BINDING_ACTION_PREFIX}{binding}"));
            let mut timeline_view = crate::view::TimelineView::new(
                if playhead.is_finite() { *playhead } else { 0.0 },
                *duration,
                height.unwrap_or(96),
            )
            .ruler_height(ruler_height.unwrap_or(crate::view::DEFAULT_TIMELINE_RULER_HEIGHT))
            .zoom_if(zoom)
            .offset_if(offset_val)
            .markers(timeline_markers)
            .loop_region_if(loop_region)
            .selection_if(selection)
            .action_id(action);

            if let Some(indent) = header_indent {
                timeline_view = timeline_view.header_indent(*indent);
            }
            if let Some(bpm_val) = bpm {
                if let Some((num, denom)) = time_signature {
                    timeline_view = timeline_view.time_signature(*bpm_val, *num, *denom);
                } else {
                    timeline_view = timeline_view.beats(*bpm_val);
                }
            }
            if let Some((num, denom)) = beats_domain {
                timeline_view = timeline_view.beats_domain(*num, *denom);
            }
            View::Timeline(timeline_view)
        }
        Widget::Stepper {
            binding,
            step,
            min,
            max,
            action,
        } => {
            let Some(Value::Float(value)) = states.get(binding) else {
                return Err(format!("Stepper binding `{binding}` must be Float"));
            };
            if !value.is_finite() || *value < *min || *value > *max {
                return Err(format!(
                    "Stepper binding `{binding}` must be finite and within [{min}, {max}]"
                ));
            }
            if !step.is_finite() || *step <= 0.0 {
                return Err("Stepper step must be a positive number".to_owned());
            }
            let action = action
                .clone()
                .unwrap_or_else(|| format!("{IMPLICIT_BINDING_ACTION_PREFIX}{binding}"));
            View::Stepper(
                StepperView::new(*value as f32, *step as f32, *min as f32, *max as f32)
                    .action_id(action),
            )
        }
        Widget::ColorPicker { binding, action } => {
            let Some(Value::String(color)) = states.get(binding) else {
                return Err(format!("ColorPicker binding `{binding}` must be String"));
            };
            if !crate::view::is_valid_hex_color(color) {
                return Err(format!("ColorPicker binding `{binding}` must use #RRGGBB"));
            }
            let action = action
                .clone()
                .unwrap_or_else(|| format!("{IMPLICIT_BINDING_ACTION_PREFIX}{binding}"));
            View::ColorPicker(crate::view::ColorPickerView::new(color.clone()).action_id(action))
        }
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
        Widget::ValueSlider {
            binding,
            min,
            max,
            unit,
            precision,
            action,
        } => {
            let Some(Value::Float(value)) = states.get(binding) else {
                return Err(format!("ValueSlider binding `{binding}` must be Float"));
            };
            if !value.is_finite() || *value < *min || *value > *max {
                return Err(format!(
                    "ValueSlider binding `{binding}` must be finite and within [{min}, {max}]"
                ));
            }
            // Derive the percentage from the declared range so non-zero minima still read correctly.
            let ratio = ((*value - min) / (max - min)).clamp(0.0, 1.0);
            let percent = (ratio * 100.0).round() as u32;
            let decimals = usize::from(*precision);
            let value_text = format!("{value:.decimals$}");
            let mut labels = vec![View::Text(format!("{percent}%"))];
            if !unit.is_empty() {
                labels.push(View::Caption(format!(
                    "{value_text} / {max:.decimals$} {unit}"
                )));
            }
            View::Stack {
                axis: StackAxis::Horizontal,
                spacing: 12,
                children: vec![
                    // Keep a useful track length when the settings row is measured from
                    // intrinsic content; the dynamic value labels stay beside the control.
                    View::Slider(
                        SliderView::new(*value as f32, *min as f32, *max as f32).action_id(action),
                    )
                    .frame(Some(160), None),
                    View::AlignedStack {
                        axis: StackAxis::Vertical,
                        spacing: 2,
                        children: labels,
                        align_items: crate::view::CrossAlignment::End,
                    },
                ],
            }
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
        Widget::UnitPicker {
            value_binding,
            unit_binding,
            min,
            max,
            value_action,
            unit_action,
            options,
        } => {
            let Some(Value::Float(value)) = states.get(value_binding) else {
                return Err(format!(
                    "UnitPicker value binding `{value_binding}` must be Float"
                ));
            };
            if !value.is_finite() || *value < *min || *value > *max {
                return Err(format!(
                    "UnitPicker value `{value_binding}` must be finite and within [{min}, {max}]"
                ));
            }
            let Some(Value::String(selected)) = states.get(unit_binding) else {
                return Err(format!(
                    "UnitPicker unit binding `{unit_binding}` must be String"
                ));
            };
            let localized = options
                .iter()
                .map(|option| {
                    Ok(crate::view::SelectOption::new(
                        &option.id,
                        render_template(&option.label, states)?,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let selected_id = if options.iter().any(|option| option.id == *selected) {
                selected.clone()
            } else {
                let matches = localized
                    .iter()
                    .filter(|option| option.label == *selected)
                    .collect::<Vec<_>>();
                match matches.as_slice() {
                    [option] => option.id.clone(),
                    [] => {
                        return Err(format!(
                            "UnitPicker unit `{selected}` is not an option ID or label"
                        ));
                    }
                    _ => return Err(format!("UnitPicker label `{selected}` is ambiguous")),
                }
            };
            View::Stack {
                axis: StackAxis::Horizontal,
                spacing: 8,
                children: vec![
                    DragValueView::new(*value as f32, *min as f32, *max as f32)
                        .action_id(value_action)
                        .into(),
                    View::Select(SelectView::new(selected_id, localized).action_id(unit_action)),
                ],
            }
        }
        Widget::ColorSwatches { binding, colors } => {
            let Some(Value::String(selected)) = states.get(binding) else {
                return Err(format!("ColorSwatches binding `{binding}` must be String"));
            };
            View::Stack {
                axis: StackAxis::Horizontal,
                spacing: 8,
                children: colors
                    .iter()
                    .map(|color| {
                        crate::view::ButtonView::new(format!("Color {color}"))
                            .small()
                            .action_id(format!("{IMPLICIT_BINDING_ACTION_PREFIX}{binding}"))
                            .action_value(color)
                            .color_swatch(color, selected.eq_ignore_ascii_case(color))
                            .into()
                    })
                    .collect(),
            }
        }
        Widget::ShortcutEditor {
            category_binding,
            search_binding,
            reset_action,
            import_action,
            export_action,
            categories,
        } => {
            let Some(Value::String(selected_category)) = states.get(category_binding) else {
                return Err(format!(
                    "ShortcutEditor category `{category_binding}` must be String"
                ));
            };
            let Some(Value::String(search_value)) = states.get(search_binding) else {
                return Err(format!(
                    "ShortcutEditor search `{search_binding}` must be String"
                ));
            };
            let search = search_value.trim().to_lowercase();
            // Parse through the shared shortcut grammar so `Primary+S` and its
            // platform-specific spelling produce the same conflict identity.
            let assigned = categories
                .iter()
                .flat_map(|category| &category.groups)
                .flat_map(|group| &group.bindings)
                .filter_map(|item| match states.get(&item.binding) {
                    Some(Value::String(value)) if !value.trim().is_empty() => {
                        crate::event::Shortcut::parse(value.trim())
                            .ok()
                            .map(|shortcut| (item.id.as_str(), shortcut))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let all_button = if selected_category == "all" {
                ButtonView::new("All").primary()
            } else {
                ButtonView::new("All").secondary()
            };
            let mut navigation = vec![
                all_button
                    .action_id(format!(
                        "{IMPLICIT_BINDING_ACTION_PREFIX}{category_binding}"
                    ))
                    .action_value("all")
                    .into(),
            ];
            for category in categories {
                let button = if selected_category.as_str() == category.id {
                    ButtonView::new(&category.label).primary()
                } else {
                    ButtonView::new(&category.label).secondary()
                };
                navigation.push(
                    button
                        .action_id(format!(
                            "{IMPLICIT_BINDING_ACTION_PREFIX}{category_binding}"
                        ))
                        .action_value(&category.id)
                        .into(),
                );
            }
            let mut content = vec![
                TextFieldView::new(search_value, "Search shortcuts")
                    .change_action_id(format!("{IMPLICIT_BINDING_ACTION_PREFIX}{search_binding}"))
                    .into(),
            ];
            let mut visible_count = 0usize;
            for category in categories.iter().filter(|category| {
                selected_category == "all" || selected_category.as_str() == category.id
            }) {
                for (group_index, group) in category.groups.iter().enumerate() {
                    let matching = group
                        .bindings
                        .iter()
                        .filter_map(|item| {
                            let Some(Value::String(shortcut)) = states.get(&item.binding) else {
                                return None;
                            };
                            let searchable = format!("{} {} {}", group.title, item.label, shortcut)
                                .to_lowercase();
                            if !search.is_empty() && !searchable.contains(&search) {
                                None
                            } else {
                                Some((item, shortcut.as_str()))
                            }
                        })
                        .collect::<Vec<_>>();
                    if matching.is_empty() {
                        continue;
                    }
                    visible_count += matching.len();
                    let group_key = format!("{}::{group_index}::{}", category.id, group.title);
                    let collapsed = search.is_empty()
                        && matches!(
                            states.get(&format!("{SHORTCUT_GROUP_COLLAPSED_PREFIX}{group_key}")),
                            Some(Value::Bool(true))
                        );
                    let mut group_views = vec![
                        ButtonView::new(format!(
                            "{} {}",
                            if collapsed { "▸" } else { "▾" },
                            group.title
                        ))
                        .secondary()
                        .action_id(format!("{SHORTCUT_GROUP_ACTION_PREFIX}{group_key}"))
                        .into(),
                    ];
                    if !collapsed {
                        for (item, shortcut) in matching {
                            let recording = matches!(
                                states.get(SHORTCUT_RECORDING_STATE),
                                Some(Value::String(binding_id)) if binding_id == &item.id
                            );
                            let assigned_key = crate::event::Shortcut::parse(shortcut.trim()).ok();
                            let conflict = assigned_key.as_ref().is_some_and(|assigned_key| {
                                assigned.iter().any(|(other_id, other_key)| {
                                    *other_id != item.id && other_key == assigned_key
                                })
                            });
                            let mut row = vec![
                                View::Text(item.label.clone()).grow(1),
                                ButtonView::new(if recording {
                                    "Press a key…"
                                } else if shortcut.trim().is_empty() {
                                    "Press a key"
                                } else {
                                    shortcut
                                })
                                .secondary()
                                // The runtime owns capture so raw native key presses cannot leak to other shortcuts.
                                .action_id(format!(
                                    "{SHORTCUT_RECORD_ACTION_PREFIX}{}|{}",
                                    item.binding, item.record_action
                                ))
                                .action_value(&item.id)
                                .into(),
                            ];
                            if conflict {
                                row.push(View::Caption("Conflict".to_owned()));
                            }
                            group_views.push(View::HStack(row));
                        }
                    }
                    content.push(View::Card(group_views));
                }
            }
            if visible_count == 0 {
                content.push(View::Caption("No shortcuts found".to_owned()));
            }
            content.push(View::HStack(vec![
                ButtonView::new("Reset all")
                    .secondary()
                    // Runtime reset restores the `.ame` defaults; the suffix
                    // still dispatches the host hook for persistence/UI feedback.
                    .action_id(format!("{SHORTCUT_RESET_ACTION_PREFIX}{reset_action}"))
                    .into(),
                ButtonView::new("Import…")
                    .secondary()
                    .action_id(import_action)
                    .into(),
                ButtonView::new("Export…")
                    .secondary()
                    .action_id(export_action)
                    .into(),
            ]));
            View::HStack(vec![
                View::VStack(navigation).frame(Some(152), None),
                View::VStack(content).grow(1),
            ])
        }
        Widget::AdaptiveLabel {
            full_label,
            compact_label,
            breakpoint,
        } => View::Responsive {
            breakpoint: *breakpoint,
            regular_breakpoint: None,
            compact: Some(Box::new(View::Text(compact_label.clone()))),
            regular: None,
            wide: Box::new(View::Text(full_label.clone())),
        },
        Widget::Select {
            binding,
            action,
            options,
            searchable,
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
            View::Select(
                SelectView::new(selected_id, localized_options)
                    .action_id(action)
                    .searchable(*searchable),
            )
        }
        Widget::FontPicker { binding, action } => {
            let Some(Value::String(selected)) = states.get(binding) else {
                return Err(format!("FontPicker binding `{binding}` must be String"));
            };
            View::FontPicker(
                crate::view::FontPickerView::new(selected.clone()).action_id(action.clone()),
            )
        }
        Widget::CurveEditor { binding, action } => {
            let Some(Value::String(json)) = states.get(binding) else {
                return Err(format!("CurveEditor binding `{binding}` must be String"));
            };
            let points = crate::view::parse_curve_json(json).ok_or_else(|| {
                format!(
                    "CurveEditor binding `{binding}` must hold a canonical [[x, y], ...] JSON array with pinned endpoints"
                )
            })?;
            View::CurveEditor(crate::view::CurveEditorView::new(points).action_id(action.clone()))
        }
        Widget::GradientPicker { binding, action } => {
            let Some(Value::String(css)) = states.get(binding) else {
                return Err(format!("GradientPicker binding `{binding}` must be String"));
            };
            let (angle, stops) = crate::view::parse_gradient_css(css).ok_or_else(|| {
                format!(
                    "GradientPicker binding `{binding}` must hold a canonical linear-gradient(...) string"
                )
            })?;
            View::GradientPicker(
                crate::view::GradientPickerView::new(stops)
                    .angle(angle)
                    .action_id(action.clone()),
            )
        }
        Widget::Diff { old, new, mode } => {
            let resolve = |source: &DiffSource| -> Result<String, String> {
                match source {
                    DiffSource::Template(template) => {
                        render_template(template, states).map_err(|error| error.to_string())
                    }
                    DiffSource::Expression(expression) => {
                        Ok(evaluate(expression, states)?.display())
                    }
                }
            };
            let old_text = resolve(old)?;
            let new_text = resolve(new)?;
            let rows = crate::view::compute_diff_rows(&old_text, &new_text)?;
            View::Diff(crate::view::DiffView {
                rows,
                mode: mode.unwrap_or_default(),
            })
        }
        Widget::CommandPalette {
            commands,
            action,
            placeholder,
        } => {
            let mut palette = crate::view::CommandPaletteView::new(
                commands
                    .iter()
                    .map(|command| {
                        let mut entry = crate::view::CommandEntry::new(
                            command.id.clone(),
                            command.label.clone(),
                        );
                        if let Some(hint) = &command.hint {
                            entry = entry.with_hint(hint.clone());
                        }
                        entry
                    })
                    .collect::<Vec<_>>(),
            )
            .action_id(action.clone());
            if let Some(placeholder) = placeholder {
                palette = palette.placeholder(placeholder.clone());
            }
            View::CommandPalette(palette)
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
            loading,
            icon_name,
            content,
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
            let mut button = ButtonView::new(render_template(label, states)?)
                .action_id(action)
                .disabled(is_disabled)
                .loading(is_loading);
            if let Some(icon_name) = icon_name {
                button = button.icon(icon_name);
            }
            let button = button;
            let button = if let Some(content) = content {
                button.content(lower_widget(content, states, components, component_stack)?)
            } else {
                button
            };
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
        }
        Widget::TextField {
            binding,
            placeholder,
            action,
            submit_action,
            invalid,
            password,
            allow_reveal,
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
            if allow_reveal && !password {
                return Err("TextField allow_reveal requires password: true".to_owned());
            }
            let mut field = TextFieldView::new(value, render_template(placeholder, states)?)
                .change_action_id(action)
                .invalid(invalid)
                .password(password)
                .allow_reveal(allow_reveal);
            if let Some(submit_action) = submit_action {
                field = field.submit_action_id(submit_action.clone());
            }
            View::TextField(field)
        }
        Widget::FormField {
            label,
            error_binding,
            child,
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
        Widget::Icon { name, size, color } => View::Svg {
            source: if let Some(color) = color {
                crate::icons::svg_with_color(name, *size, color)?
            } else {
                crate::icons::svg(name, *size)
                    .ok_or_else(|| format!("unknown Ame icon `{name}`"))?
            },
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
                return Err(format!(
                    "Rating binding `{binding}` must be between 0 and {max}"
                ));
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
            adaptive_grid,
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
                    let grid_spec = adaptive_grid
                        .as_ref()
                        .map(|options| -> Result<crate::view::AdaptiveGridSpec, String> {
                            let spacing = match evaluate(&options.spacing, states)? {
                                Value::Int(value) => value as u32,
                                Value::Float(value)
                                    if value.is_finite() && (0.0..=256.0).contains(&value) =>
                                {
                                    value as u32
                                }
                                _ => {
                                    return Err(
                                        "ForEach grid spacing must be a number 0-256".to_owned()
                                    );
                                }
                            };
                            let spec = crate::view::AdaptiveGridSpec {
                                min_item_width: options.min_item_width,
                                max_item_width: options.max_item_width,
                                max_columns: options.max_columns,
                                spacing,
                            };
                            if !spec.is_valid() {
                                return Err(
                                    "ForEach grid parameters are outside the supported ranges"
                                        .to_owned(),
                                );
                            }
                            Ok(spec)
                        })
                        .transpose()?;
                    let estimated_columns = grid_spec.as_ref().map_or(1, |spec| {
                        crate::layout::AdaptiveGridMetrics::resolve(
                            1200.0,
                            spec.min_item_width,
                            spec.max_item_width,
                            spec.max_columns,
                            spec.spacing,
                            1,
                        )
                        .map_or(1, |metrics| metrics.columns)
                    });
                    let initial_count = (((*height as usize).div_ceil(*row_height as usize))
                        .saturating_add(*overscan as usize)
                        .max(1)
                        * estimated_columns)
                        .min(total_count);
                    let requested = states
                        .virtual_list_range(source_id)
                        .unwrap_or(0..initial_count);
                    let start = requested.start.min(total_count);
                    let end = requested.end.max(start).min(total_count);
                    Some((*height, *row_height, *overscan, start, end, grid_spec))
                }
                (None, None, None) => None,
                _ => return Err("ForEach window configuration is incomplete".to_owned()),
            };
            let (start, end) = window
                .map(|(_, _, _, start, end, _)| (start, end))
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
            if let Some((height, row_height, overscan, start, _, grid_spec)) = window {
                View::virtual_list_grid_windowed(
                    height,
                    row_height,
                    overscan,
                    total_count,
                    start,
                    source_id.clone(),
                    grid_spec.unwrap_or_default(),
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
                        animation: None,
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
                        animation: None,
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
            horizontal_scroll,
            source_id,
            sort_action,
            sort_field,
            sort_descending,
            filter,
            selected_field,
            select_action,
            columns,
            frozen_columns,
            ..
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
            let filter_text = filter
                .as_ref()
                .map(|binding| match states.get(binding) {
                    Some(Value::String(value)) => Ok(value.trim().to_lowercase()),
                    Some(_) => Err(format!("Table filter binding `{binding}` must be String")),
                    None => Err(format!("unknown Table filter binding `{binding}`")),
                })
                .transpose()?
                .unwrap_or_default();
            let mut selected_indices = items
                .iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    let Value::Record(fields) = item else {
                        return None;
                    };
                    let matches = filter_text.is_empty()
                        || columns.iter().any(|column| {
                            fields.get(&column.field).is_some_and(|value| {
                                value.display().to_lowercase().contains(&filter_text)
                            })
                        });
                    matches.then_some(index)
                })
                .collect::<Vec<_>>();
            let active_sort_field = if let Some(binding) = sort_field {
                match states.get(binding) {
                    Some(Value::String(value)) if !value.is_empty() => Some(value.as_str()),
                    Some(Value::String(_)) => None,
                    Some(_) => {
                        return Err(format!(
                            "Table sort field binding `{binding}` must be String"
                        ));
                    }
                    None => return Err(format!("unknown Table sort field binding `{binding}`")),
                }
            } else {
                None
            };
            if let Some(sort_field) = active_sort_field {
                if !columns.iter().any(|column| column.field == sort_field) {
                    return Err(format!(
                        "Table sort field `{sort_field}` is not a declared column"
                    ));
                }
                let descending = sort_descending
                    .as_ref()
                    .map(|binding| match states.get(binding) {
                        Some(Value::Bool(value)) => Ok(*value),
                        Some(_) => Err(format!(
                            "Table sort direction binding `{binding}` must be Bool"
                        )),
                        None => Err(format!("unknown Table sort direction binding `{binding}`")),
                    })
                    .transpose()?
                    .unwrap_or(false);
                selected_indices.sort_by(|left_index, right_index| {
                    let left = match &items[*left_index] {
                        Value::Record(fields) => fields.get(sort_field),
                        _ => None,
                    };
                    let right = match &items[*right_index] {
                        Value::Record(fields) => fields.get(sort_field),
                        _ => None,
                    };
                    let order = compare_table_values(left, right);
                    if descending { order.reverse() } else { order }
                });
            }
            let filtered_count = selected_indices.len();
            let first_visible = states.virtual_list_range(source_id).unwrap_or_else(|| {
                0..((*height as usize - *row_height as usize).div_ceil(*row_height as usize)
                    + *overscan as usize)
                    .min(filtered_count)
            });
            let start_index = first_visible.start.min(filtered_count);
            let end_index = first_visible.end.max(start_index).min(filtered_count);
            let table_content_width = columns
                .iter()
                .filter_map(|column| column.width)
                .fold(0_u32, u32::saturating_add);
            let pinned_width = columns
                .iter()
                .take(*frozen_columns)
                .filter_map(|column| column.width)
                .fold(0_u32, u32::saturating_add);
            if let Some(viewport_width) = horizontal_scroll
                && *frozen_columns > 0
                && pinned_width >= *viewport_width
            {
                return Err(
                    "Table frozen columns must be narrower than the horizontal viewport".to_owned(),
                );
            }
            let mut rows = Vec::with_capacity(end_index - start_index);
            let mut row_scroll_ids = Vec::new();
            for (visible_offset, source_index) in
                selected_indices[start_index..end_index].iter().enumerate()
            {
                let item = &items[*source_index];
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
                let mut cell_views = columns
                    .iter()
                    .map(|column| {
                        let value = fields.get(&column.field).ok_or_else(|| {
                            format!("Table row is missing field `{}`", column.field)
                        })?;
                        let cell = View::Text(value.display());
                        Ok(if horizontal_scroll.is_some() {
                            View::Frame {
                                width: column.width,
                                height: None,
                                animation: None,
                                child: Box::new(cell),
                            }
                        } else {
                            cell
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let cells = if let Some(viewport_width) = horizontal_scroll {
                    if *frozen_columns > 0 {
                        let scrolling = cell_views.split_off(*frozen_columns);
                        let pinned = cell_views;
                        let scroll_id = format!("{source_id}.row.{}", start_index + visible_offset);
                        // Give each materialized row its own clipped viewport;
                        // the sync group keeps those viewports aligned with the header.
                        row_scroll_ids.push(scroll_id.clone());
                        View::HStack(vec![
                            View::HStack(pinned),
                            View::horizontal_scroll_view_synced(
                                viewport_width.saturating_sub(pinned_width).max(1),
                                scroll_id,
                                vec![View::HStack(scrolling).frame(
                                    Some(table_content_width.saturating_sub(pinned_width)),
                                    None,
                                )],
                            ),
                        ])
                    } else {
                        View::HStack(cell_views)
                    }
                } else {
                    View::grid(columns.len() as u32, 8, cell_views)
                };
                let row = View::Frame {
                    width: horizontal_scroll.map(|width| {
                        if *frozen_columns > 0 {
                            width
                        } else {
                            table_content_width
                        }
                    }),
                    height: Some(*row_height),
                    animation: None,
                    child: Box::new(cells),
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
            let mut header_cell_views = localized_columns
                .iter()
                .map(|(column, label)| {
                    let cell = if let Some(action) = sort_action {
                        View::accessible(
                            View::Button({
                                let mut button = ButtonView::new(label)
                                    .small()
                                    .secondary()
                                    .action_id(action)
                                    .action_value(&column.field);
                                if let Some(binding) = sort_field {
                                    button =
                                        button.table_sort_binding(binding, sort_descending.clone());
                                }
                                button
                            }),
                            crate::view::AccessibilityRole::Button,
                            format!("Sort by {label}"),
                        )
                    } else {
                        View::Caption(label.clone())
                    };
                    if horizontal_scroll.is_some() {
                        View::Frame {
                            width: column.width,
                            height: None,
                            animation: None,
                            child: Box::new(cell),
                        }
                    } else {
                        cell
                    }
                })
                .collect::<Vec<_>>();
            let header_cells = if let Some(viewport_width) = horizontal_scroll {
                if *frozen_columns > 0 {
                    let scrolling = header_cell_views.split_off(*frozen_columns);
                    let pinned = header_cell_views;
                    let header_scroll_id = format!("{source_id}.header.scroll");
                    row_scroll_ids.insert(0, header_scroll_id.clone());
                    View::HStack(vec![
                        View::HStack(pinned),
                        View::horizontal_scroll_view_synced(
                            viewport_width.saturating_sub(pinned_width).max(1),
                            header_scroll_id,
                            vec![View::HStack(scrolling).frame(
                                Some(table_content_width.saturating_sub(pinned_width)),
                                None,
                            )],
                        ),
                    ])
                } else {
                    View::HStack(header_cell_views)
                }
            } else {
                View::grid(columns.len() as u32, 8, header_cell_views)
            };
            let header = View::Frame {
                width: horizontal_scroll.map(|width| {
                    if *frozen_columns > 0 {
                        width
                    } else {
                        table_content_width
                    }
                }),
                height: Some(*row_height),
                animation: None,
                child: Box::new(header_cells),
            };
            let list = View::virtual_list_windowed(
                height.saturating_sub(*row_height).max(1),
                *row_height,
                *overscan,
                filtered_count,
                start_index,
                source_id.clone(),
                rows,
            );
            let table_content = if let Some(viewport_width) = horizontal_scroll {
                let header_id = format!("{source_id}.header");
                let body_id = format!("{source_id}.body");
                if *frozen_columns > 0 {
                    if row_scroll_ids.len() > 1 {
                        View::sync_scroll(row_scroll_ids, false, View::VStack(vec![header, list]))
                    } else {
                        // An empty table has no row viewport to synchronize yet.
                        View::VStack(vec![header, list])
                    }
                } else {
                    View::sync_scroll(
                        [header_id.clone(), body_id.clone()],
                        false,
                        View::VStack(vec![
                            View::horizontal_scroll_view_synced(
                                *viewport_width,
                                header_id,
                                vec![header],
                            ),
                            View::horizontal_scroll_view_synced(
                                *viewport_width,
                                body_id,
                                vec![list.frame(Some(table_content_width), None)],
                            ),
                        ]),
                    )
                }
            } else {
                View::VStack(vec![header, list])
            };
            View::accessible(
                table_content,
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
        Widget::DropTarget {
            action,
            accepts,
            preview,
            child,
        } => {
            let mut accepted = Vec::new();
            for name in accepts {
                let category = match name.as_str() {
                    "file" | "File" => crate::view::DropAccept::File,
                    "image" | "Image" => crate::view::DropAccept::Image,
                    "audio" | "Audio" => crate::view::DropAccept::Audio,
                    "video" | "Video" => crate::view::DropAccept::Video,
                    "text" | "Text" => crate::view::DropAccept::Text,
                    "internal" | "Internal" => crate::view::DropAccept::Internal,
                    "dock_panel" | "DockPanel" => crate::view::DropAccept::DockPanel,
                    other => {
                        return Err(format!(
                            "unknown DropTarget accept category `{other}`; expected file, image, audio, video, text, internal, or dock_panel"
                        ));
                    }
                };
                if !accepted.contains(&category) {
                    accepted.push(category);
                }
            }
            let preview_style = match preview.as_deref() {
                None | Some("") => crate::view::DropPreview::default(),
                Some("insertion_marker") => crate::view::DropPreview::InsertionMarker,
                Some("dock") => crate::view::DropPreview::Dock,
                Some("outline") => crate::view::DropPreview::Outline,
                Some("highlight") => crate::view::DropPreview::Highlight,
                Some("ghost") => crate::view::DropPreview::Ghost,
                Some("none") => crate::view::DropPreview::None,
                Some(other) => {
                    return Err(format!(
                        "unknown DropTarget preview `{other}`; expected insertion_marker, dock, outline, highlight, ghost, or none"
                    ));
                }
            };
            View::drop_target_for(
                action.clone(),
                accepted,
                preview_style,
                lower_widget(child, states, components, component_stack)?,
            )
        }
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
        Widget::SyncScroll {
            views,
            proportional,
            child,
        } => View::sync_scroll(
            views.clone(),
            *proportional,
            lower_widget(child, states, components, component_stack)?,
        ),
        Widget::Offset { x, y, child } => {
            let offset_x = match evaluate(x, states)? {
                Value::Int(value) => value as i32,
                Value::Float(value) => value as i32,
                _ => return Err("Offset x must evaluate to a number".to_owned()),
            };
            let offset_y = match evaluate(y, states)? {
                Value::Int(value) => value as i32,
                Value::Float(value) => value as i32,
                _ => return Err("Offset y must evaluate to a number".to_owned()),
            };
            View::Offset {
                x: offset_x.clamp(-32_768, 32_768),
                y: offset_y.clamp(-32_768, 32_768),
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::HoverAction {
            enter_action,
            exit_action,
            exit_delay_ms,
            hover_group,
            child,
        } => {
            let child_view = lower_widget(child, states, components, component_stack)?;
            if enter_action.is_none() && exit_action.is_none() {
                return Err("HoverAction requires an `enter` or `exit` action".to_owned());
            }
            child_view.on_hover(
                enter_action.clone(),
                exit_action.clone(),
                *exit_delay_ms,
                hover_group.clone(),
            )
        }
        Widget::Material { material, child } => {
            let Some(spec) = states.material(material) else {
                return Err(format!("unknown material `{material}`"));
            };
            View::Material {
                spec: spec.clone(),
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Tooltip { .. } => {
            return Err(
                "Tooltip is only supported as a Button modifier; standalone Tooltip rendering is not implemented yet"
                    .to_owned(),
            );
        }
        Widget::FocusScope { .. } => {
            return Err("FocusScope is not implemented by the Ame runtime yet".to_owned());
        }
        Widget::SharedElement { .. } => {
            return Err("SharedElement is not implemented by the Ame runtime yet".to_owned());
        }
        Widget::PointerLighting { enabled, child } => View::PointerLighting {
            enabled: *enabled,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Transformable { .. } => {
            return Err("Transformable is not implemented by the Ame runtime yet".to_owned());
        }
        Widget::NotificationToast { .. } => {
            return Err("NotificationToast is not implemented by the Ame runtime yet".to_owned());
        }
        Widget::ManagedOverlay {
            id,
            modal,
            dismiss_action,
            base,
            overlay,
            ..
        } => {
            let is_active = match states.get(id) {
                Some(Value::Bool(b)) => *b,
                _ => match states.get(&format!("show_{id}")) {
                    Some(Value::Bool(b)) => *b,
                    _ => false,
                },
            };
            let base_view = lower_widget(base, states, components, component_stack)?;
            if is_active {
                let content = lower_widget(overlay, states, components, component_stack)?;
                let action_id = dismiss_action
                    .clone()
                    .unwrap_or_else(|| format!("__ame_managed_overlay_dismiss__{id}"));
                if *modal {
                    View::overlay_with_dismissal(base_view, content, action_id)
                } else {
                    View::overlay(base_view, content)
                }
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
        Widget::EmptyState {
            collection,
            on_empty,
            content,
        } => {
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
            binding, action, ..
        } => {
            let current = states.get(binding).map(|v| v.display()).unwrap_or_default();
            View::TextField(
                crate::view::TextFieldView::new(binding, current).change_action_id(action),
            )
        }
        Widget::AsyncBoundary {
            binding,
            loading,
            error,
            cancelled,
            timeout,
            content,
        } => {
            // Evaluates loading/error/cancelled/timeout/content based on status binding if present
            if let Some(val) = states.get(binding) {
                let status_str = val.display();
                if status_str == "loading" {
                    lower_widget(loading, states, components, component_stack)?
                } else if status_str == "error" && error.is_some() {
                    lower_widget(error.as_ref().unwrap(), states, components, component_stack)?
                } else if (status_str == "cancelled" || status_str == "canceled")
                    && cancelled.is_some()
                {
                    lower_widget(
                        cancelled.as_ref().unwrap(),
                        states,
                        components,
                        component_stack,
                    )?
                } else if status_str == "timeout" && timeout.is_some() {
                    lower_widget(
                        timeout.as_ref().unwrap(),
                        states,
                        components,
                        component_stack,
                    )?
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
            adaptive_grid,
            variable_height,
            body,
        } => {
            let Some(Value::List(items)) = states.get(collection) else {
                return Err(format!(
                    "VirtualList source `{collection}` is not a List<Record>"
                ));
            };
            let total_count = items.len();
            let grid_spec = adaptive_grid
                .as_ref()
                .map(|options| -> Result<crate::view::AdaptiveGridSpec, String> {
                    let spacing = match evaluate(&options.spacing, states)? {
                        Value::Int(value) => value as u32,
                        Value::Float(value)
                            if value.is_finite() && (0.0..=256.0).contains(&value) =>
                        {
                            value as u32
                        }
                        _ => {
                            return Err(
                                "VirtualList grid spacing must be a number 0-256".to_owned()
                            );
                        }
                    };
                    let spec = crate::view::AdaptiveGridSpec {
                        min_item_width: options.min_item_width,
                        max_item_width: options.max_item_width,
                        max_columns: options.max_columns,
                        spacing,
                    };
                    if !spec.is_valid() {
                        return Err(
                            "VirtualList grid parameters are outside the supported ranges"
                                .to_owned(),
                        );
                    }
                    Ok(spec)
                })
                .transpose()?;
            let estimated_columns = grid_spec.as_ref().map_or(1, |spec| {
                crate::layout::AdaptiveGridMetrics::resolve(
                    1200.0,
                    spec.min_item_width,
                    spec.max_item_width,
                    spec.max_columns,
                    spec.spacing,
                    1,
                )
                .map_or(1, |metrics| metrics.columns)
            });
            let initial_count = (((*height as usize).div_ceil(*row_height as usize))
                .saturating_add(*overscan as usize)
                .max(1)
                * estimated_columns)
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
            let variable_height = match variable_height {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("VirtualList variable_height must be Bool".to_owned()),
                },
                None => false,
            };
            if variable_height {
                if adaptive_grid.is_some() {
                    return Err(
                        "VirtualList variable_height cannot be combined with grid options"
                            .to_owned(),
                    );
                }
                View::virtual_list_variable_height_windowed(
                    *height,
                    *row_height,
                    *overscan,
                    total_count,
                    start_index,
                    collection.clone(),
                    rows,
                )
            } else {
                View::virtual_list_grid_windowed(
                    *height,
                    *row_height,
                    *overscan,
                    total_count,
                    start_index,
                    collection.clone(),
                    grid_spec.unwrap_or_default(),
                    rows,
                )
            }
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
    actions: &HashMap<String, Vec<ActionStatement>>,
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
        Widget::CardStyled { children, .. } => {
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
            ..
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
        Widget::RelativeFrame {
            height,
            min_height,
            max_height,
            child,
        } => {
            if !matches!(
                check_expression(height, state_types)?,
                AmeType::Int | AmeType::Float
            ) {
                return Err("RelativeFrame height must have type Int or Float".to_owned());
            }
            if min_height.is_some_and(|value| !(1..=32_768).contains(&value))
                || max_height.is_some_and(|value| !(1..=32_768).contains(&value))
                || matches!((min_height, max_height), (Some(min), Some(max)) if min > max)
            {
                return Err("RelativeFrame height bounds must be 1–32768 and ordered".to_owned());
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
        Widget::Icon { name, size, .. } => {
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
        Widget::MultiSplit {
            action,
            ratio_bindings,
            children,
            ..
        } => {
            if !host_actions.contains(action) {
                return Err(format!(
                    "MultiSplit requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::Float, host_action_types)?;
            if children.len() < 2 || children.len() != ratio_bindings.len() + 1 {
                return Err(format!(
                    "MultiSplit requires at least two panes and one divider ratio per divider (got {} panes and {} ratios)",
                    children.len(),
                    ratio_bindings.len()
                ));
            }
            for binding in ratio_bindings {
                validate_control_value_path(
                    binding,
                    AmeType::Float,
                    "MultiSplit divider",
                    state_types,
                    bindings,
                )?;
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
        Widget::TextWeight { child, .. }
        | Widget::TextContrast { child, .. }
        | Widget::TextDecoration { child, .. } => validate_widget(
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
        Widget::Scale { factor, child, .. } => {
            if check_expression(factor, state_types)? != AmeType::Float {
                return Err("Scale factor must have type Float".to_owned());
            }
            if matches!(factor, Expr::Literal(Value::Float(value)) if !value.is_finite() || !(0.01..=100.0).contains(value))
            {
                return Err("Scale factor must be between 0.01 and 100".to_owned());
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
        Widget::SettingsRow {
            label,
            label_width,
            children,
        } => {
            if label.trim().is_empty() || label.chars().count() > 256 {
                return Err("SettingsRow label must contain 1–256 characters".to_owned());
            }
            if !(48..=640).contains(label_width) {
                return Err("SettingsRow label_width must be between 48 and 640".to_owned());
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
        Widget::SettingsSection { title, children } => {
            if title.trim().is_empty() || title.chars().count() > 256 {
                return Err("SettingsSection title must contain 1–256 characters".to_owned());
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
        Widget::AttachedButton {
            label,
            action,
            child,
        } => {
            if label.trim().is_empty() || label.chars().count() > 128 {
                return Err("AttachedButton label must contain 1–128 characters".to_owned());
            }
            if !actions.contains_key(action) {
                return Err(format!(
                    "AttachedButton refers to unknown action `{action}`"
                ));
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
        Widget::SettingsCard { title, children } => {
            if title.trim().is_empty() || title.chars().count() > 256 {
                return Err("SettingsCard title must contain 1–256 characters".to_owned());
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
        Widget::AdaptiveGrid {
            min_item_width,
            max_item_width,
            max_columns,
            children,
            ..
        } => {
            let max_width_ok = max_item_width
                .as_ref()
                .is_none_or(|width| *width >= *min_item_width && *width <= 8192);
            if !(1..=8192).contains(min_item_width)
                || !max_width_ok
                || !(1..=32).contains(max_columns)
            {
                return Err("AdaptiveGrid parameters are outside the supported ranges".to_owned());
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
        Widget::Responsive { narrow, wide, .. } => {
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
        Widget::DatePicker { binding, .. } => match state_types.get(binding) {
            Some(AmeType::String) => {}
            Some(other) => {
                return Err(format!(
                    "DatePicker binding `{binding}` must be String, got {other:?}"
                ));
            }
            None if bindings.contains(binding) => {}
            None => {
                return Err(format!("unknown DatePicker binding `{binding}`"));
            }
        },
        Widget::Accordion { header, body, .. } => {
            if header.trim().is_empty() || header.chars().count() > 256 {
                return Err("accordion header must contain 1-256 characters".to_owned());
            }
            validate_widget(
                body,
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
        Widget::Pagination {
            page, total_pages, ..
        } => {
            for (role, name) in [("page", page), ("total", total_pages)] {
                match state_types.get(name) {
                    Some(AmeType::Int) => {}
                    Some(other) => {
                        return Err(format!(
                            "Pagination {role} binding `{name}` must be Int, got {other:?}"
                        ));
                    }
                    None if bindings.contains(name) => {}
                    None => {
                        return Err(format!("unknown Pagination {role} binding `{name}`"));
                    }
                }
            }
        }
        Widget::Timeline {
            binding,
            duration,
            height,
            ruler_height,
            header_indent,
            bpm,
            time_signature,
            beats_domain,
            zoom,
            offset,
            markers,
            loop_start,
            loop_end,
            selection_start,
            selection_end,
            ..
        } => {
            match state_types.get(binding) {
                Some(AmeType::Float) => {}
                Some(other) => {
                    return Err(format!(
                        "Timeline binding `{binding}` must be Float, got {other:?}"
                    ));
                }
                None if bindings.contains(binding) => {}
                None => return Err(format!("unknown Timeline binding `{binding}`")),
            }
            if !duration.is_finite() || *duration < 0.0 {
                return Err(format!(
                    "Timeline duration must be finite and >= 0, got {duration}"
                ));
            }
            if let Some(height) = height
                && (*height < 32 || *height > 4096)
            {
                return Err(format!(
                    "Timeline height must be within 32..=4096, got {height}"
                ));
            }
            if let Some(ruler_height) = ruler_height
                && (*ruler_height < 16 || *ruler_height > 96)
            {
                return Err(format!(
                    "Timeline ruler_height must be within 16..=96, got {ruler_height}"
                ));
            }
            if let Some(indent) = header_indent
                && *indent > 2048
            {
                return Err(format!(
                    "Timeline header_indent must be <= 2048, got {indent}"
                ));
            }
            if let Some(bpm_val) = bpm
                && (!bpm_val.is_finite() || *bpm_val < 1.0 || *bpm_val > 1000.0)
            {
                return Err(format!(
                    "Timeline bpm must be finite within 1.0..=1000.0, got {bpm_val}"
                ));
            }
            if let Some((num, denom)) = time_signature
                && (*num < 1 || *num > 64 || *denom < 1 || *denom > 64)
            {
                return Err(format!(
                    "Timeline time_signature must have numerator and denominator within 1..=64, got {num}/{denom}"
                ));
            }
            if let Some((num, denom)) = beats_domain {
                if *num < 1 || *num > 64 || *denom < 1 || *denom > 64 {
                    return Err(format!(
                        "Timeline beats_domain must have numerator and denominator within 1..=64, got {num}/{denom}"
                    ));
                }
                if bpm.is_some() || time_signature.is_some() {
                    return Err(
                        "Timeline beats_domain is mutually exclusive with bpm/time_signature"
                            .to_owned(),
                    );
                }
            }
            if let Some(zoom) = zoom
                && (!zoom.is_finite() || !(0.1..=20_000.0).contains(zoom))
            {
                return Err(format!(
                    "Timeline zoom must be within 0.1..=20000 px/s, got {zoom}"
                ));
            }
            if let Some(offset) = offset {
                match state_types.get(offset) {
                    Some(AmeType::Float) | Some(AmeType::Optional(ScalarType::Float)) => {}
                    Some(other) => {
                        return Err(format!(
                            "Timeline offset binding `{offset}` must be a Float or Optional<Float>, got {other:?}"
                        ));
                    }
                    None if bindings.contains(offset) => {}
                    None => return Err(format!("unknown Timeline offset binding `{offset}`")),
                }
            }
            if let Some(name) = markers {
                match collection_types.get(name) {
                    Some(record_name) => {
                        let Some(fields) = records.get(record_name) else {
                            return Err(format!(
                                "Timeline markers record `{record_name}` is not declared"
                            ));
                        };
                        let time_type = fields.get("time").ok_or_else(|| {
                            format!("Timeline markers record `{record_name}` has no `time` field")
                        })?;
                        if !matches!(time_type, AmeType::Int | AmeType::Float) {
                            return Err(format!(
                                "Timeline markers `time` field must be Int or Float, got {time_type:?}"
                            ));
                        }
                        let label_type = fields.get("label").ok_or_else(|| {
                            format!("Timeline markers record `{record_name}` has no `label` field")
                        })?;
                        if *label_type != AmeType::String {
                            return Err(format!(
                                "Timeline markers `label` field must be String, got {label_type:?}"
                            ));
                        }
                    }
                    None => return Err(format!("unknown Timeline markers binding `{name}`")),
                }
            }
            for (role, start_name, end_name) in [
                ("loop", loop_start, loop_end),
                ("selection", selection_start, selection_end),
            ] {
                for (edge, name) in [("start", start_name), ("end", end_name)] {
                    let Some(name) = name else { continue };
                    match state_types.get(name) {
                        Some(AmeType::Float | AmeType::Int) => {}
                        Some(AmeType::Optional(ScalarType::Float | ScalarType::Int)) => {}
                        Some(other) => {
                            return Err(format!(
                                "Timeline {role} {edge} binding `{name}` must be a number or an Optional number, got {other:?}"
                            ));
                        }
                        None if bindings.contains(name) => {}
                        None => {
                            return Err(format!("unknown Timeline {role} {edge} binding `{name}`"));
                        }
                    }
                }
            }
        }
        Widget::Stepper {
            binding,
            step,
            min,
            max,
            ..
        } => {
            match state_types.get(binding) {
                Some(AmeType::Float) => {}
                Some(other) => {
                    return Err(format!(
                        "Stepper binding `{binding}` must be Float, got {other:?}"
                    ));
                }
                None if bindings.contains(binding) => {}
                None => return Err(format!("unknown Stepper binding `{binding}`")),
            }
            if *step <= 0.0 || !step.is_finite() {
                return Err("Stepper step must be a positive number".to_owned());
            }
            if !min.is_finite() || !max.is_finite() || min > max {
                return Err("Stepper bounds must be finite with min <= max".to_owned());
            }
        }
        Widget::ColorPicker { binding, .. } => match state_types.get(binding) {
            Some(AmeType::String) => {}
            Some(other) => {
                return Err(format!(
                    "ColorPicker binding `{binding}` must be String, got {other:?}"
                ));
            }
            None if bindings.contains(binding) => {}
            None => {
                return Err(format!("unknown ColorPicker binding `{binding}`"));
            }
        },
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
        Widget::ValueSlider {
            binding,
            min,
            max,
            unit,
            precision,
            action,
        } => {
            validate_control_value_path(
                binding,
                AmeType::Float,
                "ValueSlider",
                state_types,
                bindings,
            )?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err(
                    "ValueSlider bounds must be finite f32 values with min < max".to_owned(),
                );
            }
            if unit.chars().count() > 16 || *precision > 3 {
                return Err("ValueSlider unit or precision is invalid".to_owned());
            }
            if !is_implicit_binding_action(action) && !host_actions.contains(action) {
                return Err(format!(
                    "ValueSlider requires a declared host action `{action}`"
                ));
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
        Widget::UnitPicker {
            value_binding,
            unit_binding,
            min,
            max,
            value_action,
            unit_action,
            options,
        } => {
            validate_control_value_path(
                value_binding,
                AmeType::Float,
                "UnitPicker value",
                state_types,
                bindings,
            )?;
            validate_control_value_path(
                unit_binding,
                AmeType::String,
                "UnitPicker unit",
                state_types,
                bindings,
            )?;
            if !min.is_finite()
                || !max.is_finite()
                || min >= max
                || *min < -(f32::MAX as f64)
                || *max > f32::MAX as f64
            {
                return Err("UnitPicker bounds must be finite f32 values with min < max".to_owned());
            }
            if !host_actions.contains(value_action) {
                return Err(format!(
                    "UnitPicker requires a declared value action `{value_action}`"
                ));
            }
            if !host_actions.contains(unit_action) {
                return Err(format!(
                    "UnitPicker requires a declared unit action `{unit_action}`"
                ));
            }
            register_host_action_type(value_action, AmeType::Float, host_action_types)?;
            register_host_action_type(unit_action, AmeType::String, host_action_types)?;
            if options.is_empty() || options.len() > 64 {
                return Err("UnitPicker must contain 1–64 unit options".to_owned());
            }
            if options
                .iter()
                .any(|option| option.label.trim().is_empty() || option.label.chars().count() > 1024)
            {
                return Err("UnitPicker labels must contain 1–1024 characters".to_owned());
            }
            for option in options {
                validate_template(&option.label, state_types)?;
            }
        }
        Widget::ColorSwatches { binding, colors } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "ColorSwatches",
                state_types,
                bindings,
            )?;
            if colors.is_empty() || colors.len() > 32 {
                return Err("ColorSwatches must contain 1–32 colors".to_owned());
            }
            let mut seen = HashSet::new();
            for color in colors {
                let Some(hex) = color.strip_prefix('#') else {
                    return Err("ColorSwatches colors must use #RRGGBB".to_owned());
                };
                if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return Err("ColorSwatches colors must use #RRGGBB".to_owned());
                }
                if !seen.insert(color.to_ascii_uppercase()) {
                    return Err("ColorSwatches cannot contain duplicate colors".to_owned());
                }
            }
        }
        Widget::ShortcutEditor {
            category_binding,
            search_binding,
            reset_action,
            import_action,
            export_action,
            categories,
        } => {
            validate_control_value_path(
                category_binding,
                AmeType::String,
                "ShortcutEditor category",
                state_types,
                bindings,
            )?;
            validate_control_value_path(
                search_binding,
                AmeType::String,
                "ShortcutEditor search",
                state_types,
                bindings,
            )?;
            for action in [reset_action, import_action, export_action] {
                if !host_actions.contains(action) {
                    return Err(format!(
                        "ShortcutEditor requires declared action `{action}`"
                    ));
                }
            }
            if categories.is_empty() || categories.len() > 64 {
                return Err("ShortcutEditor must contain 1–64 categories".to_owned());
            }
            let mut category_ids = HashSet::new();
            let mut binding_ids = HashSet::new();
            for category in categories {
                if category.id == "all"
                    || category.label.trim().is_empty()
                    || !category_ids.insert(&category.id)
                    || category.groups.is_empty()
                {
                    return Err("ShortcutEditor category metadata is invalid".to_owned());
                }
                for group in &category.groups {
                    if group.title.trim().is_empty() || group.bindings.is_empty() {
                        return Err(
                            "ShortcutEditor groups need a title and at least one keybinding"
                                .to_owned(),
                        );
                    }
                    for item in &group.bindings {
                        if item.id.trim().is_empty()
                            || item.label.trim().is_empty()
                            || !binding_ids.insert(&item.id)
                        {
                            return Err("ShortcutEditor keybinding metadata is invalid".to_owned());
                        }
                        validate_control_value_path(
                            &item.binding,
                            AmeType::String,
                            "ShortcutEditor keybinding",
                            state_types,
                            bindings,
                        )?;
                        if !host_actions.contains(&item.record_action) {
                            return Err(format!(
                                "ShortcutEditor requires declared recording action `{}`",
                                item.record_action
                            ));
                        }
                    }
                }
            }
        }
        Widget::AdaptiveLabel {
            full_label,
            compact_label,
            breakpoint,
        } => {
            if full_label.trim().is_empty()
                || compact_label.trim().is_empty()
                || full_label.chars().count() > 256
                || compact_label.chars().count() > 256
            {
                return Err("AdaptiveLabel labels must contain 1–256 characters".to_owned());
            }
            if !(96..=2048).contains(breakpoint) {
                return Err("AdaptiveLabel breakpoint must be between 96 and 2048".to_owned());
            }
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
            searchable: _,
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
        Widget::CurveEditor { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "CurveEditor",
                state_types,
                bindings,
            )?;
            if !host_actions.contains(action) {
                return Err(format!(
                    "CurveEditor requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
        }
        Widget::GradientPicker { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "GradientPicker",
                state_types,
                bindings,
            )?;
            if !host_actions.contains(action) {
                return Err(format!(
                    "GradientPicker requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
        }
        Widget::FontPicker { binding, action } => {
            validate_control_value_path(
                binding,
                AmeType::String,
                "FontPicker",
                state_types,
                bindings,
            )?;
            if !host_actions.contains(action) {
                return Err(format!(
                    "FontPicker requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
        }
        Widget::Diff { old, new, mode: _ } => match (old, new) {
            (DiffSource::Template(old), DiffSource::Template(new)) => {
                validate_template(old, state_types)?;
                validate_template(new, state_types)?;
            }
            (DiffSource::Expression(old), DiffSource::Expression(new)) => {
                for expression in [old, new] {
                    if check_expression(expression, state_types)? == AmeType::ListRecord {
                        return Err("Diff expressions must produce scalar values".to_owned());
                    }
                }
            }
            _ => {
                return Err("Diff sides must both be templates or both be expressions".to_owned());
            }
        },
        Widget::CommandPalette {
            commands,
            action,
            placeholder,
        } => {
            if !host_actions.contains(action) {
                return Err(format!(
                    "CommandPalette requires a declared host action `{action}`"
                ));
            }
            register_host_action_type(action, AmeType::String, host_action_types)?;
            if commands.is_empty() || commands.len() > 1024 {
                return Err("CommandPalette must contain between 1 and 1024 commands".to_owned());
            }
            let mut ids = HashSet::new();
            for command in commands {
                if command.id.trim().is_empty() || command.id.chars().count() > 256 {
                    return Err(format!(
                        "Command `{}` IDs must contain 1–256 characters",
                        command.id
                    ));
                }
                if command.label.trim().is_empty() || command.label.chars().count() > 1024 {
                    return Err(format!(
                        "Command `{}` labels must contain 1–1024 characters",
                        command.id
                    ));
                }
                if command
                    .hint
                    .as_ref()
                    .is_some_and(|hint| hint.trim().is_empty() || hint.chars().count() > 256)
                {
                    return Err(format!(
                        "Command `{}` hints must contain 1–256 characters",
                        command.id
                    ));
                }
                if !ids.insert(command.id.clone()) {
                    return Err(format!(
                        "CommandPalette has a duplicate command ID `{}`",
                        command.id
                    ));
                }
            }
            if let Some(placeholder) = placeholder
                && placeholder.chars().count() > 256
            {
                return Err(
                    "CommandPalette placeholders must contain at most 256 characters".to_owned(),
                );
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
            horizontal_scroll,
            sort_action,
            sort_field,
            sort_descending,
            filter,
            selected_field,
            select_action,
            columns,
            frozen_columns,
            ..
        } => {
            if columns.is_empty() || columns.len() > 64 {
                return Err("Table requires 1–64 columns".to_owned());
            }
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
            if horizontal_scroll.is_some() {
                if columns.iter().any(|column| column.width.is_none()) {
                    return Err(
                        "Table horizontal_scroll requires an explicit width on every Column"
                            .to_owned(),
                    );
                }
                let content_width = columns
                    .iter()
                    .filter_map(|column| column.width)
                    .try_fold(0_u32, u32::checked_add)
                    .ok_or_else(|| "Table total column width exceeds 4294967295".to_owned())?;
                if content_width == 0 || content_width > 32768 {
                    return Err("Table total column width must be between 1 and 32768".to_owned());
                }
                let frozen_width = columns
                    .iter()
                    .take(*frozen_columns)
                    .filter_map(|column| column.width)
                    .fold(0_u32, u32::saturating_add);
                if *frozen_columns >= columns.len()
                    || frozen_width >= horizontal_scroll.unwrap_or_default()
                {
                    return Err("Table frozen columns must leave at least one scrollable column and fit inside the horizontal viewport".to_owned());
                }
            } else if *frozen_columns != 0 {
                return Err("Table frozen_columns requires horizontal_scroll".to_owned());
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
            if let Some(binding) = sort_field {
                validate_control_value_path(
                    binding,
                    AmeType::String,
                    "Table sort field",
                    state_types,
                    bindings,
                )?;
            }
            if let Some(binding) = sort_descending {
                if sort_field.is_none() {
                    return Err("Table `sort_descending` requires `sort_field`".to_owned());
                }
                validate_control_value_path(
                    binding,
                    AmeType::Bool,
                    "Table sort direction",
                    state_types,
                    bindings,
                )?;
            }
            if let Some(binding) = filter {
                validate_control_value_path(
                    binding,
                    AmeType::String,
                    "Table filter",
                    state_types,
                    bindings,
                )?;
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
        Widget::DropTarget {
            action,
            accepts,
            preview,
            child,
            ..
        } => {
            const DROP_CATEGORIES: [&str; 7] = [
                "file",
                "image",
                "audio",
                "video",
                "text",
                "internal",
                "dock_panel",
            ];
            for name in accepts {
                if !DROP_CATEGORIES.contains(&name.to_ascii_lowercase().as_str()) {
                    return Err(format!(
                        "unknown DropTarget accept category `{name}`; expected file, image, audio, video, text, internal, or dock_panel"
                    ));
                }
            }
            if let Some(preview) = preview
                && ![
                    "insertion_marker",
                    "dock",
                    "outline",
                    "highlight",
                    "ghost",
                    "none",
                ]
                .contains(&preview.as_str())
            {
                return Err(format!(
                    "unknown DropTarget preview `{preview}`; expected insertion_marker, dock, outline, highlight, ghost, or none"
                ));
            }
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
        Widget::SyncScroll {
            views,
            proportional: _,
            child,
        } => {
            let unique = views.iter().collect::<HashSet<_>>();
            if views.len() < 2
                || unique.len() != views.len()
                || views
                    .iter()
                    .any(|id| id.trim().is_empty() || id.chars().count() > 128)
            {
                return Err(
                    "SyncScroll requires at least two distinct valid viewport IDs".to_owned(),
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
        Widget::HoverAction {
            enter_action,
            exit_action,
            hover_group,
            child,
            ..
        } => {
            if enter_action.is_none() && exit_action.is_none() {
                return Err("HoverAction requires an `enter` or `exit` action".to_owned());
            }
            for (role, action) in [("enter", enter_action), ("exit", exit_action)] {
                if let Some(action) = action
                    && !actions.contains_key(action)
                    && !host_actions.contains(action)
                {
                    return Err(format!("unknown HoverAction {role} action `{action}`"));
                }
            }
            if let Some(group) = hover_group
                && (group.is_empty() || group.len() > 128)
            {
                return Err("HoverAction group must be 1–128 characters".to_owned());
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
        Widget::Material { child, .. }
        | Widget::Offset { child, .. }
        | Widget::PointerLighting { child, .. } => {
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
        Widget::ManagedOverlay {
            id,
            dismiss_action,
            base,
            overlay,
            ..
        } => {
            let show_id = format!("show_{id}");
            let is_bool_state = state_types.get(id) == Some(&AmeType::Bool)
                || state_types.get(&show_id) == Some(&AmeType::Bool);
            // A declared non-Bool state is always a mistake. An entirely
            // unknown overlay id stays valid: the overlay lowers to its base
            // until the host controls the Bool value at runtime.
            if !is_bool_state
                && (state_types.contains_key(id)
                    || state_types.contains_key(&show_id)
                    || bindings.contains(id)
                    || bindings.contains(&show_id))
            {
                return Err(format!(
                    "ManagedOverlay `{id}` requires a Bool state or binding"
                ));
            }
            if let Some(action) = dismiss_action
                && !actions.contains_key(action)
                && !host_actions.contains(action)
            {
                return Err(format!("unknown ManagedOverlay dismiss action `{action}`"));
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
        Widget::EmptyState {
            collection,
            on_empty,
            content,
        } => {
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
            cancelled,
            timeout,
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
            if let Some(canc_widget) = cancelled {
                validate_widget(
                    canc_widget,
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
            if let Some(tout_widget) = timeout {
                validate_widget(
                    tout_widget,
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
            loading,
            content,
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
            if let Some(loading) = loading
                && check_expression(loading, state_types)? != AmeType::Bool
            {
                return Err("Button loading expression must have type Bool".to_owned());
            }
            if let Some(content) = content {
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
                    state_types,
                    bindings,
                )?;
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
        Widget::TextField {
            binding,
            action,
            submit_action,
            invalid,
            placeholder,
            password: _,
            allow_reveal: _,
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
