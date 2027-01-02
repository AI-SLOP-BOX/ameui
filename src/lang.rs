//! The first executable subset of the Ame programming language.
//!
//! This is a language frontend and stateful runtime, not a Rust macro wrapper.
//! `.ame` programs are parsed, type-checked, evaluated, and lowered to the
//! versioned shared view tree consumed by the desktop renderer.

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    io::Read,
    ops::Range,
    path::PathBuf,
    sync::Arc,
};
#[cfg(feature = "watch")]
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use crate::app::{FrameMetrics, NativeMenu, NativeMenuItem};
use crate::event::ActionValue;

const VIEWPORT_DIMENSIONS: [&str; 2] = ["ViewportWidth", "ViewportHeight"];

pub(super) const IMPLICIT_BINDING_ACTION_PREFIX: &str = "__ame_binding_update_";
/// Scope key prefix under which a component's resolved `Action` parameters
/// (REQ-632) live: an `Action` parameter `on_press` is stored as
/// `"__ame_action_param_on_press"` → the resolved app/host action id of the
/// call site. Wiring sites route `action:` strings through
/// `resolve_action_id` so a parameter reference resolves to the caller's
/// action while plain app actions pass through untouched.
pub(super) const ACTION_PARAM_SCOPE_PREFIX: &str = "__ame_action_param_";
/// Selection rows write `<binding>|<source collection>` so the runtime can
/// rebuild a record-list selection from the original rows (no host code).
pub(super) const SELECTION_BINDING_ACTION_PREFIX: &str = "__ame_selection_update_";
/// Implicit accumulator actions a `GestureSurface` emits so `.ame` can
/// implement canvas-free zoom/pan surfaces by writing gesture deltas into
/// the declared Float bindings directly (no host code).
pub(crate) const ACCUMULATE_BINDING_ACTION_PREFIX: &str = "__ame_add_float_";
pub(super) const SHORTCUT_RECORD_ACTION_PREFIX: &str = "__ame_shortcut_record__";
pub(super) const SHORTCUT_RECORDING_STATE: &str = "__ame_internal_shortcut_recording";
pub(super) const SHORTCUT_RESET_ACTION_PREFIX: &str = "__ame_shortcut_reset__";
pub(super) const SHORTCUT_GROUP_ACTION_PREFIX: &str = "__ame_shortcut_group__";
pub(super) const SHORTCUT_GROUP_COLLAPSED_PREFIX: &str =
    "__ame_internal_shortcut_group_collapsed__";
use crate::{
    app::WindowConfig,
    view::{
        AnimationSpec, ButtonSize, ButtonTone, ButtonView, CheckboxView, CrossAlignment, DiffMode,
        DragValueView, Easing, EdgeInsets, ImageFit, NodePath, SelectOption, SelectView,
        SliderView, StableKey, StackAxis, StepperView, TextAreaView, TextContrast, TextFieldView,
        TextRole, TextSpan, TextSpanStyle, TextWeight, View, ViewTree,
    },
};
#[cfg(feature = "watch")]
use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

mod codegen;
#[cfg(feature = "ffi")]
pub mod ffi;
mod manifest;
#[path = "lang/parser.rs"]
mod parser;
#[path = "lang/runtime.rs"]
pub(in crate::lang) mod runtime;

pub use manifest::{AmeEdition, parse_edition_manifest};

// Cached tree visibility / selection computation result aliases shared by
// the runtime and the virtual-list binding support modules.
type TreeVisibilityResult = Result<Arc<[usize]>, String>;
type TreeVisibilityCache = RefCell<HashMap<String, (Vec<(String, u64)>, TreeVisibilityResult)>>;
type ForEachSelectionResult = Result<Arc<[usize]>, String>;
type ForEachSelectionCache = RefCell<HashMap<String, (Vec<(String, u64)>, ForEachSelectionResult)>>;

/// Key for the component-call memo (REQ-231). A component invocation
/// re-uses its previously built subtree only when the arguments are equal
/// AND every binding the component body may read has an unchanged
/// generation stamp since the cached build.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ComponentMemoKey {
    pub(crate) component: String,
    /// Canonical debug encoding of the argument values (in parameter order).
    pub(crate) args_key: String,
    /// (binding, generation) pairs for every binding the component body
    /// may read via expressions, templates, or binding fields.
    pub(crate) dependencies: Vec<(String, u64)>,
}

/// The memoized component subtrees (REQ-231).
pub(crate) type ComponentMemoCache = RefCell<HashMap<ComponentMemoKey, Arc<crate::view::ViewNode>>>;
pub(crate) type ComponentDependencyScanCache = RefCell<HashMap<String, Arc<BTreeSet<String>>>>;

#[path = "lang/eval.rs"]
mod eval;
#[cfg(feature = "aot-runtime")]
pub use aot::{
    AMEC_MAGIC, AMEC_VERSION, AMEP_MAGIC, AMEP_VERSION, AmecDocument, AmecHeader, PackedAmecBundle,
    decode_bytecode_amec, decode_packed_amec, emit_bytecode_amec, emit_packed_amec,
    emit_rust_app_skeleton, emit_static_binding_slots_rust, emit_static_view_rust, run_amec_blob,
};
use eval::*;
pub use eval::{ExpressionError, ExpressionErrorKind};

#[path = "lang/lower.rs"]
mod lower;

mod ame_runtime;
mod ame_runtime_actions;
#[cfg(feature = "aot-runtime")]
mod aot;
mod ast;
mod compile;
mod diagnostic;
mod gui_lint;
mod list_binding;
mod runtime_app;
mod specs;
mod value;
#[path = "lang/widget/widget_misc.rs"]
mod widget_misc;
pub(crate) use widget_misc::*;
mod widget;

pub fn compile_with_sources(
    root_name: impl Into<String>,
    root_source: &str,
    modules: &[(&str, &str)],
) -> Result<AmeRuntime, Diagnostic> {
    compile_with_sources_and_edition(root_name, root_source, modules, AmeEdition::Legacy)
}

/// Compile an in-memory root and declaration fragments using an explicit Ame
/// language edition. `compile_with_sources` retains the legacy default.
pub fn compile_with_sources_and_edition(
    root_name: impl Into<String>,
    root_source: &str,
    modules: &[(&str, &str)],
    edition: AmeEdition,
) -> Result<AmeRuntime, Diagnostic> {
    let root_name = root_name.into();
    // Run the shared pure import graph (dsl_modules::resolve_import +
    // ImportGraph) over the in-memory sources before the legacy expander so
    // cycles are rejected by the same model that guards compile_file().
    let modules_for_graph = modules.to_vec();
    parser::module_graph::validate_sources(&root_name, root_source, |path| {
        modules_for_graph
            .iter()
            .find(|(name, _)| *name == path.as_str())
            .map(|(_, source)| (*source).to_owned())
    })?
    .verify()?;
    let mut imported_lines = Vec::new();
    for (module_name, module_source) in modules {
        for (index, line) in module_source.lines().enumerate() {
            if parse_import_line(line.trim()).is_none() {
                imported_lines.push((
                    line.to_owned(),
                    SourceLocation {
                        source: (*module_name).to_owned(),
                        line: index + 1,
                    },
                ));
            }
        }
    }

    let mut own_lines: Vec<(String, SourceLocation)> = Vec::new();

    for (index, line) in root_source.lines().enumerate() {
        if parse_import_line(line.trim()).is_none() {
            own_lines.push((
                line.to_owned(),
                SourceLocation {
                    source: root_name.clone(),
                    line: index + 1,
                },
            ));
        }
    }

    if !imported_lines.is_empty() {
        if let Some(app_open) = own_lines
            .iter()
            .position(|(line, _)| line.trim_start().starts_with("app ") && line.contains('{'))
        {
            let (app_line, app_location) = own_lines.remove(app_open);
            let brace = app_line.find('{').map_or(app_line.len(), |index| index + 1);
            let before = app_line[..brace].to_owned();
            let after = app_line[brace..].to_owned();
            let mut insertion = Vec::with_capacity(imported_lines.len() + 2);
            insertion.push((before, app_location.clone()));
            insertion.append(&mut imported_lines);
            insertion.push((after, app_location));
            own_lines.splice(app_open..app_open, insertion);
        } else {
            own_lines.splice(0..0, imported_lines);
        }
    }

    finish_in_memory_compile(root_name, edition, own_lines)
}

fn finish_in_memory_compile(
    root_name: String,
    edition: AmeEdition,
    own_lines: Vec<(String, SourceLocation)>,
) -> Result<AmeRuntime, Diagnostic> {
    let text = own_lines
        .iter()
        .map(|(line, _)| line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let locations = own_lines
        .into_iter()
        .map(|(_, location)| location)
        .collect::<Vec<_>>();

    parser::parse_with_edition(root_name, &text, edition).map_err(|mut diagnostic| {
        let flattened_line = diagnostic.line;
        remap_expanded_diagnostic(&mut diagnostic, &locations);
        add_previous_declaration_location(
            &mut diagnostic,
            &ExpandedAmeFile { text, locations },
            flattened_line,
        );
        diagnostic
    })
}

/// Re-indents `.ame` source by brace depth. String literals and line
/// comments are respected so quoted braces never affect indentation.
pub fn format_source(source: &str) -> String {
    let (had_bom, source) = match source.strip_prefix('\u{FEFF}') {
        Some(rest) => (true, rest),
        None => (false, source),
    };
    let mut depth = 0usize;
    let mut output = String::with_capacity(source.len() + 3);
    if had_bom {
        output.push('\u{FEFF}');
    }
    let mut started = false;
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if started && !output.ends_with("\n\n") {
                output.push('\n');
            }
            continue;
        }
        let (opens, closes) = brace_counts(trimmed);
        let leading_closes = trimmed
            .chars()
            .take_while(|character| *character == '}' || character.is_whitespace())
            .filter(|character| *character == '}')
            .count();
        let line_depth = depth.saturating_sub(leading_closes);
        output.push_str(&"  ".repeat(line_depth.min(128)));
        output.push_str(trimmed);
        output.push('\n');
        started = true;
        depth = depth.saturating_add(opens).saturating_sub(closes).min(128);
    }
    output
}

fn brace_counts(line: &str) -> (usize, usize) {
    let mut opens = 0;
    let mut closes = 0;
    let mut quoted = false;
    let mut escaped = false;
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        if quoted {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                quoted = false;
            }
            continue;
        }
        if character == '/' && characters.peek() == Some(&'/') {
            break;
        }
        match character {
            '"' => quoted = true,
            '{' => opens += 1,
            '}' => closes += 1,
            _ => {}
        }
    }
    (opens, closes)
}

#[cfg(test)]
#[path = "lang/tests.rs"]
mod tests;

pub use ame_runtime::{AmeRuntime, SubmitOutcome};
pub use compile::{
    CompileOptions, ExternalTranslationSources, collect_import_dependencies, compile, compile_file,
    compile_file_with_options,
    compile_file_with_source, compile_file_with_source_and_translations,
    compile_file_with_translations, compile_library_file, compile_with_edition,
};
pub use diagnostic::Diagnostic;
pub use gui_lint::GuiLintDiagnostic;
pub use runtime_app::LocaleParityIssue;
pub use value::Value;
pub(crate) use value::collect_record_paths_for;

pub use diagnostic::*;
pub use specs::*;
// Private globs bring pub(crate) items of the submodules into the lang
// namespace so sibling modules can reach them through `use super::*`.
use ast::*;
use compile::*;
use list_binding::*;
use runtime_app::*;
use value::*;
use widget::*;
