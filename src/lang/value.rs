use super::*;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
    Optional(Option<Box<Value>>),
    List(Vec<Value>),
    Record(BTreeMap<String, Value>),
}

pub(crate) fn value_at_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for segment in path.split('.') {
        let Value::Record(fields) = current else {
            return None;
        };
        current = fields.get(segment)?;
    }
    Some(current)
}

pub(crate) fn record_field_at_path<'a>(
    mut fields: &'a BTreeMap<String, Value>,
    path: &str,
) -> Option<&'a Value> {
    let mut segments = path.split('.').peekable();
    while let Some(segment) = segments.next() {
        let value = fields.get(segment)?;
        if segments.peek().is_none() {
            return Some(value);
        }
        let Value::Record(nested) = value else {
            return None;
        };
        fields = nested;
    }
    None
}

pub(crate) fn set_value_at_path(value: &mut Value, path: &str, replacement: Value) -> bool {
    let mut segments = path.split('.').peekable();
    let mut current = value;
    while let Some(segment) = segments.next() {
        let Value::Record(fields) = current else {
            return false;
        };
        let Some(field) = fields.get_mut(segment) else {
            return false;
        };
        if segments.peek().is_none() {
            *field = replacement;
            return true;
        }
        current = field;
    }
    false
}

pub(crate) fn map_value_path<'a>(
    values: &'a HashMap<String, Value>,
    name: &str,
) -> Option<&'a Value> {
    values.get(name).or_else(|| {
        let (root, path) = name.split_once('.')?;
        value_at_path(values.get(root)?, path)
    })
}

/// Best-effort heap estimate of one `Value` in bytes for retention budgeting.
/// The number is an upper heuristic, not an allocator-accurate accounting:
/// enough to guide undo snapshot eviction without needing layout introspection.
pub(crate) fn value_estimated_bytes(value: &Value) -> usize {
    match value {
        Value::Int(_) | Value::Float(_) | Value::Bool(_) => 16,
        Value::String(text) => 24_usize.saturating_add(text.len()),
        Value::Optional(Some(inner)) => 8_usize.saturating_add(value_estimated_bytes(inner)),
        Value::Optional(None) => 8,
        Value::List(items) => items
            .iter()
            .fold(24_usize.saturating_add(items.len() * 16), |acc, item| {
                acc.saturating_add(value_estimated_bytes(item))
            }),
        Value::Record(fields) => fields.iter().fold(
            24_usize.saturating_add(fields.len() * 16),
            |acc, (key, value)| {
                acc.saturating_add(key.len().saturating_add(value_estimated_bytes(value)))
            },
        ),
    }
}

/// Estimated bytes of one undo snapshot (the bound to `undoable bind`ings).
/// The slice-like argument type is required signature-wise: UndoHistory
/// expects a plain `fn(&T) -> usize` over `T = Vec<(String, Value)>`.
#[allow(clippy::ptr_arg)]
pub(crate) fn undoable_snapshot_estimated_bytes(snapshot: &Vec<(String, Value)>) -> usize {
    snapshot.iter().fold(64_usize, |acc, (name, value)| {
        acc.saturating_add(name.len())
            .saturating_add(value_estimated_bytes(value))
            .saturating_add(32)
    })
}

impl Value {
    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Self::Int(_) => "Int",
            Self::Float(_) => "Float",
            Self::Bool(_) => "Bool",
            Self::String(_) => "String",
            Self::Optional(_) => "Optional",
            Self::List(_) => "List",
            Self::Record(_) => "Record",
        }
    }

    pub(crate) fn display(&self) -> String {
        match self {
            Self::Int(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Bool(value) => value.to_string(),
            Self::String(value) => value.clone(),
            Self::Optional(Some(value)) => value.display(),
            Self::Optional(None) => String::new(),
            Self::List(_) => "<list>".to_owned(),
            Self::Record(_) => "<record>".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScalarType {
    Int,
    Float,
    Bool,
    String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AmeType {
    Int,
    Float,
    Bool,
    String,
    /// Component-parameter-only type: the argument names an app or host
    /// action, and the component body wires it to buttons, fields and
    /// other action-taking widgets (REQ-632). `Action` is not a runtime
    /// value — it never appears as a state or constant type.
    Action,
    Enum(u32),
    Optional(ScalarType),
    Record(u32),
    ListRecord,
}

pub(crate) fn record_schema_key(id: u32) -> String {
    format!("\0{id}")
}

pub(crate) fn collect_record_paths_for(
    prefix: &str,
    ty: AmeType,
    records: &HashMap<String, HashMap<String, AmeType>>,
    output: &mut HashMap<String, AmeType>,
) {
    let AmeType::Record(record_id) = ty else {
        return;
    };
    let Some(fields) = records.get(&record_schema_key(record_id)) else {
        return;
    };
    for (field, field_type) in fields {
        let path = format!("{prefix}.{field}");
        output.insert(path.clone(), *field_type);
        collect_record_paths_for(&path, *field_type, records, output);
    }
}

impl AmeType {
    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        Some(match value {
            Value::Int(_) => Self::Int,
            Value::Float(_) => Self::Float,
            Value::Bool(_) => Self::Bool,
            Value::String(_) => Self::String,
            Value::Optional(Some(value)) => match Self::from_value(value)? {
                Self::Int => Self::Optional(ScalarType::Int),
                Self::Float => Self::Optional(ScalarType::Float),
                Self::Bool => Self::Optional(ScalarType::Bool),
                Self::String
                | Self::Action
                | Self::Enum(_)
                | Self::Optional(_)
                | Self::Record(_)
                | Self::ListRecord => return None,
            },
            Value::Optional(None) => return None,
            Value::List(_) | Value::Record(_) => Self::ListRecord,
        })
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "Int" => Some(Self::Int),
            "Float" => Some(Self::Float),
            "Bool" => Some(Self::Bool),
            "String" => Some(Self::String),
            "Int?" => Some(Self::Optional(ScalarType::Int)),
            "Float?" => Some(Self::Optional(ScalarType::Float)),
            "Bool?" => Some(Self::Optional(ScalarType::Bool)),
            "String?" => Some(Self::Optional(ScalarType::String)),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Int => "Int",
            Self::Float => "Float",
            Self::Bool => "Bool",
            Self::String => "String",
            Self::Action => "Action",
            Self::Enum(_) => "enum",
            Self::Optional(ScalarType::Int) => "Int?",
            Self::Optional(ScalarType::Float) => "Float?",
            Self::Optional(ScalarType::Bool) => "Bool?",
            Self::Optional(ScalarType::String) => "String?",
            Self::Record(_) => "Record",
            Self::ListRecord => "List<Record>",
        }
    }
}

pub(crate) fn value_matches_type(
    expected: &AmeType,
    item_record: Option<&str>,
    value: &Value,
    records: &HashMap<String, HashMap<String, AmeType>>,
    enum_variants: &HashMap<u32, HashSet<String>>,
) -> bool {
    match (expected, value) {
        (AmeType::Int, Value::Int(_))
        | (AmeType::Bool, Value::Bool(_))
        | (AmeType::String, Value::String(_)) => true,
        (AmeType::Enum(enum_id), Value::String(case)) => enum_variants
            .get(enum_id)
            .is_some_and(|variants| variants.contains(case)),
        (AmeType::Float, Value::Float(value)) => value.is_finite(),
        (AmeType::Optional(_), Value::Optional(None)) => true,
        (AmeType::Optional(inner), Value::Optional(Some(value))) => scalar_matches(*inner, value),
        (AmeType::Optional(inner), value) => scalar_matches(*inner, value),
        (AmeType::Record(record_id), Value::Record(values)) => records
            .get(&record_schema_key(*record_id))
            .is_some_and(|fields| {
                values.len() == fields.len()
                    && fields.iter().all(|(name, ty)| {
                        values.get(name).is_some_and(|value| {
                            value_matches_type(ty, None, value, records, enum_variants)
                        })
                    })
            }),
        (AmeType::ListRecord, Value::List(items)) => {
            let Some(record_name) = item_record else {
                return false;
            };
            let Some(fields) = records.get(record_name) else {
                return false;
            };
            items.iter().all(|item| {
                let Value::Record(values) = item else {
                    return false;
                };
                values.len() == fields.len()
                    && fields.iter().all(|(name, ty)| {
                        values.get(name).is_some_and(|value| {
                            value_matches_type(ty, None, value, records, enum_variants)
                        })
                    })
            })
        }
        _ => false,
    }
}

pub(crate) fn scalar_matches(expected: ScalarType, value: &Value) -> bool {
    match (expected, value) {
        (ScalarType::Int, Value::Int(_))
        | (ScalarType::Bool, Value::Bool(_))
        | (ScalarType::String, Value::String(_)) => true,
        (ScalarType::Float, Value::Float(value)) => value.is_finite(),
        _ => false,
    }
}

pub(crate) fn contains_non_finite_float(value: &Value) -> bool {
    match value {
        Value::Float(value) => !value.is_finite(),
        Value::Optional(Some(value)) => contains_non_finite_float(value),
        Value::List(items) => items.iter().any(contains_non_finite_float),
        Value::Record(fields) => fields.values().any(contains_non_finite_float),
        _ => false,
    }
}

pub(crate) fn optionalize(expected: AmeType, value: Value) -> Value {
    if let AmeType::Optional(inner) = expected {
        match value {
            Value::Optional(None) => Value::Optional(None),
            Value::Optional(Some(value)) => Value::Optional(Some(value)),
            value if scalar_matches(inner, &value) => Value::Optional(Some(Box::new(value))),
            value => value,
        }
    } else {
        value
    }
}

pub(crate) fn normalize_binding_numbers(
    expected: AmeType,
    item_record: Option<&str>,
    value: Value,
    records: &HashMap<String, HashMap<String, AmeType>>,
) -> Value {
    match (expected, value) {
        (AmeType::Float, Value::Int(value)) if value.unsigned_abs() <= 9_007_199_254_740_991 => {
            Value::Float(value as f64)
        }
        (AmeType::Optional(ScalarType::Float), Value::Int(value))
            if value.unsigned_abs() <= 9_007_199_254_740_991 =>
        {
            Value::Optional(Some(Box::new(Value::Float(value as f64))))
        }
        (AmeType::Optional(ScalarType::Float), Value::Optional(Some(value))) => match *value {
            Value::Int(value) if value.unsigned_abs() <= 9_007_199_254_740_991 => {
                Value::Optional(Some(Box::new(Value::Float(value as f64))))
            }
            value => Value::Optional(Some(Box::new(value))),
        },
        (AmeType::Record(record_id), Value::Record(fields)) => {
            let field_types = records.get(&record_schema_key(record_id));
            Value::Record(
                fields
                    .into_iter()
                    .map(|(name, value)| {
                        let value = match field_types.and_then(|types| types.get(&name)).copied() {
                            Some(ty) => normalize_binding_numbers(ty, None, value, records),
                            None => value,
                        };
                        (name, value)
                    })
                    .collect(),
            )
        }
        (AmeType::ListRecord, Value::List(items)) => {
            let field_types = item_record.and_then(|name| records.get(name));
            Value::List(
                items
                    .into_iter()
                    .map(|item| match item {
                        Value::Record(fields) => Value::Record(
                            fields
                                .into_iter()
                                .map(|(name, value)| {
                                    let value = match field_types
                                        .and_then(|types| types.get(&name))
                                        .copied()
                                    {
                                        Some(ty) => {
                                            normalize_binding_numbers(ty, None, value, records)
                                        }
                                        None => value,
                                    };
                                    (name, value)
                                })
                                .collect(),
                        ),
                        item => item,
                    })
                    .collect(),
            )
        }
        (_, value) => value,
    }
}

pub(crate) fn is_null_literal(expression: &Expr) -> bool {
    matches!(
        expression,
        Expr::Literal(Value::Optional(None)) | Expr::TypedNull(_)
    )
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Literal(Value),
    EnumCase {
        enum_id: u32,
        value: String,
    },
    TypedNull(AmeType),
    Variable(String),
    Modifier(ModifierKey),
    Optionalize(Box<Expr>),
    Arithmetic {
        op: ArithmeticOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Negate(Box<Expr>),
    Compare {
        op: CompareOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Logical {
        op: LogicalOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Not(Box<Expr>),
    Length(Box<Expr>),
    Count(Box<Expr>),
    Coalesce {
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Conditional {
        condition: Box<Expr>,
        when_true: Box<Expr>,
        when_false: Box<Expr>,
    },
}

/// Keep recursive type checking and evaluation bounded even for flat operator
/// chains, which do not consume the parser's syntactic nesting counter.
pub(crate) fn expression_within_limits(expression: &Expr) -> bool {
    const MAX_NODES: usize = 32_768;
    const MAX_DEPTH: usize = 128;
    let mut pending = vec![(expression, 1usize)];
    let mut visited = 0usize;
    while let Some((current, depth)) = pending.pop() {
        visited += 1;
        if visited > MAX_NODES || depth > MAX_DEPTH {
            return false;
        }
        match current {
            Expr::Optionalize(value)
            | Expr::Negate(value)
            | Expr::Not(value)
            | Expr::Length(value)
            | Expr::Count(value) => pending.push((value, depth + 1)),
            Expr::Arithmetic { left, right, .. }
            | Expr::Compare { left, right, .. }
            | Expr::Logical { left, right, .. }
            | Expr::Coalesce { left, right } => {
                pending.push((left, depth + 1));
                pending.push((right, depth + 1));
            }
            Expr::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                pending.push((condition, depth + 1));
                pending.push((when_true, depth + 1));
                pending.push((when_false, depth + 1));
            }
            Expr::Literal(_)
            | Expr::EnumCase { .. }
            | Expr::TypedNull(_)
            | Expr::Variable(_)
            | Expr::Modifier(_) => {}
        }
    }
    true
}

/// Structural constant analysis for expressions. A constant expression is one
/// whose value is independent of every observable input: it mentions no
/// variables, records, modifiers, or equivalents. Literals, enum cases, and
/// typed nulls are constant; operators fold their subtrees recursively.
///
/// Used by lowering to drop provably-dead `If` branches at compile time
/// (REQ-204 constant folding and the shared lowering pass). Anything
/// reading application state or host input is NOT constant and must stay an
/// ordinary `View::If`; do not relax this rule without new evidence.
pub(crate) fn expression_is_constant(expression: &Expr) -> bool {
    match expression {
        Expr::Literal(_) | Expr::EnumCase { .. } | Expr::TypedNull(_) => true,
        Expr::Variable(_) | Expr::Modifier(_) => false,
        Expr::Optionalize(value)
        | Expr::Negate(value)
        | Expr::Not(value)
        | Expr::Length(value)
        | Expr::Count(value) => expression_is_constant(value),
        Expr::Arithmetic { left, right, .. }
        | Expr::Compare { left, right, .. }
        | Expr::Logical { left, right, .. }
        | Expr::Coalesce { left, right } => {
            expression_is_constant(left) && expression_is_constant(right)
        }
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            expression_is_constant(condition)
                && expression_is_constant(when_true)
                && expression_is_constant(when_false)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ModifierKey {
    Shift,
    Control,
    Alt,
    Super,
}
/// Serializes a language value into JSON, mirroring the wire encoding the
/// host uses elsewhere. `Optional(None)` becomes `null`; everything else is
/// lossless for structural validation. Non-finite floats collapse to `null`
/// because JSON cannot carry them.
pub(crate) fn value_to_json(value: &Value) -> serde_json::Value {
    match value {
        Value::Int(value) => serde_json::json!(value),
        Value::Float(value) => {
            if value.is_finite() {
                serde_json::json!(value)
            } else {
                serde_json::Value::Null
            }
        }
        Value::Bool(value) => serde_json::Value::Bool(*value),
        Value::String(value) => serde_json::Value::String(value.clone()),
        Value::Optional(Some(inner)) => value_to_json(inner),
        Value::Optional(None) => serde_json::Value::Null,
        Value::List(items) => serde_json::Value::Array(items.iter().map(value_to_json).collect()),
        Value::Record(fields) => serde_json::Value::Object(
            fields
                .iter()
                .map(|(name, value)| (name.clone(), value_to_json(value)))
                .collect(),
        ),
    }
}
