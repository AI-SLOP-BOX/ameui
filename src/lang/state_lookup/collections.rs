use super::*;

pub(super) fn foreach_selection_dependencies(spec: ForEachSelectionSpec<'_>) -> BTreeSet<String> {
    let mut dependencies = BTreeSet::new();
    if let Some(filter) = spec.filter {
        collect_expression_variables(filter, &mut dependencies);
    }
    dependencies.retain(|name| {
        name != spec.item_name
            && !name
                .strip_prefix(spec.item_name)
                .is_some_and(|suffix| suffix.starts_with('.'))
    });
    dependencies.insert(spec.collection.to_owned());
    dependencies
}

fn collect_expression_variables(expression: &Expr, output: &mut BTreeSet<String>) {
    match expression {
        Expr::Variable(name) => {
            output.insert(name.clone());
        }
        Expr::Modifier(_) => {}
        Expr::Optionalize(value)
        | Expr::Negate(value)
        | Expr::Not(value)
        | Expr::Length(value)
        | Expr::Count(value) => collect_expression_variables(value, output),
        Expr::ResponsiveLength(values) => {
            output.insert("__viewport_width".to_owned());
            for value in values {
                collect_expression_variables(value, output);
            }
        }
        Expr::ViewportWidth => {
            output.insert("__viewport_width".to_owned());
        }
        Expr::ResponsiveHeight(values) => {
            output.insert("__viewport_height".to_owned());
            for value in values {
                collect_expression_variables(value, output);
            }
        }
        Expr::ViewportHeight => {
            output.insert("__viewport_height".to_owned());
        }
        Expr::Arithmetic { left, right, .. }
        | Expr::Compare { left, right, .. }
        | Expr::Logical { left, right, .. }
        | Expr::Coalesce { left, right } => {
            collect_expression_variables(left, output);
            collect_expression_variables(right, output);
        }
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            collect_expression_variables(condition, output);
            collect_expression_variables(when_true, output);
            collect_expression_variables(when_false, output);
        }
        Expr::Clamp(values) => {
            for value in values {
                collect_expression_variables(value, output);
            }
        }
        Expr::Literal(_) | Expr::EnumCase { .. } | Expr::TypedNull(_) | Expr::Spacing(_) => {}
    }
}

pub(super) fn compute_tree_visible_indices(
    items: &[Value],
    key_field: &str,
    depth_field: &str,
    label_field: &str,
    has_children_field: &str,
    expanded_field: &str,
    selected_field: &str,
) -> Result<Vec<usize>, String> {
    const MAX_TREE_ROWS: usize = 1_000_000;
    if items.len() > MAX_TREE_ROWS {
        return Err(format!(
            "Tree source exceeds the {} row safety limit",
            MAX_TREE_ROWS
        ));
    }
    let mut visible = Vec::with_capacity(items.len().min(4096));
    let mut seen_keys = HashSet::with_capacity(items.len());
    let mut collapsed_depth: Option<usize> = None;
    for (index, item) in items.iter().enumerate() {
        let Value::Record(fields) = item else {
            return Err("Tree source contains a non-record item".to_owned());
        };
        let key_value = fields
            .get(key_field)
            .ok_or_else(|| format!("Tree row is missing key field `{key_field}`"))?;
        let key = match key_value {
            Value::String(value) => StableKey::from(value.clone()),
            Value::Int(value) => StableKey::from(*value),
            _ => return Err("ForEach keys must be String or Int record fields".to_owned()),
        };
        if !seen_keys.insert(key.clone()) {
            return Err(format!("Tree contains duplicate key `{key:?}`"));
        }
        let Value::Int(depth) = fields
            .get(depth_field)
            .ok_or_else(|| format!("Tree row is missing depth field `{depth_field}`"))?
        else {
            return Err(format!("Tree depth field `{depth_field}` must be Int"));
        };
        if !(0..=64).contains(depth) {
            return Err("Tree row depth must be between 0 and 64".to_owned());
        }
        let depth = *depth as usize;
        if collapsed_depth.is_some_and(|collapsed| depth > collapsed) {
            continue;
        }
        collapsed_depth = None;

        let Value::String(label) = fields
            .get(label_field)
            .ok_or_else(|| format!("Tree row is missing label field `{label_field}`"))?
        else {
            return Err(format!("Tree label field `{label_field}` must be String"));
        };
        if label.is_empty() || label.chars().count() > 1024 {
            return Err("Tree labels must contain 1–1024 characters".to_owned());
        }
        let read_bool = |field: &str| -> Result<bool, String> {
            match fields.get(field) {
                Some(Value::Bool(value)) => Ok(*value),
                Some(_) => Err(format!("Tree field `{field}` must be Bool")),
                None => Err(format!("Tree row is missing field `{field}`")),
            }
        };
        let has_children = read_bool(has_children_field)?;
        let expanded = read_bool(expanded_field)?;
        let _selected = read_bool(selected_field)?;
        if has_children && !expanded {
            collapsed_depth = Some(depth);
        }
        visible.push(index);
    }
    Ok(visible)
}

pub(super) fn compute_foreach_selection(
    states: &dyn StateLookup,
    items: &[Value],
    spec: ForEachSelectionSpec<'_>,
) -> ForEachSelectionResult {
    let mut selected: Vec<(usize, Option<&Value>)> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        if !matches!(item, Value::Record(_)) {
            return Err(format!(
                "ForEach source `{}` contains a non-record item",
                spec.collection
            ));
        }
        let row_states = RecordScope::new(states, spec.item_name, item);
        if let Some(filter) = spec.filter {
            match evaluate(filter, &row_states)? {
                Value::Bool(true) => {}
                Value::Bool(false) => continue,
                _ => return Err("ForEach where condition must evaluate to Bool".to_owned()),
            }
        }
        let sort_key = if let Some(sort_field) = spec.sort_by {
            let Value::Record(fields) = item else {
                return Err(format!(
                    "ForEach source `{}` contains a non-record item",
                    spec.collection
                ));
            };
            let sort_key = fields.get(sort_field).ok_or_else(|| {
                format!("ForEach sort field `{sort_field}` is missing from an item")
            })?;
            if !matches!(
                sort_key,
                Value::Int(_) | Value::Float(_) | Value::Bool(_) | Value::String(_)
            ) {
                return Err(format!("ForEach sort field `{sort_field}` must be scalar"));
            }
            Some(sort_key)
        } else {
            None
        };
        selected.push((index, sort_key));
    }
    if spec.sort_by.is_some() {
        selected.sort_by(|(_, left), (_, right)| {
            let order = match (left, right) {
                (Some(Value::Int(left)), Some(Value::Int(right))) => left.cmp(right),
                (Some(Value::Float(left)), Some(Value::Float(right))) => left.total_cmp(right),
                (Some(Value::Bool(left)), Some(Value::Bool(right))) => left.cmp(right),
                (Some(Value::String(left)), Some(Value::String(right))) => left.cmp(right),
                _ => std::cmp::Ordering::Equal,
            };
            if spec.sort_descending {
                order.reverse()
            } else {
                order
            }
        });
    }
    if spec.validate_keys {
        let mut seen = HashSet::with_capacity(selected.len().min(4096));
        for (index, _) in &selected {
            let Value::Record(fields) = &items[*index] else {
                return Err("ForEach source contains a non-record item".to_owned());
            };
            let key = match fields.get(spec.key_field) {
                Some(Value::String(value)) => StableKey::from(value.clone()),
                Some(Value::Int(value)) => StableKey::from(*value),
                Some(_) => {
                    return Err(format!(
                        "ForEach key `{}` must be String or Int",
                        spec.key_field
                    ));
                }
                None => {
                    return Err(format!(
                        "ForEach key field `{}` is missing from an item",
                        spec.key_field
                    ));
                }
            };
            if !seen.insert(key.clone()) {
                return Err(format!("ForEach contains duplicate key `{key:?}`"));
            }
        }
    }
    Ok(selected
        .into_iter()
        .map(|(index, _)| index)
        .collect::<Vec<_>>()
        .into())
}

pub(super) fn compute_foreach_row_heights(
    items: &[Value],
    selected_indices: &[usize],
    field: &str,
) -> Result<Arc<[u32]>, String> {
    selected_indices
        .iter()
        .map(|index| {
            let Some(Value::Record(fields)) = items.get(*index) else {
                return Err("ForEach source contains a non-record item".to_owned());
            };
            match fields.get(field) {
                Some(Value::Int(height)) if (1..=4096).contains(height) => Ok(*height as u32),
                Some(Value::Int(height)) => Err(format!(
                    "ForEach row-height field `{field}` must be 1–4096, got {height}"
                )),
                _ => Err(format!(
                    "ForEach row-height field `{field}` must refer to an Int field"
                )),
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Arc::<[u32]>::from)
}
