use super::*;

#[path = "knob_args.rs"]
mod knob_args;
#[path = "pickers_tail.rs"]
mod pickers_tail;
pub(super) fn lower_pickers(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::Stepper {
            binding,
            step,
            min,
            max,
            action,
        } => {
            let Some(value) = numeric_value(states.get(binding)) else {
                return Err(format!("Stepper binding `{binding}` must be Float or Int"));
            };
            if !value.is_finite() || value < *min || value > *max {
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
                StepperView::new(value as f32, *step as f32, *min as f32, *max as f32)
                    .action_id(resolve_action_id(states, &action)),
            )
            .with_fallback_accessibility_name(binding.replace('_', " "))
        }
        Widget::ColorPicker { binding, action } => {
            let Some(Value::String(color)) = states.get(binding) else {
                return Err(format!("ColorPicker binding `{binding}` must be String"));
            };
            // REQ-487: a host-owned binding can carry an arbitrary string
            // (e.g. "not-a-color"). Rejecting it here aborted the whole view
            // build and crashed headless layout (`amec measure`). Sanitize only
            // the value handed to the view tree; the binding itself stays
            // exactly as the host wrote it.
            let lowered_color = match crate::view::hex_to_rgb(color) {
                Some(_) => color.clone(),
                None => {
                    states.note(&format!(
                        "ColorPicker binding `{binding}` value `{color}` is not #RRGGBB; fell back to `#808080`"
                    ));
                    "#808080".to_owned()
                }
            };
            let action = action
                .clone()
                .unwrap_or_else(|| format!("{IMPLICIT_BINDING_ACTION_PREFIX}{binding}"));
            View::ColorPicker(
                crate::view::ColorPickerView::new(lowered_color)
                    .action_id(resolve_action_id(states, &action)),
            )
        }
        Widget::Slider {
            binding,
            min,
            max,
            action,
            disabled,
            track_color,
            active_color,
            thumb_color,
            track_thickness,
            height,
        } => {
            let Some(value) = numeric_value(states.get(binding)) else {
                return Err(format!("Slider binding `{binding}` must be Float or Int"));
            };
            let disabled = match disabled {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("Slider disabled expression must be Bool".to_owned()),
                },
                None => false,
            };
            // Sanitize the value handed to the view tree; the bound `Float`
            // itself stays exactly as the host wrote it (REQ-492).
            let mut slider = SliderView::new(
                clamp_slider_value(value, *min, *max),
                *min as f32,
                *max as f32,
            )
            .action_id(resolve_action_id(states, action))
            .disabled(disabled);
            if let Some(color) = track_color {
                slider = slider.track_color(color.clone());
            }
            if let Some(color) = active_color {
                slider = slider.active_color(color.clone());
            }
            if let Some(color) = thumb_color {
                slider = slider.thumb_color(color.clone());
            }
            if let Some(thickness) = track_thickness {
                slider = slider.track_thickness(*thickness);
            }
            if let Some(box_height) = height {
                slider = slider.height(*box_height);
            }
            View::Slider(slider).with_fallback_accessibility_name(binding.replace('_', " "))
        }
        Widget::ValueSlider {
            binding,
            min,
            max,
            unit,
            precision,
            action,
        } => {
            let Some(value) = numeric_value(states.get(binding)) else {
                return Err(format!(
                    "ValueSlider binding `{binding}` must be Float or Int"
                ));
            };
            if !value.is_finite() || value < *min || value > *max {
                return Err(format!(
                    "ValueSlider binding `{binding}` must be finite and within [{min}, {max}]"
                ));
            }
            // Derive the percentage from the declared range so non-zero minima still read correctly.
            let span = max - min;
            let ratio = if span > 0.0 {
                ((value - min) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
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
                        SliderView::new(value as f32, *min as f32, *max as f32)
                            .action_id(resolve_action_id(states, action)),
                    )
                    .with_fallback_accessibility_name(binding.replace('_', " "))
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
            step,
            unit,
            compact,
            fine_step,
            default,
            precision,
        } => {
            let Some(value) = numeric_value(states.get(binding)) else {
                return Err(format!(
                    "DragValue binding `{binding}` must be Float or Int"
                ));
            };
            if !value.is_finite() || value < *min || value > *max {
                return Err(format!(
                    "DragValue binding `{binding}` must be finite and within [{min}, {max}]"
                ));
            }
            let mut view = DragValueView::new(value as f32, *min as f32, *max as f32)
                .action_id(resolve_action_id(states, action));
            if let Some(step) = step {
                view = view.step(*step as f32);
            }
            if let Some(unit) = unit {
                view = view.unit(unit.clone());
            }
            // REQ-542: compact-only options are evaluated and checked in a
            // dedicated helper so this dispatcher stays under 800 lines.
            View::from(super::drag_value_args::apply_compact_args(
                view,
                super::drag_value_args::CompactArgs {
                    compact,
                    fine_step,
                    default,
                    precision,
                },
                states,
            )?)
            .with_fallback_accessibility_name(binding.replace('_', " "))
        }
        Widget::Knob { .. } => knob_args::lower_knob(widget, states)?,
        Widget::PieMenu {
            items,
            action,
            radius,
            cancel_threshold,
        } => {
            let mut menu = crate::view::PieMenuView::new(items.clone())
                .radius(*radius as f32)
                .cancel_threshold(*cancel_threshold as f32);
            let resolved = resolve_action_id(states, action).into_owned();
            menu = menu.action_id(resolved);
            View::PieMenu(menu)
        }
        Widget::NodeGraph {
            nodes,
            on_move,
            on_connect,
        } => {
            let items = match states.get(nodes) {
                Some(Value::List(items)) => items.clone(),
                _ => return Err(format!("NodeGraph binding `{nodes}` must be a List")),
            };
            let mut views = vec![View::Caption("Node graph".to_owned())];
            for item in items.iter().take(256) {
                let Value::Record(fields) = item else {
                    return Err("NodeGraph entries must be records".to_owned());
                };
                let label = match fields.get("label").or_else(|| fields.get("id")) {
                    Some(Value::String(value)) => value.clone(),
                    Some(Value::Int(value)) => value.to_string(),
                    _ => "node".to_owned(),
                };
                views.push(View::Button(
                    crate::view::ButtonView::new(label)
                        .action_id(resolve_action_id(states, on_move)),
                ));
            }
            views.push(View::Button(
                crate::view::ButtonView::new("Connect")
                    .action_id(resolve_action_id(states, on_connect)),
            ));
            View::VStack(views)
        }
        Widget::Vec2Pad {
            x_binding,
            y_binding,
            min,
            max,
            action,
        }
        | Widget::ColorWheel {
            x_binding,
            y_binding,
            action,
            min,
            max,
            ..
        } => {
            let (lo, hi) = (*min, *max);
            let Some(x) = numeric_value(states.get(x_binding)) else {
                return Err(format!(
                    "2D widget x binding `{x_binding}` must be Float or Int"
                ));
            };
            let Some(y) = numeric_value(states.get(y_binding)) else {
                return Err(format!(
                    "2D widget y binding `{y_binding}` must be Float or Int"
                ));
            };
            if !x.is_finite() || !y.is_finite() {
                return Err("2D widget bindings must be finite".to_owned());
            }
            let label = match widget {
                Widget::ColorWheel { label, .. } => View::Text(label.clone()),
                _ => View::Text("XY".to_owned()),
            };
            let resolved_action = resolve_action_id(states, action).into_owned();
            let x_slider =
                crate::view::SliderView::new(clamp_slider_value(x, lo, hi), lo as f32, hi as f32)
                    .action_id(resolved_action.clone());
            let y_slider =
                crate::view::SliderView::new(clamp_slider_value(y, lo, hi), lo as f32, hi as f32)
                    .action_id(resolved_action);
            View::VStack(vec![label, View::Slider(x_slider), View::Slider(y_slider)])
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
            let Some(value) = numeric_value(states.get(value_binding)) else {
                return Err(format!(
                    "UnitPicker value binding `{value_binding}` must be Float or Int"
                ));
            };
            if !value.is_finite() || value < *min || value > *max {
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
            // Same fallback as `.ame` Select: an unmatched unit binding value
            // must not abort the whole view build. Remember the last good
            // option id per binding; on mismatch, fall back to it (or the
            // first declared option) and record a non-fatal diagnostic note.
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
                        match states
                            .last_valid_select(unit_binding)
                            .or_else(|| options.first().map(|option| option.id.clone()))
                        {
                            Some(fallback) => {
                                states.note(&format!(
                                    "UnitPicker unit binding `{unit_binding}` value `{selected}` matches no option id or label; fell back to `{fallback}`"
                                ));
                                fallback
                            }
                            None => {
                                return Err(format!(
                                    "UnitPicker binding `{unit_binding}` has no options and no remembered selection"
                                ));
                            }
                        }
                    }
                    _ => {
                        match states
                            .last_valid_select(unit_binding)
                            .or_else(|| options.first().map(|option| option.id.clone()))
                        {
                            Some(fallback) => {
                                states.note(&format!(
                                    "UnitPicker unit binding `{unit_binding}` value `{selected}` is ambiguous as a label; fell back to `{fallback}`"
                                ));
                                fallback
                            }
                            None => {
                                return Err(format!(
                                    "UnitPicker unit binding `{unit_binding}` is ambiguous as a label and no options remain"
                                ));
                            }
                        }
                    }
                }
            };
            states.remember_select(unit_binding, &selected_id);
            let value_label = value_binding.replace(['_', '.'], " ");
            let unit_label = unit_binding.replace(['_', '.'], " ");
            View::Stack {
                axis: StackAxis::Horizontal,
                spacing: 8,
                children: vec![
                    View::accessible(
                        DragValueView::new(value as f32, *min as f32, *max as f32)
                            .action_id(resolve_action_id(states, value_action)),
                        crate::view::AccessibilityRole::Slider,
                        value_label,
                    ),
                    View::accessible(
                        View::Select(
                            SelectView::new(selected_id, localized)
                                .action_id(resolve_action_id(states, unit_action)),
                        ),
                        crate::view::AccessibilityRole::Select,
                        unit_label,
                    ),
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
        _ => return pickers_tail::lower_pickers_tail(widget, states, components, component_stack),
    };
    Ok(Some(view))
}
