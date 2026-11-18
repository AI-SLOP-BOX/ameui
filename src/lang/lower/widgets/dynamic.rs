use super::*;

pub(super) fn lower_dynamic(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::If {
            condition,
            then_widget,
            else_widget,
        } => {
            let value = evaluate(condition, states)?;
            let Value::Bool(condition_value) = value else {
                return Err("If condition must evaluate to Bool".to_owned());
            };
            // REQ-379: lower only the active branch. The `View::If` payload
            // for the inactive branch is a zero-cost placeholder — `build_node`
            // drops it — so non-visible screens pay no lowering cost and their
            // windowed collections never consume virtual-list ordinals
            // (keeping the IDs in `virtual_list_source_indices` stable).
            let placeholder = || View::Text(String::new());
            if condition_value {
                View::If {
                    condition: true,
                    then_view: Box::new(lower_widget(
                        then_widget,
                        states,
                        components,
                        component_stack,
                    )?),
                    else_view: else_widget.as_ref().map(|_| Box::new(placeholder())),
                }
            } else {
                View::If {
                    condition: false,
                    then_view: Box::new(placeholder()),
                    else_view: else_widget
                        .as_ref()
                        .map(|widget| {
                            lower_widget(widget, states, components, component_stack).map(Box::new)
                        })
                        .transpose()?,
                }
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
                    let (requested_id, requested) = states
                        .virtual_list_range_with_id(source_id)
                        .map(|(id, range)| (id, range.unwrap_or(0..initial_count)))
                        .unwrap_or_else(|| (source_id.to_owned(), 0..initial_count));
                    let start = requested.start.min(total_count);
                    let end = requested.end.max(start).min(total_count);
                    Some((
                        *height,
                        *row_height,
                        *overscan,
                        start,
                        end,
                        grid_spec,
                        requested_id,
                    ))
                }
                (None, None, None) => None,
                _ => return Err("ForEach window configuration is incomplete".to_owned()),
            };
            let (start, end) = window
                .as_ref()
                .map(|(_, _, _, start, end, _, _)| (*start, *end))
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
            if let Some((height, row_height, overscan, start, _, grid_spec, window_source_id)) =
                window
            {
                View::virtual_list_grid_windowed(
                    height,
                    row_height,
                    overscan,
                    total_count,
                    start,
                    window_source_id,
                    grid_spec.unwrap_or_default(),
                    rows,
                )
            } else {
                View::ForEach(rows)
            }
        }

        _ => return Ok(None),
    };
    Ok(Some(view))
}
