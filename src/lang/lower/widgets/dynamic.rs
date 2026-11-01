use super::*;

pub(super) fn lower_dynamic_widget(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    Ok(match widget {
        Widget::If {
            condition,
            then_widget,
            else_widget,
        } => Some(lower_if(
            condition,
            then_widget,
            else_widget.as_deref(),
            None,
            states,
            components,
            component_stack,
        )?),
        Widget::Responsive {
            breakpoint,
            regular_breakpoint,
            width_binding,
            compact,
            regular,
            wide,
        } => Some({
            if width_binding.is_none() {
                return Ok(Some(View::responsive(
                    *breakpoint,
                    *regular_breakpoint,
                    compact
                        .as_deref()
                        .map(|branch| lower_widget(branch, states, components, component_stack))
                        .transpose()?,
                    regular
                        .as_deref()
                        .map(|branch| lower_widget(branch, states, components, component_stack))
                        .transpose()?,
                    lower_widget(wide, states, components, component_stack)?,
                )));
            }
            let responsive_width = if let Some(binding) = width_binding {
                match states.get(binding) {
                    Some(Value::Int(width)) if *width >= 0 => {
                        Some((*width).min(u32::MAX as i64) as u32)
                    }
                    Some(Value::Int(_)) => Some(0),
                    _ => {
                        return Err(format!(
                            "Responsive width_binding `{binding}` must refer to an Int state binding"
                        ));
                    }
                }
            } else {
                states.viewport_width()
            };
            let branch = match responsive_width {
                Some(width) if compact.is_some() && width <= *breakpoint => {
                    compact.as_deref().expect("compact branch checked")
                }
                Some(width)
                    if regular.is_some() && width <= regular_breakpoint.unwrap_or(u32::MAX) =>
                {
                    regular.as_deref().expect("regular branch checked")
                }
                _ => wide,
            };
            lower_widget(branch, states, components, component_stack)?
        }),
        Widget::ComponentCall {
            name,
            arguments,
            children,
        } => Some({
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
        }),
        Widget::ForEach {
            collection,
            item_name,
            key_field,
            filter,
            sort_by,
            sort_descending,
            height,
            height_binding,
            row_height,
            row_height_field,
            row_heights_revision,
            overscan,
            scroll_to,
            adaptive_grid,
            source_id,
            body,
        } => Some({
            let height = match (height, height_binding) {
                (Some(height), None) => Some(*height),
                (None, Some(binding)) => match states.get(binding) {
                    Some(Value::Int(height)) if (1..=16_384).contains(height) => {
                        Some(*height as u32)
                    }
                    Some(Value::Int(height)) => {
                        return Err(format!(
                            "ForEach height binding `{binding}` must be 1–16384, got {height}"
                        ));
                    }
                    _ => {
                        return Err(format!(
                            "ForEach height binding `{binding}` must refer to an Int state binding"
                        ));
                    }
                },
                (None, None) => None,
                (Some(_), Some(_)) => {
                    return Err("ForEach height cannot be both a literal and a binding".to_owned());
                }
            };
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
            let row_heights_revision_value = if let Some(binding) = row_heights_revision {
                match states.get(binding) {
                    Some(Value::Int(revision))
                        if (0..=9_007_199_254_740_991).contains(revision) =>
                    {
                        Some(*revision as u64)
                    }
                    Some(Value::Int(revision)) => {
                        return Err(format!(
                            "ForEach row_heights_revision binding `{binding}` must be a JSON-safe non-negative integer, got {revision}"
                        ));
                    }
                    _ => {
                        return Err(format!(
                            "ForEach row_heights_revision binding `{binding}` must refer to an Int state binding"
                        ));
                    }
                }
            } else {
                None
            };
            let row_heights = row_height_field
                .as_ref()
                .map(|field| {
                    states.foreach_row_heights(
                        source_id,
                        items,
                        &selected_indices,
                        field,
                        row_heights_revision_value,
                    )
                })
                .transpose()?;
            let window = match (height.as_ref(), row_height, overscan) {
                (Some(height), Some(row_height), Some(overscan)) => {
                    let visible_rows = if let Some(row_heights) = &row_heights {
                        crate::layout::initial_visible_variable_rows(
                            row_heights,
                            f64::from(*height),
                            *overscan as usize,
                        )
                    } else {
                        ((*height as usize).div_ceil(*row_height as usize))
                            .saturating_add(*overscan as usize)
                            .max(1)
                    };
                    let initial_columns = if let Some(grid) = adaptive_grid {
                        let width = states
                            .viewport_width()
                            .unwrap_or(grid.min_item_width)
                            .max(1);
                        let min_width = grid.min_item_width.max(1);
                        let gap = evaluate_layout_gap(
                            &grid.spacing,
                            states,
                            256,
                            "AdaptiveGrid spacing",
                        )?;
                        (width.saturating_add(gap) / min_width.saturating_add(gap).max(1))
                            .max(1)
                            .min(grid.max_columns.clamp(1, 32)) as usize
                    } else {
                        1
                    };
                    let initial_count = visible_rows
                        .saturating_mul(initial_columns)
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
                let scroll_to = if let Some(binding) = scroll_to {
                    match states.get(binding) {
                        Some(Value::Int(index)) if *index >= 0 => Some(*index as u64),
                        Some(Value::Int(_)) => {
                            return Err(format!(
                                "ForEach scroll_to binding `{binding}` must be non-negative"
                            ));
                        }
                        _ => {
                            return Err(format!(
                                "ForEach scroll_to binding `{binding}` must refer to an Int state binding"
                            ));
                        }
                    }
                } else {
                    None
                };
                let mut view = View::virtual_list_windowed_to(
                    crate::view::VirtualListWindowSpec {
                        height,
                        row_height,
                        overscan,
                        total_count,
                        start_index: start,
                        source_id: source_id.clone(),
                        scroll_to,
                    },
                    rows,
                );
                if let Some(row_heights) = row_heights {
                    view = view.with_shared_virtual_row_heights(row_heights);
                }
                if let Some(revision) = row_heights_revision_value {
                    view = view.with_virtual_row_heights_revision(revision);
                }
                if let View::VirtualList { grid, .. } = &mut view {
                    *grid = adaptive_grid
                        .as_ref()
                        .map(|spec| {
                            Ok::<crate::view::AdaptiveGridSpec, String>(
                                crate::view::AdaptiveGridSpec {
                                    min_item_width: spec.min_item_width,
                                    max_item_width: spec.max_item_width,
                                    max_columns: spec.max_columns,
                                    spacing: evaluate_layout_gap(
                                        &spec.spacing,
                                        states,
                                        256,
                                        "AdaptiveGrid spacing",
                                    )?,
                                },
                            )
                        })
                        .transpose()?;
                }
                view
            } else {
                View::ForEach(rows)
            }
        }),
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
        } => Some({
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
                let row = View::accessible(
                    View::HStack(vec![disclosure, label_button]),
                    crate::view::AccessibilityRole::TreeItem,
                    label.clone(),
                )
                .with_accessibility_selected(selected)
                .with_accessibility_level(depth as u32 + 1);
                let row = if has_children {
                    row.with_accessibility_expanded(expanded)
                } else {
                    row
                };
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
            View::accessible(
                View::virtual_list_windowed(
                    *height,
                    *row_height,
                    *overscan,
                    total_count,
                    start_index,
                    source_id.clone(),
                    rows,
                ),
                crate::view::AccessibilityRole::Tree,
                "Tree",
            )
        }),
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
            horizontal_scroll,
            columns,
        } => Some({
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
                // Use the same HStack sizing path for every table: flexible
                // cells must fill their track so wrapped text paints into the
                // full column instead of its intrinsic min-content width.
                let cells = columns
                    .iter()
                    .enumerate()
                    .map(|(index, column)| {
                        let value = fields.get(&column.field).ok_or_else(|| {
                            format!("Table row is missing field `{}`", column.field)
                        })?;
                        let label = value.display();
                        let cell = View::accessible(
                            View::Text(label.clone()),
                            crate::view::AccessibilityRole::Cell,
                            label,
                        );
                        Ok(cell.table_column_track(index, column.width, false))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let row = View::Frame {
                    width: None,
                    height: Some(*row_height),
                    // SelectionItem paints its leading accent marker inside
                    // this row; reserve matching space in every row and the
                    // header so that marker never collides with column one.
                    child: Box::new(View::HStack(cells).padding_insets(crate::view::EdgeInsets {
                        left: 18,
                        ..Default::default()
                    })),
                };
                let row_label = format!("Row {key_text}");
                let row = if let Some(action) = select_action {
                    View::selection_item(row, source_id.clone(), key_text, action.clone(), selected)
                } else {
                    row
                };
                let row = View::accessible(row, crate::view::AccessibilityRole::Row, row_label);
                rows.push((key, row));
            }
            let localized_columns = columns
                .iter()
                .map(|column| Ok((column, render_template(&column.label, states)?)))
                .collect::<Result<Vec<_>, String>>()?;
            let header_cells = localized_columns
                .iter()
                .enumerate()
                .map(|(index, (column, label))| {
                    let header_cell = if let Some(action) = sort_action {
                        View::accessible(
                            View::Button(
                                ButtonView::new(label)
                                    .small()
                                    .ghost()
                                    .action_id(action)
                                    .action_value(&column.field),
                            ),
                            crate::view::AccessibilityRole::ColumnHeader,
                            format!("Sort by {label}"),
                        )
                    } else {
                        View::accessible(
                            View::Caption(label.clone()),
                            crate::view::AccessibilityRole::ColumnHeader,
                            label.clone(),
                        )
                    };
                    header_cell.table_column_track(index, column.width, true)
                })
                .collect::<Vec<_>>();
            let header = View::accessible(
                View::Frame {
                    width: None,
                    height: Some(*row_height),
                    // Keep the first header aligned with row text after the
                    // selection marker's reserved leading gutter.
                    child: Box::new(View::HStack(header_cells).padding_insets(
                        crate::view::EdgeInsets {
                            left: 18,
                            ..Default::default()
                        },
                    )),
                },
                crate::view::AccessibilityRole::Row,
                "Column headers",
            );
            let list = View::virtual_list_windowed(
                height.saturating_sub(*row_height).max(1),
                *row_height,
                *overscan,
                items.len(),
                start_index,
                source_id.clone(),
                rows,
            );
            let list = View::accessible(list, crate::view::AccessibilityRole::RowGroup, "Rows");
            let table = if let Some((id, viewport_width)) = horizontal_scroll {
                if columns.iter().any(|column| column.width.is_none()) {
                    return Err(
                        "Table horizontal scrolling requires an explicit width for every column"
                            .to_owned(),
                    );
                }
                let header_id = format!("{id}.header");
                let body_id = format!("{id}.body");
                let content_width = columns
                    .iter()
                    .filter_map(|column| column.width)
                    .fold(0_u32, u32::saturating_add)
                    .saturating_add(18)
                    .max(*viewport_width);
                // Header and virtual rows must share explicit track widths;
                // otherwise independent intrinsic measurement can make their
                // horizontal offsets appear synchronized while cells drift.
                View::SyncScroll {
                    views: vec![header_id.clone(), body_id.clone()],
                    proportional: false,
                    child: Box::new(View::VStack(vec![
                        crate::view::horizontal_scroll_view(
                            *viewport_width,
                            Some(header_id),
                            vec![header],
                        ),
                        crate::view::horizontal_scroll_view(
                            *viewport_width,
                            Some(body_id),
                            vec![list.frame(Some(content_width), None)],
                        ),
                    ])),
                }
            } else {
                View::VStack(vec![header, list])
            };
            View::accessible(
                table,
                crate::view::AccessibilityRole::Table,
                "Table".to_owned(),
            )
        }),
        Widget::DragSource {
            payload,
            action,
            child,
        } => Some({
            let payload = super::evaluate(payload, states)?;
            if !matches!(payload, Value::String(_) | Value::Int(_)) {
                return Err("DragSource payload must be String or Int".to_owned());
            }
            View::drag_source(
                action.clone(),
                payload.display(),
                lower_widget(child, states, components, component_stack)?,
            )
        }),
        Widget::DropTarget {
            action,
            accepts,
            preview,
            child,
        } => Some({
            let accepts = accepts
                .iter()
                .map(|accept| match accept.to_ascii_lowercase().as_str() {
                    "file" => Ok(crate::view::DropAccept::File),
                    "image" => Ok(crate::view::DropAccept::Image),
                    "audio" => Ok(crate::view::DropAccept::Audio),
                    "video" => Ok(crate::view::DropAccept::Video),
                    "text" => Ok(crate::view::DropAccept::Text),
                    "internal" => Ok(crate::view::DropAccept::Internal),
                    "dock_panel" => Ok(crate::view::DropAccept::DockPanel),
                    other => Err(format!(
                        "DropTarget accepts unknown payload type `{other}`; expected File, Image, Audio, Video, Text, Internal, or DockPanel"
                    )),
                })
                .collect::<Result<Vec<_>, _>>()?;
            let preview = match preview.as_deref().unwrap_or("insertion_marker") {
                "insertion_marker" => crate::view::DropPreview::InsertionMarker,
                "outline" => crate::view::DropPreview::Outline,
                "highlight" => crate::view::DropPreview::Highlight,
                "ghost" => crate::view::DropPreview::Ghost,
                "none" => crate::view::DropPreview::None,
                other => {
                    return Err(format!(
                        "DropTarget preview `{other}` is unknown; expected insertion_marker, outline, highlight, ghost, or none"
                    ));
                }
            };
            View::drop_target_with_options(
                action.clone(),
                accepts,
                preview,
                lower_widget(child, states, components, component_stack)?,
            )
        }),
        Widget::ContextMenu { items, child } => {
            fn lower_entries(
                entries: &[ContextMenuEntry],
                states: &dyn StateLookup,
            ) -> Result<Vec<crate::view::ContextMenuItem>, String> {
                entries
                    .iter()
                    .map(|entry| match entry {
                        ContextMenuEntry::Item { label, action } => {
                            Ok(crate::view::ContextMenuItem::new(
                                action,
                                render_template(label, states)?,
                            ))
                        }
                        ContextMenuEntry::Separator => {
                            Ok(crate::view::ContextMenuItem::separator())
                        }
                        ContextMenuEntry::Submenu { label, items } => {
                            Ok(crate::view::ContextMenuItem::submenu(
                                render_template(label, states)?,
                                lower_entries(items, states)?,
                            ))
                        }
                    })
                    .collect()
            }
            Some(View::context_menu(
                lower_widget(child, states, components, component_stack)?,
                lower_entries(items, states)?,
            ))
        }
        Widget::Material { material, child } => Some({
            let spec = states
                .material(material)
                .cloned()
                .ok_or_else(|| format!("unknown material `{material}`"))?;
            View::Material {
                spec,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }),
        Widget::Tooltip {
            text,
            shortcut,
            delay_ms,
            child,
        } => Some(View::tooltip(
            shortcut
                .as_ref()
                .map_or_else(|| text.clone(), |shortcut| format!("{text}    {shortcut}")),
            delay_ms.unwrap_or(500),
            lower_widget(child, states, components, component_stack)?,
        )),
        Widget::CursorRegion { cursor, child } => {
            Some(lower_widget(child, states, components, component_stack)?.cursor(*cursor))
        }
        Widget::FocusScope { trap, child } => Some(View::focus_scope(
            lower_widget(child, states, components, component_stack)?,
            *trap,
        )),
        // These modifiers are parsed for forward-compatible language
        // experiments, but do not have runtime ViewTree representations yet.
        // Never silently erase their behavior during lowering: a clear error
        // is safer than an app that appears to accept a feature and ignores it.
        Widget::SharedElement { .. } => {
            return Err("SharedElement is not implemented by the Ame runtime yet".into());
        }
        Widget::PointerLighting { .. } => {
            return Err("PointerLighting is not implemented by the Ame runtime yet".into());
        }
        Widget::Transformable { .. } => {
            return Err("Transformable is not implemented by the Ame runtime yet".into());
        }
        Widget::NotificationToast {
            status_binding,
            on_success,
            on_failure,
            duration_ms,
            child,
        } => {
            let status = match states.get(status_binding) {
                Some(Value::String(status)) => status.clone(),
                _ => "loading".to_owned(),
            };
            let message = match status.as_str() {
                "content" => on_success.clone(),
                "error" | "cancelled" | "timeout" => on_failure.clone(),
                _ => None,
            };
            Some(View::notification_toast(
                lower_widget(child, states, components, component_stack)?,
                status,
                message,
                *duration_ms,
            ))
        }
        Widget::SyncScroll {
            views,
            proportional,
            child,
        } => Some(View::SyncScroll {
            views: views.clone(),
            proportional: *proportional,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        }),
        Widget::ManagedOverlay {
            id,
            modal,
            escape_dismiss,
            focus_return,
            dismiss_action,
            base,
            overlay,
        } => Some({
            let is_active = match states.get(id) {
                Some(Value::Bool(b)) => *b,
                _ => match states.get(&format!("show_{id}")) {
                    Some(Value::Bool(b)) => *b,
                    _ => false,
                },
            };
            let base_view = lower_widget(base, states, components, component_stack)?;
            if is_active {
                View::managed_overlay(
                    base_view,
                    lower_widget(overlay, states, components, component_stack)?,
                    Some(
                        dismiss_action
                            .clone()
                            .unwrap_or_else(|| format!("__ame_managed_overlay_dismiss__{id}")),
                    ),
                    *modal,
                    *escape_dismiss,
                    *focus_return,
                )
            } else {
                base_view
            }
        }),
        Widget::CompositeInput { label, children } => Some({
            let mut views = Vec::with_capacity(children.len() + 1);
            if !label.is_empty() {
                views.push(View::Text(label.clone()));
            }
            for c in children {
                views.push(lower_widget(c, states, components, component_stack)?);
            }
            View::HStack(views)
        }),
        Widget::EmptyState {
            collection,
            on_empty,
            content,
        } => Some({
            let is_empty = match states.get(collection) {
                Some(Value::List(items)) => items.is_empty(),
                _ => false,
            };
            if is_empty {
                lower_widget(on_empty, states, components, component_stack)?
            } else {
                lower_widget(content, states, components, component_stack)?
            }
        }),
        Widget::EditableText {
            binding, action, ..
        } => Some({
            let current = states.get(binding).map(|v| v.display()).unwrap_or_default();
            View::TextField(
                crate::view::TextFieldView::new(binding, current).change_action_id(action),
            )
        }),
        Widget::AsyncBoundary {
            binding,
            loading,
            error,
            cancelled,
            timeout,
            content,
        } => Some({
            // Selects a lifecycle branch, falling back to error for optional
            // cancelled/timeout branches and to content for unknown states.
            if let Some(val) = states.get(binding) {
                let status_str = val.display();
                let branch = match status_str.as_str() {
                    "loading" => Some(loading),
                    "error" => error.as_ref(),
                    "cancelled" => cancelled.as_ref().or(error.as_ref()),
                    "timeout" => timeout.as_ref().or(error.as_ref()),
                    _ => None,
                }
                .unwrap_or(content);
                lower_widget(branch, states, components, component_stack)?
            } else {
                lower_widget(content, states, components, component_stack)?
            }
        }),
        Widget::VirtualList {
            collection,
            item_name,
            key_field,
            height,
            row_height,
            overscan,
            body,
        } => Some({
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
        }),
        _ => None,
    })
}
