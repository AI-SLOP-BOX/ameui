use super::*;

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
        if let Some(stripped) = after_open.strip_prefix('{') {
            // `{{` is a literal `{`, not the start of a placeholder.
            remainder = stripped;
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
        if matches!(
            types.get(name),
            Some(AmeType::ListRecord | AmeType::Record(_))
        ) {
            return Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                format!("record/list `{name}` must be formatted through a scalar field"),
            ));
        }
        if let Some(format) = format {
            let ty = types.get(name).copied();
            let valid = match format {
                ".0f" | ".1f" | ".2f" | ".3f" | ".4f" | ".5f" | ".6f" => ty == Some(AmeType::Float),
                "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "," | "n" => {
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
