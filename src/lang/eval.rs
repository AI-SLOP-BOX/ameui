use super::*;

/// Category for failures produced while evaluating or checking an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpressionErrorKind {
    /// A state or binding name could not be resolved.
    UnknownName,
    /// The expression uses incompatible operand or value types.
    TypeMismatch,
    /// Arithmetic overflowed or produced an unsupported numeric value.
    Numeric,
    /// A template contains malformed braces or invalid references.
    Template,
    /// A control references a binding with an unsupported declaration.
    Binding,
    /// Expression evaluation exceeded the per-evaluation operation budget.
    BudgetExceeded,
}

/// Structured error shared by the expression evaluator, type checker, and templates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpressionError {
    pub kind: ExpressionErrorKind,
    pub message: String,
}

#[path = "eval/part01.rs"]
mod part01;
pub use part01::*;
#[path = "eval/part02.rs"]
mod part02;
pub use part02::*;
