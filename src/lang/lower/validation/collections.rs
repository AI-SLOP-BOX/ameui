// Keep the shared validation context explicit at this module boundary.
#![allow(clippy::too_many_arguments)]

use super::*;

#[allow(clippy::ptr_arg)]
pub(super) fn validate_collections(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, Vec<AmeType>>,
    bindings: &HashSet<String>,
    _components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<bool, String> {
    match widget {
        Widget::Tree {
            collection,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
            select_action,
            toggle_action,
            ..
        } => {
            if !bindings.contains(collection)
                || state_types.get(collection) != Some(&AmeType::ListRecord)
            {
                return Err(format!(
                    "Tree source `{collection}` must be a List<Record> binding"
                ));
            }
            let record_name = collection_types
                .get(collection)
                .ok_or_else(|| format!("Tree source `{collection}` has no record type"))?;
            let fields = records
                .get(record_name)
                .ok_or_else(|| format!("unknown Tree record type `{record_name}`"))?;
            let require_field = |name: &str, expected: AmeType| -> Result<(), String> {
                match fields.get(name) {
                    Some(actual) if *actual == expected => Ok(()),
                    Some(actual) => Err(format!(
                        "Tree field `{name}` must be {expected:?}, got {actual:?}"
                    )),
                    None => Err(format!("Tree record `{record_name}` has no field `{name}`")),
                }
            };
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("Tree record `{record_name}` has no key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err("Tree key field must be Int or String".to_owned());
            }
            require_field(depth_field, AmeType::Int)?;
            require_field(label_field, AmeType::String)?;
            require_field(has_children_field, AmeType::Bool)?;
            require_field(expanded_field, AmeType::Bool)?;
            require_field(selected_field, AmeType::Bool)?;
            for action in [select_action, toggle_action] {
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!("Tree requires declared host action `{action}`"));
                }
                register_host_action_type(
                    action,
                    AmeType::String,
                    "Tree",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
        }
        Widget::Table {
            collection,
            key_field,
            height,
            row_height,
            overscan,
            horizontal_scroll,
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
            ..
        } => {
            if columns.is_empty() || columns.len() > 64 {
                return Err("Table requires 1–64 columns".to_owned());
            }
            if !bindings.contains(collection)
                || state_types.get(collection) != Some(&AmeType::ListRecord)
            {
                return Err(format!(
                    "Table source `{collection}` must be a List<Record> binding"
                ));
            }
            if *height <= *row_height || *row_height == 0 || *overscan > 64 {
                return Err("Table height must exceed row_height; row_height must be positive and overscan 0–64".to_owned());
            }
            if horizontal_scroll.is_some() {
                if columns.iter().any(|column| column.width.is_none()) {
                    return Err(
                        "Table horizontal_scroll requires an explicit width on every Column"
                            .to_owned(),
                    );
                }
                let content_width = columns
                    .iter()
                    .filter_map(|column| column.width)
                    .try_fold(0_u32, u32::checked_add)
                    .ok_or_else(|| "Table total column width exceeds 4294967295".to_owned())?;
                if content_width == 0 || content_width > 32768 {
                    return Err("Table total column width must be between 1 and 32768".to_owned());
                }
                let frozen_width = columns
                    .iter()
                    .take(*frozen_columns)
                    .filter_map(|column| column.width)
                    .fold(0_u32, u32::saturating_add);
                if *frozen_columns >= columns.len()
                    || frozen_width >= horizontal_scroll.unwrap_or_default()
                {
                    return Err("Table frozen columns must leave at least one scrollable column and fit inside the horizontal viewport".to_owned());
                }
            } else if *frozen_columns != 0 {
                return Err("Table frozen_columns requires horizontal_scroll".to_owned());
            }
            let record_name = collection_types
                .get(collection)
                .ok_or_else(|| format!("Table source `{collection}` has no record type"))?;
            let fields = records
                .get(record_name)
                .ok_or_else(|| format!("unknown Table record type `{record_name}`"))?;
            let key_type = fields.get(key_field).ok_or_else(|| {
                format!("Table record `{record_name}` has no key field `{key_field}`")
            })?;
            if !matches!(key_type, AmeType::Int | AmeType::String) {
                return Err("Table key field must be Int or String".to_owned());
            }
            let key_field_ty = *key_type;
            if selection.is_none() && selected_field.is_some() != select_action.is_some() {
                return Err(
                    "Table selection requires either `selection: binding` or both `selected: field` and `select_action: action`"
                        .to_owned(),
                );
            }
            if let Some(binding) = selection {
                if !bindings.contains(binding)
                    || state_types.get(binding) != Some(&AmeType::ListRecord)
                {
                    return Err(format!(
                        "Table selection binding `{binding}` must be a List<Record> binding"
                    ));
                }
                let record_name = collection_types.get(binding).ok_or_else(|| {
                    format!("Table selection binding `{binding}` has no record type")
                })?;
                let fields = records.get(record_name).ok_or_else(|| {
                    format!("unknown Table selection record type `{record_name}`")
                })?;
                let key_type = fields.get(key_field).ok_or_else(|| {
                    format!("Table selection record `{record_name}` has no key field `{key_field}`")
                })?;
                if key_type != &key_field_ty {
                    return Err(format!(
                        "Table selection record `{record_name}` key field `{key_field}` must match the table key field type ({key_field_ty:?}), got {key_type:?}"
                    ));
                }
            }
            if selected_field.is_some() && selection.is_some() {
                return Err("Table `selected:` and `selection:` are mutually exclusive".to_owned());
            }
            if let Some(binding) = column_widths {
                if !bindings.contains(binding)
                    || state_types.get(binding) != Some(&AmeType::ListRecord)
                {
                    return Err(format!(
                        "Table column_widths binding `{binding}` must be a List<Record> binding"
                    ));
                }
                let record_name = collection_types.get(binding).ok_or_else(|| {
                    format!("Table column_widths binding `{binding}` has no record type")
                })?;
                let fields = records.get(record_name).ok_or_else(|| {
                    format!("unknown Table column_widths record type `{record_name}`")
                })?;
                match fields.get("index") {
                    Some(AmeType::Int) => {}
                    Some(other) => {
                        return Err(format!(
                            "Table column_widths record `{record_name}` field `index` must be Int, got {other:?}"
                        ));
                    }
                    None => {
                        return Err(format!(
                            "Table column_widths record `{record_name}` has no `index` field"
                        ));
                    }
                }
                match fields.get("width") {
                    Some(AmeType::Int) => {}
                    Some(other) => {
                        return Err(format!(
                            "Table column_widths record `{record_name}` field `width` must be Int, got {other:?}"
                        ));
                    }
                    None => {
                        return Err(format!(
                            "Table column_widths record `{record_name}` has no `width` field"
                        ));
                    }
                }
            }
            if let Some(binding) = sort_field {
                validate_control_value_path(
                    binding,
                    AmeType::String,
                    "Table sort field",
                    state_types,
                    bindings,
                )?;
            }
            if let Some(binding) = sort_descending {
                if sort_field.is_none() {
                    return Err("Table `sort_descending` requires `sort_field`".to_owned());
                }
                validate_control_value_path(
                    binding,
                    AmeType::Bool,
                    "Table sort direction",
                    state_types,
                    bindings,
                )?;
            }
            if let Some(binding) = filter {
                validate_control_value_path(
                    binding,
                    AmeType::String,
                    "Table filter",
                    state_types,
                    bindings,
                )?;
            }
            if let Some(field) = selected_field
                && fields.get(field) != Some(&AmeType::Bool)
            {
                return Err(format!("Table selected field `{field}` must be Bool"));
            }
            for column in columns {
                validate_template(&column.label, state_types)?;
                let ty = fields.get(&column.field).ok_or_else(|| {
                    format!(
                        "Table record `{record_name}` has no column field `{}`",
                        column.field
                    )
                })?;
                if !matches!(
                    ty,
                    AmeType::Int
                        | AmeType::Float
                        | AmeType::Bool
                        | AmeType::String
                        | AmeType::Optional(_)
                ) {
                    return Err(format!(
                        "Table column `{}` must be a scalar field",
                        column.field
                    ));
                }
            }
            if let Some(action) = sort_action {
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!("Table requires a declared sort action `{action}`"));
                }
                register_host_action_type(
                    action,
                    AmeType::String,
                    "Table",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
            if let Some(action) = select_action {
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!(
                        "Table requires a declared selection action `{action}`"
                    ));
                }
                register_host_action_type(
                    action,
                    AmeType::String,
                    "Table",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
        }

        Widget::ForEach {
            selection,
            select_action,
            key_field,
            ..
        } => {
            // REQ-544: `selection: selected_ids` binds the group's selected
            // stable keys; row clicks dispatch `ActionValue::Selection` to
            // `select_action`, which the host applies with a SelectionSet.
            if let Some(binding) = selection {
                if !bindings.contains(binding)
                    || state_types.get(binding) != Some(&AmeType::ListRecord)
                {
                    return Err(format!(
                        "ForEach selection binding `{binding}` must be a declared List<Record> binding"
                    ));
                }
                if let (Some(record_name), Some(fields)) = (
                    collection_types.get(binding),
                    collection_types
                        .get(binding)
                        .and_then(|name| records.get(name)),
                ) && !fields.contains_key(key_field)
                {
                    return Err(format!(
                        "ForEach selection record `{record_name}` has no key field `{key_field}`"
                    ));
                }
                if select_action.is_none() {
                    return Err(
                        "ForEach `selection` requires `select_action: <declared action>`"
                            .to_owned(),
                    );
                }
            }
            if let Some(action) = select_action {
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!(
                        "ForEach requires a declared selection action `{action}`"
                    ));
                }
                register_host_action_type(
                    action,
                    AmeType::String,
                    "ForEach",
                    host_action_types,
                    state_types,
                    component_stack,
                )?;
            }
            return Ok(false);
        }
        _ => return Ok(false),
    }
    Ok(true)
}
