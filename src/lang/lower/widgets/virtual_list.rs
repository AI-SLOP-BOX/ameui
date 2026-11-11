use super::*;

pub(super) fn lower_virtual_list(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::VirtualList {
            collection,
            item_name,
            key_field,
            height,
            row_height,
            overscan,
            adaptive_grid,
            variable_height,
            body,
        } => {
            let Some(Value::List(items)) = states.get(collection) else {
                return Err(format!(
                    "VirtualList source `{collection}` is not a List<Record>"
                ));
            };
            let total_count = items.len();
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
                    collection.clone(),
                    rows,
                )
            } else {
                View::virtual_list_grid_windowed(
                    *height,
                    *row_height,
                    *overscan,
                    total_count,
                    start_index,
                    collection.clone(),
                    grid_spec.unwrap_or_default(),
                    rows,
                )
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(view))
}
