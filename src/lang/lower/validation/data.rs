use super::*;

pub(super) fn validate_data_widget(
    widget: &Widget,
    context: &mut ValidationContext<'_>,
) -> Result<(), String> {
    let state_types = context.state_types;
    let host_actions = context.host_actions;
    let host_action_types = &mut *context.host_action_types;
    let bindings = context.bindings;
    let records = context.records;
    let collection_types = context.collection_types;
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
                if !host_actions.contains(action) {
                    return Err(format!("Tree requires declared host action `{action}`"));
                }
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            Ok(())
        }
        Widget::Table {
            collection,
            key_field,
            height,
            row_height,
            overscan,
            sort_action,
            selected_field,
            select_action,
            horizontal_scroll,
            columns,
            ..
        } => {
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
            if selected_field.is_some() != select_action.is_some() {
                return Err(
                    "Table selection requires both `selected: field` and `select_action: action`"
                        .to_owned(),
                );
            }
            if horizontal_scroll.is_some() && columns.iter().any(|column| column.width.is_none()) {
                return Err(
                    "Table horizontal scrolling requires an explicit width for every column"
                        .to_owned(),
                );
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
                if !host_actions.contains(action) {
                    return Err(format!("Table requires a declared sort action `{action}`"));
                }
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            if let Some(action) = select_action {
                if !host_actions.contains(action) {
                    return Err(format!(
                        "Table requires a declared selection action `{action}`"
                    ));
                }
                register_host_action_type(action, AmeType::String, host_action_types)?;
            }
            Ok(())
        }
        _ => Err("expected Tree or Table during validation".to_owned()),
    }
}
