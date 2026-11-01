use super::*;

pub(super) fn validate_collection_widget(
    widget: &Widget,
    context: &mut ValidationContext<'_>,
) -> Result<(), String> {
    let (Widget::ForEach {
        collection,
        item_name,
        key_field,
        body,
        ..
    }
    | Widget::VirtualList {
        collection,
        item_name,
        key_field,
        body,
        ..
    }) = widget
    else {
        return Err("expected ForEach or VirtualList during validation".to_owned());
    };

    let label = if matches!(widget, Widget::VirtualList { .. }) {
        "VirtualList"
    } else {
        "ForEach"
    };
    if let Widget::VirtualList {
        height,
        row_height,
        overscan,
        ..
    } = widget
        && (*height == 0
            || *height > 16_384
            || *row_height == 0
            || *row_height > 4096
            || *overscan > 64)
    {
        return Err(
            "VirtualList height must be 1–16384, row_height 1–4096, and overscan at most 64"
                .to_owned(),
        );
    }
    if let Widget::ForEach {
        height,
        height_binding,
        row_height,
        row_height_field,
        row_heights_revision,
        overscan,
        ..
    } = widget
    {
        if let Some(binding) = height_binding {
            if !context.bindings.contains(binding) {
                return Err(format!(
                    "ForEach height requires an app-level Int binding, got `{binding}`"
                ));
            }
            if context.state_types.get(binding) != Some(&AmeType::Int) {
                return Err(format!(
                    "ForEach height binding `{binding}` must have type Int"
                ));
            }
        }
        let has_height = height.is_some() || height_binding.is_some();
        match (has_height, row_height, overscan) {
            (false, None, None) => {}
            (true, Some(row_height), Some(overscan))
                if height.is_none_or(|height| (1..=16_384).contains(&height))
                    && (1..=4096).contains(row_height)
                    && *overscan <= 64 => {}
            (true, Some(_), Some(_)) => {
                return Err(
                    "ForEach height must be 1–16384, row_height 1–4096, and overscan at most 64"
                        .to_owned(),
                );
            }
            _ => {
                return Err("ForEach window configuration requires height, row_height, and overscan together".to_owned());
            }
        }
        if row_height_field.is_some() && !has_height {
            return Err("ForEach row_height_field requires a windowed list".to_owned());
        }
        if let Some(binding) = row_heights_revision {
            if !has_height || row_height_field.is_none() {
                return Err(
                    "ForEach row_heights_revision requires a windowed list with row_height_field"
                        .to_owned(),
                );
            }
            if !context.bindings.contains(binding) {
                return Err(format!(
                    "ForEach row_heights_revision requires an app-level Int binding, got `{binding}`"
                ));
            }
            if context.state_types.get(binding) != Some(&AmeType::Int) {
                return Err(format!(
                    "ForEach row_heights_revision binding `{binding}` must have type Int"
                ));
            }
        }
    }
    if !context.bindings.contains(collection) {
        return Err(format!(
            "{label} requires an app-level list `bind`, got `{collection}`"
        ));
    }
    if context.state_types.get(collection) != Some(&AmeType::ListRecord) {
        return Err(format!(
            "{label} source `{collection}` must have type List<Record>"
        ));
    }
    let record_name = context
        .collection_types
        .get(collection)
        .ok_or_else(|| format!("{label} source `{collection}` has no record type"))?;
    let fields = context
        .records
        .get(record_name)
        .ok_or_else(|| format!("unknown record type `{record_name}`"))?;
    let key_type = fields
        .get(key_field)
        .ok_or_else(|| format!("record `{record_name}` has no stable key field `{key_field}`"))?;
    if !matches!(key_type, AmeType::Int | AmeType::String) {
        return Err(format!("{label} key `{key_field}` must be Int or String"));
    }
    if let Widget::ForEach {
        row_height_field: Some(field),
        adaptive_grid,
        ..
    } = widget
    {
        if adaptive_grid.is_some() {
            return Err("ForEach row_height_field cannot be combined with AdaptiveGrid".to_owned());
        }
        match fields.get(field) {
            Some(AmeType::Int) => {}
            Some(_) => return Err(format!("ForEach row-height field `{field}` must be Int")),
            None => {
                return Err(format!(
                    "record `{record_name}` has no row-height field `{field}`"
                ));
            }
        }
    }
    if context.state_types.contains_key(item_name) {
        return Err(format!("{label} item name `{item_name}` shadows app state"));
    }
    let mut item_types = context.state_types.clone();
    item_types.insert(item_name.clone(), AmeType::ListRecord);
    for (field, ty) in fields {
        let path = format!("{item_name}.{field}");
        item_types.insert(path.clone(), *ty);
        super::super::parser::insert_record_path_types(
            &path,
            *ty,
            context.records,
            &mut item_types,
        );
    }
    if let Widget::ForEach {
        filter: Some(filter),
        ..
    } = widget
        && check_expression(filter, &item_types)? != AmeType::Bool
    {
        return Err("ForEach where condition must be Bool".to_owned());
    }
    if let Widget::ForEach {
        sort_by: Some(sort_by),
        ..
    } = widget
    {
        let Some(sort_type) = fields.get(sort_by) else {
            return Err(format!(
                "record `{record_name}` has no sort field `{sort_by}`"
            ));
        };
        if !matches!(
            sort_type,
            AmeType::Int | AmeType::Float | AmeType::Bool | AmeType::String
        ) {
            return Err(format!("ForEach sort field `{sort_by}` must be scalar"));
        }
    }
    validate_widget(
        body,
        &item_types,
        context.actions,
        context.host_actions,
        context.host_action_types,
        context.bindings,
        context.components,
        context.component_stack,
        context.records,
        context.collection_types,
    )
}
