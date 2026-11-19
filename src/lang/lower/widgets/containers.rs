use super::*;

pub(super) fn lower_containers(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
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
                animation: animation.clone(),
                action_id: Some(action.clone()),
                on_change: None,
                first: Box::new(lower_widget(first, states, components, component_stack)?),
                second: Box::new(lower_widget(second, states, components, component_stack)?),
            }
        }
        Widget::DockSpace {
            binding,
            action,
            children,
        } => {
            // The layout lives in a host-owned `String` binding as a serialized
            // DockLayout JSON document. Mirror the DockWorkspace flow:
            // de-serialize, validate, lower each panel child, then build the
            // declarative action-view so the host can apply layout changes
            // through the on-change action.
            let action = action.as_deref().unwrap_or("dock_changed");
            let Some(Value::String(layout_str)) = states.get(binding) else {
                return Err(format!(
                    "DockSpace layout `{binding}` must be a String (a serialized docking::DockLayout JSON document)"
                ));
            };
            let layout: crate::docking::DockLayout = serde_json::from_str(layout_str.as_str())
                .map_err(|error| {
                    format!(
                        "DockSpace layout `{binding}` is not a valid DockLayout document: {error}"
                    )
                })?;
            layout
                .validate()
                .map_err(|error| format!("DockSpace layout `{binding}` is invalid: {error}"))?;
            let mut panels = std::collections::HashMap::new();
            for child in children {
                match child {
                    Widget::DockPanel { id, title, child } => {
                        let lowered = lower_widget(child, states, components, component_stack)?;
                        panels.insert(
                            id.clone(),
                            crate::docking::DockPanel::new(title.clone(), lowered),
                        );
                    }
                    other => {
                        return Err(format!(
                            "DockSpace only accepts DockPanel children; got {other:?}"
                        ));
                    }
                }
            }
            // The serialized layout must only reference panels that were declared
            // both in source and in the layout JSON; mismatch is a hard error so
            // stale layouts fail loudly at load time, not later in the window pump.
            for panel_id in layout.panel_ids() {
                if !panels.contains_key(&panel_id) {
                    let missing = panel_id.clone();
                    let declared = panels.keys().cloned().collect::<Vec<_>>();
                    return Err(format!(
                        "DockSpace layout references panel `{missing}` but the source only declares panels {declared:?}"
                    ));
                }
            }
            return layout
                .to_action_view(panels, binding, action)
                .map(Some)
                .map_err(|error| format!("DockSpace view build failed: {error}"));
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
                animation: animation.clone(),
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Cursor { name, child } => View::Cursor {
            name: name.clone(),
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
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
                animation: animation.clone(),
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Haze {
            amplitude_rad,
            frequency_hz,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.6).contains(amplitude_rad) {
                return Err("Haze amplitude must be in [0, 0.6] radians".to_owned());
            }
            if !frequency_hz.is_finite() || !(0.02..=4.0).contains(frequency_hz) {
                return Err("Haze frequency must be in [0.02, 4] Hz".to_owned());
            }
            View::Haze {
                amplitude_rad: *amplitude_rad as f32,
                frequency_hz: *frequency_hz as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::BackdropBlur { radius, child } => crate::view::View::backdrop_blur(
            *radius,
            lower_widget(child, states, components, component_stack)?,
        ),
        Widget::Glow { child } => View::Glow {
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Float { amplitude, child } => {
            if !amplitude.is_finite() || !(0.0..=4.0).contains(amplitude) {
                return Err("Float amplitude must be in [0, 4]".to_owned());
            }
            View::Float {
                amplitude: *amplitude as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Tilt {
            amplitude_rad,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.3).contains(amplitude_rad) {
                return Err("Tilt amplitude must be in [0, 0.3] radians".to_owned());
            }
            View::Tilt {
                amplitude_rad: *amplitude_rad as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Orbit {
            revolutions_per_second,
            child,
        } => {
            if !revolutions_per_second.is_finite() || !(0.02..=4.0).contains(revolutions_per_second)
            {
                return Err("Orbit rate must be in [0.02, 4] rev/s".to_owned());
            }
            View::Orbit {
                revolutions_per_second: *revolutions_per_second as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Radiate { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Radiate duration must be in (0, 10000] ms".to_owned());
            }
            View::Radiate {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Typewriter {
            chars_per_second,
            child,
        } => {
            if !chars_per_second.is_finite() || !(0.1..=400.0).contains(chars_per_second) {
                return Err("Typewriter speed must be in [0.1, 400] chars/s".to_owned());
            }
            View::Typewriter {
                chars_per_second: *chars_per_second as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::MotionBlur { spread, child } => View::MotionBlur {
            spread: *spread as f32,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::PageCurl { peel_deg, child } => {
            if !(0.0..=80.0).contains(peel_deg) {
                return Err("Page curl peel_deg must be in [0, 80]".to_owned());
            }
            View::PageCurl {
                peel_deg: *peel_deg as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Chain {
            frequency_hz,
            child,
        } => {
            if !(0.1..=8.0).contains(frequency_hz) {
                return Err("Chain frequency must be in [0.1, 8] Hz".to_owned());
            }
            View::Chain {
                frequency_hz: *frequency_hz as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Collision {
            frequency_hz,
            child,
        } => {
            if !(0.05..=8.0).contains(frequency_hz) {
                return Err("Collision frequency must be in [0.05, 8] Hz".to_owned());
            }
            View::Collision {
                frequency_hz: *frequency_hz as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Flocking { child } => View::Flocking {
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::HeightReveal { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Height reveal duration must be in (0, 10000] ms".to_owned());
            }
            View::HeightReveal {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Minimize { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Minimize duration must be in (0, 10000] ms".to_owned());
            }
            View::Minimize {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::RollingNumber {
            value,
            duration_ms,
            child,
        } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Rolling number duration must be in (0, 10000] ms".to_owned());
            }
            View::RollingNumber {
                value: *value,
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::ChartLine { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Chart line duration must be in (0, 10000] ms".to_owned());
            }
            View::ChartLine {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::ProgressMorph { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Progress morph duration must be in (0, 10000] ms".to_owned());
            }
            View::ProgressMorph {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Reveal { duration_ms, child } => View::Reveal {
            duration_ms: *duration_ms,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::BorderTracer { speed, child } => View::BorderTracer {
            speed: *speed as f32,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Pendulum {
            frequency_hz,
            amplitude_rad,
            damping_seconds,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.02..=8.0).contains(frequency_hz) {
                return Err("Pendulum frequency must be finite and in [0.02, 8] Hz".to_owned());
            }
            if !amplitude_rad.is_finite() || !(0.0..=1.2).contains(amplitude_rad) {
                return Err("Pendulum amplitude must be finite and in [0, 1.2] rad".to_owned());
            }
            if !damping_seconds.is_finite() || *damping_seconds <= 0.0 {
                return Err("Pendulum damping must be finite and greater than zero".to_owned());
            }
            View::Pendulum {
                frequency_hz: *frequency_hz as f32,
                amplitude_rad: *amplitude_rad as f32,
                damping_seconds: *damping_seconds as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Liquid { child } => View::Liquid {
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Shimmer { duration_ms, child } => View::Shimmer {
            duration_ms: *duration_ms,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Magnify {
            max_scale,
            radius,
            child,
        } => {
            let Value::Float(max_scale) = evaluate(max_scale, states)? else {
                return Err("Magnify max_scale must evaluate to Float".to_owned());
            };
            let Value::Float(radius) = evaluate(radius, states)? else {
                return Err("Magnify radius must evaluate to Float".to_owned());
            };
            if !max_scale.is_finite() || !(1.0..=8.0).contains(&max_scale) {
                return Err("Magnify max_scale must be finite and between 1.0 and 8.0".to_owned());
            }
            if !radius.is_finite() || radius <= 0.0 || radius > 32_768.0 {
                return Err("Magnify radius must be finite and in (0, 32768]".to_owned());
            }
            View::Magnify {
                max_scale: max_scale as f32,
                radius: radius as f32,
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
        Widget::NavigationItem {
            label,
            width,
            selected_expr,
            group,
            key,
            action,
            compact_expr,
            child,
        } => {
            let selected = match evaluate(selected_expr, states)? {
                Value::Bool(value) => value,
                _ => {
                    return Err(
                        "NavigationItem selected condition must evaluate to Bool".to_owned()
                    );
                }
            };
            let _compact = compact_expr
                .as_ref()
                .map(|expr| -> Result<bool, String> {
                    match evaluate(expr, states)? {
                        Value::Bool(value) => Ok(value),
                        _ => {
                            Err("NavigationItem compact condition must evaluate to Bool".to_owned())
                        }
                    }
                })
                .transpose()?;
            let _ = _compact;
            let icon = lower_widget(child, states, components, component_stack)?;
            View::navigation_item(label, icon, *width, selected, group, key, action)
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
        Widget::Ledger {
            kind,
            title,
            children,
        } => View::Ledger {
            kind: *kind,
            title: title.clone(),
            children: children
                .iter()
                .map(|child| lower_widget(child, states, components, component_stack))
                .collect::<Result<Vec<_>, _>>()?,
        },
        Widget::AccessibleHitArea {
            role,
            name,
            action_id,
            child,
        } => View::accessible_hit_area(
            lower_widget(child, states, components, component_stack)?,
            *role,
            name.clone(),
            action_id.clone(),
        ),
        Widget::Breadcrumb { action, items } => {
            let entries = items
                .iter()
                .map(|item| {
                    crate::view::BreadcrumbItem::new(
                        item.label.clone(),
                        item.target.clone().unwrap_or_default(),
                    )
                })
                .collect::<Vec<_>>();
            crate::view::Breadcrumb(entries, action.clone())
        }
        Widget::AnimatedVisibility { child } => {
            View::animated_visibility(lower_widget(child, states, components, component_stack)?)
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
            animation: animation.clone(),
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
        Widget::RelativeWidth {
            width,
            min_width,
            max_width,
            child,
        } => {
            let width = match evaluate(width, states)? {
                Value::Int(value) => value as f32,
                Value::Float(value) => value as f32,
                _ => return Err("RelativeWidth width must evaluate to a number".to_owned()),
            };
            if !width.is_finite() || !(0.0..=4.0).contains(&width) {
                return Err("RelativeWidth width must be a finite fraction from 0 to 4".to_owned());
            }
            View::relative_width(
                lower_widget(child, states, components, component_stack)?,
                width,
                *min_width,
                *max_width,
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
        Widget::Divider { thickness } => crate::view::DividerWithThickness(*thickness),

        _ => return Ok(None),
    };
    Ok(Some(view))
}
