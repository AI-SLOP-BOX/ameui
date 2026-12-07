pub use super::*;

pub const MAX_RUNTIME_STRING_BYTES: usize = 1_048_576;

impl ExpressionError {
    pub fn new(kind: ExpressionErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ExpressionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ExpressionError {}

impl From<ExpressionError> for String {
    fn from(error: ExpressionError) -> Self {
        error.to_string()
    }
}

pub fn evaluate(expression: &Expr, states: &dyn StateLookup) -> Result<Value, ExpressionError> {
    match expression {
        Expr::Literal(value) => Ok(value.clone()),
        Expr::EnumCase { value, .. } => Ok(Value::String(value.clone())),
        Expr::TypedNull(_) => Ok(Value::Optional(None)),
        Expr::Variable(name) => states.get(name).cloned().ok_or_else(|| {
            ExpressionError::new(
                ExpressionErrorKind::UnknownName,
                format!("unknown state `{name}`"),
            )
        }),
        Expr::Modifier(key) => Ok(Value::Bool(states.modifier_pressed(*key))),
        Expr::Arithmetic { op, left, right } => {
            let (left, right) = (evaluate(left, states)?, evaluate(right, states)?);
            match (left, right) {
                (Value::Int(left), Value::Int(right)) => {
                    let value = match op {
                        ArithmeticOp::Add => left.checked_add(right),
                        ArithmeticOp::Subtract => left.checked_sub(right),
                        ArithmeticOp::Multiply => left.checked_mul(right),
                        ArithmeticOp::Divide => left.checked_div(right),
                        ArithmeticOp::Remainder => left.checked_rem(right),
                    }
                    .ok_or_else(|| {
                        ExpressionError::new(
                            ExpressionErrorKind::Numeric,
                            match op {
                                ArithmeticOp::Divide | ArithmeticOp::Remainder if right == 0 => {
                                    "integer division by zero"
                                }
                                _ => "integer arithmetic overflow",
                            },
                        )
                    })?;
                    Ok(Value::Int(value))
                }
                (Value::Float(left), Value::Float(right)) => {
                    if matches!(op, ArithmeticOp::Divide | ArithmeticOp::Remainder) && right == 0.0
                    {
                        return Err(ExpressionError::new(
                            ExpressionErrorKind::Numeric,
                            "floating-point division by zero",
                        ));
                    }
                    let value = match op {
                        ArithmeticOp::Add => left + right,
                        ArithmeticOp::Subtract => left - right,
                        ArithmeticOp::Multiply => left * right,
                        ArithmeticOp::Divide => left / right,
                        ArithmeticOp::Remainder => left % right,
                    };
                    value
                        .is_finite()
                        .then_some(Value::Float(value))
                        .ok_or_else(|| {
                            ExpressionError::new(
                                ExpressionErrorKind::Numeric,
                                "floating-point arithmetic produced a non-finite result",
                            )
                        })
                }
                (Value::String(mut left), Value::String(right))
                    if matches!(op, ArithmeticOp::Add) =>
                {
                    if left.len().saturating_add(right.len()) > MAX_RUNTIME_STRING_BYTES {
                        return Err(ExpressionError::new(
                            ExpressionErrorKind::Numeric,
                            "string expression exceeds the 1 MiB safety limit",
                        ));
                    }
                    left.push_str(&right);
                    Ok(Value::String(left))
                }
                _ => Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "arithmetic requires matching numeric types; `+` also joins Strings",
                )),
            }
        }
        Expr::Negate(value) => match evaluate(value, states)? {
            Value::Int(value) => value.checked_neg().map(Value::Int).ok_or_else(|| {
                ExpressionError::new(ExpressionErrorKind::Numeric, "integer negation overflow")
            }),
            Value::Float(value) => {
                let value = -value;
                value
                    .is_finite()
                    .then_some(Value::Float(value))
                    .ok_or_else(|| {
                        ExpressionError::new(
                            ExpressionErrorKind::Numeric,
                            "floating-point negation produced a non-finite result",
                        )
                    })
            }
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "unary `-` requires an Int or Float",
            )),
        },
        Expr::Compare { op, left, right } => {
            let left = evaluate(left, states)?;
            let right = evaluate(right, states)?;
            if matches!(left, Value::Optional(_)) || matches!(right, Value::Optional(_)) {
                if !matches!(op, CompareOp::Equal | CompareOp::NotEqual)
                    || !matches!(left, Value::Optional(_))
                    || !matches!(right, Value::Optional(_))
                {
                    return Err(ExpressionError::new(
                        ExpressionErrorKind::TypeMismatch,
                        "Optional values support only equality comparisons with another Optional",
                    ));
                }
                let equal = left == right;
                return Ok(Value::Bool(if matches!(op, CompareOp::Equal) {
                    equal
                } else {
                    !equal
                }));
            }
            let ordering = match (&left, &right) {
                (Value::Int(left), Value::Int(right)) => Some(left.cmp(right)),
                (Value::Float(left), Value::Float(right)) => left.partial_cmp(right),
                (Value::String(left), Value::String(right)) => Some(left.cmp(right)),
                (Value::Bool(left), Value::Bool(right)) => Some(left.cmp(right)),
                _ => {
                    return Err(ExpressionError::new(
                        ExpressionErrorKind::TypeMismatch,
                        "comparison requires values of the same scalar type",
                    ));
                }
            }
            .ok_or_else(|| {
                ExpressionError::new(
                    ExpressionErrorKind::Numeric,
                    "cannot compare non-finite floating-point values",
                )
            })?;
            let value = match op {
                CompareOp::Equal => ordering.is_eq(),
                CompareOp::NotEqual => !ordering.is_eq(),
                CompareOp::Less => ordering.is_lt(),
                CompareOp::LessEqual => !ordering.is_gt(),
                CompareOp::Greater => ordering.is_gt(),
                CompareOp::GreaterEqual => !ordering.is_lt(),
            };
            if matches!(left, Value::Bool(_))
                && !matches!(op, CompareOp::Equal | CompareOp::NotEqual)
            {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "Bool values support only `==` and `!=`",
                ));
            }
            Ok(Value::Bool(value))
        }
        Expr::Logical { op, left, right } => {
            let left = match evaluate(left, states)? {
                Value::Bool(value) => value,
                _ => {
                    return Err(ExpressionError::new(
                        ExpressionErrorKind::TypeMismatch,
                        "logical operators require Bool values",
                    ));
                }
            };
            // Preserve short-circuit semantics so an unused branch can contain
            // a safe, state-dependent expression that is not evaluated yet.
            let value = match (op, left) {
                (LogicalOp::And, false) => false,
                (LogicalOp::Or, true) => true,
                (LogicalOp::And, true) => match evaluate(right, states)? {
                    Value::Bool(value) => value,
                    _ => {
                        return Err(ExpressionError::new(
                            ExpressionErrorKind::TypeMismatch,
                            "logical operators require Bool values",
                        ));
                    }
                },
                (LogicalOp::Or, false) => match evaluate(right, states)? {
                    Value::Bool(value) => value,
                    _ => {
                        return Err(ExpressionError::new(
                            ExpressionErrorKind::TypeMismatch,
                            "logical operators require Bool values",
                        ));
                    }
                },
            };
            Ok(Value::Bool(value))
        }
        Expr::Not(value) => match evaluate(value, states)? {
            Value::Bool(value) => Ok(Value::Bool(!value)),
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "unary `!` requires a Bool",
            )),
        },
        Expr::Optionalize(value) => {
            let value = evaluate(value, states)?;
            let inner = match value {
                Value::Int(_) => ScalarType::Int,
                Value::Float(_) => ScalarType::Float,
                Value::Bool(_) => ScalarType::Bool,
                Value::String(_) => ScalarType::String,
                _ => {
                    return Err(ExpressionError::new(
                        ExpressionErrorKind::TypeMismatch,
                        "only scalar values can be converted to Optional",
                    ));
                }
            };
            Ok(optionalize(AmeType::Optional(inner), value))
        }
        Expr::Length(value) => match evaluate(value, states)? {
            Value::String(value) => i64::try_from(value.graphemes(true).count())
                .map(Value::Int)
                .map_err(|_| {
                    ExpressionError::new(
                        ExpressionErrorKind::Numeric,
                        "string is too long to count",
                    )
                }),
            Value::List(values) => i64::try_from(values.len()).map(Value::Int).map_err(|_| {
                ExpressionError::new(ExpressionErrorKind::Numeric, "list is too large to count")
            }),
            value => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                format!("Length requires String or List, got {}", value.type_name()),
            )),
        },
        Expr::Count(value) => match evaluate(value, states)? {
            Value::List(values) => i64::try_from(values.len()).map(Value::Int).map_err(|_| {
                ExpressionError::new(ExpressionErrorKind::Numeric, "list is too large to count")
            }),
            value => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                format!("Count requires a List, got {}", value.type_name()),
            )),
        },
        Expr::Coalesce { left, right } => match evaluate(left, states)? {
            Value::Optional(Some(value)) => Ok(*value),
            Value::Optional(None) => evaluate(right, states),
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "left side of `??` must be optional",
            )),
        },
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => match evaluate(condition, states)? {
            Value::Bool(true) => evaluate(when_true, states),
            Value::Bool(false) => evaluate(when_false, states),
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "conditional expression requires a Bool condition",
            )),
        },
    }
}

pub fn check_expression(
    expression: &Expr,
    types: &HashMap<String, AmeType>,
) -> Result<AmeType, ExpressionError> {
    match expression {
        Expr::Literal(Value::Int(_)) => Ok(AmeType::Int),
        Expr::EnumCase { enum_id, .. } => Ok(AmeType::Enum(*enum_id)),
        Expr::Literal(Value::Float(_)) => Ok(AmeType::Float),
        Expr::Literal(Value::Bool(_)) => Ok(AmeType::Bool),
        Expr::Literal(Value::String(_)) => Ok(AmeType::String),
        Expr::Literal(Value::Optional(Some(value))) => match AmeType::from_value(value) {
            Some(AmeType::Optional(inner)) => Ok(AmeType::Optional(inner)),
            Some(AmeType::Int) => Ok(AmeType::Optional(ScalarType::Int)),
            Some(AmeType::Float) => Ok(AmeType::Optional(ScalarType::Float)),
            Some(AmeType::Bool) => Ok(AmeType::Optional(ScalarType::Bool)),
            Some(AmeType::String) => Ok(AmeType::Optional(ScalarType::String)),
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "optional values must wrap a scalar",
            )),
        },
        Expr::Literal(Value::Optional(None)) => Ok(AmeType::Optional(ScalarType::String)),
        Expr::TypedNull(ty) => Ok(*ty),
        Expr::Literal(Value::List(_) | Value::Record(_)) => Err(ExpressionError::new(
            ExpressionErrorKind::TypeMismatch,
            "list and record literals are only valid for binding initializers",
        )),
        Expr::Variable(name) => types.get(name).copied().ok_or_else(|| {
            ExpressionError::new(
                ExpressionErrorKind::UnknownName,
                format!("unknown state `{name}`"),
            )
        }),
        Expr::Modifier(_) => Ok(AmeType::Bool),
        Expr::Optionalize(value) => {
            let value_type = check_expression(value, types)?;
            match value_type {
                AmeType::Int => Ok(AmeType::Optional(ScalarType::Int)),
                AmeType::Float => Ok(AmeType::Optional(ScalarType::Float)),
                AmeType::Bool => Ok(AmeType::Optional(ScalarType::Bool)),
                AmeType::String => Ok(AmeType::Optional(ScalarType::String)),
                _ => Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "only scalar values can be converted to Optional",
                )),
            }
        }
        Expr::Arithmetic { op, left, right } => {
            let left_type = check_expression(left, types)?;
            let right_type = check_expression(right, types)?;
            if left_type == right_type
                && (matches!(left_type, AmeType::Int | AmeType::Float)
                    || (matches!(op, ArithmeticOp::Add) && left_type == AmeType::String))
            {
                Ok(left_type)
            } else {
                Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "arithmetic requires matching numeric types; `+` also joins Strings",
                ))
            }
        }
        Expr::Negate(value) => {
            let value_type = check_expression(value, types)?;
            if matches!(value_type, AmeType::Int | AmeType::Float) {
                Ok(value_type)
            } else {
                Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "unary `-` requires an Int or Float",
                ))
            }
        }
        Expr::Compare { op, left, right } => {
            let left_type = check_expression(left, types)?;
            let right_type = check_expression(right, types)?;
            if left_type != right_type
                || !matches!(
                    left_type,
                    AmeType::Int
                        | AmeType::Float
                        | AmeType::Bool
                        | AmeType::String
                        | AmeType::Enum(_)
                        | AmeType::Optional(_)
                )
            {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "comparison requires values of the same scalar type",
                ));
            }
            if left_type == AmeType::Bool && !matches!(op, CompareOp::Equal | CompareOp::NotEqual) {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "Bool values support only `==` and `!=`",
                ));
            }
            if matches!(left_type, AmeType::Optional(_))
                && !matches!(op, CompareOp::Equal | CompareOp::NotEqual)
            {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "Optional values support only `==` and `!=`",
                ));
            }
            Ok(AmeType::Bool)
        }
        Expr::Logical { left, right, .. } => {
            let left_type = check_expression(left, types)?;
            let right_type = check_expression(right, types)?;
            if left_type == AmeType::Bool && right_type == AmeType::Bool {
                Ok(AmeType::Bool)
            } else {
                Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "logical operators require Bool expressions",
                ))
            }
        }
        Expr::Not(value) => {
            if check_expression(value, types)? == AmeType::Bool {
                Ok(AmeType::Bool)
            } else {
                Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "unary `!` requires a Bool",
                ))
            }
        }
        Expr::Length(value) => match check_expression(value, types)? {
            AmeType::String | AmeType::ListRecord => Ok(AmeType::Int),
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "Length requires a String or List",
            )),
        },
        Expr::Count(value) => match check_expression(value, types)? {
            AmeType::ListRecord => Ok(AmeType::Int),
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "Count requires a List",
            )),
        },
        Expr::Coalesce { left, right } => {
            let left_type = check_expression(left, types)?;
            let right_type = check_expression(right, types)?;
            match left_type {
                AmeType::Optional(ScalarType::Int) if right_type == AmeType::Int => Ok(right_type),
                AmeType::Optional(ScalarType::Float) if right_type == AmeType::Float => {
                    Ok(right_type)
                }
                AmeType::Optional(ScalarType::Bool) if right_type == AmeType::Bool => {
                    Ok(right_type)
                }
                AmeType::Optional(ScalarType::String) if right_type == AmeType::String => {
                    Ok(right_type)
                }
                _ => Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "`??` requires an optional value and a fallback of its wrapped type",
                )),
            }
        }
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            if check_expression(condition, types)? != AmeType::Bool {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "conditional expression requires a Bool condition",
                ));
            }
            let true_type = check_expression(when_true, types)?;
            let false_type = check_expression(when_false, types)?;
            if true_type == false_type {
                Ok(true_type)
            } else {
                Err(ExpressionError::new(
                    ExpressionErrorKind::TypeMismatch,
                    "conditional branches must have the same type",
                ))
            }
        }
    }
}

/// Checks a run of literal template text: `}}` is an escaped literal `}`
/// while any other `}` is an unmatched brace. Both the validator and the
/// runtime expander must agree on this (REQ-496).
pub(crate) fn validate_literal_braces(chunk: &str) -> Result<(), ExpressionError> {
    let mut remainder = chunk;
    while let Some(index) = remainder.find('}') {
        if remainder[index..].starts_with("}}") {
            remainder = &remainder[index + 2..];
        } else {
            return Err(ExpressionError::new(
                ExpressionErrorKind::Template,
                "template has an unmatched `}`",
            ));
        }
    }
    Ok(())
}

pub fn validate_template(
    template: &str,
    types: &HashMap<String, AmeType>,
) -> Result<(), ExpressionError> {
    let mut remainder = template;
    while let Some(start) = remainder.find('{') {
        validate_literal_braces(&remainder[..start])?;
        let after_open = &remainder[start + 1..];
        if after_open.starts_with('{') {
            // `{{` is a literal `{`, not the start of a placeholder.
            remainder = &after_open[1..];
            continue;
        }
        remainder = after_open;
        let Some(end) = remainder.find('}') else {
            return Err(ExpressionError::new(
                ExpressionErrorKind::Template,
                "template has an unclosed `{`",
            ));
        };
        let placeholder = remainder[..end].trim();
        let (name, format) = split_template_placeholder(placeholder);
        let (name, plural_argument) = split_plural_argument(name)?;
        if let Some(key) = name.strip_prefix("t.") {
            if format.is_some() {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::Template,
                    "format specifiers apply to state values, not translation keys",
                ));
            }
            if key.is_empty()
                || !key
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::Template,
                    "localized placeholders use `{t.key_name}`",
                ));
            }
            if let Some(argument) = plural_argument {
                let ty = types.get(argument).copied();
                let valid = match ty {
                    Some(AmeType::Int) | Some(AmeType::Float) => true,
                    Some(AmeType::Optional(ScalarType::Int | ScalarType::Float)) => true,
                    Some(_) | None => false,
                };
                if !valid {
                    return Err(ExpressionError::new(
                        ExpressionErrorKind::TypeMismatch,
                        format!("plural count `{argument}` must reference an Int or Float state"),
                    ));
                }
            }
            remainder = &remainder[end + 1..];
            continue;
        }
        if plural_argument.is_some() {
            return Err(ExpressionError::new(
                ExpressionErrorKind::Template,
                "plural selector applies to `{t.key}` placeholders only",
            ));
        }
        if !valid_state_path(name) {
            return Err(ExpressionError::new(
                ExpressionErrorKind::Template,
                format!("`{{{name}}}` is not a state reference"),
            ));
        }
        if !types.contains_key(name) {
            return Err(ExpressionError::new(
                ExpressionErrorKind::UnknownName,
                format!("unknown state `{name}` in template"),
            ));
        }
        if types.get(name) == Some(&AmeType::ListRecord) {
            return Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                format!("record/list `{name}` must be formatted through a scalar field"),
            ));
        }
        if let Some(format) = format {
            let ty = types.get(name).copied();
            let valid = match format {
                ".0f" | ".1f" | ".2f" | ".3f" | ".4f" | ".5f" | ".6f" => ty == Some(AmeType::Float),
                "02" | "03" | "04" | "05" | "06" | "08" | "09" | "," | "n" => {
                    ty == Some(AmeType::Int)
                }
                _ => false,
            };
            if !valid {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::Template,
                    format!(
                        "unsupported format `:{format}` for `{name}`; use `.1f`–`.6f` for Float, `02`–`09` for zero-padded Int, or `,` for grouped Int"
                    ),
                ));
            }
        }
        remainder = &remainder[end + 1..];
    }
    validate_literal_braces(remainder)?;
    Ok(())
}

pub fn valid_state_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .chars()
                    .all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
        })
}

pub fn validate_control_value_path(
    name: &str,
    expected: AmeType,
    control: &str,
    state_types: &HashMap<String, AmeType>,
    _bindings: &HashSet<String>,
) -> Result<(), ExpressionError> {
    if state_types.get(name) != Some(&expected) {
        return Err(ExpressionError::new(
            ExpressionErrorKind::Binding,
            format!(
                "{control} requires a {} value, got `{name}`",
                expected.name()
            ),
        ));
    }
    // Unified state model (REQ-181): two-way widgets may be driven by any
    // declared `state`/`bind` with the matching type. The app-level action
    // pattern (user-declared action updating `state`) is the idiomatic way
    // to mutate local state; the runtime's `__ame_binding_update_<name>`
    // bridge still binds only host-owned `bind` values.
    if state_types.contains_key(name) || name.contains('.') {
        return Ok(());
    }
    Err(ExpressionError::new(
        ExpressionErrorKind::Binding,
        format!(
            "{control} requires a declared `state`/`bind` of matching type, or a field in ForEach, got `{name}`"
        ),
    ))
}

pub fn validate_numeric_control_value_path(
    name: &str,
    control: &str,
    state_types: &HashMap<String, AmeType>,
    _bindings: &HashSet<String>,
) -> Result<(), ExpressionError> {
    if !matches!(state_types.get(name), Some(AmeType::Float | AmeType::Int)) {
        return Err(ExpressionError::new(
            ExpressionErrorKind::Binding,
            format!("{control} requires a Float or Int value, got `{name}`"),
        ));
    }
    if state_types.contains_key(name) || name.contains('.') {
        return Ok(());
    }
    Err(ExpressionError::new(
        ExpressionErrorKind::Binding,
        format!(
            "{control} requires a declared `state`/`bind` of matching type, or a field in ForEach, got `{name}`"
        ),
    ))
}

pub fn render_template(
    template: &str,
    states: &dyn StateLookup,
) -> Result<String, ExpressionError> {
    render_template_depth(template, states, 0)
}
