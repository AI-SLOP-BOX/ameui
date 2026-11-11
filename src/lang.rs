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
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
    time::Instant,
};

use crate::app::{FrameMetrics, NativeMenu, NativeMenuItem};
use crate::event::ActionValue;

pub(super) const IMPLICIT_BINDING_ACTION_PREFIX: &str = "__ame_binding_update_";
pub(super) const SHORTCUT_RECORD_ACTION_PREFIX: &str = "__ame_shortcut_record__";
pub(super) const SHORTCUT_RECORDING_STATE: &str = "__ame_internal_shortcut_recording";
pub(super) const SHORTCUT_RESET_ACTION_PREFIX: &str = "__ame_shortcut_reset__";
pub(super) const SHORTCUT_GROUP_ACTION_PREFIX: &str = "__ame_shortcut_group__";
pub(super) const SHORTCUT_GROUP_COLLAPSED_PREFIX: &str =
    "__ame_internal_shortcut_group_collapsed__";
use crate::{
    app::WindowConfig,
    view::{
        AnimationSpec, ButtonSize, ButtonTone, ButtonView, CheckboxView, CommandEntry,
        CrossAlignment, DiffMode, DragValueView, Easing, EdgeInsets, ImageFit, NodePath,
        SelectOption, SelectView, SliderView, StableKey, StackAxis, StepperView, TextAreaView,
        TextContrast, TextFieldView, TextRole, TextSpan, TextSpanStyle, TextWeight, View, ViewKind,
        ViewTree,
    },
};
use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

mod codegen;
pub mod ffi;
mod manifest;
#[path = "lang/parser.rs"]
mod parser;
#[path = "lang/runtime.rs"]
pub(in crate::lang) mod runtime;

pub use manifest::AmeEdition;

/// A symbol category the language server can resolve without textual guesses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    App,
    Component,
    State,
    Binding,
    Constant,
    Action,
    Function,
    Record,
    Enum,
}

/// UTF-16 source range for one resolved declaration or reference. Lines and
/// characters are zero-based, matching the Language Server Protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SymbolRange {
    pub start_line: u32,
    pub start_character: u32,
    pub end_line: u32,
    pub end_character: u32,
}

/// A parser-resolved symbol occurrence with a stable kind/name identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolOccurrence {
    pub name: String,
    pub kind: SymbolKind,
    pub range: SymbolRange,
    pub declaration: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub source: String,
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub related: Vec<Diagnostic>,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}:{}:{}: {}",
            self.source, self.line, self.column, self.message
        )?;
        for related in &self.related {
            write!(formatter, "\n{related}")?;
        }
        Ok(())
    }
}

impl Diagnostic {
    /// Renders a compiler diagnostic with the source line and a caret at the
    /// reported column, suitable for command-line editors and build output.
    pub fn render_with_source(&self, source_text: &str) -> String {
        let mut rendered = self.render_one(source_text);
        for related in &self.related {
            rendered.push_str("\n\n");
            rendered.push_str(&related.render_one(source_text));
        }
        rendered
    }

    fn render_one(&self, source_text: &str) -> String {
        let line_number = self.line.max(1);
        let source_line = source_text.lines().nth(line_number - 1).unwrap_or("");
        let gutter_width = line_number.to_string().len();
        let caret_column = self.column.saturating_sub(1);
        let mut display_source_line = String::new();
        let mut display_column = 0usize;
        for character in source_line.chars() {
            if character == '\t' {
                let next_tab_stop = (display_column / 8 + 1) * 8;
                display_source_line.push_str(&" ".repeat(next_tab_stop - display_column));
                display_column = next_tab_stop;
            } else {
                let width = character.width().unwrap_or(0);
                display_source_line.push(character);
                display_column += width;
            }
        }
        let caret_display_column =
            source_line
                .chars()
                .take(caret_column)
                .fold(0usize, |column, character| {
                    if character == '\t' {
                        (column / 8 + 1) * 8
                    } else {
                        column + character.width().unwrap_or(0)
                    }
                });
        let hint = if self.message.starts_with("unknown state")
            || self.message.starts_with("unknown binding")
        {
            suggest_from_source(&self.message, source_text, &["state", "bind"])
                .map(|name| format!("hint: unknown name; did you mean `{name}`?"))
                .unwrap_or_else(|| "hint: check the binding name and its scope".to_owned())
        } else if self.message.contains("unknown component") {
            suggest_from_source(&self.message, source_text, &["component"])
                .map(|name| format!("hint: unknown component; did you mean `{name}`?"))
                .unwrap_or_else(|| "hint: check the component declaration name".to_owned())
        } else if self.message.contains("unknown action") {
            suggest_from_source(&self.message, source_text, &["action"])
                .map(|name| format!("hint: unknown action; did you mean `{name}`?"))
                .unwrap_or_else(|| "hint: check that the action is declared in this app".to_owned())
        } else if self.message.starts_with("unknown widget") {
            suggest_from_list(
                &self.message,
                &[
                    "Canvas",
                    "VStack",
                    "HStack",
                    "Grid",
                    "GridSpan",
                    "Card",
                    "Overlay",
                    "Padding",
                    "Indent",
                    "Tree",
                    "Table",
                    "DragSource",
                    "DropTarget",
                    "MaxWidth",
                    "MinWidth",
                    "Frame",
                    "Grow",
                    "Align",
                    "Dialog",
                    "ScrollView",
                    "Spacer",
                    "Text",
                    "Title",
                    "Caption",
                    "Button",
                    "TextField",
                    "TextArea",
                    "Checkbox",
                    "Slider",
                    "Select",
                    "Tabs",
                    "ProgressBar",
                    "Svg",
                    "Icon",
                    "Image",
                    "AssetImage",
                    "If",
                    "ForEach",
                    "VirtualList",
                ],
            )
            .map(|name| format!("hint: unknown widget; did you mean `{name}`?"))
            .unwrap_or_else(|| "hint: check the widget name and its capitalization".to_owned())
        } else if self.message.starts_with("unknown modifier") {
            suggest_from_list(
                &self.message,
                &[
                    "padding",
                    "card",
                    "max_width",
                    "min_width",
                    "frame",
                    "grow",
                    "align",
                    "font_size",
                    "secondary",
                    "accent",
                    "dialog",
                ],
            )
            .map(|name| format!("hint: unknown modifier; did you mean `.{name}(...)`?"))
            .unwrap_or_else(|| {
                "hint: modifiers are written after a widget, for example `.padding(8)`".to_owned()
            })
        } else if self.message.contains("cannot assign")
            || self.message.contains(" expects ")
            || self.message.contains(" must be ")
            || self.message.contains("requires matching")
        {
            "hint: check that the value's type matches the state, binding, or component parameter"
                .to_owned()
        } else if self.message.starts_with("expected") {
            "hint: check the nearby parentheses, commas, and braces".to_owned()
        } else if self.message.contains("must be Bool") {
            "hint: compare values explicitly, for example `count > 0`".to_owned()
        } else {
            "hint: the location points to the token where parsing or type checking stopped"
                .to_owned()
        };
        format!(
            "{}:{}:{}: {}\n{:>gutter_width$} |\n{} | {}\n{:>gutter_width$} | {}^\n{}",
            self.source,
            line_number,
            self.column.max(1),
            self.message,
            "",
            line_number,
            display_source_line,
            "",
            " ".repeat(caret_display_column),
            hint,
            gutter_width = gutter_width,
        )
    }
}

fn suggest_from_source(message: &str, source_text: &str, declarations: &[&str]) -> Option<String> {
    let unknown = message.split('`').nth(1)?.rsplit('.').next()?;
    let words = source_text
        .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
        .collect::<Vec<_>>();
    let candidates = words
        .windows(2)
        .filter(|parts| declarations.contains(&parts[0]))
        .map(|parts| parts[1]);
    closest_suggestion(unknown, candidates)
}

fn suggest_from_list(message: &str, candidates: &[&str]) -> Option<String> {
    let unknown = message.split('`').nth(1)?.trim_start_matches('.');
    closest_suggestion(unknown, candidates.iter().copied())
}

fn closest_suggestion<'a>(
    unknown: &str,
    candidates: impl Iterator<Item = &'a str>,
) -> Option<String> {
    candidates
        .map(|candidate| (edit_distance(unknown, candidate), candidate))
        .filter(|(distance, _)| *distance <= 3)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate.to_owned())
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    for (left_index, left_char) in left.chars().enumerate() {
        let mut current = vec![left_index + 1; right.len() + 1];
        for (right_index, right_char) in right.iter().enumerate() {
            current[right_index + 1] = (previous[right_index + 1] + 1)
                .min(current[right_index] + 1)
                .min(previous[right_index] + usize::from(left_char != *right_char));
        }
        previous = current;
    }
    previous[right.len()]
}

impl std::error::Error for Diagnostic {}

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

fn value_at_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for segment in path.split('.') {
        let Value::Record(fields) = current else {
            return None;
        };
        current = fields.get(segment)?;
    }
    Some(current)
}

fn record_field_at_path<'a>(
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

fn set_value_at_path(value: &mut Value, path: &str, replacement: Value) -> bool {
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

fn map_value_path<'a>(values: &'a HashMap<String, Value>, name: &str) -> Option<&'a Value> {
    values.get(name).or_else(|| {
        let (root, path) = name.split_once('.')?;
        value_at_path(values.get(root)?, path)
    })
}

impl Value {
    fn type_name(&self) -> &'static str {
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

    fn display(&self) -> String {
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
pub(super) enum ScalarType {
    Int,
    Float,
    Bool,
    String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AmeType {
    Int,
    Float,
    Bool,
    String,
    Enum(u32),
    Optional(ScalarType),
    Record(u32),
    ListRecord,
}

fn record_schema_key(id: u32) -> String {
    format!("\0{id}")
}

impl AmeType {
    fn from_value(value: &Value) -> Option<Self> {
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
                | Self::Enum(_)
                | Self::Optional(_)
                | Self::Record(_)
                | Self::ListRecord => return None,
            },
            Value::Optional(None) => return None,
            Value::List(_) | Value::Record(_) => Self::ListRecord,
        })
    }

    fn from_name(name: &str) -> Option<Self> {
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

    fn name(self) -> &'static str {
        match self {
            Self::Int => "Int",
            Self::Float => "Float",
            Self::Bool => "Bool",
            Self::String => "String",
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

fn value_matches_type(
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

fn scalar_matches(expected: ScalarType, value: &Value) -> bool {
    match (expected, value) {
        (ScalarType::Int, Value::Int(_))
        | (ScalarType::Bool, Value::Bool(_))
        | (ScalarType::String, Value::String(_)) => true,
        (ScalarType::Float, Value::Float(value)) => value.is_finite(),
        _ => false,
    }
}

fn contains_non_finite_float(value: &Value) -> bool {
    match value {
        Value::Float(value) => !value.is_finite(),
        Value::Optional(Some(value)) => contains_non_finite_float(value),
        Value::List(items) => items.iter().any(contains_non_finite_float),
        Value::Record(fields) => fields.values().any(contains_non_finite_float),
        _ => false,
    }
}

fn optionalize(expected: AmeType, value: Value) -> Value {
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

fn normalize_binding_numbers(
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

fn is_null_literal(expression: &Expr) -> bool {
    matches!(
        expression,
        Expr::Literal(Value::Optional(None)) | Expr::TypedNull(_)
    )
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Expr {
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
fn expression_within_limits(expression: &Expr) -> bool {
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum ModifierKey {
    Shift,
    Control,
    Alt,
    Super,
}

#[derive(Debug, Clone)]
struct PureFunction {
    parameters: Vec<ComponentParameter>,
    body: Expr,
}

fn substitute_expression<'a>(
    expression: &Expr,
    substitutions: &HashMap<&'a str, &'a Expr>,
) -> Expr {
    match expression {
        Expr::Literal(value) => Expr::Literal(value.clone()),
        Expr::EnumCase { enum_id, value } => Expr::EnumCase {
            enum_id: *enum_id,
            value: value.clone(),
        },
        Expr::TypedNull(ty) => Expr::TypedNull(*ty),
        Expr::Variable(name) => substitutions
            .get(name.as_str())
            .map(|value| (*value).clone())
            .unwrap_or_else(|| Expr::Variable(name.clone())),
        Expr::Modifier(key) => Expr::Modifier(*key),
        Expr::Optionalize(value) => {
            Expr::Optionalize(Box::new(substitute_expression(value, substitutions)))
        }
        Expr::Arithmetic { op, left, right } => Expr::Arithmetic {
            op: *op,
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Negate(value) => Expr::Negate(Box::new(substitute_expression(value, substitutions))),
        Expr::Compare { op, left, right } => Expr::Compare {
            op: *op,
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Logical { op, left, right } => Expr::Logical {
            op: *op,
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Not(value) => Expr::Not(Box::new(substitute_expression(value, substitutions))),
        Expr::Length(value) => Expr::Length(Box::new(substitute_expression(value, substitutions))),
        Expr::Count(value) => Expr::Count(Box::new(substitute_expression(value, substitutions))),
        Expr::Coalesce { left, right } => Expr::Coalesce {
            left: Box::new(substitute_expression(left, substitutions)),
            right: Box::new(substitute_expression(right, substitutions)),
        },
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => Expr::Conditional {
            condition: Box::new(substitute_expression(condition, substitutions)),
            when_true: Box::new(substitute_expression(when_true, substitutions)),
            when_false: Box::new(substitute_expression(when_false, substitutions)),
        },
    }
}

fn expanded_expression_size(
    expression: &Expr,
    substitutions: &HashMap<&str, usize>,
    depth: usize,
    limit: usize,
) -> Option<usize> {
    if depth > 128 {
        return None;
    }
    let next_depth = depth + 1;
    let unary_size = |value: &Expr| {
        let total = 1usize.checked_add(expanded_expression_size(
            value,
            substitutions,
            next_depth,
            limit,
        )?)?;
        (total <= limit).then_some(total)
    };
    let binary_size = |left: &Expr, right: &Expr| {
        let left = expanded_expression_size(left, substitutions, next_depth, limit)?;
        let total = 1usize.checked_add(left)?;
        if total > limit {
            return None;
        }
        let total = total.checked_add(expanded_expression_size(
            right,
            substitutions,
            next_depth,
            limit,
        )?)?;
        (total <= limit).then_some(total)
    };
    match expression {
        Expr::Variable(name) => {
            let size = substitutions.get(name.as_str()).copied().unwrap_or(1);
            (size <= limit).then_some(size)
        }
        Expr::Optionalize(value)
        | Expr::Negate(value)
        | Expr::Not(value)
        | Expr::Length(value)
        | Expr::Count(value) => unary_size(value),
        Expr::Arithmetic { left, right, .. }
        | Expr::Compare { left, right, .. }
        | Expr::Logical { left, right, .. }
        | Expr::Coalesce { left, right } => binary_size(left, right),
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            let condition = expanded_expression_size(condition, substitutions, next_depth, limit)?;
            let when_true = expanded_expression_size(when_true, substitutions, next_depth, limit)?;
            let when_false =
                expanded_expression_size(when_false, substitutions, next_depth, limit)?;
            let total = 1usize
                .checked_add(condition)?
                .checked_add(when_true)?
                .checked_add(when_false)?;
            (total <= limit).then_some(total)
        }
        Expr::Literal(_) | Expr::EnumCase { .. } | Expr::TypedNull(_) | Expr::Modifier(_) => {
            Some(1)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LogicalOp {
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum ArithmeticOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CompareOp {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Debug, Clone)]
struct Assignment {
    name: String,
    value: Expr,
}

#[derive(Debug, Clone)]
// Keep branches structured: flattening to guarded assignments would re-evaluate
// a condition after earlier assignments and change ordinary if/else semantics.
enum ActionStatement {
    Assignment(Assignment),
    If {
        condition: Expr,
        then_branch: Vec<ActionStatement>,
        else_branch: Vec<ActionStatement>,
    },
}

#[derive(Debug, Clone)]
struct ComponentParameter {
    name: String,
    ty: AmeType,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct AdaptiveGridOptions {
    pub(super) min_item_width: u32,
    pub(super) max_item_width: Option<u32>,
    pub(super) max_columns: u32,
    pub(super) spacing: Expr,
}

#[derive(Debug, Clone)]
struct Component {
    parameters: Vec<ComponentParameter>,
    body: Widget,
    has_children_slot: bool,
}

#[derive(Debug, Clone)]
struct ShortcutEditorCategory {
    id: String,
    label: String,
    groups: Vec<ShortcutEditorGroup>,
}

#[derive(Debug, Clone)]
struct ShortcutEditorGroup {
    title: String,
    bindings: Vec<ShortcutEditorBinding>,
}

#[derive(Debug, Clone)]
struct ShortcutEditorBinding {
    id: String,
    label: String,
    binding: String,
    record_action: String,
}

#[derive(Debug, Clone)]
struct PendingShortcutCapture {
    binding: String,
    binding_id: String,
    action: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ShortcutBindingsFile {
    version: u32,
    bindings: std::collections::BTreeMap<String, String>,
}

/// One side of a `Diff` widget: a literal template or a runtime expression.
#[derive(Debug, Clone)]
pub(super) enum DiffSource {
    Template(String),
    Expression(Expr),
}

#[derive(Debug, Clone)]
enum Widget {
    Canvas(String),
    Stack {
        axis: StackAxis,
        spacing: u32,
        align_items: Option<CrossAlignment>,
        children: Vec<Widget>,
    },
    Wrap {
        item_spacing: u32,
        line_spacing: u32,
        children: Vec<Widget>,
    },
    ZStack(Vec<Widget>),
    Positioned {
        top: Option<u32>,
        right: Option<u32>,
        bottom: Option<u32>,
        left: Option<u32>,
        child: Box<Widget>,
    },
    SplitPane {
        axis: StackAxis,
        binding: String,
        action: String,
        animation: Option<AnimationSpec>,
        first: Box<Widget>,
        second: Box<Widget>,
    },
    MultiSplit {
        axis: StackAxis,
        action: String,
        ratio_bindings: Vec<String>,
        children: Vec<Widget>,
    },
    Opacity {
        binding: String,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    Scale {
        factor: Expr,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    Grid {
        columns: u32,
        spacing: u32,
        children: Vec<Widget>,
    },
    AdaptiveGrid {
        min_item_width: u32,
        max_item_width: Option<u32>,
        max_columns: u32,
        spacing: Expr,
        children: Vec<Widget>,
    },
    SettingsRow {
        label: String,
        label_width: u32,
        children: Vec<Widget>,
    },
    SettingsSection {
        title: String,
        children: Vec<Widget>,
    },
    AttachedButton {
        label: String,
        action: String,
        child: Box<Widget>,
    },
    SettingsCard {
        title: String,
        children: Vec<Widget>,
    },
    UnitPicker {
        value_binding: String,
        unit_binding: String,
        min: f64,
        max: f64,
        value_action: String,
        unit_action: String,
        options: Vec<SelectOption>,
    },
    ColorSwatches {
        binding: String,
        colors: Vec<String>,
    },
    ShortcutEditor {
        category_binding: String,
        search_binding: String,
        reset_action: String,
        import_action: String,
        export_action: String,
        categories: Vec<ShortcutEditorCategory>,
    },
    AdaptiveLabel {
        full_label: String,
        compact_label: String,
        breakpoint: u32,
    },
    GridSpan {
        column: Option<u32>,
        row: Option<u32>,
        columns: u32,
        rows: u32,
        child: Box<Widget>,
    },
    Center(Vec<Widget>),
    Card(Vec<Widget>),
    CardStyled {
        children: Vec<Widget>,
        padding: Option<u32>,
        spacing: Option<u32>,
        hover_color: Option<String>,
        hover_border_color: Option<String>,
        hover_duration_ms: Option<u32>,
        hover_easing: Option<Easing>,
        hover_elevation: Option<f32>,
        hover_strength: Option<f32>,
        hover_scale: Option<f32>,
        background_color: Option<String>,
        border_color: Option<String>,
        radius: Option<f32>,
        border: Option<bool>,
    },
    Overlay {
        children: Vec<Widget>,
        dismiss_action: Option<String>,
    },
    PaddingXY {
        horizontal: u32,
        vertical: u32,
        child: Box<Widget>,
    },
    Indent {
        depth: Expr,
        child: Box<Widget>,
    },
    MaxWidth {
        width: u32,
        child: Box<Widget>,
    },
    Frame {
        width: Option<u32>,
        height: Option<u32>,
        animation: Option<AnimationSpec>,
        child: Box<Widget>,
    },
    Offset {
        x: Expr,
        y: Expr,
        child: Box<Widget>,
    },
    HoverAction {
        enter_action: Option<String>,
        exit_action: Option<String>,
        exit_delay_ms: u32,
        hover_group: Option<String>,
        child: Box<Widget>,
    },
    RelativeFrame {
        height: Expr,
        min_height: Option<u32>,
        max_height: Option<u32>,
        child: Box<Widget>,
    },
    MinWidth {
        width: u32,
        child: Box<Widget>,
    },
    Grow {
        weight: u32,
        child: Box<Widget>,
    },
    Align {
        alignment: CrossAlignment,
        child: Box<Widget>,
    },
    Dialog {
        open: Expr,
        action: String,
        base: Box<Widget>,
        content: Box<Widget>,
    },
    ScrollView {
        height: u32,
        follow_binding: Option<String>,
        scroll_binding: Option<String>,
        children: Vec<Widget>,
    },
    HorizontalScrollView {
        width: u32,
        children: Vec<Widget>,
    },
    Spacer,
    Text(String),
    Markdown(String),
    SelectableText(String),
    SelectableTextExpression(Expr),
    TextExpression(Expr),
    TextExpressionSized {
        expression: Expr,
        size: u32,
    },
    TextSecondary(String),
    TextExpressionSecondary(Expr),
    TextAccent(String),
    TextExpressionAccent(Expr),
    TextSecondarySized(String, u32),
    TextExpressionSecondarySized(Expr, u32),
    TextAccentSized(String, u32),
    TextExpressionAccentSized(Expr, u32),
    TextSized {
        template: String,
        size: u32,
    },
    TextWeight {
        weight: TextWeight,
        child: Box<Widget>,
    },
    /// Inline italic/underline treatment for plain Text and Text expressions.
    TextDecoration {
        style: Option<crate::view::TextSpanStyle>,
        letter_spacing: Option<i16>,
        font_family: Option<String>,
        role: Option<TextRole>,
        child: Box<Widget>,
    },
    TextContrast {
        contrast: TextContrast,
        child: Box<Widget>,
    },
    Title(String),
    Caption(String),
    ProgressBar(ProgressBarValue),
    Slider {
        binding: String,
        min: f64,
        max: f64,
        action: String,
    },
    ColorPicker {
        binding: String,
        action: Option<String>,
    },
    Accordion {
        header: String,
        expanded: Option<Expr>,
        body: Box<Widget>,
    },
    Stepper {
        binding: String,
        step: f64,
        min: f64,
        max: f64,
        action: Option<String>,
    },
    Pagination {
        page: String,
        total_pages: String,
        action: Option<String>,
    },
    Timeline {
        binding: String,
        duration: f64,
        height: Option<u32>,
        ruler_height: Option<u32>,
        header_indent: Option<u32>,
        bpm: Option<f64>,
        time_signature: Option<(u32, u32)>,
        beats_domain: Option<(u32, u32)>,
        zoom: Option<f64>,
        offset: Option<String>,
        markers: Option<String>,
        loop_start: Option<String>,
        loop_end: Option<String>,
        selection_start: Option<String>,
        selection_end: Option<String>,
        action: Option<String>,
    },
    DatePicker {
        binding: String,
        action: Option<String>,
    },
    ValueSlider {
        binding: String,
        min: f64,
        max: f64,
        unit: String,
        precision: u8,
        action: String,
    },
    DragValue {
        binding: String,
        min: f64,
        max: f64,
        action: String,
    },
    Select {
        binding: String,
        action: String,
        options: Vec<SelectOption>,
        searchable: bool,
    },
    CommandPalette {
        commands: Vec<CommandEntry>,
        action: String,
        placeholder: Option<String>,
    },
    Diff {
        old: DiffSource,
        new: DiffSource,
        mode: Option<DiffMode>,
    },
    FontPicker {
        binding: String,
        action: String,
    },
    GradientPicker {
        binding: String,
        action: String,
    },
    CurveEditor {
        binding: String,
        action: String,
    },
    Tabs {
        binding: String,
        action: String,
        tabs: Vec<TabItem>,
    },
    Button {
        label: String,
        action: String,
        tone: ButtonTone,
        size: ButtonSize,
        tooltip: Option<String>,
        disabled: Option<Expr>,
        loading: Option<Expr>,
        icon_name: Option<String>,
        content: Option<Box<Widget>>,
    },
    TextField {
        binding: String,
        placeholder: String,
        action: String,
        submit_action: Option<String>,
        invalid: Option<Expr>,
        password: Option<Expr>,
        allow_reveal: Option<Expr>,
    },
    FormField {
        label: String,
        error_binding: Option<String>,
        child: Box<Widget>,
    },
    TextArea {
        binding: String,
        placeholder: String,
        height: u32,
        action: String,
        submit_action: Option<String>,
    },
    Svg {
        source: String,
        width: u32,
        height: u32,
    },
    Icon {
        name: String,
        size: u32,
        color: Option<String>,
    },
    Image {
        source: String,
        width: u32,
        height: u32,
    },
    AssetImage {
        asset_id: String,
        revision: u64,
        width: u32,
        height: u32,
    },
    Checkbox {
        label: String,
        binding: String,
        mixed: Option<Expr>,
        action: String,
    },
    Rating {
        binding: String,
        max: u8,
        action: String,
    },
    If {
        condition: Expr,
        then_widget: Box<Widget>,
        else_widget: Option<Box<Widget>>,
    },
    Responsive {
        #[allow(dead_code)]
        breakpoint: u32,
        narrow: Box<Widget>,
        wide: Box<Widget>,
    },
    ComponentCall {
        name: String,
        arguments: Vec<(String, Expr)>,
        children: Option<Box<Widget>>,
    },
    Slot,
    ForEach {
        collection: String,
        item_name: String,
        key_field: String,
        filter: Option<Expr>,
        sort_by: Option<String>,
        sort_descending: bool,
        height: Option<u32>,
        row_height: Option<u32>,
        overscan: Option<u32>,
        adaptive_grid: Option<AdaptiveGridOptions>,
        source_id: String,
        body: Box<Widget>,
    },
    Tree {
        collection: String,
        height: u32,
        row_height: u32,
        overscan: u32,
        source_id: String,
        key_field: String,
        depth_field: String,
        label_field: String,
        has_children_field: String,
        expanded_field: String,
        selected_field: String,
        select_action: String,
        toggle_action: String,
    },
    Table {
        collection: String,
        key_field: String,
        height: u32,
        row_height: u32,
        overscan: u32,
        horizontal_scroll: Option<u32>,
        source_id: String,
        sort_action: Option<String>,
        sort_field: Option<String>,
        sort_descending: Option<String>,
        filter: Option<String>,
        selected_field: Option<String>,
        select_action: Option<String>,
        columns: Vec<TableColumn>,
        frozen_columns: usize,
    },
    DragSource {
        payload: Expr,
        action: String,
        child: Box<Widget>,
    },
    DropTarget {
        action: String,
        #[allow(dead_code)]
        accepts: Vec<String>,
        #[allow(dead_code)]
        preview: Option<String>,
        child: Box<Widget>,
    },
    ContextMenu {
        items: Vec<(String, String)>,
        child: Box<Widget>,
    },
    Tooltip {
        #[allow(dead_code)]
        text: String,
        #[allow(dead_code)]
        shortcut: Option<String>,
        #[allow(dead_code)]
        delay_ms: Option<u32>,
        child: Box<Widget>,
    },
    FocusScope {
        #[allow(dead_code)]
        trap: bool,
        child: Box<Widget>,
    },
    AsyncBoundary {
        binding: String,
        loading: Box<Widget>,
        error: Option<Box<Widget>>,
        cancelled: Option<Box<Widget>>,
        timeout: Option<Box<Widget>>,
        content: Box<Widget>,
    },
    SharedElement {
        #[allow(dead_code)]
        key: String,
        child: Box<Widget>,
    },
    Material {
        #[allow(dead_code)]
        material: String,
        child: Box<Widget>,
    },
    PointerLighting {
        #[allow(dead_code)]
        enabled: bool,
        child: Box<Widget>,
    },
    EditableText {
        binding: String,
        action: String,
        #[allow(dead_code)]
        cancel_action: Option<String>,
        #[allow(dead_code)]
        non_empty: bool,
    },
    SyncScroll {
        #[allow(dead_code)]
        views: Vec<String>,
        #[allow(dead_code)]
        proportional: bool,
        child: Box<Widget>,
    },
    ManagedOverlay {
        #[allow(dead_code)]
        id: String,
        #[allow(dead_code)]
        modal: bool,
        #[allow(dead_code)]
        escape_dismiss: bool,
        #[allow(dead_code)]
        focus_return: bool,
        dismiss_action: Option<String>,
        base: Box<Widget>,
        overlay: Box<Widget>,
    },
    EmptyState {
        collection: String,
        on_empty: Box<Widget>,
        content: Box<Widget>,
    },
    Transformable {
        #[allow(dead_code)]
        handles: Vec<String>,
        #[allow(dead_code)]
        preserve_aspect: bool,
        #[allow(dead_code)]
        snap_grid: Option<u32>,
        child: Box<Widget>,
    },
    NotificationToast {
        #[allow(dead_code)]
        on_success: Option<String>,
        #[allow(dead_code)]
        on_failure: Option<String>,
        child: Box<Widget>,
    },
    CompositeInput {
        label: String,
        children: Vec<Widget>,
    },
    VirtualList {
        collection: String,
        item_name: String,
        key_field: String,
        height: u32,
        row_height: u32,
        overscan: u32,
        adaptive_grid: Option<AdaptiveGridOptions>,
        variable_height: Option<Expr>,
        body: Box<Widget>,
    },
}

#[derive(Debug, Clone)]
enum ProgressBarValue {
    Literal(u8),
    Binding(String),
}

#[derive(Debug, Clone)]
struct TabItem {
    id: String,
    label: String,
    content: Widget,
}

#[derive(Debug, Clone)]
struct TableColumn {
    field: String,
    label: String,
    width: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ThemeMode {
    #[default]
    Light,
    Dark,
}

/// A UI event returned to an embedding host. Text inputs carry `Text`; checkboxes carry `Checked`.
#[derive(Debug, Clone, PartialEq)]
pub struct HostAction {
    pub name: String,
    pub value: Option<ActionValue>,
    /// Stable structural target path, populated for native UI events so a host
    /// can identify the keyed list row that emitted an action.
    pub target: Option<NodePath>,
}

impl HostAction {
    /// Returns the host-owned binding changed by a direct `bind:` control.
    ///
    /// Direct-binding events use an internal action ID on the wire for
    /// backwards compatibility. Hosts should use this accessor instead of
    /// parsing that reserved ID themselves. Named actions return `None`.
    pub fn binding_name(&self) -> Option<&str> {
        self.name.strip_prefix(IMPLICIT_BINDING_ACTION_PREFIX)
    }

    /// Returns whether this event represents a direct binding update.
    pub fn is_binding_update(&self) -> bool {
        self.binding_name().is_some()
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ShortcutModifiers {
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
    pub super_key: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionMode {
    #[default]
    Single,
    Multiple,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionModel {
    pub mode: SelectionMode,
    pub keyboard_nav: bool,
    pub range_key_shift: bool,
    pub toggle_key_primary: bool,
}

impl Default for SelectionModel {
    fn default() -> Self {
        Self {
            mode: SelectionMode::Multiple,
            keyboard_nav: true,
            range_key_shift: true,
            toggle_key_primary: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub command_name: String,
    pub undo_action: Option<String>,
    pub redo_action: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AccessibilityAdaptation {
    pub high_contrast: bool,
    pub reduced_motion: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    #[default]
    LiquidGlass,
    Neumorphic,
    Bloom,
    MeshGradient,
    Iridescent,
    LiquidShape,
    Grain,
    GradientBorder,
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MaterialSpec {
    pub kind: MaterialKind,
    pub blur: f32,
    pub refraction: f32,
    pub tint: Option<[f32; 4]>,
    pub specular_border: f32,
    pub iridescence: f32,
    pub intensity: f32,
    pub radius: f32,
    pub elevation: f32,
    pub light_angle: f32,
    pub roughness: f32,
    pub grain_density: f32,
    pub border_width: f32,
}

impl Default for MaterialSpec {
    fn default() -> Self {
        Self {
            kind: MaterialKind::LiquidGlass,
            blur: 0.0,
            refraction: 0.0,
            tint: None,
            specular_border: 0.0,
            iridescence: 0.0,
            intensity: 1.0,
            radius: 16.0,
            elevation: 0.0,
            light_angle: 0.0,
            roughness: 0.0,
            grain_density: 0.0,
            border_width: 0.0,
        }
    }
}

impl MaterialSpec {
    pub fn is_valid(&self) -> bool {
        let finite = [
            self.blur,
            self.refraction,
            self.specular_border,
            self.iridescence,
            self.intensity,
            self.radius,
            self.elevation,
            self.light_angle,
            self.roughness,
            self.grain_density,
            self.border_width,
        ]
        .into_iter()
        .all(f32::is_finite);
        finite
            && (0.0..=128.0).contains(&self.blur)
            && (0.0..=1.0).contains(&self.refraction)
            && (0.0..=100.0).contains(&self.specular_border)
            && (0.0..=1.0).contains(&self.iridescence)
            && (0.0..=1.0).contains(&self.intensity)
            && (0.0..=128.0).contains(&self.radius)
            && (0.0..=256.0).contains(&self.elevation)
            && (0.0..=360.0).contains(&self.light_angle)
            && (0.0..=1.0).contains(&self.roughness)
            && (0.0..=1.0).contains(&self.grain_density)
            && (0.0..=16.0).contains(&self.border_width)
            && self.tint.is_none_or(|rgba| {
                rgba.into_iter()
                    .all(|value| value.is_finite() && (0.0..=1.0).contains(&value))
            })
    }

    /// Returns whether every configured material effect is implemented by the
    /// current renderer. Values may be structurally valid while still being
    /// unsupported; rejecting those values prevents silent visual no-ops.
    pub fn is_render_supported(&self) -> bool {
        self.blur == 0.0
            && self.refraction == 0.0
            && self.grain_density == 0.0
            && match self.kind {
                MaterialKind::LiquidGlass => true,
                MaterialKind::Iridescent => self.specular_border > 0.0 && self.iridescence > 0.0,
                MaterialKind::GradientBorder => {
                    self.border_width > 0.0 || self.specular_border > 0.0
                }
                MaterialKind::Neumorphic => self.elevation > 0.0,
                MaterialKind::Bloom => true,
                MaterialKind::MeshGradient => true,
                MaterialKind::LiquidShape | MaterialKind::Grain | MaterialKind::Custom(_) => false,
            }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingSpec {
    pub key: String,
    pub ty_name: String,
    pub label: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub default_value: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WindowSnapRules {
    pub snap_to: Vec<String>,
    pub gap: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorkspaceRestoreSpec {
    pub persist_items: Vec<String>,
    pub restore_on_launch: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShortcutConflictSpec {
    pub strategy: String,
    pub log_conflicts: bool,
}

impl Default for ShortcutConflictSpec {
    fn default() -> Self {
        Self {
            strategy: "first_wins".to_string(),
            log_conflicts: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CommandHistory {
    pub undo_stack: Vec<HistoryEntry>,
    pub redo_stack: Vec<HistoryEntry>,
    pub max_depth: usize,
}

impl CommandHistory {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(10),
        }
    }

    pub fn record(&mut self, entry: HistoryEntry) {
        if entry.undo_action.is_some() {
            self.undo_stack.push(entry);
            if self.undo_stack.len() > self.max_depth {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn pop_undo(&mut self) -> Option<HistoryEntry> {
        let entry = self.undo_stack.pop()?;
        self.redo_stack.push(entry.clone());
        Some(entry)
    }

    pub fn pop_redo(&mut self) -> Option<HistoryEntry> {
        let entry = self.redo_stack.pop()?;
        self.undo_stack.push(entry.clone());
        Some(entry)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionMetadata {
    pub label: Option<String>,
    pub shortcut: Option<String>,
    pub palette: bool,
    pub context_menu: bool,
    pub description: Option<String>,
    pub undo_action: Option<String>,
    pub redo_action: Option<String>,
    pub file_dialog: Option<FileDialogAction>,
    pub file_read: Option<FileReadAction>,
    pub file_write: Option<FileWriteAction>,
}

/// A standard file-read action: loads `path` (a String state holding a file
/// path) into `into` (a `String?` or String state) with UTF-8 contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReadAction {
    pub path: String,
    pub into: String,
}

/// A standard file-write action: writes `from` (a String state) to the file
/// at `path` (a String state), reporting success through the optional
/// `status` Bool?/Bool state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileWriteAction {
    pub path: String,
    pub from: String,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileDialogOperation {
    PickFile,
    SaveFile,
    PickFolder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogAction {
    pub operation: FileDialogOperation,
    pub binding: String,
    pub title: Option<String>,
    pub filter_name: Option<String>,
    pub extensions: Vec<String>,
    pub directory: Option<String>,
    pub file_name: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FileDialogCompletion {
    binding: String,
    path: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FileReadCompletion {
    into: String,
    content: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FileWriteCompletion {
    status: String,
    success: bool,
}

const FILE_DIALOG_COMPLETION_PREFIX: &str = "__ame_file_dialog_completion__";
const FILE_READ_COMPLETION_PREFIX: &str = "__ame_file_read_completion__";
const FILE_WRITE_COMPLETION_PREFIX: &str = "__ame_file_write_completion__";

#[derive(Debug, Clone)]
pub(crate) struct Shortcut {
    pub key: String,
    pub modifiers: ShortcutModifiers,
    pub action: String,
}

/// A loaded `.ame` program with its typed mutable state and desktop window
/// configuration. Use [`AmeRuntime::view_tree`] to render and
/// [`AmeRuntime::invoke_action`] to execute a declared action.
#[derive(Debug)]
pub struct AmeRuntime {
    pub app_name: String,
    pub window: WindowConfig,
    edition: AmeEdition,
    theme: crate::theme::Theme,
    font_profile: Option<crate::font::FontProfile>,
    // Retain the selected preset separately because the C ABI reports light/dark
    // mode even when this runtime also carries per-app token overrides.
    theme_mode: ThemeMode,
    states: HashMap<String, Value>,
    state_types: HashMap<String, AmeType>,
    bindings: HashSet<String>,
    default_bindings: HashMap<String, Value>,
    shortcut_bindings: HashSet<String>,
    view: Widget,
    components: HashMap<String, Component>,
    binding_types: HashMap<String, AmeType>,
    records: HashMap<String, HashMap<String, AmeType>>,
    enum_variants: HashMap<u32, HashSet<String>>,
    enum_names: HashMap<u32, String>,
    record_names: HashMap<u32, String>,
    collection_types: HashMap<String, String>,
    actions: HashMap<String, Vec<ActionStatement>>,
    command_history: CommandHistory,
    selection_models: HashMap<String, SelectionModel>,
    action_metadata: HashMap<String, ActionMetadata>,
    app_event_sender: Option<crate::app::AppEventSender>,
    accessibility_adaptation: AccessibilityAdaptation,
    materials: HashMap<String, MaterialSpec>,
    settings: HashMap<String, SettingSpec>,
    window_snap: WindowSnapRules,
    workspace_restore: WorkspaceRestoreSpec,
    shortcut_conflict: ShortcutConflictSpec,
    shortcuts: Vec<Shortcut>,
    native_menus: Vec<NativeMenu>,
    translations: HashMap<String, HashMap<String, String>>,
    translation_locale_binding: Option<String>,
    translation_fallback_locale: Option<String>,
    host_actions: HashSet<String>,
    host_action_types: HashMap<String, AmeType>,
    drag_value_actions: HashSet<String>,
    current_modifiers: crate::event::KeyModifiers,
    pending_actions: Vec<HostAction>,
    pending_shortcut_capture: Option<PendingShortcutCapture>,
    virtual_list_ranges: HashMap<String, Range<usize>>,
    cached_view_tree: RefCell<Option<Arc<ViewTree>>>,
    // Bindings actually read by the most recently lowered tree. This lets
    // unrelated host state updates leave a valid tree cached.
    view_binding_dependencies: RefCell<HashSet<String>>,
    virtual_list_key_fields: HashMap<String, Vec<String>>,
    binding_generations: HashMap<String, u64>,
    binding_spans: HashMap<String, (usize, usize)>,
    validated_virtual_list_generations: HashMap<(String, String), u64>,
    tree_visibility_cache: TreeVisibilityCache,
    foreach_selection_cache: ForEachSelectionCache,
    virtual_list_source_indices: HashMap<String, usize>,
    frame_metrics_output: bool,
    layout_inspector_output: bool,
    task_manager: Option<crate::task::TaskManager>,
    symbols: Vec<SymbolOccurrence>,
    task_status_bindings: HashMap<u64, runtime::tasks::TaskStatusBindings>,
    task_result_bindings: HashMap<u64, runtime::tasks::TaskResultBinding>,
    source: String,
}

impl AmeRuntime {
    /// Return the current key assignments as a versioned JSON document.
    /// The object is keyed by `.ame` binding name so hosts can persist it as-is.
    pub fn export_shortcut_bindings(&self) -> Result<String, Diagnostic> {
        let mut bindings = std::collections::BTreeMap::new();
        for name in &self.shortcut_bindings {
            let Some(Value::String(value)) = self.states.get(name) else {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("shortcut binding `{name}` is not a String"),
                ));
            };
            bindings.insert(name.clone(), value.clone());
        }
        serde_json::to_string(&ShortcutBindingsFile {
            version: 1,
            bindings,
        })
        .map_err(|error| self.diagnostic(1, 1, format!("could not serialize shortcuts: {error}")))
    }

    /// Import a versioned JSON document produced by `export_shortcut_bindings`.
    /// The update is validated in full before any live binding is changed.
    pub fn import_shortcut_bindings(&mut self, json: &str) -> Result<(), Diagnostic> {
        let file: ShortcutBindingsFile = serde_json::from_str(json).map_err(|error| {
            self.diagnostic(1, 1, format!("invalid shortcut settings JSON: {error}"))
        })?;
        if file.version != 1 {
            return Err(self.diagnostic(
                1,
                1,
                format!("unsupported shortcut settings version {}", file.version),
            ));
        }
        for (name, shortcut) in &file.bindings {
            if !self.shortcut_bindings.contains(name) {
                return Err(self.diagnostic(1, 1, format!("unknown shortcut binding `{name}`")));
            }
            if !shortcut.is_empty() && crate::event::Shortcut::parse(shortcut).is_err() {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("invalid shortcut `{shortcut}` for binding `{name}`"),
                ));
            }
        }
        for (name, shortcut) in file.bindings {
            self.set_binding(&name, Value::String(shortcut))?;
        }
        Ok(())
    }

    fn reset_shortcut_bindings(&mut self) {
        // Reset to the values declared in `.ame`, not empty strings: these are
        // the author's intended defaults and are captured before host edits.
        let defaults = self
            .shortcut_bindings
            .iter()
            .filter_map(|name| {
                self.default_bindings
                    .get(name)
                    .cloned()
                    .map(|value| (name.clone(), value))
            })
            .collect::<Vec<_>>();
        for (name, value) in defaults {
            let _ = self.set_binding(&name, value);
        }
    }

    /// Language edition selected by the project's `ame.toml` manifest.
    pub fn language_edition(&self) -> AmeEdition {
        self.edition
    }

    /// Returns selection model configured for a given target name.
    pub fn selection_model(&self, target: &str) -> Option<&SelectionModel> {
        self.selection_models.get(target)
    }

    /// Returns all registered selection models.
    pub fn selection_models(&self) -> &HashMap<String, SelectionModel> {
        &self.selection_models
    }

    pub fn accessibility_adaptation(&self) -> AccessibilityAdaptation {
        self.accessibility_adaptation
    }

    pub fn material(&self, name: &str) -> Option<&MaterialSpec> {
        self.materials.get(name)
    }

    pub fn materials(&self) -> &HashMap<String, MaterialSpec> {
        &self.materials
    }

    pub fn setting(&self, key: &str) -> Option<&SettingSpec> {
        self.settings.get(key)
    }

    pub fn settings(&self) -> &HashMap<String, SettingSpec> {
        &self.settings
    }

    pub fn window_snap(&self) -> &WindowSnapRules {
        &self.window_snap
    }

    pub fn workspace_restore(&self) -> &WorkspaceRestoreSpec {
        &self.workspace_restore
    }

    pub fn shortcut_conflict(&self) -> &ShortcutConflictSpec {
        &self.shortcut_conflict
    }

    /// Record a command into undo history.
    pub fn record_history(&mut self, command_name: &str) {
        if let Some(meta) = self.action_metadata.get(command_name) {
            let entry = HistoryEntry {
                command_name: command_name.to_string(),
                undo_action: meta.undo_action.clone(),
                redo_action: meta.redo_action.clone(),
            };
            self.command_history.record(entry);
        }
    }

    /// Perform automated undo, returning the action to invoke if available.
    pub fn undo(&mut self) -> Option<String> {
        let entry = self.command_history.pop_undo()?;
        entry.undo_action
    }

    /// Perform automated redo, returning the action to invoke if available.
    pub fn redo(&mut self) -> Option<String> {
        let entry = self.command_history.pop_redo()?;
        entry.redo_action
    }

    pub fn can_undo(&self) -> bool {
        self.command_history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.command_history.can_redo()
    }

    /// Returns action metadata for a given action name.
    pub fn action_metadata(&self, name: &str) -> Option<&ActionMetadata> {
        self.action_metadata.get(name)
    }

    /// Returns all registered action metadata.
    pub fn actions_metadata(&self) -> &HashMap<String, ActionMetadata> {
        &self.action_metadata
    }

    /// Returns list of actions configured for command palette discovery.
    /// Returns whether this runtime has any registered global shortcuts.
    pub fn has_shortcuts(&self) -> bool {
        !self.shortcuts.is_empty()
    }

    pub fn palette_actions(&self) -> Vec<(&str, &ActionMetadata)> {
        self.action_metadata
            .iter()
            .filter(|(_, meta)| meta.palette)
            .map(|(name, meta)| (name.as_str(), meta))
            .collect()
    }

    pub fn state(&self, name: &str) -> Option<&Value> {
        self.states.get(name)
    }

    /// Enable periodic frame timing output for an interactive development preview.
    pub fn set_frame_metrics_output(&mut self, enabled: bool) {
        self.frame_metrics_output = enabled;
    }

    /// Enable layout-bound overlays in an interactive development preview.
    pub fn set_layout_inspector_output(&mut self, enabled: bool) {
        self.layout_inspector_output = enabled;
    }

    /// Exposes declared state values to an embedding host without requiring it
    /// to inspect the serialized view tree.
    pub fn states(&self) -> &HashMap<String, Value> {
        &self.states
    }

    /// Update a host-owned value bound to the UI. The value must keep the type
    /// declared by the `.ame` source.
    pub fn set_binding(&mut self, name: &str, value: Value) -> Result<(), Diagnostic> {
        let (root_name, nested_path) = name
            .split_once('.')
            .map_or((name, None), |(root, path)| (root, Some(path)));
        let (line, column) = self
            .binding_spans
            .get(name)
            .or_else(|| self.binding_spans.get(root_name))
            .copied()
            .unwrap_or((1, 1));
        if !self.bindings.contains(name) {
            return Err(self.diagnostic(line, column, format!("unknown binding `{name}`")));
        }
        if nested_path.is_some() && !self.bindings.contains(root_name) {
            return Err(self.diagnostic(
                line,
                column,
                format!("nested binding `{name}` has no host-owned root binding"),
            ));
        }
        // FAST PATH: If the incoming value is identical to the currently stored value,
        // we can immediately return Ok(()). The existing value has already passed all
        // type verification, enum checking, and non-finite number checks when it was stored.
        let previous_value = nested_path
            .and_then(|path| {
                self.states
                    .get(root_name)
                    .and_then(|root| value_at_path(root, path))
            })
            .or_else(|| self.states.get(name));
        if previous_value == Some(&value) {
            return Ok(());
        }
        let Some(expected) = self.binding_types.get(name) else {
            return Err(self.diagnostic(
                line,
                column,
                format!("binding `{name}` has no declared type; runtime state is inconsistent"),
            ));
        };
        if contains_non_finite_float(&value) {
            return Err(self.diagnostic(
                line,
                column,
                format!("binding `{name}` cannot contain a non-finite Float"),
            ));
        }
        if let AmeType::Enum(enum_id) = expected {
            let is_valid = matches!(&value, Value::String(case)
                if self.enum_variants.get(enum_id).is_some_and(|variants| variants.contains(case)));
            if !is_valid {
                let type_name = self
                    .enum_names
                    .get(enum_id)
                    .map(String::as_str)
                    .unwrap_or("enum");
                return Err(self.diagnostic(
                    line,
                    column,
                    format!("binding `{name}` expects a valid `{type_name}` case"),
                ));
            }
        }
        let item_record = self.collection_types.get(name).map(String::as_str);
        // JSON has one numeric representation in JavaScript, and encoders in
        // several hosts serialize an integral Float (for example 1.0) as an
        // integer token. The declared binding type is authoritative, so accept
        // a safe integer token for Float fields and normalize it here.
        let value = normalize_binding_numbers(*expected, item_record, value, &self.records);
        let value = optionalize(*expected, value);
        // In case normalization changed the representation, check if the normalized value equals previous value.
        if previous_value == Some(&value) {
            return Ok(());
        }
        let list_validation = if *expected == AmeType::ListRecord {
            item_record.and_then(|record_name| {
                self.records.get(record_name).map(|record_fields| {
                    let key_fields = self
                        .virtual_list_key_fields
                        .get(name)
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    validate_list_record_binding(
                        &value,
                        record_fields,
                        key_fields,
                        &self.records,
                        &self.enum_variants,
                    )
                })
            })
        } else {
            None
        };
        if let Some(result) = list_validation {
            if let Err(error) = result {
                match error {
                    ListBindingValidationError::TypeMismatch => {
                        let expected_name = item_record
                            .map(|item| format!("List<{item}>"))
                            .unwrap_or_else(|| expected.name().to_owned());
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!(
                                "binding `{name}` expects {expected_name}, got {}",
                                value.type_name()
                            ),
                        ));
                    }
                    ListBindingValidationError::Key(message) => {
                        return Err(self.diagnostic(
                            line,
                            column,
                            format!("binding `{name}`: {message}"),
                        ));
                    }
                }
            }
        } else if !value_matches_type(
            expected,
            item_record,
            &value,
            &self.records,
            &self.enum_variants,
        ) {
            let expected_name = item_record
                .map(|item| format!("List<{item}>"))
                .unwrap_or_else(|| expected.name().to_owned());
            return Err(self.diagnostic(
                line,
                column,
                format!(
                    "binding `{name}` expects {expected_name}, got {}",
                    value.type_name()
                ),
            ));
        }
        let generation = self.binding_generations.entry(name.to_owned()).or_default();
        *generation = generation.saturating_add(1);
        let generation = *generation;
        if let Some(key_fields) = self.virtual_list_key_fields.get(name) {
            for key_field in key_fields {
                self.validated_virtual_list_generations
                    .insert((name.to_owned(), key_field.clone()), generation);
            }
        }
        if let Some(path) = nested_path {
            let Some(mut root) = self.states.get(root_name).cloned() else {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("nested binding `{name}` has no runtime root value"),
                ));
            };
            if !set_value_at_path(&mut root, path, value) {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("nested binding path `{name}` no longer matches its record"),
                ));
            }
            self.states.insert(root_name.to_owned(), root);
        } else {
            self.states.insert(name.to_owned(), value);
        }
        self.invalidate_view_tree_for_bindings(&[name.to_owned()]);
        Ok(())
    }

    /// Parser-resolved symbol occurrences for the language server.
    pub fn symbols(&self) -> &[SymbolOccurrence] {
        &self.symbols
    }

    /// Take the next named event emitted by a host action declaration.
    /// Direct-binding updates remain queued for [`Self::take_pending_event`].
    pub fn take_pending_action(&mut self) -> Option<String> {
        let index = self
            .pending_actions
            .iter()
            .position(|event| !event.is_binding_update())?;
        Some(self.pending_actions.remove(index).name)
    }

    /// Take a named host event together with its typed control value, if any.
    pub fn take_pending_event(&mut self) -> Option<HostAction> {
        if self.pending_actions.is_empty() {
            None
        } else {
            Some(self.pending_actions.remove(0))
        }
    }

    /// Launch a minimal desktop preview for this `.ame` program. Applications
    /// should embed the runtime in their host so host actions can be handled.
    pub fn run(self) -> Result<(), winit::error::EventLoopError> {
        crate::app::run(self)
    }

    /// Launch this `.ame` program from an Android `android_main` entry point.
    /// The `AndroidApp` handle connects winit to NativeActivity surface and
    /// lifecycle events.
    #[cfg(target_os = "android")]
    pub fn run_android(
        self,
        android_app: crate::app::AndroidApp,
    ) -> Result<(), winit::error::EventLoopError> {
        crate::app::run_android(android_app, self)
    }

    /// Launches a native preview and recompiles the source after each saved edit.
    /// A failed compile is reported to stderr while the last valid UI stays open.
    pub fn run_with_reload(
        self,
        path: impl Into<PathBuf>,
        initial_source: String,
    ) -> Result<(), winit::error::EventLoopError> {
        let path = path.into();
        let frame_metrics_output = self.frame_metrics_output;
        let layout_inspector_output = self.layout_inspector_output;
        crate::app::run_with(move |context| {
            let revision = context.state(0_u64);
            let (sender, receiver) = mpsc::channel();
            let (watch_sender, watch_receiver) = mpsc::channel();
            let watcher_wake = watch_sender.clone();
            let stop = Arc::new(AtomicBool::new(false));
            let watcher_stop = Arc::clone(&stop);
            let watcher_revision = revision.clone();
            let watcher_path = path.clone();
            if let Err(error) = thread::Builder::new()
                .name("ame-preview-watch".to_owned())
                .spawn(move || {
                    watch_source(
                        watcher_path,
                        initial_source,
                        sender,
                        watcher_wake,
                        watch_receiver,
                        watcher_revision,
                        watcher_stop,
                    );
                })
            {
                eprintln!("amec preview: could not start file watcher: {error}");
            }
            PreviewApp {
                runtime: self,
                frame_metrics_output,
                layout_inspector_output,
                reload_error: None,
                receiver,
                revision,
                stop,
                watch_wake: watch_sender,
            }
        })
    }

    /// Dispatch a declared action. Host-declared actions are queued for the
    /// embedding application; presentation-local action blocks execute here.
    pub fn invoke_action(&mut self, name: &str) -> Result<(), Diagnostic> {
        self.invoke_action_with_context(name, None, None, crate::event::KeyModifiers::default())
    }

    fn invoke_action_with_context(
        &mut self,
        name: &str,
        value: Option<ActionValue>,
        target: Option<NodePath>,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<(), Diagnostic> {
        if let Some(spec) = self
            .action_metadata
            .get(name)
            .and_then(|metadata| metadata.file_dialog.clone())
        {
            return self.launch_file_dialog(spec);
        }
        if let Some(spec) = self
            .action_metadata
            .get(name)
            .and_then(|metadata| metadata.file_read.clone())
        {
            return self.launch_file_read(spec);
        }
        if let Some(spec) = self
            .action_metadata
            .get(name)
            .and_then(|metadata| metadata.file_write.clone())
        {
            return self.launch_file_write(spec);
        }
        if self.host_actions.contains(name) {
            let drag_value_action = self.drag_value_actions.contains(name);
            if let Some(value) = &value {
                let actual = match value {
                    ActionValue::Text(_) if drag_value_action => AmeType::Float,
                    ActionValue::Text(_) => AmeType::String,
                    ActionValue::Checked(_) => AmeType::Bool,
                    ActionValue::Number(value) if value.is_finite() => AmeType::Float,
                    // Drop targets are declared as string-payload actions, but
                    // carry insertion position alongside that payload.
                    ActionValue::Drop { .. } | ActionValue::Selection { .. } => AmeType::String,
                    ActionValue::Number(_) => {
                        return Err(self.diagnostic(
                            1,
                            1,
                            "numeric host action value must be finite".to_owned(),
                        ));
                    }
                };
                // An unannotated host action is allowed to receive a control's
                // typed payload; only actions with an explicit type contract
                // need an exact match. Requiring Some(actual) here silently
                // discarded ordinary String/Bool control and recorder events.
                if !drag_value_action
                    && self
                        .host_action_types
                        .get(name)
                        .is_some_and(|expected| expected != &actual)
                {
                    return Err(self.diagnostic(
                        1,
                        1,
                        format!(
                            "host action `{name}` does not accept {} values",
                            actual.name()
                        ),
                    ));
                }
            } else if self.host_action_types.contains_key(name) {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("host action `{name}` requires a typed value"),
                ));
            }
            self.pending_actions.push(HostAction {
                name: name.to_owned(),
                value,
                target,
            });
            return Ok(());
        }
        let statements = self
            .actions
            .get(name)
            .cloned()
            .ok_or_else(|| self.diagnostic(1, 1, format!("unknown action `{name}`")))?;
        let mut updates = HashMap::new();
        self.execute_action_statements(&statements, modifiers, &mut updates)
            .map_err(|message| self.diagnostic(1, 1, message))?;
        let changed_bindings: Vec<_> = updates
            .iter()
            .filter(|(binding, value)| self.states.get(*binding) != Some(*value))
            .map(|(binding, _)| binding.clone())
            .collect();
        let has_changes = !changed_bindings.is_empty();
        // Validate every changed collection before mutating generation metadata
        // so a rejected multi-binding action cannot leave partial bookkeeping.
        for binding in &changed_bindings {
            if let (Some(key_fields), Some(Value::List(items))) = (
                self.virtual_list_key_fields.get(binding),
                updates.get(binding),
            ) {
                for key_field in key_fields {
                    validate_virtual_list_keys(items, key_field).map_err(|message| {
                        self.diagnostic(1, 1, format!("binding `{binding}`: {message}"))
                    })?;
                }
            }
        }
        for binding in &changed_bindings {
            let generation = self.binding_generations.entry(binding.clone()).or_default();
            *generation = generation.saturating_add(1);
            if let Some(key_fields) = self.virtual_list_key_fields.get(binding) {
                for key_field in key_fields {
                    self.validated_virtual_list_generations
                        .insert((binding.clone(), key_field.clone()), *generation);
                }
            }
        }
        if has_changes {
            self.invalidate_view_tree_for_bindings(&changed_bindings);
        }
        self.states.extend(updates);
        Ok(())
    }

    fn launch_file_dialog(&self, spec: FileDialogAction) -> Result<(), Diagnostic> {
        let Some(sender) = self.app_event_sender.clone() else {
            return Err(self.diagnostic(
                1,
                1,
                "native file dialogs are only available in the desktop runtime".to_owned(),
            ));
        };
        let mut dialog = crate::platform::NativeFileDialog::new();
        if let Some(title) = spec.title {
            dialog = dialog.set_title(title);
        }
        if let Some(directory) = spec.directory {
            dialog = dialog.set_directory(directory);
        }
        if let Some(file_name) = spec.file_name {
            dialog = dialog.set_file_name(file_name);
        }
        if let Some(filter_name) = spec.filter_name {
            let extensions = spec
                .extensions
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>();
            dialog = dialog.add_filter(filter_name, &extensions);
        }
        let binding = spec.binding;
        let complete = move |path: Option<PathBuf>| {
            let completion = FileDialogCompletion {
                binding,
                path: path.map(|path| path.to_string_lossy().into_owned()),
            };
            if let Ok(payload) = serde_json::to_string(&completion) {
                let _ = sender.send(format!("{FILE_DIALOG_COMPLETION_PREFIX}{payload}"));
            }
        };
        match spec.operation {
            FileDialogOperation::PickFile => dialog.pick_file_async(complete),
            FileDialogOperation::SaveFile => dialog.save_file_async(complete),
            FileDialogOperation::PickFolder => dialog.pick_folder_async(complete),
        }
        Ok(())
    }

    /// Loads the file at the path state into the `into` binding. Desktop
    /// runtimes read on a worker thread; runtimes without an event sender
    /// (headless previews) read inline so tests stay deterministic.
    fn launch_file_read(&mut self, spec: FileReadAction) -> Result<(), Diagnostic> {
        let path = match self.states.get(&spec.path) {
            Some(Value::String(path)) => path.clone(),
            other => {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!(
                        "file_read path `{}` must be a String, got {other:?}",
                        spec.path
                    ),
                ));
            }
        };
        let apply = |runtime: &mut Self, content: Option<String>| {
            let value = Value::Optional(content.map(|content| Box::new(Value::String(content))));
            if let Err(error) = runtime.set_binding(&spec.into, value) {
                eprintln!("ame: could not apply file read result: {error}");
            }
        };
        match self.app_event_sender.clone() {
            Some(sender) => {
                let into = spec.into.clone();
                std::thread::spawn(move || {
                    let content = std::fs::read_to_string(&path).ok();
                    let completion = FileReadCompletion { into, content };
                    if let Ok(payload) = serde_json::to_string(&completion) {
                        let _ = sender.send(format!("{FILE_READ_COMPLETION_PREFIX}{payload}"));
                    }
                });
            }
            None => {
                let content = std::fs::read_to_string(&path).ok();
                apply(self, content);
            }
        }
        Ok(())
    }

    /// Writes the `from` state to the file at the path state, reporting
    /// success through the optional `status` binding when declared.
    fn launch_file_write(&mut self, spec: FileWriteAction) -> Result<(), Diagnostic> {
        let path = match self.states.get(&spec.path) {
            Some(Value::String(path)) => path.clone(),
            other => {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!(
                        "file_write path `{}` must be a String, got {other:?}",
                        spec.path
                    ),
                ));
            }
        };
        let content = match self.states.get(&spec.from) {
            Some(Value::String(content)) => Some(content.clone()),
            Some(Value::Optional(Some(boxed))) => match boxed.as_ref() {
                Value::String(content) => Some(content.clone()),
                other => {
                    return Err(self.diagnostic(
                        1,
                        1,
                        format!(
                            "file_write source `{}` must be a String, got Some({other:?})",
                            spec.from
                        ),
                    ));
                }
            },
            // A null source is a no-op that reports an unsuccessful write.
            Some(Value::Optional(None)) => None,
            other => {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!(
                        "file_write source `{}` must be a String, got {other:?}",
                        spec.from
                    ),
                ));
            }
        };
        let apply = |runtime: &mut Self, success: bool| {
            if let Some(status) = &spec.status {
                let value = Value::Optional(Some(Box::new(Value::Bool(success))));
                if let Err(error) = runtime.set_binding(status, value) {
                    eprintln!("ame: could not apply file write status: {error}");
                }
            }
        };
        match (self.app_event_sender.clone(), content) {
            (Some(sender), Some(content)) => {
                let status = spec.status.clone();
                std::thread::spawn(move || {
                    let success = std::fs::write(&path, content).is_ok();
                    if let Some(status) = status {
                        let completion = FileWriteCompletion { status, success };
                        if let Ok(payload) = serde_json::to_string(&completion) {
                            let _ = sender.send(format!("{FILE_WRITE_COMPLETION_PREFIX}{payload}"));
                        }
                    }
                });
            }
            (Some(sender), None) => {
                if let Some(status) = spec.status {
                    let completion = FileWriteCompletion {
                        status,
                        success: false,
                    };
                    if let Ok(payload) = serde_json::to_string(&completion) {
                        let _ = sender.send(format!("{FILE_WRITE_COMPLETION_PREFIX}{payload}"));
                    }
                }
            }
            (None, content) => {
                let success = content
                    .map(|content| std::fs::write(&path, content).is_ok())
                    .unwrap_or(false);
                apply(self, success);
            }
        }
        Ok(())
    }

    fn execute_action_statements(
        &self,
        statements: &[ActionStatement],
        modifiers: crate::event::KeyModifiers,
        updates: &mut HashMap<String, Value>,
    ) -> Result<(), String> {
        for statement in statements {
            match statement {
                ActionStatement::Assignment(assignment) => {
                    let state = ActionStateOverlay {
                        base: &self.states,
                        updates,
                        modifiers,
                    };
                    let value = evaluate(&assignment.value, &state)?;
                    let value = self
                        .state_types
                        .get(&assignment.name)
                        .copied()
                        .map(|ty| optionalize(ty, value.clone()))
                        .unwrap_or(value);
                    if let Some((root_name, path)) = assignment.name.split_once('.') {
                        let Some(mut root) = updates
                            .get(root_name)
                            .cloned()
                            .or_else(|| self.states.get(root_name).cloned())
                        else {
                            return Err(format!(
                                "nested state `{}` has no root record",
                                assignment.name
                            ));
                        };
                        if !set_value_at_path(&mut root, path, value) {
                            return Err(format!(
                                "nested state path `{}` is invalid",
                                assignment.name
                            ));
                        }
                        updates.insert(root_name.to_owned(), root);
                    } else {
                        updates.insert(assignment.name.clone(), value);
                    }
                }
                ActionStatement::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    let state = ActionStateOverlay {
                        base: &self.states,
                        updates,
                        modifiers,
                    };
                    let branch = match evaluate(condition, &state)? {
                        Value::Bool(true) => then_branch,
                        Value::Bool(false) => else_branch,
                        _ => return Err("if condition did not evaluate to Bool".to_owned()),
                    };
                    self.execute_action_statements(branch, modifiers, updates)?;
                }
            }
        }
        Ok(())
    }

    /// Dispatch a control event emitted by a text field or checkbox.
    pub fn invoke_action_with_value(
        &mut self,
        name: &str,
        value: ActionValue,
    ) -> Result<(), Diagnostic> {
        if !self.host_actions.contains(name) {
            return Err(self.diagnostic(1, 1, format!("unknown host action `{name}`")));
        }
        self.invoke_action_with_context(
            name,
            Some(value),
            None,
            crate::event::KeyModifiers::default(),
        )
    }

    pub fn view_tree(&self) -> Result<ViewTree, Diagnostic> {
        self.cached_view_tree_arc().map(|tree| (*tree).clone())
    }

    fn cached_view_tree_arc(&self) -> Result<Arc<ViewTree>, Diagnostic> {
        if let Some(tree) = self.cached_view_tree.borrow().as_ref() {
            return Ok(Arc::clone(tree));
        }
        let tree = Arc::new(self.build_view_tree()?);
        *self.cached_view_tree.borrow_mut() = Some(Arc::clone(&tree));
        Ok(tree)
    }

    fn invalidate_view_tree(&self) {
        *self.cached_view_tree.borrow_mut() = None;
    }

    fn invalidate_view_tree_for_bindings(&self, changed: &[String]) {
        if self.cached_view_tree.borrow().is_none() {
            return;
        }
        let dependencies = self.view_binding_dependencies.borrow();
        let affects_view = changed.iter().any(|name| {
            dependencies.iter().any(|dependency| {
                dependency == name
                    || dependency
                        .strip_prefix(name)
                        .is_some_and(|suffix| suffix.starts_with('.'))
                    || name
                        .strip_prefix(dependency)
                        .is_some_and(|suffix| suffix.starts_with('.'))
            })
        });
        drop(dependencies);
        if affects_view {
            self.invalidate_view_tree();
        }
    }

    fn build_view_tree(&self) -> Result<ViewTree, Diagnostic> {
        let profile = std::env::var_os("AME_UI_PROFILE").is_some();
        let started = Instant::now();
        let lookup = RuntimeLookup {
            states: &self.states,
            translations: &self.translations,
            translation_locale_binding: self.translation_locale_binding.as_deref(),
            translation_fallback_locale: self.translation_fallback_locale.as_deref(),
            materials: &self.materials,
            virtual_list_ranges: &self.virtual_list_ranges,
            binding_generations: &self.binding_generations,
            validated_virtual_list_generations: &self.validated_virtual_list_generations,
            tree_visibility_cache: &self.tree_visibility_cache,
            foreach_selection_cache: &self.foreach_selection_cache,
            virtual_list_source_indices: &self.virtual_list_source_indices,
            virtual_list_range_cursors: RefCell::new(HashMap::new()),
            reads: RefCell::new(HashSet::new()),
        };
        let view = lower::lower_widget(&self.view, &lookup, &self.components, &mut Vec::new())
            .map_err(|message| self.diagnostic(1, 1, message))?;
        let dependencies = lookup.reads.borrow().clone();
        let lowered = Instant::now();
        let mut tree = view
            .build()
            .map(|built| built.tree)
            .map_err(|error| self.diagnostic(1, 1, error.to_string()))?;
        assign_virtual_list_source_ids(
            &mut tree.root,
            &self.virtual_list_source_indices,
            &mut HashMap::new(),
        );
        // Track only the active branches of this snapshot. A state change
        // which switches a branch invalidates the tree and refreshes this set.
        *self.view_binding_dependencies.borrow_mut() = dependencies;
        if profile {
            let mut pending = vec![&tree.root];
            let mut nodes = 0usize;
            while let Some(node) = pending.pop() {
                nodes += 1;
                pending.extend(&node.children);
            }
            eprintln!(
                "ame-ui .ame tree lower={:.2}ms build_validate={:.2}ms nodes={nodes}",
                lowered.duration_since(started).as_secs_f64() * 1000.0,
                Instant::now().duration_since(lowered).as_secs_f64() * 1000.0,
            );
        }
        Ok(tree)
    }

    /// Return the current `.ame` UI as a subtree that can be composed with
    /// Rust-authored `View` nodes during a gradual migration.
    pub fn embedded_view(&self) -> Result<View, Diagnostic> {
        self.view_tree().map(View::embedded_tree)
    }

    fn diagnostic(&self, line: usize, column: usize, message: String) -> Diagnostic {
        Diagnostic {
            source: self.source.clone(),
            line,
            column,
            message,
            related: Vec::new(),
        }
    }
}

impl AmeRuntime {
    fn finish_shortcut_capture(&mut self) -> Option<PendingShortcutCapture> {
        let pending = self.pending_shortcut_capture.take()?;
        self.states.remove(SHORTCUT_RECORDING_STATE);
        self.invalidate_view_tree();
        Some(pending)
    }

    fn capture_shortcut_key(&mut self, key: &str, modifiers: crate::event::KeyModifiers) -> bool {
        let key = normalize_shortcut_key(key);
        if key.eq_ignore_ascii_case("Escape") {
            if let Some(capture) = self.finish_shortcut_capture() {
                // Keep the row ID and outcome together for hosts that persist shortcut changes.
                let result = format!("{}\t<canceled>", capture.binding_id);
                let _ = self.invoke_action_with_context(
                    &capture.action,
                    Some(ActionValue::Text(result)),
                    None,
                    modifiers,
                );
            }
            return true;
        }
        if matches!(
            key.to_ascii_lowercase().as_str(),
            "shift" | "control" | "ctrl" | "alt" | "super" | "meta"
        ) {
            return true;
        }

        let assignment = if modifiers.is_empty()
            && (key.eq_ignore_ascii_case("Backspace") || key.eq_ignore_ascii_case("Delete"))
        {
            String::new()
        } else {
            let mut parts = Vec::with_capacity(4);
            if modifiers.is_primary() {
                parts.push("Primary");
            } else {
                if modifiers.control {
                    parts.push("Ctrl");
                }
                if modifiers.super_key {
                    parts.push("Win");
                }
            }
            if modifiers.alt {
                parts.push("Alt");
            }
            if modifiers.shift {
                parts.push("Shift");
            }
            let printable_key = if key.chars().count() == 1 {
                key.to_ascii_uppercase()
            } else {
                key
            };
            let pattern = if parts.is_empty() {
                printable_key
            } else {
                format!("{}+{printable_key}", parts.join("+"))
            };
            if crate::event::Shortcut::parse(&pattern).is_err() {
                return true;
            }
            pattern
        };
        let Some(capture) = self.finish_shortcut_capture() else {
            return true;
        };
        if let Err(error) = self.set_binding(&capture.binding, Value::String(assignment.clone())) {
            eprintln!(
                "ame: could not record shortcut `{}`: {error}",
                capture.binding_id
            );
        }
        // The row ID disambiguates shared record actions; the binding itself is already updated.
        let result = format!("{}\t{assignment}", capture.binding_id);
        let _ = self.invoke_action_with_context(
            &capture.action,
            Some(ActionValue::Text(result)),
            None,
            modifiers,
        );
        true
    }
}

impl crate::app::App for AmeRuntime {
    fn on_event_loop_ready(&mut self, sender: crate::app::AppEventSender) {
        self.app_event_sender = Some(sender);
    }

    fn on_task_manager_ready(&mut self, tasks: crate::task::TaskManager) {
        self.task_manager = Some(tasks);
    }

    fn theme(&self) -> crate::theme::Theme {
        self.theme
    }

    fn font_family(&self) -> Option<&str> {
        self.font_profile
            .as_ref()
            .and_then(|profile| profile.default_family.as_deref())
    }

    fn font_profile(&self) -> Option<&crate::font::FontProfile> {
        self.font_profile.as_ref()
    }

    fn window_config(&self) -> WindowConfig {
        self.window.clone()
    }

    fn native_menus(&self) -> Vec<NativeMenu> {
        self.native_menus.clone()
    }

    fn on_native_menu_action(&mut self, id: &str) {
        if let Err(error) = self.invoke_action(id) {
            eprintln!("ame: native menu action `{id}` failed: {error}");
        }
    }

    fn on_shortcut(&mut self, key: &str, modifiers: crate::event::KeyModifiers) -> bool {
        if self.pending_shortcut_capture.is_some() {
            return self.capture_shortcut_key(key, modifiers);
        }
        let platform = crate::platform::DesktopPlatform::current();
        let key = normalize_shortcut_key(key);
        let Some(shortcut) = self.shortcuts.iter().find(|shortcut| {
            let expected_control = shortcut.modifiers.control
                || (shortcut.modifiers.primary
                    && platform != crate::platform::DesktopPlatform::MacOs);
            let expected_super = shortcut.modifiers.super_key
                || (shortcut.modifiers.primary
                    && platform == crate::platform::DesktopPlatform::MacOs);
            shortcut.key.eq_ignore_ascii_case(&key)
                && modifiers.shift == shortcut.modifiers.shift
                && modifiers.alt == shortcut.modifiers.alt
                && modifiers.control == expected_control
                && modifiers.super_key == expected_super
        }) else {
            return false;
        };
        let action = shortcut.action.clone();
        self.invoke_action_with_context(&action, None, None, modifiers)
            .is_ok()
    }

    fn has_global_shortcuts(&self) -> bool {
        !self.shortcuts.is_empty() || self.pending_shortcut_capture.is_some()
    }

    fn captures_keyboard_input(&self) -> bool {
        self.pending_shortcut_capture.is_some()
    }

    fn on_frame_metrics(&mut self, metrics: FrameMetrics) {
        if self.frame_metrics_output && metrics.frame_index.is_multiple_of(30) {
            eprintln!(
                "amec metrics frame={} fps={:.1} interval={:.2}ms tree={:.2}ms ui={:.2}ms canvas={:.2}ms canvas_texture_draws={} canvas_texture_bytes={} canvas_tree_reused={} gpu_submit_cpu={:.2}ms nodes={} cache_text={:.2}MiB cache_image={:.2}MiB cache_assets={:.2}MiB cache_entries={} scenes={} text_buffers={} slow={}",
                metrics.frame_index,
                metrics.frames_per_second,
                metrics.frame_interval_ms,
                metrics.tree_build_ms,
                metrics.ui_record_ms,
                metrics.canvas_record_ms,
                metrics.canvas_texture_draws,
                metrics.canvas_texture_bytes_referenced,
                metrics.reused_view_tree,
                metrics.gpu_submit_ms,
                metrics.node_count,
                metrics.cache.text_bytes as f64 / (1024.0 * 1024.0),
                metrics.cache.image_bytes as f64 / (1024.0 * 1024.0),
                metrics.cache.asset_bytes as f64 / (1024.0 * 1024.0),
                metrics.cache.entries,
                metrics.cache.scene_entries,
                metrics.cache.text_buffers,
                metrics.slow_frame,
            );
        }
    }

    fn show_frame_metrics_overlay(&self) -> bool {
        self.frame_metrics_output
    }

    fn show_layout_inspector_overlay(&self) -> bool {
        self.layout_inspector_output
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        self.view_tree().ok()
    }

    fn try_shared_view_tree(&mut self) -> Result<Option<ViewTree>, String> {
        self.view_tree()
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn try_shared_view_tree_arc(&mut self) -> Result<Option<Arc<ViewTree>>, String> {
        self.cached_view_tree_arc()
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn set_virtual_list_ranges(&mut self, ranges: &HashMap<String, Range<usize>>) {
        if self.virtual_list_ranges != *ranges {
            self.virtual_list_ranges.clone_from(ranges);
            self.invalidate_view_tree();
        }
    }

    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        if let crate::event::AmeEvent::TaskUpdated { task_id } = event
            && let Some(snapshot) = self
                .task_manager
                .as_ref()
                .and_then(|tasks| tasks.snapshot_by_id(*task_id))
        {
            self.update_task_status_bindings(*task_id, &snapshot);
        }
        if let crate::event::AmeEvent::AppMessage(message) = event
            && let Some(payload) = message.strip_prefix(FILE_DIALOG_COMPLETION_PREFIX)
        {
            match serde_json::from_str::<FileDialogCompletion>(payload) {
                Ok(completion) => {
                    let value =
                        Value::Optional(completion.path.map(|path| Box::new(Value::String(path))));
                    if let Err(error) = self.set_binding(&completion.binding, value) {
                        eprintln!("ame: could not apply file dialog result: {error}");
                    }
                }
                Err(error) => eprintln!("ame: invalid file dialog completion: {error}"),
            }
            return;
        }
        if let crate::event::AmeEvent::AppMessage(message) = event
            && let Some(payload) = message.strip_prefix(FILE_READ_COMPLETION_PREFIX)
        {
            match serde_json::from_str::<FileReadCompletion>(payload) {
                Ok(completion) => {
                    let value = Value::Optional(
                        completion
                            .content
                            .map(|content| Box::new(Value::String(content))),
                    );
                    if let Err(error) = self.set_binding(&completion.into, value) {
                        eprintln!("ame: could not apply file read result: {error}");
                    }
                }
                Err(error) => eprintln!("ame: invalid file read completion: {error}"),
            }
            return;
        }
        if let crate::event::AmeEvent::AppMessage(message) = event
            && let Some(payload) = message.strip_prefix(FILE_WRITE_COMPLETION_PREFIX)
        {
            match serde_json::from_str::<FileWriteCompletion>(payload) {
                Ok(completion) => {
                    let value = Value::Optional(Some(Box::new(Value::Bool(completion.success))));
                    if let Err(error) = self.set_binding(&completion.status, value) {
                        eprintln!("ame: could not apply file write status: {error}");
                    }
                }
                Err(error) => eprintln!("ame: invalid file write completion: {error}"),
            }
            return;
        }
        if let crate::event::AmeEvent::Key { modifiers, .. } = event {
            self.current_modifiers = *modifiers;
        } else if matches!(
            event,
            crate::event::AmeEvent::Focused(false)
                | crate::event::AmeEvent::AppSuspended
                | crate::event::AmeEvent::CloseRequested
        ) {
            self.current_modifiers = crate::event::KeyModifiers::default();
        }
        if matches!(
            event,
            crate::event::AmeEvent::Focused(false) | crate::event::AmeEvent::AppSuspended
        ) && self.pending_shortcut_capture.is_some()
        {
            self.finish_shortcut_capture();
        }
        if let crate::event::AmeEvent::ActionInvoked {
            target,
            action_id,
            value,
        } = event
        {
            // Compile-time validation guarantees that declared button actions
            // exist; runtime evaluation can still fail (for example overflow).
            let target_info = self.cached_view_tree_arc().ok().and_then(|tree| {
                tree.node(*target).map(|node| {
                    let sort_binding = match &node.kind {
                        crate::view::ViewKind::Button {
                            action_id: Some(button_action),
                            action_value: Some(button_value),
                            sort_field_binding: Some(field_binding),
                            sort_descending_binding,
                            ..
                        } if button_action == action_id
                            && matches!(value, Some(ActionValue::Text(value)) if value == button_value) =>
                        {
                            Some((
                                field_binding.clone(),
                                sort_descending_binding.clone(),
                                button_value.clone(),
                            ))
                        }
                        _ => None,
                    };
                    (node.identity.clone(), sort_binding)
                })
            });
            let identity = target_info.as_ref().map(|(identity, _)| identity.clone());
            if let Some(group_key) = action_id.strip_prefix(SHORTCUT_GROUP_ACTION_PREFIX) {
                let state_key = format!("{SHORTCUT_GROUP_COLLAPSED_PREFIX}{group_key}");
                let collapsed = matches!(self.states.get(&state_key), Some(Value::Bool(true)));
                self.states.insert(state_key, Value::Bool(!collapsed));
                self.invalidate_view_tree();
                return;
            }
            if let Some(action) = action_id.strip_prefix(SHORTCUT_RESET_ACTION_PREFIX) {
                self.reset_shortcut_bindings();
                let _ =
                    self.invoke_action_with_context(action, None, identity, self.current_modifiers);
                return;
            }
            if let Some(payload) = action_id.strip_prefix(SHORTCUT_RECORD_ACTION_PREFIX) {
                let Some((binding, action)) = payload.split_once('|') else {
                    return;
                };
                let Some(ActionValue::Text(binding_id)) = value.as_ref() else {
                    return;
                };
                if !self.bindings.contains(binding) || !self.host_actions.contains(action) {
                    return;
                }
                self.pending_shortcut_capture = Some(PendingShortcutCapture {
                    binding: binding.to_owned(),
                    binding_id: binding_id.clone(),
                    action: action.to_owned(),
                });
                self.states.insert(
                    SHORTCUT_RECORDING_STATE.to_owned(),
                    Value::String(binding_id.clone()),
                );
                self.invalidate_view_tree();
                let _ = self.invoke_action_with_context(
                    action,
                    Some(ActionValue::Text(binding_id.clone())),
                    identity,
                    self.current_modifiers,
                );
                return;
            }
            if let Some(binding) = action_id.strip_prefix(IMPLICIT_BINDING_ACTION_PREFIX) {
                let expected_type = self.state_types.get(binding).copied();
                let Some(binding_value) = value
                    .as_ref()
                    .and_then(|value| action_value_to_binding(value, expected_type))
                else {
                    return;
                };
                if self.set_binding(binding, binding_value).is_ok() {
                    self.pending_actions.push(HostAction {
                        name: action_id.clone(),
                        value: value.clone(),
                        target: identity,
                    });
                }
            } else {
                if let Some((field_binding, descending_binding, selected_field)) =
                    target_info.and_then(|(_, sort_binding)| sort_binding)
                {
                    let same_field = matches!(
                        self.state(&field_binding),
                        Some(Value::String(current)) if current == &selected_field
                    );
                    let _ = self.set_binding(&field_binding, Value::String(selected_field));
                    if let Some(descending_binding) = descending_binding {
                        let descending = if same_field {
                            !matches!(self.state(&descending_binding), Some(Value::Bool(true)))
                        } else {
                            false
                        };
                        let _ = self.set_binding(&descending_binding, Value::Bool(descending));
                    }
                }
                let _ = self.invoke_action_with_context(
                    action_id,
                    value.clone(),
                    identity,
                    self.current_modifiers,
                );
            }
        }
    }
}

fn action_value_to_binding(value: &ActionValue, expected_type: Option<AmeType>) -> Option<Value> {
    match value {
        ActionValue::Text(value) => match expected_type {
            Some(AmeType::Int) => value.parse::<i64>().ok().map(Value::Int),
            Some(AmeType::Float) => value
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .map(Value::Float),
            _ => Some(Value::String(value.clone())),
        },
        ActionValue::Checked(value) => Some(Value::Bool(*value)),
        ActionValue::Number(value) if value.is_finite() => match expected_type {
            Some(AmeType::Int)
                if value.fract() == 0.0
                    && *value >= i64::MIN as f64
                    && *value <= i64::MAX as f64 =>
            {
                Some(Value::Int(*value as i64))
            }
            Some(AmeType::Float) | None => Some(Value::Float(*value)),
            _ => None,
        },
        _ => None,
    }
}

fn normalize_shortcut_key(key: &str) -> String {
    key.strip_prefix("Named(")
        .and_then(|key| key.strip_suffix(')'))
        .unwrap_or(key)
        .to_owned()
}

struct PreviewApp {
    runtime: AmeRuntime,
    frame_metrics_output: bool,
    layout_inspector_output: bool,
    reload_error: Option<String>,
    receiver: Receiver<Result<AmeRuntime, String>>,
    revision: crate::state::State<u64>,
    stop: Arc<AtomicBool>,
    watch_wake: Sender<notify::Result<notify::Event>>,
}

impl Drop for PreviewApp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self
            .watch_wake
            .send(Ok(notify::Event::new(notify::EventKind::Other)));
    }
}

impl crate::app::App for PreviewApp {
    fn theme(&self) -> crate::theme::Theme {
        crate::app::App::theme(&self.runtime)
    }

    fn font_family(&self) -> Option<&str> {
        crate::app::App::font_family(&self.runtime)
    }

    fn font_data(&self) -> Vec<&[u8]> {
        crate::app::App::font_data(&self.runtime)
    }

    fn font_profile(&self) -> Option<&crate::font::FontProfile> {
        crate::app::App::font_profile(&self.runtime)
    }

    fn window_config(&self) -> WindowConfig {
        crate::app::App::window_config(&self.runtime)
    }

    fn native_menus(&self) -> Vec<NativeMenu> {
        crate::app::App::native_menus(&self.runtime)
    }

    fn on_native_menu_action(&mut self, id: &str) {
        crate::app::App::on_native_menu_action(&mut self.runtime, id);
    }

    fn scroll_physics(&self) -> crate::platform::ScrollPhysics {
        crate::app::App::scroll_physics(&self.runtime)
    }

    fn content_max_width(&self) -> Option<f32> {
        crate::app::App::content_max_width(&self.runtime)
    }

    fn set_virtual_list_ranges(&mut self, ranges: &HashMap<String, Range<usize>>) {
        crate::app::App::set_virtual_list_ranges(&mut self.runtime, ranges);
    }

    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        crate::app::App::on_event(&mut self.runtime, event);
    }

    fn on_shortcut(&mut self, key: &str, modifiers: crate::event::KeyModifiers) -> bool {
        crate::app::App::on_shortcut(&mut self.runtime, key, modifiers)
    }

    fn has_global_shortcuts(&self) -> bool {
        crate::app::App::has_global_shortcuts(&self.runtime)
    }

    fn on_frame_metrics(&mut self, metrics: FrameMetrics) {
        self.runtime.frame_metrics_output = self.frame_metrics_output;
        crate::app::App::on_frame_metrics(&mut self.runtime, metrics);
    }

    fn show_frame_metrics_overlay(&self) -> bool {
        self.frame_metrics_output
    }

    fn show_layout_inspector_overlay(&self) -> bool {
        self.layout_inspector_output
    }

    fn development_error_overlay_message(&self) -> Option<&str> {
        self.reload_error.as_deref()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        self.try_shared_view_tree().ok().flatten()
    }

    fn try_shared_view_tree(&mut self) -> Result<Option<ViewTree>, String> {
        // Reading this state registers the preview as a dependent view so a
        // successful compile from the watcher requests a fresh frame.
        let _revision = self.revision.get();
        while let Ok(reloaded) = self.receiver.try_recv() {
            match reloaded {
                Ok(mut runtime) => {
                    runtime.frame_metrics_output = self.frame_metrics_output;
                    runtime.layout_inspector_output = self.layout_inspector_output;
                    self.runtime = runtime;
                    self.reload_error = None;
                }
                Err(diagnostic) => {
                    eprintln!("{diagnostic}");
                    self.reload_error = Some(diagnostic);
                }
            }
        }
        self.runtime
            .view_tree()
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn try_shared_view_tree_arc(&mut self) -> Result<Option<Arc<ViewTree>>, String> {
        // Keep the preview's watcher revision dependency while sharing the
        // runtime's cached immutable tree with the window loop.
        let _revision = self.revision.get();
        while let Ok(reloaded) = self.receiver.try_recv() {
            match reloaded {
                Ok(mut runtime) => {
                    runtime.frame_metrics_output = self.frame_metrics_output;
                    runtime.layout_inspector_output = self.layout_inspector_output;
                    self.runtime = runtime;
                    self.reload_error = None;
                }
                Err(diagnostic) => {
                    eprintln!("{diagnostic}");
                    self.reload_error = Some(diagnostic);
                }
            }
        }
        self.runtime
            .cached_view_tree_arc()
            .map(Some)
            .map_err(|error| error.to_string())
    }
}

fn watch_source(
    path: PathBuf,
    last_source: String,
    sender: Sender<Result<AmeRuntime, String>>,
    event_sender: Sender<notify::Result<notify::Event>>,
    event_receiver: Receiver<notify::Result<notify::Event>>,
    revision: crate::state::State<u64>,
    stop: Arc<AtomicBool>,
) {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut watcher = match notify::recommended_watcher(event_sender.clone()) {
        Ok(watcher) => watcher,
        Err(error) => {
            eprintln!("amec preview: could not create file watcher: {error}");
            return;
        }
    };
    let mut watched_directories = HashSet::new();
    let mut dependencies = collect_import_dependencies(&path);
    let root_directory =
        std::fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf());
    watched_directories.insert(root_directory.clone());
    if let Err(error) = watcher.watch(&root_directory, RecursiveMode::NonRecursive) {
        eprintln!(
            "amec preview: could not watch {}: {error}",
            root_directory.display()
        );
        return;
    }
    register_import_directories(&mut watcher, &dependencies, &mut watched_directories);

    // Catch an edit made after the initial compile but before the watcher was
    // installed, without introducing a recurring file-read poll.
    if let Some(source) = read_watch_source(&path)
        && source != last_source
    {
        let compiled = compile_file(&path).map_err(|diagnostic| diagnostic.to_string());
        dependencies = collect_import_dependencies(&path);
        register_import_directories(&mut watcher, &dependencies, &mut watched_directories);
        if sender.send(compiled).is_err() {
            return;
        }
        revision.update(|value| *value = value.wrapping_add(1));
    }

    while !stop.load(Ordering::Acquire) {
        let event = match event_receiver.recv() {
            Ok(Ok(event)) => event,
            Ok(Err(error)) => {
                eprintln!("amec preview: file watcher error: {error}");
                continue;
            }
            Err(_) => break,
        };
        let matches_file = event.paths.iter().any(|event_path| {
            let normalized =
                std::fs::canonicalize(event_path).unwrap_or_else(|_| event_path.to_path_buf());
            dependencies.contains(&normalized) || event_path == &path
        });
        if !matches_file {
            continue;
        }

        // Editors commonly save by replacing the file atomically. Let the
        // short burst settle before reading the final contents.
        thread::sleep(Duration::from_millis(80));
        while event_receiver.try_recv().is_ok() {}
        if stop.load(Ordering::Acquire) {
            break;
        }
        let compiled = compile_file(&path).map_err(|diagnostic| diagnostic.to_string());
        dependencies = collect_import_dependencies(&path);
        register_import_directories(&mut watcher, &dependencies, &mut watched_directories);
        if sender.send(compiled).is_err() {
            break;
        }
        revision.update(|value| *value = value.wrapping_add(1));
    }
}

fn collect_import_dependencies(root: &std::path::Path) -> Vec<PathBuf> {
    fn visit(
        path: &std::path::Path,
        depth: usize,
        seen: &mut HashSet<PathBuf>,
        output: &mut Vec<PathBuf>,
    ) {
        if depth >= 32 || seen.len() >= 256 {
            return;
        }
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                std::env::current_dir().unwrap_or_default().join(path)
            }
        });
        if !seen.insert(path.clone()) {
            return;
        }
        output.push(path.clone());
        let Some(source) = read_watch_source(&path) else {
            return;
        };
        for line in source.lines() {
            if let Some(specifier) = parse_import_line(line.trim()) {
                let child = path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."))
                    .join(specifier);
                visit(&child, depth + 1, seen, output);
            }
        }
    }
    let mut seen = HashSet::new();
    let mut output = Vec::new();
    visit(root, 0, &mut seen, &mut output);
    output
}

fn read_watch_source(path: &std::path::Path) -> Option<String> {
    const MAX_WATCH_SOURCE_BYTES: usize = 8 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take((MAX_WATCH_SOURCE_BYTES as u64) + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_WATCH_SOURCE_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn register_import_directories(
    watcher: &mut notify::RecommendedWatcher,
    dependencies: &[PathBuf],
    watched_directories: &mut HashSet<PathBuf>,
) {
    for directory in dependencies.iter().filter_map(|path| path.parent()) {
        if !watched_directories.insert(directory.to_path_buf()) {
            continue;
        }
        if let Err(error) = watcher.watch(directory, RecursiveMode::NonRecursive) {
            eprintln!(
                "amec preview: could not watch import directory {}: {error}",
                directory.display()
            );
        }
    }
}

/// Parse and type-check an `.ame` source file into an executable program.
pub fn compile(source_name: impl Into<String>, source: &str) -> Result<AmeRuntime, Diagnostic> {
    compile_with_edition(source_name, source, AmeEdition::Legacy)
}

/// Parse and type-check in-memory `.ame` source using an explicit language edition.
/// Use this when the source comes from an embedder rather than `compile_file`,
/// which resolves the edition from the nearest `ame.toml`.
pub fn compile_with_edition(
    source_name: impl Into<String>,
    source: &str,
    edition: AmeEdition,
) -> Result<AmeRuntime, Diagnostic> {
    let source_name = source_name.into();
    if source.len() > 8 * 1024 * 1024 {
        return Err(Diagnostic {
            source: source_name,
            line: 1,
            column: 1,
            message: "source exceeds the 8 MiB limit".to_owned(),
            related: Vec::new(),
        });
    }
    // Parsing large application files on a small host worker stack can overflow
    // before the language's explicit nesting limit is reached. Keep small
    // snippets zero-thread and parse larger files on a bounded, known-size stack.
    const LARGE_SOURCE_THRESHOLD: usize = 16 * 1024;
    // Large imported apps parse root declarations and deferred component bodies together.
    const PARSER_STACK_SIZE: usize = 16 * 1024 * 1024;
    if source.len() < LARGE_SOURCE_THRESHOLD {
        return parser::parse_with_edition(source_name, source, edition);
    }
    let error_source = source_name.clone();
    let worker_result: Result<Result<AmeRuntime, Diagnostic>, String> =
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new()
                .name("ame-parser".to_owned())
                .stack_size(PARSER_STACK_SIZE)
                .spawn_scoped(scope, move || {
                    parser::parse_with_edition(source_name, source, edition)
                })
                .map_err(|error| error.to_string())?;
            let parsed = worker
                .join()
                .map_err(|_| "parser worker panicked".to_owned())?;
            Ok(parsed)
        });
    match worker_result {
        Ok(parsed) => parsed,
        Err(message) => Err(Diagnostic {
            source: error_source,
            line: 1,
            column: 1,
            message: format!("could not compile source on parser worker: {message}"),
            related: Vec::new(),
        }),
    }
}

/// Compile an `.ame` file with declaration fragments from relative imports.
/// Imported files contain reusable `const`, `enum`, `component`, `record`,
/// `action`, `theme`, `translations`, or `fonts` declarations; the root file owns the single `app` declaration.
pub fn compile_file(path: impl AsRef<std::path::Path>) -> Result<AmeRuntime, Diagnostic> {
    let path = path.as_ref();
    let edition = manifest::edition_for_source(path)?;
    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let mut total_bytes = 0usize;
    let expanded = expand_ame_file(path, true, &mut visited, &mut active, &mut total_bytes)?;
    compile_with_edition(path.display().to_string(), &expanded.text, edition).map_err(
        |mut diagnostic| {
            let flattened_line = diagnostic.line;
            remap_expanded_diagnostic(&mut diagnostic, &expanded.locations);
            add_previous_declaration_location(&mut diagnostic, &expanded, flattened_line);
            diagnostic
        },
    )
}

#[derive(Default)]
struct ExpandedAmeFile {
    text: String,
    locations: Vec<SourceLocation>,
}

#[derive(Clone)]
struct SourceLocation {
    source: String,
    line: usize,
}

fn remap_expanded_diagnostic(diagnostic: &mut Diagnostic, locations: &[SourceLocation]) {
    if let Some(index) = diagnostic.line.checked_sub(1) {
        if index >= locations.len() {
            debug_assert!(
                false,
                "expanded `.ame` diagnostic line {} has no source mapping ({} lines)",
                diagnostic.line,
                locations.len()
            );
            diagnostic.source = "<expanded .ame source>".to_owned();
            diagnostic.line = 1;
            diagnostic.column = 1;
            diagnostic.message = format!(
                "source mapping failed for generated diagnostic: {}",
                diagnostic.message
            );
            return;
        }
        let location = &locations[index];
        diagnostic.source.clone_from(&location.source);
        diagnostic.line = location.line;
    }
    for related in &mut diagnostic.related {
        remap_expanded_diagnostic(related, locations);
    }
}

fn add_previous_declaration_location(
    diagnostic: &mut Diagnostic,
    expanded: &ExpandedAmeFile,
    flattened_line: usize,
) {
    if !diagnostic.message.contains("duplicate") {
        return;
    }
    let Some(name) = diagnostic.message.split('`').nth(1) else {
        return;
    };
    let current_line = flattened_line.saturating_sub(1);
    let prior = expanded
        .text
        .lines()
        .take(current_line)
        .enumerate()
        .filter_map(|(index, line)| {
            let line = line.trim_start();
            let declaration = line
                .strip_prefix("component ")
                .or_else(|| line.strip_prefix("fn "))?;
            let declared_name = declaration
                .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .next()?;
            (declared_name == name)
                .then(|| expanded.locations.get(index))
                .flatten()
        })
        .last();
    if let Some(location) = prior {
        diagnostic.related.push(Diagnostic {
            source: location.source.clone(),
            line: location.line,
            column: 1,
            message: format!("previous declaration of `{name}` is here"),
            related: Vec::new(),
        });
    }
}

fn expand_ame_file(
    path: &std::path::Path,
    is_root: bool,
    visited: &mut HashSet<PathBuf>,
    active: &mut HashSet<PathBuf>,
    total_bytes: &mut usize,
) -> Result<ExpandedAmeFile, Diagnostic> {
    const MAX_IMPORT_BYTES: usize = 8 * 1024 * 1024;
    const MAX_IMPORT_DEPTH: usize = 32;
    const MAX_IMPORT_FILES: usize = 256;
    if active.len() >= MAX_IMPORT_DEPTH {
        return Err(import_diagnostic(
            path,
            1,
            "import nesting exceeds 32 files",
        ));
    }
    let canonical = std::fs::canonicalize(path)
        .map_err(|error| import_diagnostic(path, 1, &format!("cannot resolve import: {error}")))?;
    if active.contains(&canonical) {
        return Err(import_diagnostic(path, 1, "cyclic `.ame` import detected"));
    }
    if !visited.contains(&canonical) && visited.len() >= MAX_IMPORT_FILES {
        return Err(import_diagnostic(
            path,
            1,
            "import graph exceeds the 256-file limit",
        ));
    }
    if !visited.insert(canonical.clone()) {
        return Ok(ExpandedAmeFile::default());
    }
    active.insert(canonical.clone());
    let remaining_bytes = MAX_IMPORT_BYTES.saturating_sub(*total_bytes);
    let mut bytes = Vec::with_capacity(remaining_bytes.min(8 * 1024));
    std::fs::File::open(&canonical)
        .map_err(|error| import_diagnostic(&canonical, 1, &format!("cannot read file: {error}")))?
        .take((remaining_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| import_diagnostic(&canonical, 1, &format!("cannot read file: {error}")))?;
    if bytes.len() > remaining_bytes {
        active.remove(&canonical);
        return Err(import_diagnostic(
            &canonical,
            1,
            "combined imported source exceeds 8 MiB",
        ));
    }
    *total_bytes += bytes.len();
    let source = String::from_utf8(bytes).map_err(|error| {
        import_diagnostic(
            &canonical,
            1,
            &format!("source file is not valid UTF-8: {error}"),
        )
    })?;

    let mut own_lines = Vec::new();
    let mut imported_lines = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(specifier) = parse_import_line(trimmed) {
            let child = canonical
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .join(specifier);
            let contents = expand_ame_file(&child, false, visited, active, total_bytes)?;
            for (line, location) in contents.text.lines().zip(contents.locations) {
                imported_lines.push((line.to_owned(), location));
            }
        } else {
            if !is_root && trimmed.starts_with("app ") {
                active.remove(&canonical);
                return Err(import_diagnostic(
                    &canonical,
                    index + 1,
                    "imported files must contain declarations, not an `app` block",
                ));
            }
            own_lines.push((
                line.to_owned(),
                SourceLocation {
                    source: canonical.display().to_string(),
                    line: index + 1,
                },
            ));
        }
    }
    active.remove(&canonical);
    if is_root && !imported_lines.is_empty() {
        let app_open = own_lines
            .iter()
            .position(|(line, _)| line.trim_start().starts_with("app ") && line.contains('{'))
            .ok_or_else(|| {
                import_diagnostic(&canonical, 1, "root source must declare `app Name {`")
            })?;
        let (app_line, app_location) = own_lines.remove(app_open);
        let Some(brace) = app_line.find('{').map(|index| index + 1) else {
            return Err(import_diagnostic(
                &canonical,
                app_location.line,
                "root source must declare `app Name {`",
            ));
        };
        let before = app_line[..brace].to_owned();
        let after = app_line[brace..].to_owned();
        let mut insertion = Vec::with_capacity(imported_lines.len() + 2);
        insertion.push((before, app_location.clone()));
        insertion.append(&mut imported_lines);
        insertion.push((after, app_location));
        own_lines.splice(app_open..app_open, insertion);
    } else if !is_root {
        imported_lines.append(&mut own_lines);
        own_lines = imported_lines;
    }
    let text = own_lines
        .iter()
        .map(|(line, _)| line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let locations = own_lines
        .into_iter()
        .map(|(_, location)| location)
        .collect();
    Ok(ExpandedAmeFile { text, locations })
}

fn parse_import_line(line: &str) -> Option<&str> {
    let mut quoted = false;
    let mut escaped = false;
    let comment_start = line.char_indices().find_map(|(index, character)| {
        if escaped {
            escaped = false;
            return None;
        }
        if character == '\\' && quoted {
            escaped = true;
            return None;
        }
        if character == '"' {
            quoted = !quoted;
            return None;
        }
        (character == '/' && !quoted && line[index..].starts_with("//")).then_some(index)
    });
    let line = comment_start.map_or(line, |index| &line[..index]).trim();
    let body = line.strip_prefix("import ")?.strip_suffix(';')?.trim();
    let path = body.strip_prefix('"')?.strip_suffix('"')?;
    (!path.is_empty() && !path.contains(['\\', '"'])).then_some(path)
}

fn import_diagnostic(path: &std::path::Path, line: usize, message: &str) -> Diagnostic {
    Diagnostic {
        source: path.display().to_string(),
        line,
        column: 1,
        message: message.to_owned(),
        related: Vec::new(),
    }
}

type TreeVisibilityResult = Result<Arc<[usize]>, String>;
type TreeVisibilityCache = RefCell<HashMap<String, (u64, TreeVisibilityResult)>>;
type ForEachSelectionResult = Result<Arc<[usize]>, String>;
type ForEachSelectionCache = RefCell<HashMap<String, (Vec<(String, u64)>, ForEachSelectionResult)>>;

#[derive(Clone, Copy)]
struct ForEachSelectionSpec<'a> {
    source_id: &'a str,
    collection: &'a str,
    item_name: &'a str,
    key_field: &'a str,
    filter: Option<&'a Expr>,
    sort_by: Option<&'a str>,
    sort_descending: bool,
    validate_keys: bool,
}

trait StateLookup {
    fn get(&self, name: &str) -> Option<&Value>;
    fn material(&self, _name: &str) -> Option<&MaterialSpec> {
        None
    }
    fn slot_binding(&self) -> Option<(&Widget, &dyn StateLookup)> {
        None
    }
    fn localized(&self, _key: &str) -> Option<String> {
        None
    }
    fn modifier_pressed(&self, _key: ModifierKey) -> bool {
        false
    }
    fn virtual_list_range(&self, _source: &str) -> Option<Range<usize>> {
        None
    }
    fn virtual_list_keys_validated(&self, _source: &str, _key_field: &str) -> bool {
        false
    }
    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult;
    #[allow(clippy::too_many_arguments)]
    fn tree_visible_indices(
        &self,
        _source_id: &str,
        _collection: &str,
        items: &[Value],
        key_field: &str,
        depth_field: &str,
        label_field: &str,
        has_children_field: &str,
        expanded_field: &str,
        selected_field: &str,
    ) -> Result<Arc<[usize]>, String> {
        compute_tree_visible_indices(
            items,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
        )
        .map(Arc::<[usize]>::from)
    }
}

struct ActionStateOverlay<'a> {
    base: &'a HashMap<String, Value>,
    updates: &'a HashMap<String, Value>,
    modifiers: crate::event::KeyModifiers,
}

impl StateLookup for ActionStateOverlay<'_> {
    fn get(&self, name: &str) -> Option<&Value> {
        map_value_path(self.updates, name).or_else(|| map_value_path(self.base, name))
    }

    fn modifier_pressed(&self, key: ModifierKey) -> bool {
        match key {
            ModifierKey::Shift => self.modifiers.shift,
            ModifierKey::Control => self.modifiers.control,
            ModifierKey::Alt => self.modifiers.alt,
            ModifierKey::Super => self.modifiers.super_key,
        }
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        compute_foreach_selection(self, items, spec)
    }
}

struct RuntimeLookup<'a> {
    states: &'a HashMap<String, Value>,
    translations: &'a HashMap<String, HashMap<String, String>>,
    translation_locale_binding: Option<&'a str>,
    translation_fallback_locale: Option<&'a str>,
    materials: &'a HashMap<String, MaterialSpec>,
    virtual_list_ranges: &'a HashMap<String, Range<usize>>,
    binding_generations: &'a HashMap<String, u64>,
    validated_virtual_list_generations: &'a HashMap<(String, String), u64>,
    tree_visibility_cache: &'a TreeVisibilityCache,
    foreach_selection_cache: &'a ForEachSelectionCache,
    virtual_list_source_indices: &'a HashMap<String, usize>,
    virtual_list_range_cursors: RefCell<HashMap<String, usize>>,
    reads: RefCell<HashSet<String>>,
}

impl StateLookup for RuntimeLookup<'_> {
    fn get(&self, name: &str) -> Option<&Value> {
        self.reads.borrow_mut().insert(name.to_owned());
        map_value_path(self.states, name)
    }
    fn material(&self, name: &str) -> Option<&MaterialSpec> {
        self.materials.get(name)
    }
    fn localized(&self, key: &str) -> Option<String> {
        let locale_binding = self.translation_locale_binding?;
        self.reads.borrow_mut().insert(locale_binding.to_owned());
        let locale = match self.states.get(locale_binding)? {
            Value::String(locale) => locale,
            _ => return None,
        };
        self.translations
            .get(locale)
            .and_then(|entries| entries.get(key))
            .or_else(|| {
                self.translation_fallback_locale
                    .and_then(|fallback| self.translations.get(fallback))
                    .and_then(|entries| entries.get(key))
            })
            .cloned()
    }
    fn virtual_list_range(&self, source: &str) -> Option<Range<usize>> {
        let index = *self.virtual_list_source_indices.get(source)?;
        let ordinal = {
            let mut cursors = self.virtual_list_range_cursors.borrow_mut();
            let cursor = cursors.entry(source.to_owned()).or_default();
            let ordinal = *cursor;
            *cursor = cursor.saturating_add(1);
            ordinal
        };
        self.virtual_list_ranges
            .get(&virtual_list_source_id(index, ordinal))
            .cloned()
            .or_else(|| {
                (ordinal == 0)
                    .then(|| self.virtual_list_ranges.get(source).cloned())
                    .flatten()
            })
    }
    fn virtual_list_keys_validated(&self, source: &str, key_field: &str) -> bool {
        let generation = self
            .binding_generations
            .get(source)
            .copied()
            .unwrap_or_default();
        self.validated_virtual_list_generations
            .get(&(source.to_owned(), key_field.to_owned()))
            == Some(&generation)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        let generations = foreach_selection_dependencies(spec)
            .into_iter()
            .map(|name| {
                let generation = self
                    .binding_generations
                    .get(&name)
                    .copied()
                    .unwrap_or_default();
                (name, generation)
            })
            .collect::<Vec<_>>();
        if let Some((cached_generations, result)) =
            self.foreach_selection_cache.borrow().get(spec.source_id)
            && *cached_generations == generations
        {
            return result.clone();
        }
        let result = compute_foreach_selection(self, items, spec);
        self.foreach_selection_cache
            .borrow_mut()
            .insert(spec.source_id.to_owned(), (generations, result.clone()));
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn tree_visible_indices(
        &self,
        source_id: &str,
        collection: &str,
        items: &[Value],
        key_field: &str,
        depth_field: &str,
        label_field: &str,
        has_children_field: &str,
        expanded_field: &str,
        selected_field: &str,
    ) -> Result<Arc<[usize]>, String> {
        let generation = self
            .binding_generations
            .get(collection)
            .copied()
            .unwrap_or_default();
        let mut cache = self.tree_visibility_cache.borrow_mut();
        if let Some((cached_generation, cached_result)) = cache.get(source_id)
            && *cached_generation == generation
        {
            return cached_result.clone();
        }
        let result = compute_tree_visible_indices(
            items,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
        )
        .map(Arc::<[usize]>::from);
        cache.insert(source_id.to_owned(), (generation, result.clone()));
        result
    }
}

fn foreach_selection_dependencies(spec: ForEachSelectionSpec<'_>) -> BTreeSet<String> {
    let mut dependencies = BTreeSet::new();
    if let Some(filter) = spec.filter {
        collect_expression_variables(filter, &mut dependencies);
    }
    dependencies.retain(|name| {
        name != spec.item_name
            && !name
                .strip_prefix(spec.item_name)
                .is_some_and(|suffix| suffix.starts_with('.'))
    });
    dependencies.insert(spec.collection.to_owned());
    dependencies
}

fn collect_expression_variables(expression: &Expr, output: &mut BTreeSet<String>) {
    match expression {
        Expr::Variable(name) => {
            output.insert(name.clone());
        }
        Expr::Modifier(_) => {}
        Expr::Optionalize(value)
        | Expr::Negate(value)
        | Expr::Not(value)
        | Expr::Length(value)
        | Expr::Count(value) => collect_expression_variables(value, output),
        Expr::Arithmetic { left, right, .. }
        | Expr::Compare { left, right, .. }
        | Expr::Logical { left, right, .. }
        | Expr::Coalesce { left, right } => {
            collect_expression_variables(left, output);
            collect_expression_variables(right, output);
        }
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            collect_expression_variables(condition, output);
            collect_expression_variables(when_true, output);
            collect_expression_variables(when_false, output);
        }
        Expr::Literal(_) | Expr::EnumCase { .. } | Expr::TypedNull(_) => {}
    }
}

fn compute_tree_visible_indices(
    items: &[Value],
    key_field: &str,
    depth_field: &str,
    label_field: &str,
    has_children_field: &str,
    expanded_field: &str,
    selected_field: &str,
) -> Result<Vec<usize>, String> {
    const MAX_TREE_ROWS: usize = 1_000_000;
    if items.len() > MAX_TREE_ROWS {
        return Err(format!(
            "Tree source exceeds the {} row safety limit",
            MAX_TREE_ROWS
        ));
    }
    let mut visible = Vec::with_capacity(items.len().min(4096));
    let mut seen_keys = HashSet::with_capacity(items.len());
    let mut collapsed_depth: Option<usize> = None;
    for (index, item) in items.iter().enumerate() {
        let Value::Record(fields) = item else {
            return Err("Tree source contains a non-record item".to_owned());
        };
        let key_value = fields
            .get(key_field)
            .ok_or_else(|| format!("Tree row is missing key field `{key_field}`"))?;
        let key = match key_value {
            Value::String(value) => StableKey::from(value.clone()),
            Value::Int(value) => StableKey::from(*value),
            _ => return Err("ForEach keys must be String or Int record fields".to_owned()),
        };
        if !seen_keys.insert(key.clone()) {
            return Err(format!("Tree contains duplicate key `{key:?}`"));
        }
        let Value::Int(depth) = fields
            .get(depth_field)
            .ok_or_else(|| format!("Tree row is missing depth field `{depth_field}`"))?
        else {
            return Err(format!("Tree depth field `{depth_field}` must be Int"));
        };
        if !(0..=64).contains(depth) {
            return Err("Tree row depth must be between 0 and 64".to_owned());
        }
        let depth = *depth as usize;
        if collapsed_depth.is_some_and(|collapsed| depth > collapsed) {
            continue;
        }
        collapsed_depth = None;

        let Value::String(label) = fields
            .get(label_field)
            .ok_or_else(|| format!("Tree row is missing label field `{label_field}`"))?
        else {
            return Err(format!("Tree label field `{label_field}` must be String"));
        };
        if label.is_empty() || label.chars().count() > 1024 {
            return Err("Tree labels must contain 1–1024 characters".to_owned());
        }
        let read_bool = |field: &str| -> Result<bool, String> {
            match fields.get(field) {
                Some(Value::Bool(value)) => Ok(*value),
                Some(_) => Err(format!("Tree field `{field}` must be Bool")),
                None => Err(format!("Tree row is missing field `{field}`")),
            }
        };
        let has_children = read_bool(has_children_field)?;
        let expanded = read_bool(expanded_field)?;
        let _selected = read_bool(selected_field)?;
        if has_children && !expanded {
            collapsed_depth = Some(depth);
        }
        visible.push(index);
    }
    Ok(visible)
}

fn compute_foreach_selection(
    states: &dyn StateLookup,
    items: &[Value],
    spec: ForEachSelectionSpec<'_>,
) -> ForEachSelectionResult {
    let mut selected: Vec<(usize, Option<&Value>)> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        if !matches!(item, Value::Record(_)) {
            return Err(format!(
                "ForEach source `{}` contains a non-record item",
                spec.collection
            ));
        }
        let row_states = RecordScope::new(states, spec.item_name, item);
        if let Some(filter) = spec.filter {
            match evaluate(filter, &row_states)? {
                Value::Bool(true) => {}
                Value::Bool(false) => continue,
                _ => return Err("ForEach where condition must evaluate to Bool".to_owned()),
            }
        }
        let sort_key = if let Some(sort_field) = spec.sort_by {
            let Value::Record(fields) = item else {
                return Err(format!(
                    "ForEach source `{}` contains a non-record item",
                    spec.collection
                ));
            };
            let sort_key = fields.get(sort_field).ok_or_else(|| {
                format!("ForEach sort field `{sort_field}` is missing from an item")
            })?;
            if !matches!(
                sort_key,
                Value::Int(_) | Value::Float(_) | Value::Bool(_) | Value::String(_)
            ) {
                return Err(format!("ForEach sort field `{sort_field}` must be scalar"));
            }
            Some(sort_key)
        } else {
            None
        };
        selected.push((index, sort_key));
    }
    if spec.sort_by.is_some() {
        selected.sort_by(|(_, left), (_, right)| {
            let order = match (left, right) {
                (Some(Value::Int(left)), Some(Value::Int(right))) => left.cmp(right),
                (Some(Value::Float(left)), Some(Value::Float(right))) => left.total_cmp(right),
                (Some(Value::Bool(left)), Some(Value::Bool(right))) => left.cmp(right),
                (Some(Value::String(left)), Some(Value::String(right))) => left.cmp(right),
                _ => std::cmp::Ordering::Equal,
            };
            if spec.sort_descending {
                order.reverse()
            } else {
                order
            }
        });
    }
    if spec.validate_keys {
        let mut seen = HashSet::with_capacity(selected.len().min(4096));
        for (index, _) in &selected {
            let Value::Record(fields) = &items[*index] else {
                return Err("ForEach source contains a non-record item".to_owned());
            };
            let key = match fields.get(spec.key_field) {
                Some(Value::String(value)) => StableKey::from(value.clone()),
                Some(Value::Int(value)) => StableKey::from(*value),
                Some(_) => {
                    return Err(format!(
                        "ForEach key `{}` must be String or Int",
                        spec.key_field
                    ));
                }
                None => {
                    return Err(format!(
                        "ForEach key field `{}` is missing from an item",
                        spec.key_field
                    ));
                }
            };
            if !seen.insert(key.clone()) {
                return Err(format!("ForEach contains duplicate key `{key:?}`"));
            }
        }
    }
    Ok(selected
        .into_iter()
        .map(|(index, _)| index)
        .collect::<Vec<_>>()
        .into())
}

fn virtual_list_source_id(source_index: usize, ordinal: usize) -> String {
    format!("ame-vl-{source_index}-{ordinal}")
}

fn assign_virtual_list_source_ids(
    node: &mut crate::view::ViewNode,
    source_indices: &HashMap<String, usize>,
    cursors: &mut HashMap<String, usize>,
) {
    if let ViewKind::VirtualList { source_id, .. } = &mut node.kind
        && let Some(source) = source_id.as_ref()
        && let Some(index) = source_indices.get(source)
    {
        let ordinal = cursors.entry(source.clone()).or_default();
        *source_id = Some(virtual_list_source_id(*index, *ordinal));
        *ordinal = ordinal.saturating_add(1);
    }
    for child in &mut node.children {
        assign_virtual_list_source_ids(child, source_indices, cursors);
    }
}

enum ListBindingValidationError {
    TypeMismatch,
    Key(String),
}

fn validate_list_record_binding(
    value: &Value,
    record_fields: &HashMap<String, AmeType>,
    key_fields: &[String],
    records: &HashMap<String, HashMap<String, AmeType>>,
    enum_variants: &HashMap<u32, HashSet<String>>,
) -> Result<(), ListBindingValidationError> {
    let Value::List(items) = value else {
        return Err(ListBindingValidationError::TypeMismatch);
    };
    let mut seen_keys: Vec<HashSet<String>> = key_fields
        .iter()
        .map(|_| HashSet::with_capacity(items.len().min(4096)))
        .collect();
    let mut first_key_error = None;
    for item in items {
        let Value::Record(values) = item else {
            return Err(ListBindingValidationError::TypeMismatch);
        };
        if values.len() != record_fields.len()
            || record_fields.iter().any(|(name, ty)| {
                values.get(name).is_none_or(|value| {
                    !value_matches_type(ty, None, value, records, enum_variants)
                })
            })
        {
            return Err(ListBindingValidationError::TypeMismatch);
        }
        for (index, key_field) in key_fields.iter().enumerate() {
            let Some(value) = values.get(key_field) else {
                // Record shape validation above normally catches this. Keep a
                // specific key diagnostic if an inconsistent schema reaches
                // this path.
                first_key_error.get_or_insert_with(|| {
                    format!("VirtualList key field `{key_field}` is missing from an item")
                });
                continue;
            };
            let key = match value {
                Value::String(value) => format!("s:{value}"),
                Value::Int(value) => format!("i:{value}"),
                _ => {
                    first_key_error.get_or_insert_with(|| {
                        format!("VirtualList key `{key_field}` must be String or Int")
                    });
                    continue;
                }
            };
            if !seen_keys[index].insert(key.clone()) {
                first_key_error
                    .get_or_insert_with(|| format!("VirtualList contains duplicate key `{key}`"));
            }
        }
    }
    if let Some(message) = first_key_error {
        return Err(ListBindingValidationError::Key(message));
    }
    Ok(())
}

fn validate_virtual_list_keys(items: &[Value], key_field: &str) -> Result<(), String> {
    let mut seen = HashSet::with_capacity(items.len().min(4096));
    for item in items {
        let Value::Record(fields) = item else {
            return Err("VirtualList source contains a non-record item".to_owned());
        };
        let key = match fields.get(key_field) {
            Some(Value::String(value)) => format!("s:{value}"),
            Some(Value::Int(value)) => format!("i:{value}"),
            Some(_) => {
                return Err(format!(
                    "VirtualList key `{key_field}` must be String or Int"
                ));
            }
            None => {
                return Err(format!(
                    "VirtualList key field `{key_field}` is missing from an item"
                ));
            }
        };
        if !seen.insert(key.clone()) {
            return Err(format!("VirtualList contains duplicate key `{key}`"));
        }
    }
    Ok(())
}

fn collect_virtual_list_key_fields(widget: &Widget, output: &mut HashMap<String, Vec<String>>) {
    if let Widget::VirtualList {
        collection,
        key_field,
        ..
    }
    | Widget::Table {
        collection,
        key_field,
        ..
    } = widget
    {
        let fields = output.entry(collection.clone()).or_default();
        if !fields.contains(key_field) {
            fields.push(key_field.clone());
        }
    }
    for child in parser::validation_children(widget) {
        collect_virtual_list_key_fields(child, output);
    }
}

fn collect_virtual_tree_sources(widget: &Widget, output: &mut Vec<String>) {
    if let Widget::Tree { source_id, .. }
    | Widget::Table { source_id, .. }
    | Widget::ForEach {
        source_id,
        height: Some(_),
        ..
    } = widget
    {
        output.push(source_id.clone());
    }
    for child in parser::validation_children(widget) {
        collect_virtual_tree_sources(child, output);
    }
}

impl StateLookup for HashMap<String, Value> {
    fn get(&self, name: &str) -> Option<&Value> {
        map_value_path(self, name)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        compute_foreach_selection(self, items, spec)
    }
}

struct ScopedState<'a, 'slot> {
    parent: &'a dyn StateLookup,
    local: HashMap<String, Value>,
    slot: Option<(&'slot Widget, &'a dyn StateLookup)>,
}

impl<'a, 'slot> ScopedState<'a, 'slot> {
    fn new(parent: &'a dyn StateLookup) -> Self {
        Self {
            parent,
            local: HashMap::new(),
            slot: None,
        }
    }

    fn insert(&mut self, name: &str, value: Value) {
        if let Some(existing) = self.local.get_mut(name) {
            *existing = value;
        } else {
            self.local.insert(name.to_owned(), value);
        }
    }
}

impl StateLookup for ScopedState<'_, '_> {
    fn get(&self, name: &str) -> Option<&Value> {
        map_value_path(&self.local, name).or_else(|| self.parent.get(name))
    }

    fn slot_binding(&self) -> Option<(&Widget, &dyn StateLookup)> {
        self.slot.or_else(|| self.parent.slot_binding())
    }

    fn localized(&self, key: &str) -> Option<String> {
        self.parent.localized(key)
    }

    fn virtual_list_range(&self, source: &str) -> Option<Range<usize>> {
        self.parent.virtual_list_range(source)
    }

    fn virtual_list_keys_validated(&self, source: &str, key_field: &str) -> bool {
        self.parent.virtual_list_keys_validated(source, key_field)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        compute_foreach_selection(self, items, spec)
    }

    #[allow(clippy::too_many_arguments)]
    fn tree_visible_indices(
        &self,
        source_id: &str,
        collection: &str,
        items: &[Value],
        key_field: &str,
        depth_field: &str,
        label_field: &str,
        has_children_field: &str,
        expanded_field: &str,
        selected_field: &str,
    ) -> Result<Arc<[usize]>, String> {
        self.parent.tree_visible_indices(
            source_id,
            collection,
            items,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
        )
    }
}

/// A row-local lookup that borrows its record instead of copying the record
/// and every field into a temporary map for each `ForEach`/`VirtualList` row.
struct RecordScope<'a, S: StateLookup + ?Sized = dyn StateLookup> {
    parent: &'a S,
    item_name: &'a str,
    item: &'a Value,
}

impl<'a, S: StateLookup + ?Sized> RecordScope<'a, S> {
    fn new(parent: &'a S, item_name: &'a str, item: &'a Value) -> Self {
        Self {
            parent,
            item_name,
            item,
        }
    }
}

impl<S: StateLookup + ?Sized> StateLookup for RecordScope<'_, S> {
    fn get(&self, name: &str) -> Option<&Value> {
        if name == self.item_name {
            return Some(self.item);
        }
        if let Some(field) = name
            .strip_prefix(self.item_name)
            .and_then(|suffix| suffix.strip_prefix('.'))
            && let Value::Record(fields) = self.item
            && let Some(value) = record_field_at_path(fields, field)
        {
            return Some(value);
        }
        self.parent.get(name)
    }

    fn localized(&self, key: &str) -> Option<String> {
        self.parent.localized(key)
    }

    fn virtual_list_range(&self, source: &str) -> Option<Range<usize>> {
        self.parent.virtual_list_range(source)
    }

    fn virtual_list_keys_validated(&self, source: &str, key_field: &str) -> bool {
        self.parent.virtual_list_keys_validated(source, key_field)
    }

    fn foreach_selection(
        &self,
        items: &[Value],
        spec: ForEachSelectionSpec<'_>,
    ) -> ForEachSelectionResult {
        compute_foreach_selection(self, items, spec)
    }

    #[allow(clippy::too_many_arguments)]
    fn tree_visible_indices(
        &self,
        source_id: &str,
        collection: &str,
        items: &[Value],
        key_field: &str,
        depth_field: &str,
        label_field: &str,
        has_children_field: &str,
        expanded_field: &str,
        selected_field: &str,
    ) -> Result<Arc<[usize]>, String> {
        self.parent.tree_visible_indices(
            source_id,
            collection,
            items,
            key_field,
            depth_field,
            label_field,
            has_children_field,
            expanded_field,
            selected_field,
        )
    }
}

#[path = "lang/eval.rs"]
mod eval;
use eval::*;
pub use eval::{ExpressionError, ExpressionErrorKind};

#[path = "lang/lower.rs"]
mod lower;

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
    let mut first_import_pos = None;

    for (index, line) in root_source.lines().enumerate() {
        if parse_import_line(line.trim()).is_some() {
            if first_import_pos.is_none() {
                first_import_pos = Some(own_lines.len());
            }
        } else {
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
        let insert_idx = first_import_pos.unwrap_or(own_lines.len());
        own_lines.splice(insert_idx..insert_idx, imported_lines);
    }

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
    let mut depth = 0usize;
    let mut output = String::with_capacity(source.len());
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !output.is_empty() && !output.ends_with("\n\n") {
                output.push('\n');
            }
            continue;
        }
        let (opens, closes) = brace_counts(trimmed);
        let leading_closes = trimmed
            .chars()
            .take_while(|character| *character == '}')
            .count();
        let line_depth = depth.saturating_sub(leading_closes);
        output.push_str(&"  ".repeat(line_depth.min(128)));
        output.push_str(trimmed);
        output.push('\n');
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
mod tests {
    use super::*;
    use crate::view::ViewKind;

    const COUNTER: &str = r#"
app Counter {
  window {
    title: "Ame Counter"
    size: 960, 640
    min_size: 520, 400
  }
  state count: Int = 0;
  view {
    VStack(spacing: 12) {
      Title("Ame Language")
      Text("Count: {count}")
      Button("Add", action: increment)
    }
  }
  action increment {
    count = count + 1;
  }
}
"#;

    #[test]
    fn native_menu_items_resolve_actions_and_dispatch_them() {
        let source = r#"
app Menubar {
  window {
    title: "Menu test"
    size: 640, 480
    min_size: 320, 240
  }
  state saved: Bool = false;
  menu "File" {
    item "Save" action save;
  }
  action save { saved = true; }
  view { Text("Menu test") }
}
"#;
        let mut runtime = compile("menu.ame", source).expect("valid menu source");
        assert_eq!(runtime.native_menus[0].items[0].id, "save");
        crate::app::App::on_native_menu_action(&mut runtime, "save");
        assert_eq!(runtime.state("saved"), Some(&Value::Bool(true)));

        let invalid = source.replace("action save { saved = true; }", "action other;");
        assert!(
            compile("menu.ame", &invalid)
                .expect_err("unknown menu actions are rejected")
                .message
                .contains("unknown action")
        );
    }

    #[test]
    fn ame_virtual_list_lowers_only_the_requested_window() {
        let source = r#"
app LazyRows {
  window { title: "Rows" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { VirtualList(rows, row, key: id, height: 200, row_height: 20, overscan: 1) { Text(row.label) } }
}
"#;
        let mut runtime = compile("lazy_rows.ame", source).unwrap();
        runtime
            .set_binding(
                "rows",
                Value::List(
                    (0..1000)
                        .map(|id| {
                            Value::Record(BTreeMap::from([
                                ("id".to_owned(), Value::Int(id)),
                                ("label".to_owned(), Value::String(format!("Row {id}"))),
                            ]))
                        })
                        .collect(),
                ),
            )
            .unwrap();
        let first = runtime.view_tree().unwrap();
        assert_eq!(first.root.children.len(), 11);
        assert!(matches!(
            first.root.kind,
            ViewKind::VirtualList {
                total_count: 1000,
                start_index: 0,
                ..
            }
        ));
        crate::app::App::set_virtual_list_ranges(
            &mut runtime,
            &HashMap::from([("rows".to_owned(), 400..411)]),
        );
        let windowed = runtime.view_tree().unwrap();
        assert_eq!(windowed.root.children.len(), 11);
        assert!(matches!(
            windowed.root.kind,
            ViewKind::VirtualList {
                total_count: 1000,
                start_index: 400,
                ..
            }
        ));
        assert!(format!("{:?}", windowed.root.children[0].identity).contains("400"));
        assert!(format!("{:?}", windowed.root.children[10].identity).contains("410"));
    }

    #[test]
    fn progress_bar_reads_typed_integer_bindings_and_rejects_invalid_literals() {
        let source = r#"
app RenderProgress {
  window { title: "Render" size: 640, 480 min_size: 400, 300 }
  bind progress: Int = 15;
  view { ProgressBar(progress) }
}
"#;
        let mut runtime = compile("render_progress.ame", source).unwrap();
        assert!(matches!(
            runtime.view_tree().unwrap().root.kind,
            crate::view::ViewKind::ProgressBar { value: 15 }
        ));
        runtime.set_binding("progress", Value::Int(64)).unwrap();
        assert!(matches!(
            runtime.view_tree().unwrap().root.kind,
            crate::view::ViewKind::ProgressBar { value: 64 }
        ));

        let invalid = source.replace("ProgressBar(progress)", "ProgressBar(101)");
        assert!(
            compile("invalid_progress.ame", &invalid)
                .unwrap_err()
                .message
                .contains("between 0 and 100")
        );
    }

    #[test]
    fn optional_scalar_types_share_generic_coalescing_and_assignment() {
        let source = r#"
app OptionalScalars {
  window { title: "Optional" size: 640, 480 min_size: 400, 300 }
  state score: Int? = null;
  state ratio: Float? = 1.5;
  state enabled: Bool? = true;
  state name: String? = "Ame";
  view {
    VStack(spacing: 0) {
      Text("{score}")
      Text("{ratio}")
      Text("{enabled}")
      Text("{name}")
    }

  }
  action update { score = score ?? 7; ratio = ratio ?? 2.0; enabled = false; }
}
"#;
        let mut runtime = compile("optional_scalars.ame", source).unwrap();
        runtime.invoke_action("update").unwrap();
        assert!(
            matches!(runtime.state("score"), Some(Value::Optional(Some(value))) if **value == Value::Int(7))
        );
        assert!(
            matches!(runtime.state("enabled"), Some(Value::Optional(Some(value))) if **value == Value::Bool(false))
        );
        fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
            let own_text = match &node.kind {
                crate::view::ViewKind::Text(text)
                | crate::view::ViewKind::Title(text)
                | crate::view::ViewKind::Caption(text) => text.contains(expected),
                crate::view::ViewKind::TextSized { text, .. } => text.contains(expected),
                _ => false,
            };

            own_text
                || node
                    .children
                    .iter()
                    .any(|child| contains_text(child, expected))
        }
        assert!(contains_text(&runtime.view_tree().unwrap().root, "7"));
    }

    #[test]
    fn optional_types_flow_through_functions_components_and_records() {
        let source = r#"
app OptionalEverywhere {
  window { title: "Optional" size: 640, 480 min_size: 400, 300 }
  record Entry { id: Int; note: String?; }
  bind entries: List<Entry> = [{id: 1, note: null}];
  state amount: Int = 4;
  state maybe: Int? = 5;
  fn fallback(value: Int?): Int { value ?? 9 }
  fn absent(): Int? { null }
  fn greeting(value: String?): String { value ?? "none" }
  fn missing(): String? { null }
  component Label(value: Int?) { Text(value ?? 0) }
  action clear { maybe = null; }
  view { VStack(spacing: 0) { Label(value: amount) Label(value: null) Text(fallback(amount)) Text(absent() ?? 0) Text(greeting(null)) Text(missing() ?? "fallback") } }
}
"#;
        let mut runtime = compile("optional_everywhere.ame", source).unwrap();
        runtime.invoke_action("clear").unwrap();
        assert!(matches!(
            runtime.state("maybe"),
            Some(Value::Optional(None))
        ));
        assert!(matches!(runtime.state("entries"), Some(Value::List(items))
            if matches!(items.first(), Some(Value::Record(fields))
                if matches!(fields.get("note"), Some(Value::Optional(None))))));
        let tree = runtime.view_tree().unwrap();
        fn text_content(node: &crate::view::ViewNode, out: &mut Vec<String>) {
            match &node.kind {
                crate::view::ViewKind::Text(text)
                | crate::view::ViewKind::Title(text)
                | crate::view::ViewKind::Caption(text) => out.push(text.clone()),
                crate::view::ViewKind::TextSized { text, .. } => out.push(text.clone()),
                _ => {}
            }
            for child in &node.children {
                text_content(child, out);
            }
        }
        let mut texts = Vec::new();
        text_content(&tree.root, &mut texts);
        assert!(texts.iter().any(|text| text == "4"));
        assert_eq!(texts.iter().filter(|text| text.as_str() == "4").count(), 2);
        assert!(texts.iter().any(|text| text == "0"));
        assert!(texts.iter().any(|text| text == "none"));
        assert!(texts.iter().any(|text| text == "fallback"));
    }

    #[test]
    fn compile_file_expands_relative_component_imports() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("ame-import-test-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let module = directory.join("components.ame");
        let root = directory.join("main.ame");
        std::fs::write(
            &module,
            "component ImportedLabel() { Text(\"From module\") }\n",
        )
        .unwrap();
        std::fs::write(
            &root,
            "import \"components.ame\";\napp ImportedApp {\n  window { title: \"Import\" size: 640, 480 min_size: 400, 300 }\n  view { ImportedLabel() }\n}\n",
        )
        .unwrap();
        let runtime = compile_file(&root).unwrap();
        fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
            matches!(&node.kind, crate::view::ViewKind::Text(text) if text == expected)
                || node
                    .children
                    .iter()
                    .any(|child| contains_text(child, expected))
        }
        assert!(contains_text(
            &runtime.view_tree().unwrap().root,
            "From module"
        ));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn compile_file_imported_component_foreach_resolves_later_root_record_binding() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "ame-import-foreach-root-types-test-{}-{nonce}",
            std::process::id()
        ));
        let components = directory.join("components");
        std::fs::create_dir_all(&components).unwrap();
        std::fs::write(
            components.join("recent_rows.ame"),
            r#"component RecentRows() { ForEach(recent_project_items, project, key: id) { Text("{project.name}") } }"#,
        )
        .unwrap();
        let root = directory.join("main.ame");
        std::fs::write(
            &root,
            r#"import "components/recent_rows.ame";
app ImportedRecentProjects {
  window { title: "Recent projects" size: 640, 480 min_size: 400, 300 }
  record RecentProject { id: Int; name: String; }
  bind recent_project_items: List<RecentProject> = [
    { id: 7, name: "AmeUI" }
  ];
  view { RecentRows() }
}"#,
        )
        .unwrap();
        let runtime = compile_file(&root).unwrap();
        fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
            matches!(&node.kind, crate::view::ViewKind::Text(text) if text == expected)
                || node
                    .children
                    .iter()
                    .any(|child| contains_text(child, expected))
        }
        assert!(contains_text(&runtime.view_tree().unwrap().root, "AmeUI"));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn import_lines_allow_trailing_comments_without_stripping_quoted_slashes() {
        assert_eq!(
            parse_import_line("  import \"widgets/a.ame\"; // shared UI"),
            Some("widgets/a.ame")
        );
        assert_eq!(
            parse_import_line("import \"assets//icons.ame\"; // comment"),
            Some("assets//icons.ame")
        );
    }

    #[test]
    fn imported_declaration_conflicts_report_both_source_files() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "ame-import-conflict-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let first = directory.join("first.ame");
        let second = directory.join("second.ame");
        let root = directory.join("main.ame");
        std::fs::write(&first, "component Shared() { Text(\"First\") }\n").unwrap();
        std::fs::write(&second, "component Shared() { Text(\"Second\") }\n").unwrap();
        std::fs::write(
            &root,
            "import \"first.ame\";\nimport \"second.ame\";\napp Conflict { window { title: \"Conflict\" size: 640, 480 min_size: 400, 300 } view { Shared() } }\n",
        )
        .unwrap();

        let error = compile_file(&root).unwrap_err();
        assert!(error.source.ends_with("second.ame"), "{error}");
        assert!(error.message.contains("duplicate declaration"), "{error}");
        assert_eq!(error.related.len(), 1);
        assert!(error.related[0].source.ends_with("first.ame"));

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn import_file_limit_counts_the_root_and_unique_imports() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "ame-import-limit-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let mut source = String::new();
        for index in 0..256 {
            let filename = format!("part-{index}.ame");
            std::fs::write(directory.join(&filename), "\n").unwrap();
            source.push_str(&format!("import \"{filename}\";\n"));
        }
        source.push_str("app TooMany { window { title: \"Limit\" size: 640, 480 min_size: 400, 300 } view { Text(\"x\") } }\n");
        let root = directory.join("main.ame");
        std::fs::write(&root, source).unwrap();

        let error = compile_file(&root).unwrap_err();
        assert!(error.message.contains("256-file limit"));

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn compile_file_rejects_oversized_source_with_bounded_read() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "ame-oversized-source-test-{}-{nonce}.ame",
            std::process::id()
        ));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len((8 * 1024 * 1024 + 1) as u64).unwrap();

        let error = compile_file(&path).unwrap_err();
        assert!(
            error
                .message
                .contains("combined imported source exceeds 8 MiB")
        );

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn function_forward_reference_and_expansion_limit_are_diagnostic() {
        let forward = r#"
app Forward {
 window { title: "Forward" size: 640, 480 min_size: 400, 300 }
 fn first(): Int { later() }
 fn later(): Int { 1 }
 view { Text(first()) }
}
"#;
        let error = compile("forward.ame", forward).unwrap_err();
        assert!(error.message.contains("declared later"));

        let typo = r#"
app FunctionTypo {
 window { title: "Function" size: 640, 480 min_size: 400, 300 }
 fn greeting(): Int { 1 }
 view { Text(greetng()) }
}
"#;
        let error = compile("function_typo.ame", typo).unwrap_err();
        assert!(error.message.contains("did you mean `greeting`"));

        let mut source = String::from(
            "app Expansion { window { title: \"Expansion\" size: 640, 480 min_size: 400, 300 } state value: Int = 1; fn f0(x: Int): Int { x }\n",
        );
        for index in 1..20 {
            source.push_str(&format!(
                "fn f{index}(x: Int): Int {{ f{}(x) + f{}(x) }}\n",
                index - 1,
                index - 1
            ));
        }
        source.push_str("view { Text(f19(value)) } }");
        let error = compile("expansion.ame", &source).unwrap_err();
        assert!(error.message.contains("32,768-node"));
    }

    #[test]
    fn count_is_list_only_and_function_component_names_cannot_collide() {
        let count_string = r#"
app CountString {
 window { title: "Count" size: 640, 480 min_size: 400, 300 }
 state name: String = "Ame";
 view { Text(Count(name)) }
}
"#;
        assert!(
            compile("count_string.ame", count_string)
                .unwrap_err()
                .message
                .contains("Count requires a List")
        );

        let collision = r#"
app Collision {
 window { title: "Collision" size: 640, 480 min_size: 400, 300 }
 fn Panel(): Int { 1 }
 component Panel() { Text("Panel") }
 view { Panel() }
}
"#;
        assert!(
            compile("collision.ame", collision)
                .unwrap_err()
                .message
                .contains("share one namespace")
        );

        let untyped_null = r#"
app UntypedNull {
 window { title: "Null" size: 640, 480 min_size: 400, 300 }
 state value = null;
 view { Text("x") }
}
"#;
        assert!(
            compile("untyped_null.ame", untyped_null)
                .unwrap_err()
                .message
                .contains("explicit optional type")
        );
        assert_eq!(
            AmeType::from_value(&Value::Optional(Some(Box::new(Value::List(vec![]))))),
            None
        );
    }

    #[test]
    fn pure_functions_are_typed_reused_in_views_and_actions() {
        let source = r#"
app Functions {
  window { title: "Functions" size: 640, 480 min_size: 400, 300 }
  fn twice(value: Int): Int { value * 2 }
  fn greeting(name: String): String { "Hello, " + name }
  state count: Int = 3;
  view { VStack(spacing: 0) { Text(twice(count)) Text(greeting("Ame")) } }
  action update { count = twice(count); }
}
"#;
        let mut runtime = compile("functions.ame", source).unwrap();
        fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
            matches!(&node.kind, crate::view::ViewKind::Text(text) if text == expected)
                || node
                    .children
                    .iter()
                    .any(|child| contains_text(child, expected))
        }
        let tree = runtime.view_tree().unwrap();
        assert!(contains_text(&tree.root, "6"));
        assert!(contains_text(&tree.root, "Hello, Ame"));
        runtime.invoke_action("update").unwrap();
        assert_eq!(runtime.state("count"), Some(&Value::Int(6)));

        let invalid = source.replace("twice(count)", "twice(\"wrong\")");
        assert!(
            compile("bad_function_call.ame", &invalid)
                .unwrap_err()
                .message
                .contains("expects Int, got String")
        );
    }

    #[test]
    fn button_tone_and_density_are_part_of_the_ame_presentation_language() {
        let source = r#"
app StyledButtons {
  window { title: "Buttons" size: 640, 480 min_size: 400, 300 }
  action open;
  view { Button("Open", action: open, tone: secondary, size: small) }
}
"#;
        let runtime = compile("styled_buttons.ame", source).unwrap();
        assert!(matches!(
            runtime.view_tree().unwrap().root.kind,
            crate::view::ViewKind::Button {
                tone: ButtonTone::Secondary,
                size: ButtonSize::Small,
                ..
            }
        ));

        let invalid = source.replace("tone: secondary", "tone: neon");
        let diagnostic = compile("invalid_button.ame", &invalid).unwrap_err();
        assert!(diagnostic.message.contains("button tone must be"));
        assert_eq!(diagnostic.source, "invalid_button.ame");
    }

    #[test]
    fn body_text_can_express_typographic_hierarchy_without_a_new_renderer() {
        let source = r#"
app StyledText {
  window { title: "Text" size: 640, 480 min_size: 400, 300 }
  view { Text("Section label", size: 12) }
}
"#;
        let runtime = compile("styled_text.ame", source).unwrap();
        assert!(matches!(
            runtime.view_tree().unwrap().root.kind,
            crate::view::ViewKind::TextSized {
                size: 12,
                role: crate::view::TextRole::Body,
                ..
            }
        ));

        let invalid = source.replace("size: 12", "size: 0");
        assert!(
            compile("invalid_text.ame", &invalid)
                .unwrap_err()
                .message
                .contains("text size must be between")
        );
    }

    #[test]
    fn image_data_uri_is_a_first_class_ame_widget() {
        let source = r#"
app ImageCanvas {
  window { title: "Image" size: 640, 480 min_size: 400, 300 }
  view { Image("data:image/jpeg;base64,AA==", 320, 180) }
}
"#;
        let runtime = compile("image_canvas.ame", source).unwrap();
        assert!(matches!(
            runtime.view_tree().unwrap().root.kind,
            crate::view::ViewKind::Image {
                width: 320,
                height: 180,
                fit: ImageFit::Cover,
                ..
            }
        ));
    }

    #[test]
    fn host_asset_image_uses_the_versioned_shared_asset_node() {
        let source = r#"
app HostAsset {
  window { title: "Image" size: 640, 480 min_size: 400, 300 }
  view { AssetImage("studio.alpine", 3, 420, 236) }
}
"#;
        let runtime = compile("host_asset.ame", source).unwrap();
        assert!(matches!(
            runtime.view_tree().unwrap().root.kind,
            crate::view::ViewKind::AssetImage {
                ref asset_id,
                revision: 3,
                width: 420,
                height: 236,
                fit: ImageFit::Cover,
            } if asset_id == "studio.alpine"
        ));
    }

    #[test]
    fn ame_alignment_lowers_to_the_shared_alignment_node() {
        let source = r#"
app AlignedPane {
  window { title: "Aligned" size: 640, 480 min_size: 400, 300 }
  view {
    HStack(spacing: 12) {
      Text("List")
      Align(start) { Card { Text("Details") } }
    }
  }
}
"#;
        let tree = compile("alignment.ame", source)
            .unwrap()
            .view_tree()
            .unwrap();
        fn has_start_alignment(node: &crate::view::ViewNode) -> bool {
            matches!(
                node.kind,
                crate::view::ViewKind::Aligned {
                    alignment: CrossAlignment::Start
                }
            ) || node.children.iter().any(has_start_alignment)
        }
        assert!(has_start_alignment(&tree.root));
    }

    #[test]
    fn ame_grid_is_a_typed_shared_layout_container() {
        let source = r#"
app WorkspaceGrid {
  window { title: "Grid" size: 640, 480 min_size: 400, 300 }
  view {
    Grid(columns: 2, spacing: 12) {
      Card { Text("One") }
      Card { Text("Two") }
      Card { Text("Three") }
    }
  }
}
"#;
        let tree = compile("grid.ame", source).unwrap().view_tree().unwrap();
        assert!(matches!(
            tree.root.kind,
            crate::view::ViewKind::Grid {
                columns: 2,
                spacing: 12
            }
        ));
        assert_eq!(tree.root.children.len(), 3);
        assert!(
            compile(
                "invalid-grid.ame",
                &source.replace("columns: 2", "columns: 0")
            )
            .is_err()
        );
    }

    #[test]
    fn counter_compiles_dispatches_and_rebuilds_a_shared_tree() {
        let mut runtime = compile("counter.ame", COUNTER).unwrap();
        assert_eq!(runtime.app_name, "Counter");
        assert_eq!(runtime.window.width, 960.0);
        assert_eq!(runtime.window.min_width, 520.0);
        assert_eq!(runtime.state("count"), Some(&Value::Int(0)));
        let before = runtime.view_tree().unwrap();
        let before_json = serde_json::to_value(&before).unwrap();
        assert!(before_json.to_string().contains("Count: 0"));
        assert!(before_json.to_string().contains("increment"));

        runtime.invoke_action("increment").unwrap();
        assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
        let after_json = serde_json::to_value(runtime.view_tree().unwrap()).unwrap();
        assert!(after_json.to_string().contains("Count: 1"));
    }

    #[test]
    fn localization_resolves_current_locale_and_falls_back_to_default() {
        // `import` is resolved while reading files from disk, so compile from
        // the examples directory instead of the in-memory source.
        let mut runtime = compile_file("examples/localized_settings.ame").unwrap();

        let english = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(english.contains("Language settings"));
        assert!(english.contains("Hello, Ame"));
        assert!(english.contains("Search settings…"));

        runtime
            .set_binding("locale", Value::String("ja".to_owned()))
            .unwrap();
        let japanese = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(japanese.contains("言語設定"));
        assert!(japanese.contains("こんにちは、Ameさん"));
        assert!(japanese.contains("設定を検索…"));
        assert!(japanese.contains("変更を保存"));

        runtime
            .set_binding("locale", Value::String("fr".to_owned()))
            .unwrap();
        let fallback = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(fallback.contains("Language settings"));
        assert!(fallback.contains("Save changes"));

        // Compile a variant whose fallback translation loses one key; the
        // import resolver reads both files from a temporary directory.
        let dir = std::env::temp_dir().join("ame-localization-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let strings = std::fs::read_to_string("examples/strings.ame").unwrap();
        let missing_fallback_key = strings.replace("save: \"Save changes\";", "");
        std::fs::write(dir.join("strings.ame"), missing_fallback_key).unwrap();
        let source = std::fs::read_to_string("examples/localized_settings.ame").unwrap();
        std::fs::write(dir.join("localized_settings.ame"), source).unwrap();
        assert!(
            compile_file(dir.join("localized_settings.ame"))
                .unwrap_err()
                .message
                .contains("missing from the fallback locale")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn capability_sample_compiles_to_shared_scroll_text_area_and_svg_nodes() {
        let source = include_str!("../examples/ame_capabilities.ame");
        let runtime = compile("ame_capabilities.ame", source).unwrap();
        let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(json.contains("scroll_view"));
        assert!(json.contains("text_area"));
        assert!(json.contains("<svg"));
        assert!(json.contains("Documentation"));
        assert!(json.contains("One UI language. Native desktop runtime."));
    }

    #[test]
    fn keyed_records_retain_row_identity_after_reorder_and_actions_carry_the_key_path() {
        let source = include_str!("../examples/ame_keyed_catalog.ame");
        let mut runtime = compile("ame_keyed_catalog.ame", source).unwrap();
        let original = runtime.view_tree().unwrap();
        fn inspect_button(tree: &ViewTree, node: &crate::view::ViewNode) -> Option<NodePath> {
            if tree.button_action_id(node.id) == Some("inspect_entry") {
                return Some(node.identity.clone());
            }
            node.children
                .iter()
                .find_map(|child| inspect_button(tree, child))
        }
        let first_identity = inspect_button(&original, &original.root).unwrap();
        assert!(first_identity.segments.iter().any(|segment| {
            *segment == crate::view::NodePathSegment::Key(StableKey::from(101_i32))
        }));
        let button_node = find_button_node(&original, "inspect_entry").unwrap();
        let action_event = crate::event::AmeEvent::ActionInvoked {
            target: button_node.id,
            action_id: "inspect_entry".to_owned(),
            value: None,
        };
        crate::app::App::on_event(&mut runtime, &action_event);
        assert_eq!(
            runtime.take_pending_event().unwrap().target,
            Some(first_identity.clone())
        );

        let checkbox = find_checkbox_node(&original, "enabled_changed").unwrap();
        crate::app::App::on_event(
            &mut runtime,
            &crate::event::AmeEvent::ActionInvoked {
                target: checkbox.id,
                action_id: "enabled_changed".to_owned(),
                value: Some(ActionValue::Checked(true)),
            },
        );
        let row_change = runtime.take_pending_event().unwrap();
        assert_eq!(row_change.value, Some(ActionValue::Checked(true)));
        assert!(row_change.target.unwrap().segments.iter().any(|segment| {
            *segment == crate::view::NodePathSegment::Key(StableKey::from(101_i32))
        }));

        let Value::List(mut rows) = runtime.state("entries").unwrap().clone() else {
            panic!("typed list binding")
        };
        rows.reverse();
        runtime
            .set_binding("entries", Value::List(rows.clone()))
            .unwrap();
        let reordered = runtime.view_tree().unwrap();
        let reordered_identity = find_button_path_for_key(&reordered, "inspect_entry", 101);
        assert_eq!(reordered_identity, first_identity);

        let Value::Record(first) = &mut rows[0] else {
            panic!("record row")
        };
        first.insert("id".to_owned(), Value::Int(205));
        runtime.set_binding("entries", Value::List(rows)).unwrap();
        assert!(
            runtime
                .view_tree()
                .unwrap_err()
                .message
                .contains("duplicate stable key")
        );
    }

    fn find_button_node<'a>(tree: &'a ViewTree, action: &str) -> Option<&'a crate::view::ViewNode> {
        fn walk<'a>(
            tree: &'a ViewTree,
            node: &'a crate::view::ViewNode,
            action: &str,
        ) -> Option<&'a crate::view::ViewNode> {
            if tree.button_action_id(node.id) == Some(action) {
                return Some(node);
            }
            node.children
                .iter()
                .find_map(|child| walk(tree, child, action))
        }
        walk(tree, &tree.root, action)
    }

    fn find_button_path_for_key(tree: &ViewTree, action: &str, key: i64) -> NodePath {
        fn walk(
            tree: &ViewTree,
            node: &crate::view::ViewNode,
            action: &str,
            key: i64,
        ) -> Option<NodePath> {
            if tree.button_action_id(node.id) == Some(action)
                && node.identity.segments.iter().any(|segment| {
                    *segment == crate::view::NodePathSegment::Key(StableKey::from(key))
                })
            {
                return Some(node.identity.clone());
            }
            node.children
                .iter()
                .find_map(|child| walk(tree, child, action, key))
        }
        walk(tree, &tree.root, action, key).unwrap()
    }

    fn find_checkbox_node<'a>(
        tree: &'a ViewTree,
        action: &str,
    ) -> Option<&'a crate::view::ViewNode> {
        fn walk<'a>(
            tree: &'a ViewTree,
            node: &'a crate::view::ViewNode,
            action: &str,
        ) -> Option<&'a crate::view::ViewNode> {
            if tree.checkbox_action_id(node.id) == Some(action) {
                return Some(node);
            }
            node.children
                .iter()
                .find_map(|child| walk(tree, child, action))
        }
        walk(tree, &tree.root, action)
    }

    #[test]
    fn host_list_binding_rejects_records_that_do_not_match_declared_fields() {
        let source = include_str!("../examples/ame_keyed_catalog.ame");
        let mut runtime = compile("ame_keyed_catalog.ame", source).unwrap();
        assert!(
            runtime
                .set_binding("entries", Value::List(vec![Value::Record(BTreeMap::new())]))
                .unwrap_err()
                .message
                .contains("List<CatalogEntry>")
        );
    }

    #[test]
    fn typed_components_reuse_templates_and_follow_bound_state() {
        let source = r#"
app Components {
  window { title: "Components" size: 640, 480 min_size: 400, 300 }
  bind person: String = "Ame";
  component Greeting(name: String) {
    Card { Text("Hello, {name}!") }
  }
  view { Greeting(name: person) }
}
"#;
        let mut runtime = compile("components.ame", source).unwrap();
        let first = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(first.contains("Hello, Ame!"));
        runtime
            .set_binding("person", Value::String("日本語".to_owned()))
            .unwrap();
        let second = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
        assert!(second.contains("Hello, 日本語!"));
    }

    #[test]
    fn components_reject_bad_arguments_and_recursive_definitions() {
        let source = r#"
app Components {
  window { title: "Components" size: 640, 480 min_size: 400, 300 }
  bind title: String = "Title";
  component Heading(label: String) { Text("{label}") }
  view { Heading(label: true) }
}
"#;
        assert!(
            compile("component_type.ame", source)
                .unwrap_err()
                .message
                .contains("expects String, got Bool")
        );

        let recursive = source
            .replace("component Heading(label: String) { Text(\"{label}\") }", "component Heading(label: String) { Other(label: label) }\n  component Other(label: String) { Heading(label: label) }")
            .replace("Heading(label: true)", "Heading(label: title)");
        assert!(
            compile("component_recursion.ame", &recursive)
                .unwrap_err()
                .message
                .contains("recursive component")
        );
    }

    #[test]
    fn text_area_uses_typed_host_change_events_and_rejects_wrong_binding_types() {
        let source = r#"
app Editor {
  window { title: "Editor" size: 640, 480 min_size: 400, 300 }
  bind body: String = "日本語";
  action body_changed;
  view { TextArea(body, "本文", 180, action: body_changed) }
}
"#;
        let mut runtime = compile("editor.ame", source).unwrap();
        runtime
            .invoke_action_with_value("body_changed", ActionValue::Text("更新済み".into()))
            .unwrap();
        assert_eq!(
            runtime.take_pending_event().unwrap().value,
            Some(ActionValue::Text("更新済み".into()))
        );
        assert!(
            serde_json::to_string(&runtime.view_tree().unwrap())
                .unwrap()
                .contains("日本語")
        );

        let invalid = source
            .replace("String =", "Bool =")
            .replace("= \"日本語\"", "= true");
        assert!(
            compile("editor.ame", &invalid)
                .unwrap_err()
                .message
                .contains("String value")
        );
    }

    #[test]
    fn new_language_widgets_reject_unbounded_or_zero_dimensions() {
        let base = r#"
app InvalidSize {
  window { title: "Invalid" size: 640, 480 min_size: 400, 300 }
  bind value: String = "";
  action changed;
  view { CONTENT }
}
"#;
        let cases = [
            (
                "TextArea(value, \"\", 0, action: changed)",
                "TextArea height",
            ),
            ("ScrollView(20000) { Text(\"row\") }", "ScrollView height"),
            ("Svg(\"<svg/>\", 0, 10)", "Svg dimensions"),
        ];
        for (content, expected) in cases {
            let source = base.replace("CONTENT", content);
            let error = compile("invalid_size.ame", &source).unwrap_err();
            assert!(error.message.contains(expected), "{error}");
        }
    }

    #[test]
    fn declared_theme_selects_the_semantic_palette() {
        let source = COUNTER.replace("app Counter {", "app Counter {\n  theme dark;");
        let runtime = compile("dark.ame", &source).unwrap();
        assert_eq!(
            crate::app::App::theme(&runtime),
            crate::theme::Theme::dark()
        );
    }

    #[test]
    fn inline_button_body_gets_a_private_compiler_owned_action_key() {
        let source = COUNTER
            .replace("state count: Int = 0;", "state count = 0;")
            .replace(
                "Button(\"Add\", action: increment)",
                "Button(\"Add\") { count += 1; }",
            )
            .replace("  action increment {\n    count = count + 1;\n  }\n", "");
        let mut runtime = compile("inline.ame", &source).unwrap();
        let tree = runtime.view_tree().unwrap();
        let action = tree
            .button_action_id(tree.root.children[2].id)
            .expect("inline button action is lowered")
            .to_owned();
        assert!(action.starts_with("__ame_inline_"));

        runtime.invoke_action(&action).unwrap();
        assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
        assert!(
            serde_json::to_string(&runtime.view_tree().unwrap())
                .unwrap()
                .contains("Count: 1")
        );
    }

    #[test]
    fn inline_action_namespace_is_reserved_from_user_declarations() {
        let source = COUNTER.replace("action increment", "action __ame_inline_0");
        let error = compile("reserved.ame", &source).unwrap_err();
        assert!(error.message.contains("are reserved"));
    }

    #[test]
    fn type_errors_have_source_locations_and_do_not_partially_run() {
        let bad = COUNTER.replace("count = count + 1;", "count = true;");
        let error = compile("broken.ame", &bad).unwrap_err();
        assert_eq!(error.source, "broken.ame");
        assert!(error.line > 1 && error.column > 1);
        assert!(error.message.contains("cannot assign Bool to Int"));
    }

    #[test]
    fn unknown_template_names_and_button_actions_are_rejected() {
        let bad_template = COUNTER.replace("{count}", "{missing}");
        assert!(
            compile("template.ame", &bad_template)
                .unwrap_err()
                .message
                .contains("unknown state `missing`")
        );
        let bad_action = COUNTER.replace("action: increment", "action: missing");
        assert!(
            compile("action.ame", &bad_action)
                .unwrap_err()
                .message
                .contains("unknown action `missing`")
        );
    }

    #[test]
    fn action_updates_are_atomic_on_integer_overflow() {
        let source = COUNTER.replace("count: Int = 0", "count: Int = 9223372036854775807");
        let mut runtime = compile("overflow.ame", &source).unwrap();
        assert!(runtime.invoke_action("increment").is_err());
        assert_eq!(runtime.state("count"), Some(&Value::Int(i64::MAX)));
    }

    #[test]
    fn binding_type_mismatch_diagnostics_report_exact_declaration_line() {
        let source = r#"
app TestApp {
  window {
    title: "Test"
    size: 960, 640
    min_size: 400, 300
  }
  bind active_flag: Bool = true;
  view {
    VStack(spacing: 8) {
      Button("Toggle", action: toggle)
    }
  }
  action toggle {
  }
}
"#;
        let mut runtime = compile("test_binding.ame", source).unwrap();
        let err = runtime
            .set_binding("active_flag", Value::String("not_a_bool".into()))
            .unwrap_err();
        assert_eq!(
            err.line, 8,
            "Expected error on declaration line 8 of active_flag"
        );
        assert!(err.message.contains("expects Bool, got String"));
    }

    #[test]
    fn parser_records_symbols_for_the_language_server() {
        use crate::lang::{SymbolKind, SymbolOccurrence};

        let source = r#"
app SymbolProbe {
  window { title: "Probe" size: 640, 480 min_size: 320, 240 }
  state count: Int = 0;
  bind label: String = "ready";
  record Row { id: Int; }
  enum Mood { Happy, Sad }
  action increment;
  fn double(x: Int): Int { x * 2 }
  component Badge(text: String) {
    Text("{text}")
  }
  view {
    VStack(spacing: 8) {
      Badge(text: "one")
      Badge(text: "two")
    }
  }
}
"#;
        let runtime = compile("symbols.ame", source).expect("probe compiles");
        let symbols = runtime.symbols();

        let declarations = |kind: SymbolKind| -> Vec<&str> {
            symbols
                .iter()
                .filter(|symbol| symbol.kind == kind && symbol.declaration)
                .map(|symbol| symbol.name.as_str())
                .collect()
        };
        assert!(declarations(SymbolKind::Component).contains(&"Badge"));
        assert!(declarations(SymbolKind::Record).contains(&"Row"));
        assert!(declarations(SymbolKind::Enum).contains(&"Mood"));
        assert!(declarations(SymbolKind::Action).contains(&"increment"));
        assert!(declarations(SymbolKind::Function).contains(&"double"));
        assert!(declarations(SymbolKind::State).contains(&"count"));
        assert!(declarations(SymbolKind::Binding).contains(&"label"));

        let usages: Vec<&SymbolOccurrence> = symbols
            .iter()
            .filter(|symbol| symbol.kind == SymbolKind::Component && !symbol.declaration)
            .collect();
        assert_eq!(usages.len(), 2, "both Badge call sites are recorded");
        eprintln!("usages: {usages:?}");
        for usage in &usages {
            let line = usage.range.start_line as usize;
            let start_character = usage.range.start_character as usize;
            let end_character = usage.range.end_character as usize;
            let source_line = source.lines().nth(line).expect("range inside source");
            let utf16: Vec<u16> = source_line.encode_utf16().collect();
            let spelled: String = String::from_utf16_lossy(&utf16[start_character..end_character]);
            assert_eq!(spelled, "Badge", "usage range must spell the symbol name");
        }
    }
}
