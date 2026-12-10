use std::collections::BTreeMap;
use std::fmt;

/// Type of a component argument; `Record`/`List` are the REQ-173 composites.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgType {
    String,
    Int,
    Float,
    Bool,
    /// Named user `record`, e.g. `Record("User")`.
    Record(String),
    List(Box<ArgType>),
    Any,
}

impl ArgType {
    /// Whether an actual argument of type `actual` satisfies this declaration.
    pub fn accepts(&self, actual: &ArgType) -> bool {
        match (self, actual) {
            (ArgType::Any, _) => true,
            (ArgType::Record(a), ArgType::Record(b)) => a == b,
            (ArgType::List(a), ArgType::List(b)) => a.accepts(b),
            (a, b) => a == b,
        }
    }
}

impl fmt::Display for ArgType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArgType::String => f.write_str("String"),
            ArgType::Int => f.write_str("Int"),
            ArgType::Float => f.write_str("Float"),
            ArgType::Bool => f.write_str("Bool"),
            ArgType::Record(name) => write!(f, "Record({name})"),
            ArgType::List(elem) => write!(f, "List<{elem}>"),
            ArgType::Any => f.write_str("Any"),
        }
    }
}

/// One declared argument of a composite component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgDef {
    pub name: String,
    pub ty: ArgType,
    /// Source text of the default expression; `None` means required.
    pub default: Option<String>,
}

impl ArgDef {
    pub fn required(name: impl Into<String>, ty: ArgType) -> Self {
        Self {
            name: name.into(),
            ty,
            default: None,
        }
    }

    pub fn optional(name: impl Into<String>, ty: ArgType, default: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ty,
            default: Some(default.into()),
        }
    }

    pub fn is_required(&self) -> bool {
        self.default.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgDiagnosticKind {
    EmptyName,
    DuplicateArg,
    MissingRequired,
    UnknownArg,
    TypeMismatch,
}

/// A single argument diagnostic. `position` is the declaration index for
/// declaration/missing errors, or the sorted supply index for the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgDiagnostic {
    pub name: String,
    pub kind: ArgDiagnosticKind,
    pub position: usize,
    /// Extra context (e.g. `"expected String, found Int"`); empty when unused.
    pub detail: String,
}

impl ArgDiagnostic {
    pub fn new(
        name: impl Into<String>,
        kind: ArgDiagnosticKind,
        position: usize,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            kind,
            position,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for ArgDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "argument {:?} '{}' (index {}): {}",
            self.kind, self.name, self.position, self.detail
        )
    }
}

impl std::error::Error for ArgDiagnostic {}

/// Where an effective argument value came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgSource {
    Supplied,
    /// Bound to this default expression after omission.
    Default(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedArg {
    pub name: String,
    pub ty: ArgType,
    pub source: ArgSource,
}

/// Result of a successful resolve, in declaration order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedArgs {
    entries: Vec<ResolvedArg>,
}

impl ResolvedArgs {
    pub fn entries(&self) -> &[ResolvedArg] {
        &self.entries
    }

    pub fn get(&self, name: &str) -> Option<&ResolvedArg> {
        self.entries.iter().find(|arg| arg.name == name)
    }

    pub fn effective_type(&self, name: &str) -> Option<&ArgType> {
        self.get(name).map(|arg| &arg.ty)
    }

    pub fn defaulted(&self) -> impl Iterator<Item = (&str, &str)> + '_ {
        self.entries.iter().filter_map(|arg| match &arg.source {
            ArgSource::Default(expr) => Some((arg.name.as_str(), expr.as_str())),
            ArgSource::Supplied => None,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Declaration of a reusable component's typed arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentSignature {
    pub name: String,
    pub args: Vec<ArgDef>,
}

impl ComponentSignature {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            args: Vec::new(),
        }
    }

    pub fn with_arg(mut self, arg: ArgDef) -> Self {
        self.args.push(arg);
        self
    }

    pub fn arg(&self, name: &str) -> Option<&ArgDef> {
        self.args.iter().find(|arg| arg.name == name)
    }

    /// Check the declaration itself: names must be non-empty and unique.
    pub fn validate_declaration(&self) -> Result<(), Vec<ArgDiagnostic>> {
        let mut errors = Vec::new();
        for (i, arg) in self.args.iter().enumerate() {
            if arg.name.is_empty() {
                errors.push(ArgDiagnostic::new("", ArgDiagnosticKind::EmptyName, i, ""));
            }
            if self.args[..i].iter().any(|prev| prev.name == arg.name) {
                errors.push(ArgDiagnostic::new(
                    &arg.name,
                    ArgDiagnosticKind::DuplicateArg,
                    i,
                    "",
                ));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Type-check supplies and apply defaults for omitted optional args.
    /// Diagnostics are stable: declaration errors, then unknown/mismatches in
    /// supply order (sorted by name), then missing required args in order.
    pub fn resolve(
        &self,
        supplied: &BTreeMap<String, ArgType>,
    ) -> Result<ResolvedArgs, Vec<ArgDiagnostic>> {
        let mut errors = self.validate_declaration().err().unwrap_or_default();
        for (i, (name, actual)) in supplied.iter().enumerate() {
            match self.arg(name) {
                None => errors.push(ArgDiagnostic::new(
                    name,
                    ArgDiagnosticKind::UnknownArg,
                    i,
                    "",
                )),
                Some(def) if !def.ty.accepts(actual) => errors.push(ArgDiagnostic::new(
                    name,
                    ArgDiagnosticKind::TypeMismatch,
                    i,
                    format!("expected {}, found {}", def.ty, actual),
                )),
                Some(_) => {}
            }
        }
        for (i, def) in self.args.iter().enumerate() {
            if def.is_required() && !supplied.contains_key(&def.name) {
                errors.push(ArgDiagnostic::new(
                    &def.name,
                    ArgDiagnosticKind::MissingRequired,
                    i,
                    "",
                ));
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let entries = self
            .args
            .iter()
            .map(|def| {
                let source = match supplied.get(&def.name) {
                    Some(_) => ArgSource::Supplied,
                    None => ArgSource::Default(def.default.clone().expect("optional has default")),
                };
                ResolvedArg {
                    name: def.name.clone(),
                    ty: def.ty.clone(),
                    source,
                }
            })
            .collect();
        Ok(ResolvedArgs { entries })
    }
}

/// Signature of a host action. `payload: None` is a wildcard "void" action
/// that ignores any payload a widget injects (REQ-182).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionSignature {
    pub payload: Option<ArgType>,
}

impl ActionSignature {
    pub fn wildcard() -> Self {
        Self { payload: None }
    }

    pub fn expecting(ty: ArgType) -> Self {
        Self { payload: Some(ty) }
    }

    pub fn accepts(&self, payload: Option<&ArgType>) -> bool {
        match (self.payload.as_ref(), payload) {
            (None, _) => true,
            (Some(expected), Some(actual)) => expected.accepts(actual),
            (Some(_), None) => false,
        }
    }
}

/// Shape descriptor for an action-body statement (no expression AST / runtime).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionControl {
    /// State assignment: `name = expr;` or `name += expr;`.
    Assign(String),
    /// Action-local `const` binding (REQ-174).
    Local(String),
    /// `if`/`else` chain with this many branches (REQ-174).
    IfElse(usize),
    /// `for item in collection (key: ...)` loop (REQ-184).
    ForIn(String, String, Option<String>),
}

/// How a front-end treats statement terminators (REQ-175).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemicolonPolicy {
    Required,
    Optional,
    AutoInsert,
}

impl SemicolonPolicy {
    /// Whether a statement with/without a terminator is acceptable.
    pub fn accepts(&self, terminated: bool, followed_by_stmt: bool) -> bool {
        match self {
            Self::Required => terminated,
            Self::Optional => true,
            Self::AutoInsert => terminated || !followed_by_stmt,
        }
    }
}
