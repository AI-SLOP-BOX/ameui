use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EnumExpr<T> {
    Literal(T),
    Conditional {
        condition: Expr,
        when_true: Box<EnumExpr<T>>,
        when_false: Box<EnumExpr<T>>,
    },
}

impl<T: Copy> EnumExpr<T> {
    pub(crate) fn check(
        &self,
        types: &HashMap<String, AmeType>,
        label: &str,
    ) -> Result<(), String> {
        match self {
            Self::Literal(_) => Ok(()),
            Self::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if check_expression(condition, types).map_err(|e| e.message)? != AmeType::Bool {
                    return Err(format!("{label} condition must have type Bool"));
                }
                when_true.check(types, label)?;
                when_false.check(types, label)
            }
        }
    }

    pub(crate) fn evaluate(&self, states: &dyn StateLookup, label: &str) -> Result<T, String> {
        match self {
            Self::Literal(value) => Ok(*value),
            Self::Conditional {
                condition,
                when_true,
                when_false,
            } => match evaluate(condition, states).map_err(|e| e.message)? {
                Value::Bool(true) => when_true.evaluate(states, label),
                Value::Bool(false) => when_false.evaluate(states, label),
                _ => Err(format!("{label} condition must evaluate to Bool")),
            },
        }
    }
}
