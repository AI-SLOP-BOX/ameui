//! Dynamic AST specs for `ContextMenu` (#109) and `CommandPalette` (#116).

use super::Expr;

/// One node inside `.context_menu() { ... }`.
#[derive(Debug, Clone)]
pub(crate) enum ContextMenuNodeSpec {
    Item {
        label: String,
        action: String,
        disabled: Option<Expr>,
        checked: Option<Expr>,
    },
    Separator,
    Submenu {
        label: String,
        items: Vec<ContextMenuNodeSpec>,
    },
    If {
        condition: Expr,
        then_items: Vec<ContextMenuNodeSpec>,
        else_items: Vec<ContextMenuNodeSpec>,
    },
    ForEach {
        item_name: String,
        index_name: Option<String>,
        items_expr: Expr,
        body: Vec<ContextMenuNodeSpec>,
    },
}

impl ContextMenuNodeSpec {
    pub(crate) fn collect_templates<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            Self::Item { label, .. } => out.push(label.as_str()),
            Self::Separator => {}
            Self::Submenu { label, items } => {
                out.push(label.as_str());
                for item in items {
                    item.collect_templates(out);
                }
            }
            Self::If {
                then_items,
                else_items,
                ..
            } => {
                for item in then_items {
                    item.collect_templates(out);
                }
                for item in else_items {
                    item.collect_templates(out);
                }
            }
            Self::ForEach { body, .. } => {
                for item in body {
                    item.collect_templates(out);
                }
            }
        }
    }
}

/// One node inside `CommandPalette(...) { ... }`.
#[derive(Debug, Clone)]
pub(crate) enum CommandNodeSpec {
    Command {
        id: String,
        label: String,
        hint: Option<String>,
        disabled: Option<Expr>,
        category: Option<String>,
        icon: Option<String>,
    },
    If {
        condition: Expr,
        then_items: Vec<CommandNodeSpec>,
        else_items: Vec<CommandNodeSpec>,
    },
    ForEach {
        item_name: String,
        index_name: Option<String>,
        items_expr: Expr,
        body: Vec<CommandNodeSpec>,
    },
}

impl CommandNodeSpec {
    pub(crate) fn collect_templates<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            Self::Command {
                id,
                label,
                hint,
                category,
                icon,
                ..
            } => {
                out.push(id.as_str());
                out.push(label.as_str());
                if let Some(h) = hint.as_deref() {
                    out.push(h);
                }
                if let Some(c) = category.as_deref() {
                    out.push(c);
                }
                if let Some(i) = icon.as_deref() {
                    out.push(i);
                }
            }
            Self::If {
                then_items,
                else_items,
                ..
            } => {
                for item in then_items {
                    item.collect_templates(out);
                }
                for item in else_items {
                    item.collect_templates(out);
                }
            }
            Self::ForEach { body, .. } => {
                for item in body {
                    item.collect_templates(out);
                }
            }
        }
    }
}

/// One node inside `Select(...) { ... }`.
#[derive(Debug, Clone)]
pub(crate) enum SelectOptionNode {
    Option {
        id: Expr,
        label: Expr,
        disabled: Option<Expr>,
    },
    If {
        condition: Expr,
        then_items: Vec<SelectOptionNode>,
        else_items: Vec<SelectOptionNode>,
    },
    ForEach {
        item_name: String,
        index_name: Option<String>,
        items_expr: Expr,
        body: Vec<SelectOptionNode>,
    },
}

impl SelectOptionNode {
    pub(crate) fn collect_templates<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            Self::Option { id, label, .. } => {
                if let Expr::Literal(crate::lang::Value::String(s)) = id {
                    out.push(s.as_str());
                }
                if let Expr::Literal(crate::lang::Value::String(s)) = label {
                    out.push(s.as_str());
                }
            }
            Self::If {
                then_items,
                else_items,
                ..
            } => {
                for item in then_items {
                    item.collect_templates(out);
                }
                for item in else_items {
                    item.collect_templates(out);
                }
            }
            Self::ForEach { body, .. } => {
                for item in body {
                    item.collect_templates(out);
                }
            }
        }
    }

    pub(crate) fn collect_static_ids(&self, out: &mut Vec<String>) -> bool {
        match self {
            Self::Option {
                id: Expr::Literal(crate::lang::Value::String(id)),
                ..
            } if !id.contains('{') => {
                if !out.contains(id) {
                    out.push(id.clone());
                }
                true
            }
            Self::Option { .. } | Self::If { .. } | Self::ForEach { .. } => false,
        }
    }
}
