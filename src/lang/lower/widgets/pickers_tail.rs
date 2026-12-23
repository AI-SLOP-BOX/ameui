use super::super::*;

#[path = "pickers_tabs.rs"]
mod pickers_tabs;

pub(super) fn lower_pickers_tail(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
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
            options_source,
            searchable,
            disabled,
        } => {
            let Some(Value::String(selected)) = states.get(binding) else {
                return Err(format!("Select binding `{binding}` must be String"));
            };
            let mut localized_options = Vec::new();
            if let Some(source) = options_source {
                super::menu_lowering::lower_select_options_source(
                    source,
                    states,
                    &mut localized_options,
                )?;
            } else {
                super::menu_lowering::lower_select_option_nodes(
                    options,
                    states,
                    &mut localized_options,
                )?;
            }
            if localized_options.len() > 256 {
                return Err("Select supports at most 256 options".to_owned());
            }
            let mut seen_ids = std::collections::HashSet::with_capacity(localized_options.len());
            for option in &localized_options {
                if !seen_ids.insert(option.id.as_str()) {
                    return Err(format!("Select has a duplicate option ID `{}`", option.id));
                }
            }
            // IDs remain canonical because actions return IDs. For projects
            // whose initial state stores the visible label, accept only one
            // exact label match rather than silently picking among duplicates.
            // A value that matches neither still lowers the view: fall back to
            // the last valid id remembered from a previous build (or the
            // first option) and record a non-fatal diagnostic note instead
            // of aborting the whole view tree (the Kagari black window).
            let selected_id = if localized_options
                .iter()
                .any(|option| option.id == *selected)
            {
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
                            .or_else(|| localized_options.first().map(|option| option.id.clone()))
                        {
                            Some(fallback) => {
                                states.note(&format!(
                                    "Select binding `{binding}` value `{selected}` matches no option id or label; fell back to `{fallback}`"
                                ));
                                fallback
                            }
                            None => {
                                states.note(&format!(
                                    "Select binding `{binding}` has no options and no remembered selection"
                                ));
                                selected.clone()
                            }
                        }
                    }
                    _ => {
                        match states
                            .last_valid_select(binding)
                            .or_else(|| localized_options.first().map(|option| option.id.clone()))
                        {
                            Some(fallback) => {
                                states.note(&format!(
                                    "Select binding `{binding}` value `{selected}` is ambiguous as a label; fell back to `{fallback}`"
                                ));
                                fallback
                            }
                            None => {
                                states.note(&format!(
                                    "Select binding `{binding}` is ambiguous as a label and no options remain"
                                ));
                                selected.clone()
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
            autofocus,
        } => {
            let mut lowered_cmds = Vec::new();
            super::menu_lowering::lower_command_palette_nodes(commands, states, &mut lowered_cmds)?;
            let autofocus = match autofocus {
                Some(expression) => match evaluate(expression, states)? {
                    Value::Bool(value) => value,
                    _ => return Err("CommandPalette autofocus expression must be Bool".to_owned()),
                },
                None => false,
            };
            let mut palette = crate::view::CommandPaletteView::new(lowered_cmds)
                .action_id(resolve_action_id(states, action))
                .autofocus(autofocus);
            if let Some(placeholder) = placeholder {
                palette = palette.placeholder(render_template(placeholder, states)?);
            }
            View::CommandPalette(palette)
        }
        Widget::Tabs {
            binding,
            action,
            keep_alive,
            tabs,
        } => pickers_tabs::lower_tabs(
            binding,
            action,
            *keep_alive,
            tabs,
            states,
            components,
            component_stack,
        )?,

        _ => return Ok(None),
    };
    Ok(Some(view))
}
