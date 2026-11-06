use super::*;

fn evaluate_card_radius(
    expression: &Expr,
    states: &dyn StateLookup,
    side: &str,
) -> Result<f32, String> {
    let value = match evaluate(expression, states)? {
        Value::Int(value) => value as f32,
        Value::Float(value) => value as f32,
        _ => return Err(format!("Card {side} must evaluate to a number")),
    };
    if !value.is_finite() || !(0.0..=256.0).contains(&value) {
        return Err(format!("Card {side} must be finite and between 0 and 256"));
    }
    Ok(value)
}

pub(super) fn lower_layout_widget(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    Ok(match widget {
        Widget::AdaptiveNavigationRail {
            collapse_breakpoint,
            expanded_width,
            compact_width,
            children,
        } => {
            // The rail uses the window viewport because its own width is the
            // value being switched and cannot serve as a stable breakpoint.
            let width = if states
                .viewport_width()
                .is_some_and(|viewport_width| viewport_width <= *collapse_breakpoint)
            {
                *compact_width
            } else {
                *expanded_width
            };
            Some(View::Frame {
                width: Some(width),
                height: None,
                child: Box::new(View::VStack(
                    children
                        .iter()
                        .map(|child| lower_widget(child, states, components, component_stack))
                        .collect::<Result<_, _>>()?,
                )),
            })
        }
        Widget::TextAlignment { alignment, child } => Some(View::TextAlignment {
            alignment: *alignment,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        }),
        Widget::Canvas(canvas_id) => Some(View::canvas(canvas_id.clone())),
        Widget::Slot => Some({
            let (slot, slot_states) = states.slot_binding().ok_or_else(|| {
                "`slot` is only valid inside a component with children".to_owned()
            })?;
            lower_widget(slot, slot_states, components, component_stack)?
        }),
        Widget::Stack {
            axis,
            spacing,
            children,
        } => Some(View::Stack {
            axis: *axis,
            spacing: evaluate_stack_spacing(spacing, states)?,
            children: children
                .iter()
                .map(|child| {
                    lower_widget_in_stack(child, *axis, states, components, component_stack)
                })
                .collect::<Result<_, _>>()?,
        }),
        Widget::Wrap {
            item_spacing,
            line_spacing,
            children,
        } => Some(View::Wrap {
            item_spacing: evaluate_layout_gap(item_spacing, states, 256, "Wrap item spacing")?,
            line_spacing: evaluate_layout_gap(line_spacing, states, 256, "Wrap line spacing")?,
            children: children
                .iter()
                .map(|child| {
                    lower_widget_in_stack(
                        child,
                        StackAxis::Horizontal,
                        states,
                        components,
                        component_stack,
                    )
                })
                .collect::<Result<_, _>>()?,
        }),
        Widget::ZStack(children) => Some(View::ZStack(
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        )),
        Widget::Positioned {
            top,
            right,
            bottom,
            left,
            width,
            height,
            animation,
            child,
        } => Some({
            let evaluate_offset = |value: Option<&Expr>| -> Result<Option<i32>, String> {
                let Some(value) = value else { return Ok(None) };
                let Value::Int(value) = evaluate(value, states)? else {
                    return Err("Positioned offsets must evaluate to Int".to_owned());
                };
                i32::try_from(value)
                    .ok()
                    .filter(|value| (-32_768..=32_768).contains(value))
                    .map(Some)
                    .ok_or_else(|| {
                        "Positioned offsets must be between -32768 and 32768 logical pixels"
                            .to_owned()
                    })
            };
            let evaluate_dimension = |value: Option<&Expr>| -> Result<Option<u32>, String> {
                let Some(value) = value else { return Ok(None) };
                let Value::Int(value) = evaluate(value, states)? else {
                    return Err("Positioned width and height must evaluate to Int".to_owned());
                };
                u32::try_from(value)
                    .ok()
                    .filter(|value| *value <= 32_768)
                    .map(Some)
                    .ok_or_else(|| {
                        "Positioned width and height must be between 0 and 32768 logical pixels"
                            .to_owned()
                    })
            };
            View::Positioned {
                top: evaluate_offset(top.as_ref())?,
                right: evaluate_offset(right.as_ref())?,
                bottom: evaluate_offset(bottom.as_ref())?,
                left: evaluate_offset(left.as_ref())?,
                width: evaluate_dimension(width.as_ref())?,
                height: evaluate_dimension(height.as_ref())?,
                animation: *animation,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }),
        Widget::Offset {
            x,
            y,
            animation,
            child,
        } => Some({
            let evaluate_offset = |value: &Expr| -> Result<i32, String> {
                let Value::Int(value) = evaluate(value, states)? else {
                    return Err("Offset values must evaluate to Int".to_owned());
                };
                i32::try_from(value)
                    .ok()
                    .filter(|value| (-32_768..=32_768).contains(value))
                    .ok_or_else(|| {
                        "Offset values must be between -32768 and 32768 logical pixels".to_owned()
                    })
            };
            View::Offset {
                x: evaluate_offset(x)?,
                y: evaluate_offset(y)?,
                initial_x: None,
                initial_y: None,
                animation: *animation,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }),
        Widget::SplitPane {
            axis,
            binding,
            action,
            animation,
            first,
            second,
        } => Some({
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
        }),
        Widget::Opacity {
            binding,
            animation,
            child,
        } => Some({
            let Some(Value::Float(opacity)) = states.get(binding) else {
                return Err(format!("opacity binding `{binding}` must be Float"));
            };
            View::Opacity {
                opacity: *opacity as f32,
                initial_opacity: None,
                animation: *animation,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }),
        Widget::IgnorePointer { binding, child } => Some({
            let Some(Value::Bool(ignoring)) = states.get(binding) else {
                return Err(format!("IgnorePointer binding `{binding}` must be Bool"));
            };
            View::IgnorePointer {
                ignoring: *ignoring,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }),
        Widget::AnimatedVisibility {
            binding,
            animation,
            slide_x,
            slide_y,
            child,
        } => Some({
            let Some(Value::Bool(visible)) = states.get(binding) else {
                return Err(format!(
                    "AnimatedVisibility binding `{binding}` must be Bool"
                ));
            };
            let slide_x = evaluate_visibility_slide(slide_x.as_ref(), states, "slide_x")?;
            let slide_y = evaluate_visibility_slide(slide_y.as_ref(), states, "slide_y")?;
            View::animated_visibility_with_offset(
                lower_widget(child, states, components, component_stack)?,
                *visible,
                slide_x,
                slide_y,
                animation.duration_ms,
                animation.easing,
            )
        }),
        Widget::Scale {
            factor,
            animation,
            child,
        } => Some({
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
        }),
        Widget::Grid {
            columns,
            spacing,
            children,
        } => Some(View::grid(
            *columns,
            evaluate_layout_gap(spacing, states, 256, "Grid spacing")?,
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        Widget::AdaptiveGrid {
            min_item_width,
            max_item_width,
            max_columns,
            spacing,
            children,
        } => Some({
            let spacing = evaluate_layout_gap(spacing, states, 256, "AdaptiveGrid spacing")?;
            let mut lowered = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?;
            if lowered.len() == 1 {
                match lowered.pop() {
                    Some(View::VirtualList {
                        height,
                        row_height,
                        row_heights,
                        row_heights_revision,
                        overscan,
                        total_count,
                        start_index,
                        source_id,
                        scroll_to,
                        children,
                        ..
                    }) => View::VirtualList {
                        height,
                        row_height,
                        row_heights,
                        row_heights_revision,
                        overscan,
                        grid: Some(crate::view::AdaptiveGridSpec {
                            min_item_width: *min_item_width,
                            max_item_width: *max_item_width,
                            max_columns: *max_columns,
                            spacing,
                        }),
                        total_count,
                        start_index,
                        source_id,
                        scroll_to,
                        children,
                    },
                    Some(child) => adaptive_grid_view(
                        *min_item_width,
                        *max_item_width,
                        *max_columns,
                        spacing,
                        vec![child],
                    ),
                    None => adaptive_grid_view(
                        *min_item_width,
                        *max_item_width,
                        *max_columns,
                        spacing,
                        Vec::new(),
                    ),
                }
            } else {
                adaptive_grid_view(
                    *min_item_width,
                    *max_item_width,
                    *max_columns,
                    spacing,
                    lowered,
                )
            }
        }),
        Widget::GridSpan {
            column,
            row,
            columns,
            rows,
            child,
        } => Some(View::grid_item(
            *column,
            *row,
            *columns,
            *rows,
            lower_widget(child, states, components, component_stack)?,
        )),
        Widget::Center(children) => Some(View::Center(
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        )),
        Widget::PortalAnchor { anchor_id, child } => Some({
            lower_widget(child, states, components, component_stack)?
                .portal_anchor(anchor_id.clone())
        }),
        Widget::Portal {
            anchor_id,
            placement,
            child,
        } => Some(View::portal(
            anchor_id.clone(),
            *placement,
            lower_widget(child, states, components, component_stack)?,
        )),
        Widget::Card(children) => Some(View::Card(
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        )),
        Widget::StyledCard {
            children,
            surface,
            border,
            radius,
            radius_left,
            radius_right,
            border_style,
            elevation,
            padding,
            spacing,
        } => {
            let radius = radius
                .as_ref()
                .map(|expression| {
                    let value = match evaluate(expression, states)? {
                        Value::Int(value) => value as f32,
                        Value::Float(value) => value as f32,
                        _ => return Err("Card radius must evaluate to a number".to_owned()),
                    };
                    if !value.is_finite() || !(0.0..=256.0).contains(&value) {
                        return Err("Card radius must be finite and between 0 and 256".to_owned());
                    }
                    Ok(value)
                })
                .transpose()?;
            let radius_left = radius_left
                .as_ref()
                .map(|expression| evaluate_card_radius(expression, states, "left corner radius"))
                .transpose()?;
            let radius_right = radius_right
                .as_ref()
                .map(|expression| evaluate_card_radius(expression, states, "right corner radius"))
                .transpose()?;
            let elevation = elevation
                .as_ref()
                .map(|expression| {
                    let value = match evaluate(expression, states)? {
                        Value::Int(value) => value as f32,
                        Value::Float(value) => value as f32,
                        _ => return Err("Card elevation must evaluate to a number".to_owned()),
                    };
                    if !value.is_finite() || !(0.0..=64.0).contains(&value) {
                        return Err("Card elevation must be finite and between 0 and 64".to_owned());
                    }
                    Ok(value)
                })
                .transpose()?;
            if border_style.is_some_and(|style| !style.is_valid()) {
                return Err(
                    "Card border dash and gap must be finite and between 1 and 64".to_owned(),
                );
            }
            // Card density is local to this instance. Validate it before
            // constructing layout wrappers so invalid DSL values fail during
            // lowering instead of becoming negative or non-finite Taffy gaps.
            let padding = padding
                .as_ref()
                .map(|expression| evaluate_layout_gap(expression, states, 256, "Card padding"))
                .transpose()?;
            let spacing = spacing
                .as_ref()
                .map(|expression| evaluate_layout_gap(expression, states, 256, "Card spacing"))
                .transpose()?;
            let mut card_children = children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(spacing) = spacing {
                // Keep Card's established 12px default when spacing is omitted;
                // only an explicit DSL value replaces it.
                card_children = vec![View::Stack {
                    axis: StackAxis::Vertical,
                    spacing,
                    children: card_children,
                }];
            }
            if let Some(padding) = padding {
                card_children = vec![View::Padding {
                    insets: crate::view::EdgeInsets::all(padding),
                    child: Box::new(View::VStack(card_children)),
                }];
            }
            Some(View::CardStyled {
                children: card_children,
                style: crate::view::CardStyle {
                    surface: *surface,
                    border: *border,
                    radius,
                    radius_left,
                    radius_right,
                    border_style: *border_style,
                    elevation,
                },
            })
        }
        Widget::ActionCard {
            action,
            label,
            children,
        } => Some(View::action_card(
            action.clone(),
            render_template(label, states)?,
            children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<_, _>>()?,
        )),
        Widget::ActionArea {
            action,
            label,
            child,
        } => Some(View::action_area(
            action.clone(),
            render_template(label, states)?,
            lower_widget(child, states, components, component_stack)?,
        )),
        Widget::Overlay {
            children,
            dismiss_action,
        } => Some({
            if children.len() != 2 {
                return Err("Overlay requires exactly two children: base and foreground".to_owned());
            }
            let base = lower_widget(&children[0], states, components, component_stack)?;
            let foreground = lower_widget(&children[1], states, components, component_stack)?;
            match dismiss_action {
                Some(action) => View::overlay_with_dismissal(base, foreground, action),
                None => View::overlay(base, foreground),
            }
        }),
        Widget::Padding {
            amount,
            animation,
            child,
        } => Some({
            let child = lower_widget(child, states, components, component_stack)?;
            let Value::Int(amount) = evaluate(amount, states)? else {
                return Err("Padding amount must evaluate to Int".to_owned());
            };
            if !(0..=16_384).contains(&amount) {
                return Err("Padding must be between 0 and 16384 logical pixels".to_owned());
            }
            match animation {
                Some(animation) => View::AnimatedPadding {
                    insets: EdgeInsets::all(amount as u32),
                    animation: *animation,
                    child: Box::new(child),
                },
                None => View::Padding {
                    insets: EdgeInsets::all(amount as u32),
                    child: Box::new(child),
                },
            }
        }),
        Widget::PaddingXY {
            horizontal,
            vertical,
            animation,
            child,
        } => Some({
            let child = lower_widget(child, states, components, component_stack)?;
            let evaluate_inset = |expression: &Expr| -> Result<u32, String> {
                let Value::Int(value) = evaluate(expression, states)? else {
                    return Err("Padding values must evaluate to Int".to_owned());
                };
                if !(0..=16_384).contains(&value) {
                    return Err("Padding must be between 0 and 16384 logical pixels".to_owned());
                }
                Ok(value as u32)
            };
            let insets = EdgeInsets::vertical_horizontal(
                evaluate_inset(vertical)?,
                evaluate_inset(horizontal)?,
            );
            match animation {
                Some(animation) => View::AnimatedPadding {
                    insets,
                    animation: *animation,
                    child: Box::new(child),
                },
                None => View::Padding {
                    insets,
                    child: Box::new(child),
                },
            }
        }),
        Widget::PaddingEdges {
            top,
            right,
            bottom,
            left,
            animation,
            child,
        } => Some({
            let child = lower_widget(child, states, components, component_stack)?;
            let evaluate_edge = |expression: &Expr| -> Result<u32, String> {
                let Value::Int(value) = evaluate(expression, states)? else {
                    return Err("Padding edge values must evaluate to Int".to_owned());
                };
                if !(0..=16_384).contains(&value) {
                    return Err("Padding must be between 0 and 16384 logical pixels".to_owned());
                }
                Ok(value as u32)
            };
            let insets = EdgeInsets {
                top: evaluate_edge(top)?,
                right: evaluate_edge(right)?,
                bottom: evaluate_edge(bottom)?,
                left: evaluate_edge(left)?,
            };
            match animation {
                Some(animation) => View::AnimatedPadding {
                    insets,
                    animation: *animation,
                    child: Box::new(child),
                },
                None => View::Padding {
                    insets,
                    child: Box::new(child),
                },
            }
        }),
        Widget::Indent { depth, child } => Some({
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
        }),
        Widget::MaxWidth { width, child } => Some(View::MaxWidth {
            width: *width,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        }),
        Widget::Frame {
            width,
            height,
            animation,
            child,
        } => Some({
            let child = lower_widget(child, states, components, component_stack)?;
            match animation {
                Some(animation) => View::AnimatedFrame {
                    width: *width,
                    height: *height,
                    animation: *animation,
                    child: Box::new(child),
                },
                None => View::frame(child, *width, *height),
            }
        }),
        Widget::DynamicFrame {
            width,
            height,
            animation,
            child,
        } => Some({
            let evaluate_dimension = |expression: Option<&Expr>| -> Result<Option<u32>, String> {
                expression
                    .map(|expression| match evaluate(expression, states)? {
                        Value::Int(value) if (1..=16_384).contains(&value) => Ok(value as u32),
                        Value::Int(_) => Err(
                            "Frame dimensions must be between 1 and 16384 logical pixels"
                                .to_owned(),
                        ),
                        _ => Err("Frame dimensions must evaluate to Int".to_owned()),
                    })
                    .transpose()
            };
            let child = lower_widget(child, states, components, component_stack)?;
            let width = evaluate_dimension(width.as_ref())?;
            let height = evaluate_dimension(height.as_ref())?;
            match animation {
                Some(animation) => View::AnimatedFrame {
                    width,
                    height,
                    animation: *animation,
                    child: Box::new(child),
                },
                None => View::frame(child, width, height),
            }
        }),
        Widget::RelativeFrame {
            width,
            height,
            min_width,
            max_width,
            min_height,
            max_height,
            animation,
            child,
        } => Some({
            let evaluate_fraction = |expression: Option<&Expr>| -> Result<Option<f32>, String> {
                expression
                    .map(|expression| {
                        let fraction = match evaluate(expression, states)? {
                            Value::Int(value) => value as f32,
                            Value::Float(value) => value as f32,
                            _ => {
                                return Err(
                                    "RelativeFrame dimensions must evaluate to a number".to_owned()
                                );
                            }
                        };
                        if !fraction.is_finite() || !(0.0..=4.0).contains(&fraction) {
                            return Err(
                                "RelativeFrame dimensions must be finite fractions from 0 to 4"
                                    .to_owned(),
                            );
                        }
                        Ok(fraction)
                    })
                    .transpose()
            };
            let width = evaluate_fraction(width.as_ref())?;
            let height = evaluate_fraction(height.as_ref())?;
            let evaluate_bound = |expression: Option<&Expr>, label: &str| {
                let Some(expression) = expression else {
                    return Ok(None);
                };
                let Value::Int(value) = evaluate(expression, states)? else {
                    return Err(format!("RelativeFrame {label} must evaluate to Int"));
                };
                u32::try_from(value)
                    .ok()
                    .filter(|value| *value <= 32_768)
                    .map(Some)
                    .ok_or_else(|| {
                        format!("RelativeFrame {label} must be between 0 and 32768 logical pixels")
                    })
            };
            let min_width = evaluate_bound(min_width.as_ref(), "min_width")?;
            let max_width = evaluate_bound(max_width.as_ref(), "max_width")?;
            let min_height = evaluate_bound(min_height.as_ref(), "min_height")?;
            let max_height = evaluate_bound(max_height.as_ref(), "max_height")?;
            if min_width.zip(max_width).is_some_and(|(min, max)| min > max) {
                return Err("RelativeFrame min_width must not exceed max_width".to_owned());
            }
            if min_height
                .zip(max_height)
                .is_some_and(|(min, max)| min > max)
            {
                return Err("RelativeFrame min_height must not exceed max_height".to_owned());
            }
            let child = lower_widget(child, states, components, component_stack)?;
            let has_bounds = min_width.is_some()
                || max_width.is_some()
                || min_height.is_some()
                || max_height.is_some();
            match (animation, has_bounds) {
                (Some(animation), true) => View::animated_bounded_relative_frame_constraints(
                    child,
                    crate::view::AnimatedRelativeFrameConstraints {
                        width,
                        height,
                        min_width,
                        max_width,
                        min_height,
                        max_height,
                        duration_ms: animation.duration_ms,
                        easing: animation.easing,
                    },
                ),
                (None, true) => child.bounded_relative_frame_constraints(
                    width, height, min_width, max_width, min_height, max_height,
                ),
                (Some(animation), false) => View::animated_relative_frame(
                    child,
                    width,
                    height,
                    animation.duration_ms,
                    animation.easing,
                ),
                (None, false) => child.relative_frame(width, height),
            }
        }),
        Widget::Accessible {
            role,
            name,
            description,
            child,
        } => Some({
            let child = lower_widget(child, states, components, component_stack)?;
            let name = render_template(name, states)?;
            let view = View::accessible(child, *role, name);
            if let Some(description) = description {
                view.with_accessibility_description(render_template(description, states)?)
            } else {
                view
            }
        }),
        Widget::TabOrder { order, child } => {
            Some(lower_widget(child, states, components, component_stack)?.tab_order(*order as i32))
        }
        Widget::FocusPolicy { policy, child } => {
            Some(lower_widget(child, states, components, component_stack)?.focus_policy(*policy))
        }
        Widget::AspectRatio { ratio, child } => Some({
            let ratio = match evaluate(ratio, states)? {
                Value::Float(value) if value.is_finite() && (0.01..=100.0).contains(&value) => {
                    value as f32
                }
                Value::Int(value) if (1..=100).contains(&value) => value as f32,
                Value::Float(_) | Value::Int(_) => {
                    return Err("AspectRatio must be finite and between 0.01 and 100".to_owned());
                }
                _ => return Err("AspectRatio must evaluate to a number".to_owned()),
            };
            View::AspectRatio {
                ratio,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }),
        Widget::MinWidth { width, child } => Some(View::LayoutLimits {
            min_width: Some(*width),
            max_width: None,
            min_height: None,
            max_height: None,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        }),
        Widget::Grow { weight, child } => Some(View::Grow {
            weight: *weight,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        }),
        Widget::Align { alignment, child } => Some(View::Aligned {
            alignment: *alignment,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        }),
        Widget::HoverAction {
            enter_action,
            exit_action,
            exit_delay_ms,
            hover_group,
            child,
        } => Some(View::HoverAction {
            enter_action_id: enter_action.clone(),
            exit_action_id: exit_action.clone(),
            exit_delay_ms: *exit_delay_ms,
            hover_group_id: hover_group.clone(),
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        }),
        Widget::FocusAction {
            enter_action,
            exit_action,
            child,
        } => Some(View::FocusAction {
            enter_action_id: enter_action.clone(),
            exit_action_id: exit_action.clone(),
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        }),
        Widget::Dialog {
            open,
            action,
            base,
            content,
        } => Some({
            let base = lower_widget(base, states, components, component_stack)?;
            match evaluate(open, states)? {
                Value::Bool(false) => base,
                Value::Bool(true) => {
                    let content = lower_widget(content, states, components, component_stack)?;
                    View::overlay_with_dismissal(base, content, action)
                }
                _ => return Err("Dialog open condition must evaluate to Bool".to_owned()),
            }
        }),
        Widget::ScrollView {
            height,
            follow_binding,
            scroll_binding,
            id,
            children,
        } => Some({
            let height = match evaluate(height, states)? {
                Value::Int(height) if (1..=16_384).contains(&height) => height as u32,
                Value::Int(_) => {
                    return Err(
                        "ScrollView height must evaluate to an Int from 1 to 16384".to_owned()
                    );
                }
                _ => return Err("ScrollView height must evaluate to an Int".to_owned()),
            };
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
            let mut view = crate::view::controlled_scroll_view(
                height,
                follow_bottom,
                scroll_to,
                lowered_children,
            );
            if let View::ScrollView { id: view_id, .. } = &mut view {
                *view_id = id.clone();
            }
            view
        }),
        Widget::HorizontalScrollView {
            width,
            id,
            children,
        } => Some({
            let width = match evaluate(width, states)? {
                Value::Int(width) if (1..=32_768).contains(&width) => width as u32,
                _ => {
                    return Err(
                        "HorizontalScrollView width must evaluate to an Int from 1 to 32768"
                            .to_owned(),
                    );
                }
            };
            View::HorizontalScrollView {
                width,
                id: id.clone(),
                children: children
                    .iter()
                    .map(|child| lower_widget(child, states, components, component_stack))
                    .collect::<Result<_, _>>()?,
            }
        }),
        _ => None,
    })
}
