use super::*;

#[derive(Debug, Clone)]
pub(crate) struct PureFunction {
    pub(crate) parameters: Vec<ComponentParameter>,
    pub(crate) body: Expr,
}

pub(crate) fn substitute_expression<'a>(
    expression: &Expr,
    substitutions: &HashMap<&'a str, &'a Expr>,
) -> Expr {
    match expression {
        Expr::Literal(value) => Expr::Literal(value.clone()),
        Expr::EnumCase { enum_id, value } => Expr::EnumCase {
            enum_id: *enum_id,
            value: value.clone(),
        },
        Expr::TypedNull(ty) => Expr::TypedNull(*ty),
        Expr::Variable(name) => substitutions
            .get(name.as_str())
            .map(|value| (*value).clone())
            .unwrap_or_else(|| Expr::Variable(name.clone())),
        Expr::Modifier(key) => Expr::Modifier(*key),
        Expr::Optionalize(value) => {
            Expr::Optionalize(Box::new(substitute_expression(value, substitutions)))
        }
        Expr::Arithmetic { op, left, right } => Expr::Arithmetic {
            op: *op,
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Negate(value) => Expr::Negate(Box::new(substitute_expression(value, substitutions))),
        Expr::Compare { op, left, right } => Expr::Compare {
            op: *op,
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Logical { op, left, right } => Expr::Logical {
            op: *op,
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Not(value) => Expr::Not(Box::new(substitute_expression(value, substitutions))),
        Expr::Length(value) => Expr::Length(Box::new(substitute_expression(value, substitutions))),
        Expr::Count(value) => Expr::Count(Box::new(substitute_expression(value, substitutions))),
        Expr::Coalesce { left, right } => Expr::Coalesce {
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => Expr::Conditional {
            condition: Box::new(substitute_expression(condition, substitutions)),
            when_true: Box::new(substitute_expression(when_true, substitutions)),
            when_false: Box::new(substitute_expression(when_false, substitutions)),
        },
    }
}

pub(crate) fn expanded_expression_size(
    expression: &Expr,
    substitutions: &HashMap<&str, usize>,
    depth: usize,
    limit: usize,
) -> Option<usize> {
    if depth > 128 {
        return None;
    }
    let next_depth = depth + 1;
    let unary_size = |value: &Expr| {
        let total = 1usize.checked_add(expanded_expression_size(
            value,
            substitutions,
            next_depth,
            limit,
        )?)?;
        (total <= limit).then_some(total)
    };
    let binary_size = |left: &Expr, right: &Expr| {
        let left = expanded_expression_size(left, substitutions, next_depth, limit)?;
        let total = 1usize.checked_add(left)?;
        if total > limit {
            return None;
        }
        let total = total.checked_add(expanded_expression_size(
            right,
            substitutions,
            next_depth,
            limit,
        )?)?;
        (total <= limit).then_some(total)
    };
    match expression {
        Expr::Variable(name) => {
            let size = substitutions.get(name.as_str()).copied().unwrap_or(1);
            (size <= limit).then_some(size)
        }
        Expr::Optionalize(value)
        | Expr::Negate(value)
        | Expr::Not(value)
        | Expr::Length(value)
        | Expr::Count(value) => unary_size(value),
        Expr::Arithmetic { left, right, .. }
        | Expr::Compare { left, right, .. }
        | Expr::Logical { left, right, .. }
        | Expr::Coalesce { left, right } => binary_size(left, right),
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            let condition = expanded_expression_size(condition, substitutions, next_depth, limit)?;
            let when_true = expanded_expression_size(when_true, substitutions, next_depth, limit)?;
            let when_false =
                expanded_expression_size(when_false, substitutions, next_depth, limit)?;
            let total = 1usize
                .checked_add(condition)?
                .checked_add(when_true)?
                .checked_add(when_false)?;
            (total <= limit).then_some(total)
        }
        Expr::Literal(_) | Expr::EnumCase { .. } | Expr::TypedNull(_) | Expr::Modifier(_) => {
            Some(1)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogicalOp {
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ArithmeticOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompareOp {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Debug, Clone)]
pub(crate) struct Assignment {
    pub(crate) name: String,
    pub(crate) value: Expr,
}

#[derive(Debug, Clone)]
// Keep branches structured: flattening to guarded assignments would re-evaluate
// a condition after earlier assignments and change ordinary if/else semantics.
pub(crate) enum ActionStatement {
    Assignment(Assignment),
    /// `const name = expr;` — a binding that lives only for the duration of
    /// the action invocation. It is never written to app state.
    LocalBinding {
        name: String,
        value: Expr,
        ty: Option<AmeType>,
    },
    If {
        condition: Expr,
        then_branch: Vec<ActionStatement>,
        else_branch: Vec<ActionStatement>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct ComponentParameter {
    pub(crate) name: String,
    pub(crate) ty: AmeType,
    /// For `List<Record>` parameters, the record type name backing the list
    /// (used to scope `ForEach` row fields inside the component body).
    pub(crate) record_name: Option<String>,
    /// Optional default expression used when a call site omits this argument (#622).
    pub(crate) default: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AdaptiveGridOptions {
    pub(crate) min_item_width: u32,
    pub(crate) max_item_width: Option<u32>,
    pub(crate) max_columns: u32,
    pub(crate) spacing: Expr,
}

/// One declared slot of a component: a name and whether callers must supply it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ComponentSlot {
    pub(crate) name: String,
    pub(crate) required: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Component {
    pub(crate) parameters: Vec<ComponentParameter>,
    pub(crate) body: Widget,
    /// Declared slots in declaration order. A plain `slot` is the default
    /// `children` slot; `slot name` declares a named slot.
    pub(crate) slots: Vec<ComponentSlot>,
}

#[derive(Debug, Clone)]
pub(crate) struct ShortcutEditorCategory {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) groups: Vec<ShortcutEditorGroup>,
}

#[derive(Debug, Clone)]
pub(crate) struct ShortcutEditorGroup {
    pub(crate) title: String,
    pub(crate) bindings: Vec<ShortcutEditorBinding>,
}

#[derive(Debug, Clone)]
pub(crate) struct ShortcutEditorBinding {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) binding: String,
    pub(crate) record_action: String,
}

#[derive(Debug, Clone)]
pub(crate) struct PendingShortcutCapture {
    pub(crate) binding: String,
    pub(crate) binding_id: String,
    pub(crate) action: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShortcutBindingsFile {
    pub(crate) version: u32,
    pub(crate) bindings: std::collections::BTreeMap<String, String>,
}

/// Versioned JSON container for host-owned `List<Record>` bindings — Table
/// `column_widths`, Table `selection`, and any flat record list a host wants
/// to persist as app settings. Each entry is a flat object of Int, Float,
/// Bool, String, or null fields.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BoundListFile {
    pub(crate) version: u32,
    pub(crate) binding: String,
    pub(crate) entries: Vec<std::collections::BTreeMap<String, serde_json::Value>>,
}

/// One side of a `Diff` widget: a literal template or a runtime expression.
#[derive(Debug, Clone)]
pub(crate) enum DiffSource {
    Template(String),
    Expression(Expr),
}
