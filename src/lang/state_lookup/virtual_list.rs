use super::*;

pub(in crate::lang) fn virtual_list_source_id(source_index: usize, ordinal: usize) -> String {
    format!("ame-vl-{source_index}-{ordinal}")
}

pub(in crate::lang) fn assign_virtual_list_source_ids(
    node: &mut crate::view::ViewNode,
    source_indices: &HashMap<String, usize>,
    cursors: &mut HashMap<String, usize>,
) {
    if let ViewKind::VirtualList { source_id, .. } = &mut node.kind
        && let Some(source) = source_id.as_ref()
        && let Some(index) = source_indices.get(source)
    {
        let ordinal = cursors.entry(source.clone()).or_default();
        *source_id = Some(virtual_list_source_id(*index, *ordinal));
        *ordinal = ordinal.saturating_add(1);
    }
    for child in &mut node.children {
        assign_virtual_list_source_ids(child, source_indices, cursors);
    }
}

pub(in crate::lang) enum ListBindingValidationError {
    TypeMismatch,
    Key(String),
}

pub(in crate::lang) fn validate_list_record_binding(
    value: &Value,
    record_fields: &HashMap<String, AmeType>,
    key_fields: &[String],
    records: &HashMap<String, HashMap<String, AmeType>>,
    enum_variants: &HashMap<u32, HashSet<String>>,
) -> Result<(), ListBindingValidationError> {
    let Value::List(items) = value else {
        return Err(ListBindingValidationError::TypeMismatch);
    };
    let mut seen_keys: Vec<HashSet<String>> = key_fields
        .iter()
        .map(|_| HashSet::with_capacity(items.len().min(4096)))
        .collect();
    let mut first_key_error = None;
    for item in items {
        let Value::Record(values) = item else {
            return Err(ListBindingValidationError::TypeMismatch);
        };
        if values.len() != record_fields.len()
            || record_fields.iter().any(|(name, ty)| {
                values.get(name).is_none_or(|value| {
                    !value_matches_type(ty, None, value, records, enum_variants)
                })
            })
        {
            return Err(ListBindingValidationError::TypeMismatch);
        }
        for (index, key_field) in key_fields.iter().enumerate() {
            let Some(value) = values.get(key_field) else {
                // Record shape validation above normally catches this. Keep a
                // specific key diagnostic if an inconsistent schema reaches
                // this path.
                first_key_error.get_or_insert_with(|| {
                    format!("VirtualList key field `{key_field}` is missing from an item")
                });
                continue;
            };
            let key = match value {
                Value::String(value) => format!("s:{value}"),
                Value::Int(value) => format!("i:{value}"),
                _ => {
                    first_key_error.get_or_insert_with(|| {
                        format!("VirtualList key `{key_field}` must be String or Int")
                    });
                    continue;
                }
            };
            if !seen_keys[index].insert(key.clone()) {
                first_key_error
                    .get_or_insert_with(|| format!("VirtualList contains duplicate key `{key}`"));
            }
        }
    }
    if let Some(message) = first_key_error {
        return Err(ListBindingValidationError::Key(message));
    }
    Ok(())
}

pub(in crate::lang) fn validate_virtual_list_keys(
    items: &[Value],
    key_field: &str,
) -> Result<(), String> {
    let mut seen = HashSet::with_capacity(items.len().min(4096));
    for item in items {
        let Value::Record(fields) = item else {
            return Err("VirtualList source contains a non-record item".to_owned());
        };
        let key = match fields.get(key_field) {
            Some(Value::String(value)) => format!("s:{value}"),
            Some(Value::Int(value)) => format!("i:{value}"),
            Some(_) => {
                return Err(format!(
                    "VirtualList key `{key_field}` must be String or Int"
                ));
            }
            None => {
                return Err(format!(
                    "VirtualList key field `{key_field}` is missing from an item"
                ));
            }
        };
        if !seen.insert(key.clone()) {
            return Err(format!("VirtualList contains duplicate key `{key}`"));
        }
    }
    Ok(())
}

pub(in crate::lang) fn collect_virtual_list_key_fields(
    widget: &Widget,
    output: &mut HashMap<String, Vec<String>>,
) {
    if let Widget::VirtualList {
        collection,
        key_field,
        ..
    }
    | Widget::Table {
        collection,
        key_field,
        ..
    } = widget
    {
        let fields = output.entry(collection.clone()).or_default();
        if !fields.contains(key_field) {
            fields.push(key_field.clone());
        }
    }
    for child in parser::validation_children(widget) {
        collect_virtual_list_key_fields(child, output);
    }
}

pub(in crate::lang) fn collect_virtual_tree_sources(widget: &Widget, output: &mut Vec<String>) {
    let source_id = match widget {
        Widget::Tree { source_id, .. } | Widget::Table { source_id, .. } => Some(source_id),
        Widget::ForEach {
            source_id,
            height,
            height_binding,
            ..
        } if height.is_some() || height_binding.is_some() => Some(source_id),
        _ => None,
    };
    if let Some(source_id) = source_id {
        output.push(source_id.clone());
    }
    for child in parser::validation_children(widget) {
        collect_virtual_tree_sources(child, output);
    }
}
