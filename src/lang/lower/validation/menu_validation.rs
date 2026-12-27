//! Validation helpers for dynamic `ContextMenu` (#109) and `CommandPalette` (#116) nodes.

use super::*;

fn scope_foreach_types(
    state_types: &HashMap<String, AmeType>,
    item_name: &str,
    index_name: &Option<String>,
    items_expr: &Expr,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> (HashMap<String, AmeType>, bool) {
    let mut scoped_types = state_types.clone();
    if let Some(idx_name) = index_name {
        scoped_types.insert(idx_name.clone(), AmeType::Int);
    }
    let resolved = if let Expr::Variable(collection) = items_expr
        && let Some(record_name) = collection_types.get(collection)
        && let Some(fields) = records.get(record_name)
    {
        scoped_types.insert(item_name.to_owned(), AmeType::ListRecord);
        for (f, ty) in fields {
            scoped_types.insert(format!("{item_name}.{f}"), *ty);
        }
        true
    } else {
        false
    };
    (scoped_types, resolved)
}

pub(super) fn validate_context_menu_nodes(
    nodes: &[ContextMenuNodeSpec],
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<(), String> {
    for node in nodes {
        match node {
            ContextMenuNodeSpec::Item {
                label,
                action,
                disabled,
                checked,
            } => {
                validate_template(label, state_types)?;
                if !known_action(action, actions, host_actions, state_types) {
                    return Err(format!(
                        "ContextMenu requires declared host action `{action}`"
                    ));
                }
                if let Some(expr) = disabled {
                    let ty = check_expression(expr, state_types)?;
                    if ty != AmeType::Bool {
                        return Err(format!("ContextMenu `disabled` expects Bool, got {ty:?}"));
                    }
                }
                if let Some(expr) = checked {
                    let ty = check_expression(expr, state_types)?;
                    if ty != AmeType::Bool {
                        return Err(format!("ContextMenu `checked` expects Bool, got {ty:?}"));
                    }
                }
            }
            ContextMenuNodeSpec::Separator => {}
            ContextMenuNodeSpec::Submenu { label, items } => {
                validate_template(label, state_types)?;
                validate_context_menu_nodes(
                    items,
                    state_types,
                    actions,
                    host_actions,
                    records,
                    collection_types,
                )?;
            }
            ContextMenuNodeSpec::If {
                condition,
                then_items,
                else_items,
            } => {
                let ty = check_expression(condition, state_types)?;
                if ty != AmeType::Bool {
                    return Err(format!(
                        "ContextMenu `If` condition expects Bool, got {ty:?}"
                    ));
                }
                validate_context_menu_nodes(
                    then_items,
                    state_types,
                    actions,
                    host_actions,
                    records,
                    collection_types,
                )?;
                validate_context_menu_nodes(
                    else_items,
                    state_types,
                    actions,
                    host_actions,
                    records,
                    collection_types,
                )?;
            }
            ContextMenuNodeSpec::ForEach {
                item_name,
                index_name,
                items_expr,
                body,
            } => {
                let (scoped_types, _) = scope_foreach_types(
                    state_types,
                    item_name,
                    index_name,
                    items_expr,
                    records,
                    collection_types,
                );
                validate_context_menu_nodes(
                    body,
                    &scoped_types,
                    actions,
                    host_actions,
                    records,
                    collection_types,
                )?;
            }
        }
    }
    Ok(())
}

pub(super) fn validate_command_palette_nodes(
    nodes: &[CommandNodeSpec],
    state_types: &HashMap<String, AmeType>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
    ids: &mut HashSet<String>,
) -> Result<(), String> {
    for node in nodes {
        match node {
            CommandNodeSpec::Command {
                id,
                label,
                hint,
                disabled,
                category,
                icon,
            } => {
                if id.trim().is_empty() || id.chars().count() > 256 {
                    return Err(format!("Command `{id}` IDs must contain 1–256 characters"));
                }
                if label.trim().is_empty() || label.chars().count() > 1024 {
                    return Err(format!(
                        "Command `{id}` labels must contain 1–1024 characters"
                    ));
                }
                validate_template(id, state_types)?;
                validate_template(label, state_types)?;
                if let Some(h) = hint {
                    if h.trim().is_empty() || h.chars().count() > 256 {
                        return Err(format!(
                            "Command `{id}` hints must contain 1–256 characters"
                        ));
                    }
                    validate_template(h, state_types)?;
                }
                if let Some(c) = category {
                    validate_template(c, state_types)?;
                }
                if let Some(i) = icon {
                    if i.trim().is_empty() || i.chars().count() > 64 {
                        return Err(format!("Command `{id}` icons must contain 1–64 characters"));
                    }
                    validate_template(i, state_types)?;
                }
                if let Some(expr) = disabled {
                    let ty = check_expression(expr, state_types)?;
                    if ty != AmeType::Bool {
                        return Err(format!("Command `disabled` expects Bool, got {ty:?}"));
                    }
                }
                if !id.contains('{') && !ids.insert(id.clone()) {
                    return Err(format!("CommandPalette has a duplicate command ID `{id}`"));
                }
            }
            CommandNodeSpec::If {
                condition,
                then_items,
                else_items,
            } => {
                let ty = check_expression(condition, state_types)?;
                if ty != AmeType::Bool {
                    return Err(format!(
                        "CommandPalette `If` condition expects Bool, got {ty:?}"
                    ));
                }
                validate_command_palette_nodes(
                    then_items,
                    state_types,
                    records,
                    collection_types,
                    ids,
                )?;
                validate_command_palette_nodes(
                    else_items,
                    state_types,
                    records,
                    collection_types,
                    ids,
                )?;
            }
            CommandNodeSpec::ForEach {
                item_name,
                index_name,
                items_expr,
                body,
            } => {
                let (scoped_types, _) = scope_foreach_types(
                    state_types,
                    item_name,
                    index_name,
                    items_expr,
                    records,
                    collection_types,
                );
                validate_command_palette_nodes(
                    body,
                    &scoped_types,
                    records,
                    collection_types,
                    ids,
                )?;
            }
        }
    }
    Ok(())
}

fn is_untyped_item_field(name: &str, untyped_items: &HashSet<String>) -> bool {
    name.split_once('.')
        .is_some_and(|(root, field)| !field.is_empty() && untyped_items.contains(root))
}

fn validate_select_template(
    template: &str,
    state_types: &HashMap<String, AmeType>,
    untyped_items: &HashSet<String>,
) -> Result<(), String> {
    if untyped_items.is_empty() {
        return validate_template(template, state_types).map_err(|e| e.to_string());
    }
    let mut temp_types = state_types.clone();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        if let Some(stripped) = after.strip_prefix('{') {
            rest = stripped;
            continue;
        }
        let Some(end) = after.find('}') else {
            break;
        };
        let inside = &after[..end];
        let name = inside.split(':').next().unwrap_or(inside);
        if is_untyped_item_field(name, untyped_items) {
            temp_types.entry(name.to_owned()).or_insert(AmeType::String);
        }
        rest = &after[end + 1..];
    }
    validate_template(template, &temp_types).map_err(|e| e.to_string())
}

fn validate_select_expr(
    expr: &Expr,
    state_types: &HashMap<String, AmeType>,
    untyped_items: &HashSet<String>,
    role: &str,
) -> Result<(), String> {
    if let Expr::Variable(name) = expr
        && is_untyped_item_field(name, untyped_items)
    {
        return Ok(());
    }
    let ty = check_expression(expr, state_types).map_err(|e| e.to_string())?;
    if matches!(ty, AmeType::ListRecord) {
        return Err(format!(
            "Select option {role} must evaluate to a scalar value, got {ty:?}"
        ));
    }
    Ok(())
}

pub(super) fn validate_select_option_nodes(
    nodes: &[SelectOptionNode],
    state_types: &HashMap<String, AmeType>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
    untyped_items: &HashSet<String>,
    ids: &mut HashSet<String>,
) -> Result<(), String> {
    for node in nodes {
        match node {
            SelectOptionNode::Option {
                id,
                label,
                disabled,
            } => {
                if let Some(disabled_expr) = disabled {
                    validate_select_expr(disabled_expr, state_types, untyped_items, "disabled")?;
                }
                if let Expr::Literal(Value::String(id_str)) = id {
                    if id_str.trim().is_empty() || id_str.chars().count() > 256 {
                        return Err(format!(
                            "Select option `{id_str}` IDs must contain 1–256 characters"
                        ));
                    }
                    validate_select_template(id_str, state_types, untyped_items)?;
                    if !id_str.contains('{') && !ids.insert(id_str.clone()) {
                        return Err(format!("Select has a duplicate option ID `{id_str}`"));
                    }
                } else {
                    validate_select_expr(id, state_types, untyped_items, "ID")?;
                }
                if let Expr::Literal(Value::String(label_str)) = label {
                    if label_str.trim().is_empty() || label_str.chars().count() > 1024 {
                        return Err(
                            "Select option labels must contain 1–1024 characters".to_owned()
                        );
                    }
                    validate_select_template(label_str, state_types, untyped_items)?;
                } else {
                    validate_select_expr(label, state_types, untyped_items, "label")?;
                }
            }
            SelectOptionNode::If {
                condition,
                then_items,
                else_items,
            } => {
                let ty = check_expression(condition, state_types).map_err(|e| e.to_string())?;
                if ty != AmeType::Bool {
                    return Err(format!("Select `If` condition expects Bool, got {ty:?}"));
                }
                validate_select_option_nodes(
                    then_items,
                    state_types,
                    records,
                    collection_types,
                    untyped_items,
                    ids,
                )?;
                validate_select_option_nodes(
                    else_items,
                    state_types,
                    records,
                    collection_types,
                    untyped_items,
                    ids,
                )?;
            }
            SelectOptionNode::ForEach {
                item_name,
                index_name,
                items_expr,
                body,
            } => {
                let source_ty =
                    check_expression(items_expr, state_types).map_err(|e| e.to_string())?;
                if source_ty != AmeType::ListRecord {
                    return Err(format!(
                        "Select `ForEach` source expects List<Record>, got {source_ty:?}"
                    ));
                }
                let (mut scoped_types, resolved) = scope_foreach_types(
                    state_types,
                    item_name,
                    index_name,
                    items_expr,
                    records,
                    collection_types,
                );
                let mut scoped_untyped = untyped_items.clone();
                if resolved {
                    scoped_untyped.remove(item_name);
                } else {
                    scoped_types.insert(item_name.clone(), AmeType::ListRecord);
                    scoped_untyped.insert(item_name.clone());
                }
                validate_select_option_nodes(
                    body,
                    &scoped_types,
                    records,
                    collection_types,
                    &scoped_untyped,
                    ids,
                )?;
            }
        }
    }
    Ok(())
}
