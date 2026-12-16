use super::*;

pub fn foreach_selection_dependencies(spec: ForEachSelectionSpec<'_>) -> BTreeSet<String> {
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

pub fn collect_expression_variables(expression: &Expr, output: &mut BTreeSet<String>) {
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
        Expr::Literal(_) | Expr::EnumCase { .. } | Expr::TypedNull(_) => {}
    }
}

pub fn tree_visibility_dependencies(
    collection: &str,
    filter: Option<&Expr>,
    item_name: &str,
) -> BTreeSet<String> {
    foreach_selection_dependencies(ForEachSelectionSpec {
        source_id: "",
        collection,
        item_name,
        key_field: "",
        filter,
        sort_by: None,
        sort_descending: false,
        validate_keys: false,
    })
}

#[derive(Clone, Copy)]
pub struct TreeVisibilitySpec<'a> {
    pub source_id: &'a str,
    pub collection: &'a str,
    pub key_field: &'a str,
    pub depth_field: &'a str,
    pub label_field: &'a str,
    pub has_children_field: &'a str,
    pub expanded_field: &'a str,
    pub selected_field: &'a str,
    pub filter: Option<&'a Expr>,
    pub sort_by: Option<&'a str>,
    pub sort_descending: bool,
}

pub fn compute_tree_visible_indices(
    states: &dyn StateLookup,
    items: &[Value],
    spec: TreeVisibilitySpec<'_>,
) -> Result<Vec<usize>, String> {
    let TreeVisibilitySpec {
        source_id: _,
        collection: _,
        key_field,
        depth_field,
        label_field,
        has_children_field,
        expanded_field,
        selected_field,
        filter,
        sort_by,
        sort_descending,
    } = spec;
    const MAX_TREE_ROWS: usize = 1_000_000;
    if items.len() > MAX_TREE_ROWS {
        return Err(format!(
            "Tree source exceeds the {} row safety limit",
            MAX_TREE_ROWS
        ));
    }
    let depth_of = |item: &Value| -> Result<usize, String> {
        let Value::Record(fields) = item else {
            return Err("Tree source contains a non-record item".to_owned());
        };
        let Value::Int(depth) = fields
            .get(depth_field)
            .ok_or_else(|| format!("Tree row is missing depth field `{depth_field}`"))?
        else {
            return Err(format!("Tree depth field `{depth_field}` must be Int"));
        };
        if !(0..=64).contains(depth) {
            return Err("Tree row depth must be between 0 and 64".to_owned());
        }
        Ok(*depth as usize)
    };
    // Pass 1 — validate every row and remember the structural fields the
    // later passes need; every declared field is checked regardless of the
    // filter so bad records fail the build exactly as before.
    let mut depths = Vec::with_capacity(items.len());
    let mut expanded_flags = Vec::with_capacity(items.len());
    let mut has_children_flags = Vec::with_capacity(items.len());
    let mut seen_keys = HashSet::with_capacity(items.len());
    for item in items.iter() {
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
        depths.push(depth_of(item)?);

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
        has_children_flags.push(has_children);
        expanded_flags.push(expanded);
        let _selected = read_bool(selected_field)?;
    }
    // Pass 2 — filter. A row survives when it matches the predicate or when
    // a descendant of it does, so surviving parents carry their filtered
    // children with them (preorder structure is preserved).
    let mut keep = vec![false; items.len()];
    if let Some(filter) = filter {
        for (index, item) in items.iter().enumerate() {
            let row_states = RecordScope::new(states, "row", item);
            match evaluate(filter, &row_states)? {
                Value::Bool(value) => keep[index] = value,
                _ => {
                    return Err("Tree where condition must evaluate to Bool".to_owned());
                }
            }
        }
        let mut stack: Vec<usize> = Vec::new();
        for index in (0..items.len()).rev() {
            while let Some(&top) = stack.last() {
                if depths[top] <= depths[index] {
                    stack.pop();
                } else {
                    break;
                }
            }
            if keep[index] || !stack.is_empty() {
                keep[index] = true;
                stack.push(index);
            }
        }
    } else {
        keep.fill(true);
    }
    let kept: Vec<usize> = (0..items.len()).filter(|&index| keep[index]).collect();
    // Pass 3 — sort siblings. Children always follow their (sorted) parent,
    // so the preorder shape — and the depth interpretation the visibility
    // pass relies on — is preserved.
    let order = match sort_by {
        Some(sort_field) => {
            sort_tree_siblings(items, &kept, &depth_of, sort_field, sort_descending)?
        }
        None => kept,
    };
    // Pass 4 — visibility: hide everything under a collapsed parent.
    let mut visible = Vec::with_capacity(order.len().min(4096));
    let mut collapsed_depth: Option<usize> = None;
    for index in order {
        let depth = depths[index];
        if collapsed_depth.is_some_and(|collapsed| depth > collapsed) {
            continue;
        }
        collapsed_depth = None;
        if has_children_flags[index] && !expanded_flags[index] {
            collapsed_depth = Some(depth);
        }
        visible.push(index);
    }
    Ok(visible)
}

/// Stable sibling-group sort: splits a preorder slice of row indices into
/// maximal sibling groups (a row and the deeper rows that follow it),
/// sorts each group by `sort_field`, and recurses into the children.
pub fn sort_tree_siblings(
    items: &[Value],
    rows: &[usize],
    depth_of: &dyn Fn(&Value) -> Result<usize, String>,
    sort_field: &str,
    sort_descending: bool,
) -> Result<Vec<usize>, String> {
    if rows.len() <= 1 {
        return Ok(rows.to_vec());
    }
    let depth = |position: usize| -> Result<usize, String> { depth_of(&items[rows[position]]) };
    let min_depth = rows
        .iter()
        .map(|&row| depth_of(&items[row]))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .min()
        .unwrap_or(0);
    // Split the slice into sibling groups at the shallowest depth.
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        if depth(i)? == min_depth {
            let mut j = i + 1;
            while j < rows.len() && depth(j)? > min_depth {
                j += 1;
            }
            groups.push((i, j));
            i = j;
        } else {
            // Defensive: a shallower-than-min row cannot occur after the
            // min computation; treat it as a singleton group.
            groups.push((i, i + 1));
            i += 1;
        }
    }
    // Sort sibling groups stably by the requested scalar key.
    let key_of = |position: usize| -> Result<&Value, String> {
        let Value::Record(fields) = &items[rows[position]] else {
            return Err("Tree source contains a non-record item".to_owned());
        };
        let key = fields
            .get(sort_field)
            .ok_or_else(|| format!("Tree sort field `{sort_field}` is missing from an item"))?;
        if !matches!(
            key,
            Value::Int(_) | Value::Float(_) | Value::Bool(_) | Value::String(_)
        ) {
            return Err(format!("Tree sort field `{sort_field}` must be scalar"));
        }
        Ok(key)
    };
    let mut keyed: Vec<((usize, usize), &Value)> = Vec::with_capacity(groups.len());
    for &(start, end) in &groups {
        keyed.push(((start, end), key_of(start)?));
    }
    keyed.sort_by(|(_, left), (_, right)| {
        let order = match (left, right) {
            (Value::Int(left), Value::Int(right)) => left.cmp(right),
            (Value::Float(left), Value::Float(right)) => left.total_cmp(right),
            (Value::Bool(left), Value::Bool(right)) => left.cmp(right),
            (Value::String(left), Value::String(right)) => left.cmp(right),
            _ => std::cmp::Ordering::Equal,
        };
        if sort_descending {
            order.reverse()
        } else {
            order
        }
    });
    let mut out = Vec::with_capacity(rows.len());
    for ((start, end), _) in keyed {
        out.push(rows[start]);
        out.extend(sort_tree_siblings(
            items,
            &rows[start + 1..end],
            depth_of,
            sort_field,
            sort_descending,
        )?);
    }
    Ok(out)
}

pub fn compute_foreach_selection(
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

pub fn virtual_list_source_id(source_index: usize, ordinal: usize) -> String {
    format!("ame-vl-{source_index}-{ordinal}")
}

pub enum ListBindingValidationError {
    TypeMismatch,
    FieldMismatch(String),
    Key(String),
}
