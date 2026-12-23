pub use super::*;

pub const MAX_RUNTIME_STRING_BYTES: usize = 1_048_576;
pub const DEFAULT_EVAL_BUDGET: usize = 10_000;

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
    let mut budget = DEFAULT_EVAL_BUDGET;
    evaluate_with_budget(expression, states, &mut budget)
}

/// Evaluates `expression` with an explicit operation budget to prevent
/// runaway or deeply nested expressions from hanging the UI thread.
pub fn evaluate_with_budget(
    expression: &Expr,
    states: &dyn StateLookup,
    budget: &mut usize,
) -> Result<Value, ExpressionError> {
    if *budget == 0 {
        return Err(ExpressionError::new(
            ExpressionErrorKind::BudgetExceeded,
            "expression evaluation budget exceeded",
        ));
    }
    *budget -= 1;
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
            let (left, right) = (
                evaluate_with_budget(left, states, budget)?,
                evaluate_with_budget(right, states, budget)?,
            );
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
        Expr::Negate(value) => match evaluate_with_budget(value, states, budget)? {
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
            let left = evaluate_with_budget(left, states, budget)?;
            let right = evaluate_with_budget(right, states, budget)?;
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
            let left = match evaluate_with_budget(left, states, budget)? {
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
                (LogicalOp::And, true) => match evaluate_with_budget(right, states, budget)? {
                    Value::Bool(value) => value,
                    _ => {
                        return Err(ExpressionError::new(
                            ExpressionErrorKind::TypeMismatch,
                            "logical operators require Bool values",
                        ));
                    }
                },
                (LogicalOp::Or, false) => match evaluate_with_budget(right, states, budget)? {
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
        Expr::Not(value) => match evaluate_with_budget(value, states, budget)? {
            Value::Bool(value) => Ok(Value::Bool(!value)),
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "unary `!` requires a Bool",
            )),
        },
        Expr::Optionalize(value) => {
            let value = evaluate_with_budget(value, states, budget)?;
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
        Expr::Length(value) => match evaluate_with_budget(value, states, budget)? {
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
        Expr::Count(value) => match evaluate_with_budget(value, states, budget)? {
            Value::List(values) => i64::try_from(values.len()).map(Value::Int).map_err(|_| {
                ExpressionError::new(ExpressionErrorKind::Numeric, "list is too large to count")
            }),
            value => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                format!("Count requires a List, got {}", value.type_name()),
            )),
        },
        Expr::Coalesce { left, right } => match evaluate_with_budget(left, states, budget)? {
            Value::Optional(Some(value)) => Ok(*value),
            Value::Optional(None) => evaluate_with_budget(right, states, budget),
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "left side of `??` must be optional",
            )),
        },
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => match evaluate_with_budget(condition, states, budget)? {
            Value::Bool(true) => evaluate_with_budget(when_true, states, budget),
            Value::Bool(false) => evaluate_with_budget(when_false, states, budget),
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::TypeMismatch,
                "conditional expression requires a Bool condition",
            )),
        },
    }
}

#[path = "typecheck_and_templates.rs"]
mod typecheck_and_templates;
pub use typecheck_and_templates::*;
