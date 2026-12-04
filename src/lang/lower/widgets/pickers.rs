use super::*;

#[path = "knob_args.rs"]
mod knob_args;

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
            let Some(Value::Float(value)) = states.get(binding) else {
                return Err(format!("Slider binding `{binding}` must be Float"));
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
                clamp_slider_value(*value, *min, *max),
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
                        SliderView::new(*value as f32, *min as f32, *max as f32)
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
            let Some(Value::Float(value)) = states.get(binding) else {
                return Err(format!("DragValue binding `{binding}` must be Float"));
            };
            if !value.is_finite() || *value < *min || *value > *max {
                return Err(format!(
                    "DragValue binding `{binding}` must be finite and within [{min}, {max}]"
                ));
            }
            let mut view = DragValueView::new(*value as f32, *min as f32, *max as f32)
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
            let Some(Value::Float(x)) = states.get(x_binding) else {
                return Err(format!("2D widget x binding `{x_binding}` must be Float"));
            };
            let Some(Value::Float(y)) = states.get(y_binding) else {
                return Err(format!("2D widget y binding `{y_binding}` must be Float"));
            };
            if !x.is_finite() || !y.is_finite() {
                return Err("2D widget bindings must be finite".to_owned());
            }
            let label = match widget {
                Widget::ColorWheel { label, .. } => View::Text(label.clone()),
                _ => View::Text("XY".to_owned()),
            };
            let resolved_action = resolve_action_id(states, action).into_owned();
            let x_slider = crate::view::SliderView::new(*x as f32, lo as f32, hi as f32)
                .action_id(resolved_action.clone());
            let y_slider = crate::view::SliderView::new(*y as f32, lo as f32, hi as f32)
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
            View::Stack {
                axis: StackAxis::Horizontal,
                spacing: 8,
                children: vec![
                    DragValueView::new(*value as f32, *min as f32, *max as f32)
                        .action_id(resolve_action_id(states, value_action))
                        .into(),
                    View::Select(
                        SelectView::new(selected_id, localized)
                            .action_id(resolve_action_id(states, unit_action)),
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
                    .action_id(resolve_action_id(states, import_action))
                    .into(),
                ButtonView::new("Export…")
                    .secondary()
                    .action_id(resolve_action_id(states, export_action))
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
            disabled,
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
            // A value that matches neither still lowers the view: fall back to
            // the last valid id remembered from a previous build (or the
            // first option) and record a non-fatal diagnostic note instead
            // of aborting the whole view tree (the Kagari black window).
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
                        match states
                            .last_valid_select(binding)
                            .or_else(|| options.first().map(|option| option.id.clone()))
                        {
                            Some(fallback) => {
                                states.note(&format!(
                                    "Select binding `{binding}` value `{selected}` matches no option id or label; fell back to `{fallback}`"
                                ));
                                fallback
                            }
                            None => {
                                return Err(format!(
                                    "Select binding `{binding}` has no options and no fallible remembered selection"
                                ));
                            }
                        }
                    }
                    _ => {
                        match states
                            .last_valid_select(binding)
                            .or_else(|| options.first().map(|option| option.id.clone()))
                        {
                            Some(fallback) => {
                                states.note(&format!(
                                    "Select binding `{binding}` value `{selected}` is ambiguous as a label; fell back to `{fallback}`"
                                ));
                                fallback
                            }
                            None => {
                                return Err(format!(
                                    "Select binding `{binding}` is ambiguous as a label and no options remain"
                                ));
                            }
                        }
                    }
                }
            };
            states.remember_select(binding, &selected_id);
            let is_disabled = match disabled {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("Select disabled expression must be Bool".to_owned()),
                },
                None => false,
            };
            View::Select(
                SelectView::new(selected_id, localized_options)
                    .action_id(resolve_action_id(states, action))
                    .searchable(*searchable)
                    .disabled(is_disabled),
            )
        }
        Widget::FontPicker { binding, action } => {
            let Some(Value::String(selected)) = states.get(binding) else {
                return Err(format!("FontPicker binding `{binding}` must be String"));
            };
            View::FontPicker(
                crate::view::FontPickerView::new(selected.clone())
                    .action_id(resolve_action_id(states, action)),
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
            View::CurveEditor(
                crate::view::CurveEditorView::new(points)
                    .action_id(resolve_action_id(states, action)),
            )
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
                    .action_id(resolve_action_id(states, action)),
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
            .action_id(resolve_action_id(states, action));
            if let Some(placeholder) = placeholder {
                palette = palette.placeholder(placeholder.clone());
            }
            View::CommandPalette(palette)
        }
        Widget::Tabs {
            binding,
            action,
            keep_alive,
            tabs,
        } => {
            let Some(Value::String(selected)) = states.get(binding) else {
                return Err(format!("Tabs selection `{binding}` must be String"));
            };
            // REQ-495: a stale/invalid selection (persisted id from an older
            // build, or a conditionally hidden tab) must never fail the whole
            // layout. Fall back to the first tab, matching SplitPane/Slider
            // (REQ-474/REQ-492).
            if tabs.is_empty() {
                return Err("Tabs requires at least one tab".to_owned());
            }
            let selected_index = tabs.iter().position(|tab| &tab.id == selected).unwrap_or(0);
            let active = &tabs[selected_index];
            let effective = &active.id;
            let buttons = tabs
                .iter()
                .map(|tab| {
                    let button = ButtonView::new(render_template(&tab.label, states)?)
                        .small()
                        .action_id(resolve_action_id(states, action))
                        .action_value(&tab.id);
                    Ok(View::Button(if &tab.id == effective {
                        button.primary()
                    } else {
                        button.secondary()
                    }))
                })
                .collect::<Result<Vec<_>, String>>()?;
            if *keep_alive {
                // All pages stay mounted at their declaration slots; identity of
                // each page is slot-stable, so the view-state store retains
                // per-page state (text caret, scroll, counters, ...) across
                // selection changes (REQ-234). `active` is the selected tab.
                let children: Vec<View> = tabs
                    .iter()
                    .map(|tab| lower_widget(&tab.content, states, components, component_stack))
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
                        View::KeepAlive {
                            selected: selected_index as u32,
                            children,
                        },
                    ],
                }
            } else {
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
                            StableKey::String(effective.clone()),
                            lower_widget(&active.content, states, components, component_stack)?,
                        )]),
                    ],
                }
            }
        }

        _ => return Ok(None),
    };
    Ok(Some(view))
}
