use super::*;

pub(super) fn lower_collections(
    widget: &Widget,
    states: &dyn StateLookup,
    _components: &HashMap<String, Component>,
    _component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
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
            filter,
            sort_by,
            sort_descending,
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
                filter.as_ref(),
                sort_by.as_deref(),
                *sort_descending,
            )?;
            let total_count = visible_items.len();
            let initial_count = ((*height as usize).div_ceil(*row_height as usize))
                .saturating_add(*overscan as usize)
                .max(1)
                .min(total_count);
            let (requested_id, requested) = states
                .virtual_list_range_with_id(source_id)
                .map(|(id, range)| (id, range.unwrap_or(0..initial_count)))
                .unwrap_or_else(|| (source_id.clone(), 0..initial_count));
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
                                .action_id(resolve_action_id(states, toggle_action))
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
                    .action_id(resolve_action_id(states, select_action))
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
                requested_id,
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
            selection,
            column_widths,
            columns,
            frozen_columns,
            depth_field,
            has_children_field,
            expanded_field,
            fold_action,
        } => {
            let Some(Value::List(items)) = states.get(collection) else {
                return Err(format!("Table source `{collection}` is not a List<Record>"));
            };
            // A host-owned `column_widths` binding overrides the declared
            // per-column widths. Drag-resize events persist through this
            // binding, so the table re-renders with the same widths the
            // host chose instead of snapping back to the declaration.
            let column_widths = if let Some(binding) = column_widths {
                match states.get(binding) {
                    Some(Value::List(entries)) => Some(
                        entries
                            .iter()
                            .filter_map(|entry| {
                                let Value::Record(fields) = entry else {
                                    return None;
                                };
                                let index: u32 = match fields.get("index")? {
                                    Value::Int(value) => u32::try_from((*value).max(0)).ok()?,
                                    _ => return None,
                                };
                                let width: u32 = match fields.get("width")? {
                                    Value::Int(value) => {
                                        u32::try_from((*value).clamp(40, 32_768)).ok()?
                                    }
                                    _ => return None,
                                };
                                Some((index, width))
                            })
                            .collect::<Vec<_>>(),
                    ),
                    Some(_) => {
                        return Err(format!(
                            "Table column_widths binding `{binding}` must be a List<Record>"
                        ));
                    }
                    None => {
                        return Err(format!(
                            "Table column_widths binding `{binding}` is not bound"
                        ));
                    }
                }
            } else {
                None
            };
            let columns = columns
                .iter()
                .enumerate()
                .map(|(column_index, column)| {
                    let mut column = column.clone();
                    if let Some(entries) = column_widths.as_ref()
                        && let Some((_, width)) = entries
                            .iter()
                            .find(|(index, _)| *index as usize == column_index)
                    {
                        column.width = Some(*width);
                    }
                    column
                })
                .collect::<Vec<_>>();
            // A `selection:` binding is two-way: without an explicit action,
            // rows write selected keys back into it. The source collection is
            // carried so the runtime can rebuild record-list selections.
            let select_action = select_action.clone().or_else(|| selection.as_deref()
                .map(|binding| format!("{}{}|{}", SELECTION_BINDING_ACTION_PREFIX, binding, collection)));
            let selection_ids = if let Some(binding) = &selection {
                match states.get(binding) {
                    Some(Value::List(ids)) => Some(
                        ids.iter()
                            .filter_map(|item| match item {
                                Value::Record(fields) => fields.get(key_field).cloned(),
                                Value::String(key) => Some(Value::String(key.clone())),
                                Value::Int(key) => Some(Value::Int(*key)),
                                _ => None,
                            })
                            .collect::<Vec<_>>(),
                    ),
                    Some(_) => {
                        return Err(format!(
                            "Table selection binding `{binding}` must be a List<Record>, List<String> or List<Int>"
                        ));
                    }
                    None => {
                        return Err(format!("Table selection binding `{binding}` is not bound"));
                    }
                }
            } else {
                None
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
            let fold = match (depth_field, has_children_field, expanded_field, fold_action) {
                (Some(d), Some(h), Some(e), Some(f)) => Some((d, h, e, f)),
                (None, None, None, None) => None,
                _ => {
                    return Err(
                        "Table fold requires all of `depth:`, `has_children:`, `expanded:` and `fold_action:`"
                            .to_owned(),
                    )
                }
            };
            let fold_indices: Option<Vec<usize>> = match fold.as_ref() {
                Some((depth_field, has_children_field, expanded_field, fold_action)) => {
                    let depth_field = depth_field.as_str();
                    let has_children_field = has_children_field.as_str();
                    let expanded_field = expanded_field.as_str();
                    let fold_action = fold_action.as_str();
                    let _ = fold_action; // used by the row builder below
                    // Preorder collapse: skip any row whose depth exceeds an
                    // enclosing collapsed depth. Inline here (no label check —
                    // Table columns vary).
                    let mut visible = Vec::with_capacity(items.len().min(4096));
                    let mut collapsed_depth: Option<usize> = None;
                    for (index, item) in items.iter().enumerate() {
                        let Value::Record(fields) = item else {
                            continue;
                        };
                        let depth = match fields.get(depth_field) {
                            Some(Value::Int(depth)) => match usize::try_from((*depth).max(0)) {
                                Ok(depth) if depth <= 64 => depth,
                                _ => {
                                    return Err(format!(
                                        "Table fold depth field `{depth_field}` must be between 0 and 64"
                                    ));
                                }
                            },
                            Some(_) => {
                                return Err(format!(
                                    "Table fold depth field `{depth_field}` must be Int"
                                ));
                            }
                            None => {
                                return Err(format!(
                                    "Table fold row is missing depth field `{depth_field}`"
                                ));
                            }
                        };
                        let has_children = match fields.get(has_children_field) {
                            Some(Value::Bool(value)) => *value,
                            Some(_) => {
                                return Err(format!(
                                    "Table fold has_children field `{has_children_field}` must be Bool"
                                ));
                            }
                            None => {
                                return Err(format!(
                                    "Table fold row is missing has_children field `{has_children_field}`"
                                ));
                            }
                        };
                        let expanded = match fields.get(expanded_field) {
                            Some(Value::Bool(value)) => *value,
                            Some(_) => {
                                return Err(format!(
                                    "Table fold expanded field `{expanded_field}` must be Bool"
                                ));
                            }
                            None => {
                                return Err(format!(
                                    "Table fold row is missing expanded field `{expanded_field}`"
                                ));
                            }
                        };
                        if collapsed_depth.is_some_and(|collapsed| depth > collapsed) {
                            continue;
                        }
                        if has_children && !expanded {
                            collapsed_depth = Some(depth);
                        } else {
                            collapsed_depth = None;
                        }
                        visible.push(index);
                    }
                    Some(visible)
                }
                None => None,
            };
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
            if let Some(fold_indices) = fold_indices {
                selected_indices = fold_indices;
            }
            let filtered_count = selected_indices.len();
            let (first_visible_id, first_visible) = states
                .virtual_list_range_with_id(source_id)
                .map(|(id, range)| {
                    (
                        id,
                        range.unwrap_or_else(|| {
                            0..((*height as usize - *row_height as usize)
                                .div_ceil(*row_height as usize)
                                + *overscan as usize)
                                .min(filtered_count)
                        }),
                    )
                })
                .unwrap_or_else(|| {
                    (
                        source_id.clone(),
                        0..((*height as usize - *row_height as usize)
                            .div_ceil(*row_height as usize)
                            + *overscan as usize)
                            .min(filtered_count),
                    )
                });
            let start_index = first_visible.start.min(filtered_count);
            let end_index = first_visible.end.max(start_index).min(filtered_count);
            const COLUMN_GAP: u32 = 10;
            let pinned_count = (*frozen_columns).min(columns.len());
            let scrolling_count = columns.len().saturating_sub(pinned_count);
            let pinned_gap = (pinned_count.saturating_sub(1) as u32).saturating_mul(COLUMN_GAP);
            let scrolling_gap = (scrolling_count.saturating_sub(1) as u32).saturating_mul(COLUMN_GAP);
            let total_gap = (columns.len().saturating_sub(1) as u32).saturating_mul(COLUMN_GAP);
            let pinned_columns_width = columns
                .iter()
                .take(pinned_count)
                .filter_map(|column| column.width)
                .fold(0_u32, u32::saturating_add);
            let scrolling_columns_width = columns
                .iter()
                .skip(pinned_count)
                .filter_map(|column| column.width)
                .fold(0_u32, u32::saturating_add);
            let pinned_width = pinned_columns_width.saturating_add(pinned_gap);
            let scrolling_content_width = scrolling_columns_width.saturating_add(scrolling_gap);
            let table_content_width = pinned_columns_width
                .saturating_add(scrolling_columns_width)
                .saturating_add(total_gap);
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
                let fold_row = fold.as_ref().map(
                    |(depth_field, has_children_field, expanded_field, fold_action)| {
                        let depth_field = depth_field.as_str();
                        let has_children_field = has_children_field.as_str();
                        let expanded_field = expanded_field.as_str();
                        let depth = match fields.get(depth_field) {
                            Some(Value::Int(depth)) => {
                                usize::try_from((*depth).max(0)).unwrap_or(0)
                            }
                            _ => 0,
                        };
                        let has_children = match fields.get(has_children_field) {
                            Some(Value::Bool(value)) => *value,
                            _ => false,
                        };
                        let expanded = match fields.get(expanded_field) {
                            Some(Value::Bool(value)) => *value,
                            _ => false,
                        };
                        (
                            depth,
                            has_children,
                            expanded,
                            fold_action.as_str().to_owned(),
                        )
                    },
                );
                let selected = if let Some(ids) = &selection_ids {
                    ids.iter().any(|key| match (key, fields.get(key_field)) {
                        (Value::Int(a), Some(Value::Int(b))) => a == b,
                        (Value::String(a), Some(Value::String(b))) => a == b,
                        _ => false,
                    })
                } else {
                    selected_field
                        .as_ref()
                        .map_or(Ok(false), |field| match fields.get(field) {
                            Some(Value::Bool(value)) => Ok(*value),
                            Some(_) => Err(format!("Table selected field `{field}` must be Bool")),
                            None => Err(format!("Table row is missing selected field `{field}`")),
                        })?
                };
                let mut cell_views = columns
                    .iter()
                    .enumerate()
                    .map(|(column_index, column)| {
                        let value = fields.get(&column.field).ok_or_else(|| {
                            format!("Table row is missing field `{}`", column.field)
                        })?;
                        let mut cell_body = View::Text(value.display());
                        if column_index == 0 && selected && select_action.is_some() {
                            // REQ-527: the selected-row accent bar is painted in
                            // the first 3 px of the row; inset the first column so
                            // its first glyph never sits under the bar.
                            cell_body = View::Padding {
                                insets: crate::view::EdgeInsets {
                                    left: 6,
                                    ..crate::view::EdgeInsets::default()
                                },
                                child: Box::new(cell_body),
                            };
                        }
                        let cell = match fold_row.as_ref().zip((column_index == 0).then_some(())) {
                            Some(((depth, has_children, expanded, action), _)) => {
                                let disclosure = if *has_children {
                                    View::accessible(
                                        View::Button(
                                            ButtonView::new(if *expanded { "⌄" } else { "›" })
                                                .small()
                                                .secondary()
                                                .action_id(resolve_action_id(states, action).into_owned())
                                                .action_value(key_text.clone()),
                                        ),
                                        crate::view::AccessibilityRole::Button,
                                        format!(
                                            "{} {key_text}",
                                            if *expanded { "Collapse" } else { "Expand" }
                                        ),
                                    )
                                } else {
                                    View::Frame {
                                        width: Some(28),
                                        height: Some(28),
                                        animation: None,
                                        child: Box::new(View::Text(String::new())),
                                    }
                                };
                                View::Padding {
                                    insets: crate::view::EdgeInsets {
                                        left: (*depth as u32) * 16,
                                        ..crate::view::EdgeInsets::default()
                                    },
                                    child: Box::new(View::HStack(vec![disclosure, cell_body])),
                                }
                            }
                            _ => cell_body,
                        };
                        if horizontal_scroll.is_some() {
                            Ok(View::table_column_track(
                                column_index as u32,
                                column.width,
                                false,
                                View::Frame {
                                    width: column.width,
                                    height: None,
                                    animation: None,
                                    child: Box::new(cell),
                                },
                            ))
                        } else if column.width.is_some() {
                            Ok(View::table_column_track(
                                column_index as u32,
                                column.width,
                                false,
                                cell,
                            ))
                        } else {
                            Ok(cell)
                        }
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
                                viewport_width
                                    .saturating_sub(pinned_width)
                                    .saturating_sub(COLUMN_GAP)
                                    .max(1),
                                scroll_id,
                                vec![View::HStack(scrolling).frame(Some(scrolling_content_width), None)],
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
                let row = if let Some(action) = &select_action {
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
                .enumerate()
                .map(|(column_index, (column, label))| {
                    let cell = if let Some(action) = sort_action {
                        View::accessible(
                            View::Button({
                                let mut button = ButtonView::new(label)
                                    .small()
                                    .secondary()
                                    .action_id(resolve_action_id(states, action))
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
                    let header = if horizontal_scroll.is_some() {
                        View::Frame {
                            width: column.width,
                            height: None,
                            animation: None,
                            child: Box::new(cell),
                        }
                    } else {
                        cell
                    };
                    if column.width.is_some() {
                        View::table_column_track(column_index as u32, column.width, true, header)
                    } else {
                        header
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
                            viewport_width
                                .saturating_sub(pinned_width)
                                .saturating_sub(COLUMN_GAP)
                                .max(1),
                            header_scroll_id,
                            vec![View::HStack(scrolling).frame(Some(scrolling_content_width), None)],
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
                first_visible_id,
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

        _ => return Ok(None),
    };
    Ok(Some(view))
}
