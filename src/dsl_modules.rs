//! REQ-172..184 — pure, `std`-only data model for the `.ame` DSL front-end.
//!
//! Not a parser: no `View`, events, paint or file I/O. It models canonical
//! module paths and a cycle-rejecting import graph (REQ-172), typed component
//! args including `Record`/`List<T>` with defaults (REQ-173), action payload
//! signatures (REQ-182), small control/delimiter descriptors (REQ-174/175/184)
//! and text templates with escaped delimiters and verbatim values (REQ-183).
//! Pins cover cycle rejection with a reason, arg resolution and template
//! substitution. See the residual note at the bottom of the file.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

// --- module paths and relative imports (REQ-172) ----------------------------

/// A canonical module path: relative, `/`-separated, ending in `.ame`, with no
/// `.`/`..` segments (those are collapsed by [`resolve_import`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModulePath(String);

/// A malformed path or import specifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathError(pub String);
impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for PathError {}

fn validate_spec(spec: &str) -> Result<Vec<&str>, PathError> {
    if spec.is_empty() {
        return Err(PathError("empty import path".into()));
    }
    if spec.starts_with('/') || spec.starts_with('\\') || spec.contains('\\') {
        return Err(PathError(format!("`{spec}` must be relative, using '/'")));
    }
    if !spec.ends_with(".ame") {
        return Err(PathError(format!("`{spec}` must end with .ame")));
    }
    let segments: Vec<&str> = spec.split('/').collect();
    if segments.iter().any(|seg| seg.is_empty()) {
        return Err(PathError(format!("`{spec}` has an empty segment")));
    }
    Ok(segments)
}

impl ModulePath {
    /// Build a canonical path; unlike a specifier it may not contain `.`/`..`.
    pub fn new(raw: &str) -> Result<Self, PathError> {
        let segments = validate_spec(raw)?;
        if segments.iter().any(|seg| matches!(*seg, "." | "..")) {
            return Err(PathError(format!("`{raw}` is not canonical")));
        }
        Ok(Self(segments.join("/")))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn parent(&self) -> Option<&str> {
        self.0.rsplit_once('/').map(|(p, _)| p)
    }
    pub fn name(&self) -> &str {
        self.0.rsplit_once('/').map(|(_, n)| n).unwrap_or(&self.0)
    }
}
impl fmt::Display for ModulePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Resolve an import specifier (`"./header.ame"`, `"../theme.ame"`, or a bare
/// `"row.ame"`) relative to its importer. Escaping the root is an error.
pub fn resolve_import(importer: &ModulePath, spec: &str) -> Result<ModulePath, PathError> {
    let segments = validate_spec(spec)?;
    let mut out: Vec<&str> = match importer.parent() {
        Some(parent) => parent.split('/').collect(),
        None => Vec::new(),
    };
    for segment in segments {
        match segment {
            "." => {}
            ".." => {
                if out.pop().is_none() {
                    return Err(PathError(format!("`{spec}` escapes the root")));
                }
            }
            other => out.push(other),
        }
    }
    if out.is_empty() {
        return Err(PathError(format!("`{spec}` resolves to the root")));
    }
    ModulePath::new(&out.join("/"))
}

// --- import graph (REQ-172) -------------------------------------------------

/// File/depth caps mirrored from `lang::compile`'s file-expansion limits.
pub const MAX_IMPORT_DEPTH: usize = 32;
pub const MAX_MODULES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphError(pub String);
impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for GraphError {}

/// A rejected cycle: the closed path `a -> b -> a` plus a reason naming it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleError {
    pub path: Vec<String>,
    pub reason: String,
}
impl CycleError {
    fn from_path(path: Vec<String>) -> Self {
        Self {
            reason: format!("import cycle detected: {}", path.join(" -> ")),
            path,
        }
    }
}
impl fmt::Display for CycleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}
impl std::error::Error for CycleError {}

/// Directed graph: edge `a -> b` means "`a` imports `b`". Iteration is sorted
/// so diagnostics are stable across runs.
#[derive(Debug, Clone, Default)]
pub struct ImportGraph {
    imports: BTreeMap<String, BTreeSet<String>>,
}

impl ImportGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Declare a module; exceeding [`MAX_MODULES`] is refused.
    pub fn add_module(&mut self, path: ModulePath) -> Result<(), GraphError> {
        if !self.imports.contains_key(path.as_str()) && self.imports.len() >= MAX_MODULES {
            return Err(GraphError(format!("too many modules ({MAX_MODULES} max)")));
        }
        self.imports.entry(path.as_str().to_owned()).or_default();
        Ok(())
    }

    /// Add an import edge, declaring either endpoint if absent. Self-loops are
    /// allowed here so detection is the single place that rejects them.
    pub fn add_import(&mut self, from: &ModulePath, to: &ModulePath) -> Result<(), GraphError> {
        self.add_module(ModulePath::new(from.as_str()).unwrap())?;
        self.add_module(ModulePath::new(to.as_str()).unwrap())?;
        self.imports
            .get_mut(from.as_str())
            .unwrap()
            .insert(to.as_str().to_owned());
        Ok(())
    }

    pub fn modules(&self) -> impl Iterator<Item = &str> + '_ {
        self.imports.keys().map(String::as_str)
    }
    pub fn imports_of(&self, module: &str) -> Vec<&str> {
        self.imports
            .get(module)
            .map(|d| d.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    /// First cycle found (deterministic), with its closed path and reason.
    pub fn detect_cycle(&self) -> Option<CycleError> {
        self.walk().err()
    }

    /// Modules in dependency-first order (every import precedes its importer),
    /// or a [`CycleError`] instead of a partial order when a cycle exists.
    pub fn resolve_order(&self) -> Result<Vec<ModulePath>, CycleError> {
        Ok(self
            .walk()?
            .into_iter()
            .map(|key| ModulePath::new(&key).unwrap())
            .collect())
    }

    /// DFS post-order over all nodes; returns the closed path on a back-edge.
    fn walk(&self) -> Result<Vec<String>, CycleError> {
        let mut state: BTreeMap<&str, u8> = BTreeMap::new();
        let mut stack: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for node in self.imports.keys() {
            if state.get(node.as_str()).copied().unwrap_or(0) == 0 {
                self.dfs(node, &mut state, &mut stack, &mut out)?;
            }
        }
        Ok(out)
    }

    fn dfs<'a>(
        &'a self,
        node: &'a str,
        state: &mut BTreeMap<&'a str, u8>,
        stack: &mut Vec<&'a str>,
        out: &mut Vec<String>,
    ) -> Result<(), CycleError> {
        state.insert(node, 1);
        stack.push(node);
        if let Some(deps) = self.imports.get(node) {
            for dep in deps {
                match state.get(dep.as_str()).copied().unwrap_or(0) {
                    1 => {
                        let start = stack.iter().position(|seen| *seen == dep.as_str()).unwrap();
                        let mut path: Vec<String> =
                            stack[start..].iter().map(|s| (*s).to_owned()).collect();
                        path.push(dep.clone());
                        return Err(CycleError::from_path(path));
                    }
                    2 => {}
                    _ => self.dfs(dep, state, stack, out)?,
                }
            }
        }
        stack.pop();
        state.insert(node, 2);
        out.push(node.to_owned());
        Ok(())
    }
}

// --- component arguments and action signatures (REQ-173, REQ-182) ----------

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

// --- control / delimiter descriptors (REQ-174/175/184) ----------------------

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

// --- text templates (REQ-183) -----------------------------------------------

/// Delimiters for `{name}` placeholders (default `{` / `}`). Doubling one
/// yields a literal (`{{` -> `{`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delimiters {
    pub open: char,
    pub close: char,
}
impl Default for Delimiters {
    fn default() -> Self {
        Self {
            open: '{',
            close: '}',
        }
    }
}
impl Delimiters {
    pub fn new(open: char, close: char) -> Result<Self, TemplateError> {
        if open == close {
            return Err(TemplateError(
                "open and close delimiters must differ".into(),
            ));
        }
        Ok(Self { open, close })
    }
}

/// Malformed template source or a missing substitution value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateError(pub String);
impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for TemplateError {}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    Text(String),
    Placeholder(String),
}

/// `identifier` or dotted `identifier.path` (e.g. `task.title`).
fn is_placeholder_name(name: &str) -> bool {
    !name.is_empty()
        && name.split('.').all(|part| {
            let mut chars = part.chars();
            matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

/// A parsed template with named placeholders. Substitution is non-recursive:
/// a value containing braces is emitted verbatim, never re-parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    source: String,
    delimiters: Delimiters,
    segments: Vec<Segment>,
}
impl Template {
    /// Parse with the default `{` / `}` delimiters.
    pub fn new(source: impl Into<String>) -> Result<Self, TemplateError> {
        Self::with_delimiters(source, Delimiters::default())
    }

    /// Parse with custom delimiters.
    pub fn with_delimiters(
        source: impl Into<String>,
        delimiters: Delimiters,
    ) -> Result<Self, TemplateError> {
        let source = source.into();
        let segments = parse_template(&source, delimiters)?;
        Ok(Self {
            source,
            delimiters,
            segments,
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn delimiters(&self) -> Delimiters {
        self.delimiters
    }

    /// Unique placeholder names in first-appearance order.
    pub fn placeholder_names(&self) -> Vec<&str> {
        let mut seen = BTreeSet::new();
        let mut names = Vec::new();
        for segment in &self.segments {
            if let Segment::Placeholder(name) = segment
                && seen.insert(name.as_str())
            {
                names.push(name.as_str());
            }
        }
        names
    }

    /// Substitute each placeholder via `resolve`; a missing value is an error
    /// and values are appended verbatim (no recursive interpolation).
    pub fn substitute_with(
        &self,
        mut resolve: impl FnMut(&str) -> Option<String>,
    ) -> Result<String, TemplateError> {
        let mut out = String::new();
        for segment in &self.segments {
            match segment {
                Segment::Text(text) => out.push_str(text),
                Segment::Placeholder(name) => match resolve(name) {
                    Some(value) => out.push_str(&value),
                    None => return Err(TemplateError(format!("no value for `{name}`"))),
                },
            }
        }
        Ok(out)
    }

    /// Substitute from a name -> value map.
    pub fn substitute(&self, values: &BTreeMap<String, String>) -> Result<String, TemplateError> {
        self.substitute_with(|name| values.get(name).cloned())
    }
}

fn parse_template(source: &str, delimiters: Delimiters) -> Result<Vec<Segment>, TemplateError> {
    let chars: Vec<char> = source.chars().collect();
    let mut segments = Vec::new();
    let mut text = String::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == delimiters.open {
            if chars.get(index + 1) == Some(&delimiters.open) {
                text.push(delimiters.open); // escaped literal open
                index += 2;
                continue;
            }
            let mut end = index + 1;
            while end < chars.len() && chars[end] != delimiters.close {
                end += 1;
            }
            if end == chars.len() {
                return Err(TemplateError(format!(
                    "unclosed placeholder at char {index}"
                )));
            }
            let name: String = chars[index + 1..end].iter().collect();
            if name.is_empty() {
                return Err(TemplateError(format!("empty placeholder at char {index}")));
            }
            if !is_placeholder_name(&name) {
                return Err(TemplateError(format!("invalid placeholder name `{name}`")));
            }
            if !text.is_empty() {
                segments.push(Segment::Text(std::mem::take(&mut text)));
            }
            segments.push(Segment::Placeholder(name));
            index = end + 1;
        } else if ch == delimiters.close {
            if chars.get(index + 1) == Some(&delimiters.close) {
                text.push(delimiters.close); // escaped literal close
                index += 2;
                continue;
            }
            return Err(TemplateError(format!("unmatched close at char {index}")));
        } else {
            text.push(ch);
            index += 1;
        }
    }
    if !text.is_empty() {
        segments.push(Segment::Text(text));
    }
    Ok(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_card() -> ComponentSignature {
        ComponentSignature::new("UserCard")
            .with_arg(ArgDef::required("user", ArgType::Record("User".into())))
            .with_arg(ArgDef::required(
                "tags",
                ArgType::List(Box::new(ArgType::Record("Tag".into()))),
            ))
            .with_arg(ArgDef::optional("title", ArgType::String, "\"User\""))
    }

    fn complete_supply() -> BTreeMap<String, ArgType> {
        let mut supplied = BTreeMap::new();
        supplied.insert("user".to_owned(), ArgType::Record("User".into()));
        supplied.insert(
            "tags".to_owned(),
            ArgType::List(Box::new(ArgType::Record("Tag".into()))),
        );
        supplied
    }

    /// PIN (REQ-172): cycles are rejected with the closed path and a reason,
    /// without mutating the graph or permitting a topological order.
    #[test]
    fn import_cycle_is_rejected_with_reason_and_leaves_graph_intact() {
        let a = ModulePath::new("ui/a.ame").unwrap();
        let b = ModulePath::new("ui/b.ame").unwrap();
        let c = ModulePath::new("ui/c.ame").unwrap();
        let mut graph = ImportGraph::new();
        graph.add_import(&a, &b).unwrap();
        graph.add_import(&b, &c).unwrap();
        assert!(graph.detect_cycle().is_none(), "acyclic chain must pass");
        graph.add_import(&c, &a).unwrap();
        let cycle = graph.detect_cycle().expect("a -> b -> c -> a is a cycle");
        assert_eq!(
            cycle.path,
            vec!["ui/a.ame", "ui/b.ame", "ui/c.ame", "ui/a.ame"]
        );
        assert!(cycle.reason.contains("import cycle detected"));
        assert!(cycle.reason.contains("ui/b.ame"));
        assert!(cycle.to_string().contains("ui/c.ame"));
        assert!(graph.resolve_order().is_err());
        assert_eq!(graph.modules().count(), 3, "rejecting is non-destructive");

        let mut self_loop = ImportGraph::new();
        self_loop.add_import(&a, &a).unwrap();
        assert_eq!(
            self_loop.detect_cycle().unwrap().path,
            vec!["ui/a.ame", "ui/a.ame"]
        );
    }

    /// Specifier resolution and dependency-first ordering (REQ-172), plus the
    /// small REQ-182/184/175 descriptors, stay pure and discriminating.
    #[test]
    fn specifiers_ordering_and_descriptors_are_pinned() {
        let app = ModulePath::new("ui/app.ame").unwrap();
        assert_eq!(
            resolve_import(&app, "./components/header.ame")
                .unwrap()
                .as_str(),
            "ui/components/header.ame"
        );
        assert_eq!(
            resolve_import(&app, "../theme.ame").unwrap().as_str(),
            "theme.ame"
        );
        assert_eq!(
            resolve_import(&app, "row.ame").unwrap().as_str(),
            "ui/row.ame"
        );
        assert!(resolve_import(&app, "../../escape.ame").is_err());
        assert!(ModulePath::new("../x.ame").is_err());

        let theme = ModulePath::new("theme.ame").unwrap();
        let mut acyclic = ImportGraph::new();
        acyclic.add_import(&app, &theme).unwrap();
        let order: Vec<String> = acyclic
            .resolve_order()
            .unwrap()
            .into_iter()
            .map(|p| p.as_str().to_owned())
            .collect();
        assert_eq!(order, vec!["theme.ame", "ui/app.ame"], "deps come first");
        assert_eq!(acyclic.imports_of("ui/app.ame"), vec!["theme.ame"]);

        let wildcard = ActionSignature::wildcard();
        assert!(wildcard.accepts(None));
        assert!(wildcard.accepts(Some(&ArgType::Record("User".into()))));
        let bool_action = ActionSignature::expecting(ArgType::Bool);
        assert!(bool_action.accepts(Some(&ArgType::Bool)));
        assert!(!bool_action.accepts(Some(&ArgType::String)));
        assert!(!bool_action.accepts(None));

        assert!(!SemicolonPolicy::Required.accepts(false, true));
        assert!(SemicolonPolicy::Optional.accepts(false, true));
        assert!(!SemicolonPolicy::AutoInsert.accepts(false, true));
    }

    /// PIN (REQ-173): composite `Record`/`List` args are accepted, omitted
    /// optional args bind to defaults, and bad supplies are diagnosed.
    #[test]
    fn composite_args_are_accepted_and_defaults_are_applied() {
        let resolved = user_card().resolve(&complete_supply()).unwrap();
        assert_eq!(resolved.len(), 3);
        assert_eq!(
            resolved
                .entries()
                .iter()
                .map(|arg| arg.name.as_str())
                .collect::<Vec<_>>(),
            vec!["user", "tags", "title"]
        );
        assert_eq!(
            resolved.effective_type("tags"),
            Some(&ArgType::List(Box::new(ArgType::Record("Tag".into()))))
        );
        assert_eq!(
            resolved.get("title").unwrap().source,
            ArgSource::Default("\"User\"".into())
        );
        assert_eq!(
            resolved.defaulted().collect::<Vec<_>>(),
            vec![("title", "\"User\"")]
        );
        assert_eq!(resolved.get("user").unwrap().source, ArgSource::Supplied);

        let sig = user_card();
        let mut partial = BTreeMap::new();
        partial.insert("user".to_owned(), ArgType::Record("User".into()));
        assert_eq!(
            sig.resolve(&partial),
            Err(vec![ArgDiagnostic::new(
                "tags",
                ArgDiagnosticKind::MissingRequired,
                1,
                ""
            )])
        );
        let mut bad = complete_supply();
        bad.insert("extra".to_owned(), ArgType::Int);
        bad.insert("user".to_owned(), ArgType::String);
        assert_eq!(
            sig.resolve(&bad),
            Err(vec![
                ArgDiagnostic::new("extra", ArgDiagnosticKind::UnknownArg, 0, ""),
                ArgDiagnostic::new(
                    "user",
                    ArgDiagnosticKind::TypeMismatch,
                    2,
                    "expected Record(User), found String"
                ),
            ])
        );
        assert!(
            sig.resolve(&bad).unwrap_err()[1]
                .to_string()
                .contains("Record(User), found String")
        );

        let malformed = ComponentSignature::new("Bad")
            .with_arg(ArgDef::required("x", ArgType::Int))
            .with_arg(ArgDef::required("x", ArgType::Int));
        assert_eq!(
            malformed.validate_declaration(),
            Err(vec![ArgDiagnostic::new(
                "x",
                ArgDiagnosticKind::DuplicateArg,
                1,
                ""
            )])
        );
    }

    /// PIN (REQ-183): escaped braces render literally, substituted values are
    /// never re-parsed, and unknown/invalid placeholders are diagnosed.
    #[test]
    fn placeholders_substitute_with_escaping_and_report_unknown() {
        let template = Template::new("Hi {name}, count={count}, {{x}} and }}").unwrap();
        assert_eq!(template.placeholder_names(), vec!["name", "count"]);
        let mut values = BTreeMap::new();
        values.insert("name".to_owned(), "{injected}".to_owned());
        values.insert("count".to_owned(), "3".to_owned());
        assert_eq!(
            template.substitute(&values).unwrap(),
            "Hi {injected}, count=3, {x} and }",
            "escaped braces render literally and values are not re-parsed"
        );
        assert!(
            template
                .substitute_with(|n| if n == "name" {
                    Some("Ame".into())
                } else {
                    None
                })
                .is_err()
        );
        assert_eq!(
            template
                .substitute_with(|name| Some(name.to_owned()))
                .unwrap(),
            "Hi name, count=count, {x} and }"
        );

        assert!(Template::new("Hi {name").is_err());
        assert!(Template::new("Hi } there").is_err());
        assert!(Template::new("Hi {}").is_err());
        assert!(Template::new("Hi {bad-name}").is_err());
        assert!(Delimiters::new('{', '{').is_err());

        let dotted = Template::new("{task.title}").unwrap();
        assert_eq!(dotted.placeholder_names(), vec!["task.title"]);
        let mut dotted_values = BTreeMap::new();
        dotted_values.insert("task.title".to_owned(), "Ship".to_owned());
        assert_eq!(dotted.substitute(&dotted_values).unwrap(), "Ship");

        let custom =
            Template::with_delimiters("Hello <name>!", Delimiters::new('<', '>').unwrap()).unwrap();
        let mut custom_values = BTreeMap::new();
        custom_values.insert("name".to_owned(), "Ame".to_owned());
        assert_eq!(custom.substitute(&custom_values).unwrap(), "Hello Ame!");
        assert_eq!(custom.delimiters(), Delimiters::new('<', '>').unwrap());
    }
}

// ---------------------------------------------------------------------------
// Residual: pure model only. No `.ame` parser/build wiring — no `import` /
// `component(...)` / `action { ... }` / `Text(...)` / `for ... in` syntax, no
// lowering from AST, no source-span mapping, no file I/O, and no View/event/
// paint/runtime connection. Hosts lower their own source and feed the pure
// APIs; the pins cover the completion conditions at the model level only.
