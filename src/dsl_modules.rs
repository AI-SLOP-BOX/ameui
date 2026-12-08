//! REQ-172..184 — pure, `std`-only data model for the `.ame` DSL front-end.
//!
//! Not a parser: no `View`, events, paint or file I/O. It models canonical
//! module paths and a cycle-rejecting import graph (REQ-172), typed component
//! args including `Record`/`List<T>` with defaults (REQ-173), action payload
//! signatures (REQ-182), small control/delimiter descriptors (REQ-174/175/184)
//! and text templates with escaped delimiters and verbatim values (REQ-183).
//! Pins cover cycle rejection with a reason, arg resolution and template
//! substitution.
//!
//! Residual: pure model only. No `.ame` parser/build wiring — no `import` /
//! `component(...)` / `action { ... }` / `Text(...)` / `for ... in` syntax, no
//! lowering from AST, no source-span mapping, no file I/O, and no View/event/
//! paint/runtime connection. Hosts lower their own source and feed the pure
//! APIs; the pins cover the completion conditions at the model level only.

mod imports;
mod signatures;
mod templates;
#[cfg(test)]
mod tests;

pub use imports::{
    CycleError, GraphError, ImportGraph, MAX_IMPORT_DEPTH, MAX_MODULES, ModulePath, PathError,
    resolve_import,
};
pub use signatures::{
    ActionControl, ActionSignature, ArgDef, ArgDiagnostic, ArgDiagnosticKind, ArgSource, ArgType,
    ComponentSignature, ResolvedArg, ResolvedArgs, SemicolonPolicy,
};
pub use templates::{Delimiters, Template, TemplateError};
