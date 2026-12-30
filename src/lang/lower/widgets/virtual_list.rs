use super::*;

pub(super) fn lower_virtual_list(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::HorizontalVirtualList {
            collection,
            item_name,
            key_field,
            width,
            height,
            item_width,
            variable_width,
            overscan,
            filter,
            sort_by,
            sort_descending,
            lazy,
            source_id,
            id,
            body,
        } => {
            if *lazy
                && states.virtual_list_total(collection).is_none()
                && !states.is_lazy_binding(collection)
            {
                return Err(format!(
                    "HorizontalVirtualList `{collection}` declares `lazy: true` but no window has been pushed; call AmeRuntime::set_virtual_list_window (or set_virtual_list_size) before building the tree"
                ));
            }
            let Some(Value::List(items)) = states.get(collection) else {
                return Err(format!(
                    "HorizontalVirtualList source `{collection}` is not a List<Record>"
                ));
            };
            let selected_indices = states.foreach_selection(
                items,
                ForEachSelectionSpec {
                    source_id: collection.as_str(),
                    collection,
                    item_name,
                    key_field,
                    filter: filter.as_ref(),
                    sort_by: sort_by.as_deref(),
                    sort_descending: *sort_descending,
                    validate_keys: true,
                },
            )?;
            let selected_count = selected_indices.len();
            let total_count = states
                .virtual_list_total(collection)
                .unwrap_or(selected_count);
            let window_start = states.virtual_list_window_start(collection).unwrap_or(0);
            let window_len = items.len();
            let default_item_width = item_width.unwrap_or(128) as usize;
            let initial_count = ((*width as usize) / default_item_width)
                .saturating_add(*overscan as usize)
                .max(1)
                .min(total_count);
            let lazy = states.virtual_list_total(collection).is_some();
            let (requested_id, requested) = states
                .virtual_list_range_with_id(source_id)
                .map(|(id, range)| (id, range.unwrap_or(0..initial_count)))
                .unwrap_or_else(|| (source_id.clone(), 0..initial_count));
            // REQ-409: an explicit `id:` overrides the auto-allocated id in
            // the lowered ViewKind so tests/hosts can find the list by name.
            let requested_id = id.clone().unwrap_or(requested_id);
            let local_start = requested.start.min(window_len).min(selected_indices.len());
            let local_end = requested
                .end
                .max(local_start)
                .min(window_len)
                .min(selected_indices.len());
            let abs_start_limit = window_start.saturating_add(window_len);
            let start_index = if lazy {
                local_start.saturating_add(window_start)
            } else {
                local_start
            };
            let _end_index = if lazy {
                abs_start_limit
                    .min(start_index.saturating_add(local_end.saturating_sub(local_start)))
            } else {
                local_end
            };
            let mut rows = Vec::with_capacity(local_end.saturating_sub(local_start));
            for index in &selected_indices[local_start..local_end] {
                let Some(item) = items.get(*index) else {
                    return Err(format!(
                        "HorizontalVirtualList source `{collection}` selection index is out of range"
                    ));
                };
                let Value::Record(fields) = item else {
                    return Err(format!(
                        "HorizontalVirtualList source `{collection}` contains a non-record item"
                    ));
                };
                let key = stable_key(fields.get(key_field).ok_or_else(|| {
                    format!("HorizontalVirtualList key field `{key_field}` is missing from an item")
                })?)?;
                let row_states = RecordScope::new(states, item_name, item);
                rows.push((
                    key,
                    lower_widget(body, &row_states, components, component_stack)?,
                ));
            }
            if *variable_width {
                View::horizontal_virtual_list_variable_windowed(
                    *width,
                    *height,
                    *overscan,
                    total_count,
                    start_index,
                    requested_id,
                    rows,
                )
            } else {
                View::horizontal_virtual_list_windowed(
                    *width,
                    *height,
                    item_width.unwrap_or(128),
                    *overscan,
                    total_count,
                    start_index,
                    requested_id,
                    rows,
                )
            }
        }
        Widget::VirtualList {
            collection,
            item_name,
            key_field,
            height,
            row_height,
            overscan,
            filter,
            sort_by,
            sort_descending,
            adaptive_grid,
            variable_height,
            lazy,
            source_id,
            body,
            empty,
        } => {
            if *lazy
                && states.virtual_list_total(collection).is_none()
                && !states.is_lazy_binding(collection)
            {
                return Err(format!(
                    "VirtualList `{collection}` declares `lazy: true` but no window has been pushed; call AmeRuntime::set_virtual_list_window (or set_virtual_list_size) before building the tree"
                ));
            }
            let Some(Value::List(items)) = states.get(collection) else {
                return Err(format!(
                    "VirtualList source `{collection}` is not a List<Record>"
                ));
            };
            // REQ-473: when the source collection is empty, lower the optional
            // `empty:` child in place of the virtualized list itself. This
            // mirrors Widget::EmptyState's compile-time branch so the tree
            // contains the empty-state content without a new ViewKind.
            if items.is_empty()
                && let Some(empty) = empty
            {
                return Ok(Some(lower_widget(
                    empty,
                    states,
                    components,
                    component_stack,
                )?));
            }
            // Route through the same selection helper as ForEach so
            // filtering, ordering and duplicate-key detection happen in one
            // place (and produce the same cached indices across builds).
            let selected_indices = states.foreach_selection(
                items,
                ForEachSelectionSpec {
                    source_id: collection.as_str(),
                    collection,
                    item_name,
                    key_field,
                    filter: filter.as_ref(),
                    sort_by: sort_by.as_deref(),
                    sort_descending: *sort_descending,
                    validate_keys: true,
                },
            )?;
            let selected_count = selected_indices.len();
            // Host-bound total count override: hosts that materialize only
            // a window of the source collection (REQ-355) set the total via
            // `set_virtual_list_size` so the window is correctly sized in
            // the tree. Without the call, the selected indices drive the count.
            let total_count = states
                .virtual_list_total(collection)
                .unwrap_or(selected_count);
            // When the host materializes only an absolute window of the source collection,
            // `window_start` names the absolute index represented by `items[0]`. The lowering
            // keeps absolute indices for tree identity but works on the local slice internally.
            let window_start = states.virtual_list_window_start(collection).unwrap_or(0);
            let window_len = items.len();
            let grid_spec = adaptive_grid
                .as_ref()
                .map(|options| -> Result<crate::view::AdaptiveGridSpec, String> {
                    let spacing = match evaluate(&options.spacing, states)? {
                        Value::Int(value) if (0..=256).contains(&value) => value as u32,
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
            let lazy = states.virtual_list_total(collection).is_some();
            let (requested_id, requested) = states
                .virtual_list_range_with_id(source_id)
                .map(|(id, range)| (id, range.unwrap_or(0..initial_count)))
                .unwrap_or_else(|| (source_id.clone(), 0..initial_count));
            let local_start = requested.start.min(window_len).min(selected_indices.len());
            // `selected_indices` can be shorter than the pushed window on a
            // filtered list; clamp to it so the slice below never panics.
            let local_end = requested
                .end
                .max(local_start)
                .min(window_len)
                .min(selected_indices.len());
            let abs_start_limit = window_start.saturating_add(window_len);
            let start_index = if lazy {
                local_start.saturating_add(window_start)
            } else {
                local_start
            };
            let end_index = if lazy {
                abs_start_limit
                    .min(start_index.saturating_add(local_end.saturating_sub(local_start)))
            } else {
                local_end
            };
            let mut rows = Vec::with_capacity(end_index.saturating_sub(start_index));
            for index in &selected_indices[local_start..local_end] {
                let Some(item) = items.get(*index) else {
                    return Err(format!(
                        "VirtualList source `{collection}` selection index is out of range"
                    ));
                };
                let Value::Record(fields) = item else {
                    return Err(format!(
                        "VirtualList source `{collection}` contains a non-record item"
                    ));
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
                    requested_id,
                    rows,
                )
            } else if let Some(grid_spec) = grid_spec {
                View::virtual_list_grid_windowed(
                    *height,
                    *row_height,
                    *overscan,
                    total_count,
                    start_index,
                    requested_id,
                    grid_spec,
                    rows,
                )
            } else {
                View::virtual_list_windowed(
                    *height,
                    *row_height,
                    *overscan,
                    total_count,
                    start_index,
                    requested_id,
                    rows,
                )
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(view))
}
