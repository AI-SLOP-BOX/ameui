//! Validation helpers for dynamic `ContextMenu` (#109) and `CommandPalette` (#116) nodes.

use super::*;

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
                let mut scoped_types = state_types.clone();
                if let Some(idx_name) = index_name {
                    scoped_types.insert(idx_name.clone(), AmeType::Int);
                }
                if let Expr::Variable(collection) = items_expr
                    && let Some(record_name) = collection_types.get(collection)
                    && let Some(fields) = records.get(record_name)
                {
                    scoped_types.insert(item_name.clone(), AmeType::ListRecord);
                    for (f, ty) in fields {
                        scoped_types.insert(format!("{item_name}.{f}"), *ty);
                    }
                }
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
                let mut scoped_types = state_types.clone();
                if let Some(idx_name) = index_name {
                    scoped_types.insert(idx_name.clone(), AmeType::Int);
                }
                if let Expr::Variable(collection) = items_expr
                    && let Some(record_name) = collection_types.get(collection)
                    && let Some(fields) = records.get(record_name)
                {
                    scoped_types.insert(item_name.clone(), AmeType::ListRecord);
                    for (f, ty) in fields {
                        scoped_types.insert(format!("{item_name}.{f}"), *ty);
                    }
                }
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
