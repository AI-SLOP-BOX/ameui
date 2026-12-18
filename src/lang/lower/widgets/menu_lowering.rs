//! Lowering helpers for dynamic `ContextMenu` (#109) and `CommandPalette` (#116) nodes.

use super::*;

pub(super) fn lower_context_menu_nodes(
    nodes: &[ContextMenuNodeSpec],
    states: &dyn StateLookup,
    out: &mut Vec<crate::view::ContextMenuItem>,
) -> Result<(), String> {
    for node in nodes {
        match node {
            ContextMenuNodeSpec::Item {
                label,
                action,
                disabled,
                checked,
            } => {
                let mut item = crate::view::ContextMenuItem::new(
                    resolve_action_id(states, action),
                    render_template(label, states)?,
                );
                if let Some(expr) = disabled {
                    let Value::Bool(flag) = evaluate(expr, states)? else {
                        return Err("ContextMenu `disabled` must evaluate to Bool".to_owned());
                    };
                    item = item.disabled(flag);
                }
                if let Some(expr) = checked {
                    let Value::Bool(flag) = evaluate(expr, states)? else {
                        return Err("ContextMenu `checked` must evaluate to Bool".to_owned());
                    };
                    item = item.checked(flag);
                }
                out.push(item);
            }
            ContextMenuNodeSpec::Separator => {
                out.push(crate::view::ContextMenuItem::separator());
            }
            ContextMenuNodeSpec::Submenu { label, items } => {
                let mut sub_out = Vec::new();
                lower_context_menu_nodes(items, states, &mut sub_out)?;
                out.push(crate::view::ContextMenuItem::submenu(
                    render_template(label, states)?,
                    sub_out,
                ));
            }
            ContextMenuNodeSpec::If {
                condition,
                then_items,
                else_items,
            } => {
                let Value::Bool(flag) = evaluate(condition, states)? else {
                    return Err("ContextMenu `If` condition must evaluate to Bool".to_owned());
                };
                if flag {
                    lower_context_menu_nodes(then_items, states, out)?;
                } else {
                    lower_context_menu_nodes(else_items, states, out)?;
                }
            }
            ContextMenuNodeSpec::ForEach {
                item_name,
                index_name,
                items_expr,
                body,
            } => {
                let Value::List(list) = evaluate(items_expr, states)? else {
                    return Err("ContextMenu `ForEach` source must evaluate to a List".to_owned());
                };
                let mut scoped = ScopedMenuStates {
                    parent: states,
                    overrides: HashMap::new(),
                };
                for (idx, entry) in list.into_iter().enumerate() {
                    scoped.overrides.insert(item_name.clone(), entry);
                    if let Some(idx_name) = index_name {
                        scoped
                            .overrides
                            .insert(idx_name.clone(), Value::Int(idx as i64));
                    }
                    lower_context_menu_nodes(body, &scoped, out)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn lower_command_palette_nodes(
    nodes: &[CommandNodeSpec],
    states: &dyn StateLookup,
    out: &mut Vec<crate::view::CommandEntry>,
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
                let mut entry = crate::view::CommandEntry::new(
                    render_template(id, states)?,
                    render_template(label, states)?,
                );
                if let Some(h) = hint {
                    entry = entry.with_hint(render_template(h, states)?);
                }
                if let Some(c) = category {
                    entry = entry.with_category(render_template(c, states)?);
                }
                if let Some(i) = icon {
                    entry = entry.with_icon(render_template(i, states)?);
                }
                if let Some(expr) = disabled {
                    let Value::Bool(flag) = evaluate(expr, states)? else {
                        return Err("Command `disabled` must evaluate to Bool".to_owned());
                    };
                    entry = entry.with_disabled(flag);
                }
                out.push(entry);
            }
            CommandNodeSpec::If {
                condition,
                then_items,
                else_items,
            } => {
                let Value::Bool(flag) = evaluate(condition, states)? else {
                    return Err("CommandPalette `If` condition must evaluate to Bool".to_owned());
                };
                if flag {
                    lower_command_palette_nodes(then_items, states, out)?;
                } else {
                    lower_command_palette_nodes(else_items, states, out)?;
                }
            }
            CommandNodeSpec::ForEach {
                item_name,
                index_name,
                items_expr,
                body,
            } => {
                let Value::List(list) = evaluate(items_expr, states)? else {
                    return Err(
                        "CommandPalette `ForEach` source must evaluate to a List".to_owned()
                    );
                };
                let mut scoped = ScopedMenuStates {
                    parent: states,
                    overrides: HashMap::new(),
                };
                for (idx, entry) in list.into_iter().enumerate() {
                    scoped.overrides.insert(item_name.clone(), entry);
                    if let Some(idx_name) = index_name {
                        scoped
                            .overrides
                            .insert(idx_name.clone(), Value::Int(idx as i64));
                    }
                    lower_command_palette_nodes(body, &scoped, out)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn lower_select_option_nodes(
    nodes: &[SelectOptionNode],
    states: &dyn StateLookup,
    out: &mut Vec<crate::view::SelectOption>,
) -> Result<(), String> {
    for node in nodes {
        match node {
            SelectOptionNode::Option { id, label } => {
                let id_str = match id {
                    Expr::Literal(Value::String(s)) => render_template(s, states)?,
                    expr => evaluate(expr, states)?.display(),
                };
                let label_str = match label {
                    Expr::Literal(Value::String(s)) => render_template(s, states)?,
                    expr => evaluate(expr, states)?.display(),
                };
                if id_str.trim().is_empty() || id_str.chars().count() > 256 {
                    return Err("Select option IDs must contain 1–256 characters".to_owned());
                }
                if label_str.trim().is_empty() || label_str.chars().count() > 1024 {
                    return Err("Select option labels must contain 1–1024 characters".to_owned());
                }
                out.push(crate::view::SelectOption::new(id_str, label_str));
            }
            SelectOptionNode::If {
                condition,
                then_items,
                else_items,
            } => {
                let Value::Bool(flag) = evaluate(condition, states)? else {
                    return Err("Select `If` condition must evaluate to Bool".to_owned());
                };
                if flag {
                    lower_select_option_nodes(then_items, states, out)?;
                } else {
                    lower_select_option_nodes(else_items, states, out)?;
                }
            }
            SelectOptionNode::ForEach {
                item_name,
                index_name,
                items_expr,
                body,
            } => {
                let Value::List(list) = evaluate(items_expr, states)? else {
                    return Err("Select `ForEach` source must evaluate to a List".to_owned());
                };
                let mut scoped = ScopedMenuStates {
                    parent: states,
                    overrides: HashMap::new(),
                };
                for (idx, entry) in list.into_iter().enumerate() {
                    scoped.overrides.insert(item_name.clone(), entry);
                    if let Some(idx_name) = index_name {
                        scoped
                            .overrides
                            .insert(idx_name.clone(), Value::Int(idx as i64));
                    }
                    lower_select_option_nodes(body, &scoped, out)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn lower_select_options_source(
    expr: &Expr,
    states: &dyn StateLookup,
    out: &mut Vec<crate::view::SelectOption>,
) -> Result<(), String> {
    let Value::List(list) = evaluate(expr, states)? else {
        return Err("Select `options` source must evaluate to a List".to_owned());
    };
    for entry in list {
        let Value::Record(fields) = entry else {
            return Err("Select `options` entries must be Records".to_owned());
        };
        let id_val = fields
            .get("value")
            .or_else(|| fields.get("id"))
            .ok_or_else(|| {
                "Select `options` record must contain a `value` or `id` field".to_owned()
            })?;
        let label_val = fields
            .get("label")
            .ok_or_else(|| "Select `options` record must contain a `label` field".to_owned())?;
        let id_str = id_val.display();
        let label_str = label_val.display();
        if id_str.trim().is_empty() || id_str.chars().count() > 256 {
            return Err("Select option IDs must contain 1–256 characters".to_owned());
        }
        if label_str.trim().is_empty() || label_str.chars().count() > 1024 {
            return Err("Select option labels must contain 1–1024 characters".to_owned());
        }
        out.push(crate::view::SelectOption::new(id_str, label_str));
    }
    Ok(())
}

struct ScopedMenuStates<'a> {
    parent: &'a dyn StateLookup,
    overrides: HashMap<String, Value>,
}

impl StateLookup for ScopedMenuStates<'_> {
    fn get(&self, name: &str) -> Option<&Value> {
        if let Some(v) = self.overrides.get(name) {
            return Some(v);
        }
        if let Some((root, rest)) = name.split_once('.')
            && let Some(mut cur) = self.overrides.get(root)
        {
            for part in rest.split('.') {
                let Value::Record(fields) = cur else {
                    return None;
                };
                cur = fields.get(part)?;
            }
            return Some(cur);
        }
        self.parent.get(name)
    }

    fn note(&self, message: &str) {
        self.parent.note(message);
    }

    fn is_lazy_binding(&self, name: &str) -> bool {
        self.parent.is_lazy_binding(name)
    }

    fn last_valid_select(&self, binding: &str) -> Option<String> {
        self.parent.last_valid_select(binding)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        self.parent.foreach_selection(items, spec)
    }
}
