#[path = "collections_table.rs"]
mod collections_table;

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
                items,
                TreeVisibilitySpec {
                    source_id,
                    collection,
                    key_field,
                    depth_field,
                    label_field,
                    has_children_field,
                    expanded_field,
                    selected_field,
                    filter: filter.as_ref(),
                    sort_by: sort_by.as_deref(),
                    sort_descending: *sort_descending,
                },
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
                    Some(Value::Int(depth)) => (*depth).max(0) as u32,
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
                            ButtonView::new(if expanded { "v" } else { "›" })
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
                let mut label_button = View::accessible(
                    View::Button(label_button),
                    crate::view::AccessibilityRole::TreeItem,
                    label.clone(),
                )
                .with_accessibility_level(depth)
                .with_accessibility_selected(selected);
                if has_children {
                    label_button = label_button.with_accessibility_expanded(expanded);
                }
                let row = View::HStack(vec![disclosure, label_button]);
                rows.push((
                    key,
                    View::Frame {
                        width: None,
                        height: Some(*row_height),
                        animation: None,
                        child: Box::new(View::Padding {
                            insets: EdgeInsets {
                                left: depth.saturating_mul(16),
                                ..EdgeInsets::default()
                            },
                            child: Box::new(row),
                        }),
                    },
                ));
            }
            let list = View::virtual_list_windowed(
                *height,
                *row_height,
                *overscan,
                total_count,
                start_index,
                requested_id,
                rows,
            );
            View::accessible(list, crate::view::AccessibilityRole::Tree, "Tree")
        }
        Widget::Table { .. } => collections_table::lower_table(widget, states)?,
        _ => return Ok(None),
    };
    Ok(Some(view))
}
