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
                lower_foreach_nodes(
                    "ContextMenu",
                    item_name,
                    index_name,
                    items_expr,
                    states,
                    out,
                    |scoped, out| lower_context_menu_nodes(body, scoped, out),
                )?;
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
                lower_foreach_nodes(
                    "CommandPalette",
                    item_name,
                    index_name,
                    items_expr,
                    states,
                    out,
                    |scoped, out| lower_command_palette_nodes(body, scoped, out),
                )?;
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
            SelectOptionNode::Option {
                id,
                label,
                disabled,
            } => {
                let id_str = match id {
                    Expr::Literal(Value::String(s)) => render_template(s, states)?,
                    expr => evaluate(expr, states)?.display(),
                };
                let label_str = match label {
                    Expr::Literal(Value::String(s)) => render_template(s, states)?,
                    expr => evaluate(expr, states)?.display(),
                };
                let is_disabled = match disabled {
                    Some(expr) => match evaluate(expr, states)? {
                        Value::Bool(flag) => flag,
                        _ => {
                            return Err("Select Option `disabled` must evaluate to Bool".to_owned());
                        }
                    },
                    None => false,
                };
                push_validated_select_option(id_str, label_str, is_disabled, out)?;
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
                lower_foreach_nodes(
                    "Select",
                    item_name,
                    index_name,
                    items_expr,
                    states,
                    out,
                    |scoped, out| lower_select_option_nodes(body, scoped, out),
                )?;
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
        let is_disabled = match fields.get("disabled") {
            Some(Value::Bool(flag)) => *flag,
            Some(_) => {
                return Err("Select `options` record `disabled` field must be Bool".to_owned());
            }
            None => false,
        };
        push_validated_select_option(id_str, label_str, is_disabled, out)?;
    }
    Ok(())
}

fn lower_foreach_nodes<T>(
    label: &str,
    item_name: &str,
    index_name: &Option<String>,
    items_expr: &Expr,
    states: &dyn StateLookup,
    out: &mut Vec<T>,
    mut lower_body: impl FnMut(&dyn StateLookup, &mut Vec<T>) -> Result<(), String>,
) -> Result<(), String> {
    let Value::List(list) = evaluate(items_expr, states)? else {
        return Err(format!("{label} `ForEach` source must evaluate to a List"));
    };
    let mut scoped = ScopedMenuStates {
        parent: states,
        overrides: HashMap::new(),
    };
    for (idx, entry) in list.into_iter().enumerate() {
        scoped.overrides.insert(item_name.to_owned(), entry);
        if let Some(idx_name) = index_name {
            scoped
                .overrides
                .insert(idx_name.clone(), Value::Int(idx as i64));
        }
        lower_body(&scoped, out)?;
    }
    Ok(())
}

fn push_validated_select_option(
    id_str: String,
    label_str: String,
    disabled: bool,
    out: &mut Vec<crate::view::SelectOption>,
) -> Result<(), String> {
    if id_str.trim().is_empty() || id_str.chars().count() > 256 {
        return Err("Select option IDs must contain 1–256 characters".to_owned());
    }
    if label_str.trim().is_empty() || label_str.chars().count() > 1024 {
        return Err("Select option labels must contain 1–1024 characters".to_owned());
    }
    out.push(crate::view::SelectOption::new(id_str, label_str).disabled(disabled));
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

    fn remember_select(&self, binding: &str, id: &str) {
        self.parent.remember_select(binding, id);
    }

    fn material(&self, name: &str) -> Option<&MaterialSpec> {
        self.parent.material(name)
    }

    fn slot_binding_named(&self, name: &str) -> Option<(&Widget, &dyn StateLookup)> {
        self.parent.slot_binding_named(name)
    }

    fn localized(&self, key: &str) -> Option<String> {
        self.parent.localized(key)
    }

    fn localized_plural(&self, key: &str, count: f64) -> Option<String> {
        self.parent.localized_plural(key, count)
    }

    fn modifier_pressed(&self, key: ModifierKey) -> bool {
        self.parent.modifier_pressed(key)
    }

    fn binding_generation(&self, name: &str) -> Option<u64> {
        self.parent.binding_generation(name)
    }

    fn component_memo_lookup(
        &self,
        key: &crate::lang::ComponentMemoKey,
    ) -> Option<Arc<crate::view::ViewNode>> {
        self.parent.component_memo_lookup(key)
    }

    fn component_memo_store(
        &self,
        key: crate::lang::ComponentMemoKey,
        node: Arc<crate::view::ViewNode>,
    ) {
        self.parent.component_memo_store(key, node);
    }

    fn component_dependencies(&self, component: &str) -> Arc<BTreeSet<String>> {
        self.parent.component_dependencies(component)
    }

    fn virtual_list_range_with_id(&self, source: &str) -> Option<(String, Option<Range<usize>>)> {
        self.parent.virtual_list_range_with_id(source)
    }

    fn virtual_list_total(&self, source: &str) -> Option<usize> {
        self.parent.virtual_list_total(source)
    }

    fn virtual_list_window_start(&self, source: &str) -> Option<usize> {
        self.parent.virtual_list_window_start(source)
    }

    fn virtual_list_keys_validated(&self, source: &str, key_field: &str) -> bool {
        self.parent.virtual_list_keys_validated(source, key_field)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        self.parent.foreach_selection(items, spec)
    }

    fn tree_visible_indices(
        &self,
        items: &[Value],
        spec: TreeVisibilitySpec<'_>,
    ) -> Result<Arc<[usize]>, String> {
        self.parent.tree_visible_indices(items, spec)
    }
}
