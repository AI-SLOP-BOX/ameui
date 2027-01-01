//! REQ-572 pure Language-Server feature slice: context-aware completion,
//! whole-reference rename planning and versioned incremental document sync.
//!
//! The three pieces here are deliberately transport-agnostic and depend only
//! on `std`. They model the *semantics* an LSP server needs, not the protocol:
//!
//! * [`CompletionEngine`] turns a `(source, position)` pair into a filtered,
//!   context-specific candidate list (keywords/widgets at the root, types after
//!   `:`, fields after `.`, document symbols in an expression, nothing inside a
//!   string literal). Candidates discovered from declarations in `source` are
//!   offered alongside the built-in catalogue.
//! * [`RenamePlan`] collects every whole-identifier reference to the symbol at
//!   a position (in one document or across a set of documents) and yields one
//!   [`TextEdit`] per reference. A move is delete+insert represented as a single
//!   range replacement.
//! * [`IncrementalDocument`] holds text + version and applies ordered
//!   [`TextChange`] batches atomically, with UTF-16 code-unit positions like
//!   LSP uses. A batch is one new version; changes within it are applied in
//!   order, each against the text produced by the previous change.
//!
//! Two pins hold for every input:
//! 1. Completion candidates are filtered by the *immediately preceding*
//!    identifier and drawn only from the detected context's pool; a wrong
//!    context (or a substring match) fails the pin.
//! 2. A rename plan covers *all* and *only* whole-identifier references, and an
//!    incremental sync batch is atomic: a failing change leaves both text and
//!    version untouched.
//!
//! Residual / wiring status: there is no real LSP protocol or transport wiring
//! here. This module does not parse JSON-RPC, register server capabilities or
//! touch the `amec-lsp` binary (which still advertises full sync, a static
//! completion list and its own compiler-driven rename path). Hosts must map
//! their `didChange` / `completion` / `rename` events onto these pure APIs.

use std::{error::Error, fmt};

/// LSP-style source position: zero-based line and UTF-16 code-unit column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub character: usize,
}

impl Position {
    pub fn new(line: usize, character: usize) -> Self {
        Self { line, character }
    }
}

/// Half-open source range with LSP-style (UTF-16 column) positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

impl Range {
    pub fn new(start: Position, end: Position) -> Self {
        Self { start, end }
    }

    /// True when `start` does not come after `end` in document order.
    pub fn is_valid(&self) -> bool {
        self.start <= self.end
    }
}

/// One replacement: `range` of the current document becomes `new_text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub range: Range,
    pub new_text: String,
}

impl TextEdit {
    pub fn new(range: Range, new_text: impl Into<String>) -> Self {
        Self {
            range,
            new_text: new_text.into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Shared text/position helpers (UTF-16 columns, ASCII identifiers).
// ---------------------------------------------------------------------------

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn utf16_units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Byte offset just past the `line`-th `\n`, i.e. the start of `line`.
/// Returns `None` when the document has no such line.
fn line_start_byte(text: &str, line: usize) -> Option<usize> {
    if line == 0 {
        return Some(0);
    }
    text.match_indices('\n')
        .nth(line - 1)
        .map(|(index, _)| index + 1)
}

/// End of the content of the line beginning at `start`, excluding `\n`/`\r`.
fn line_content_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut end = start;
    while end < bytes.len() && bytes[end] != b'\n' {
        end += 1;
    }
    if end > start && bytes[end - 1] == b'\r' {
        end -= 1;
    }
    end
}

/// Why a UTF-16 column cannot address a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColumnProblem {
    /// Column points into the middle of a surrogate pair.
    InsideChar,
    /// Column is past the end of the line.
    PastEnd,
}

/// Byte offset (relative to `line`) for an exact UTF-16 column.
fn byte_for_column(line: &str, column: usize) -> Result<usize, ColumnProblem> {
    let mut units = 0usize;
    let mut byte = 0usize;
    for ch in line.chars() {
        if units == column {
            return Ok(byte);
        }
        if units + ch.len_utf16() > column {
            return Err(ColumnProblem::InsideChar);
        }
        units += ch.len_utf16();
        byte += ch.len_utf8();
    }
    if units == column {
        Ok(byte)
    } else {
        Err(ColumnProblem::PastEnd)
    }
}

/// Lenient variant used by completion/rename: clamp past-end columns to the
/// line end and split surrogates down to the containing char's start.
fn byte_for_column_clamped(line: &str, column: usize) -> usize {
    match byte_for_column(line, column) {
        Ok(byte) => byte,
        Err(ColumnProblem::PastEnd) => line.len(),
        Err(ColumnProblem::InsideChar) => {
            let (mut units, mut byte) = (0usize, 0usize);
            for ch in line.chars() {
                if units + ch.len_utf16() > column {
                    break;
                }
                units += ch.len_utf16();
                byte += ch.len_utf8();
            }
            byte
        }
    }
}

/// Byte offset of `position` in `text` (strict: columns must be exact).
fn offset_of(text: &str, position: Position) -> Result<usize, ApplyError> {
    let start = line_start_byte(text, position.line).ok_or(ApplyError::LineOutOfRange {
        line: position.line,
    })?;
    let line = &text[start..line_content_end(text, start)];
    let byte = byte_for_column(line, position.character).map_err(|problem| match problem {
        ColumnProblem::InsideChar => ApplyError::InsideChar {
            line: position.line,
            character: position.character,
        },
        ColumnProblem::PastEnd => ApplyError::ColumnOutOfRange {
            line: position.line,
            character: position.character,
        },
    })?;
    Ok(start + byte)
}

/// Byte offsets of a range's endpoints, rejecting reversed ranges.
fn range_offsets(text: &str, range: Range) -> Result<(usize, usize), ApplyError> {
    let start = offset_of(text, range.start)?;
    let end = offset_of(text, range.end)?;
    if start > end {
        return Err(ApplyError::InvalidRange);
    }
    Ok((start, end))
}

/// ASCII identifier runs in one line: `(byte_start, word)`.
fn words(line: &str) -> Vec<(usize, &str)> {
    let bytes = line.as_bytes();
    let mut runs = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if is_ident_byte(bytes[index]) {
            let start = index;
            while index < bytes.len() && is_ident_byte(bytes[index]) {
                index += 1;
            }
            runs.push((start, &line[start..index]));
        } else {
            index += 1;
        }
    }
    runs
}

/// The identifier at or immediately adjacent to `position`, if any. A cursor
/// at either boundary of a run selects that run.
fn word_at(source: &str, position: Position) -> Option<String> {
    let line = source.lines().nth(position.line)?;
    let byte = byte_for_column_clamped(line, position.character);
    words(line)
        .into_iter()
        .find(|(start, word)| *start <= byte && byte <= start + word.len())
        .map(|(_, word)| word.to_owned())
}

/// Every whole-identifier occurrence of `name`, in source order.
/// Skips comments (`// ...`, `/* ... */`) and plain string literal text while
/// still scanning `{...}` interpolation expressions inside string literals.
/// Substrings of longer identifiers (`count` inside `counter`) never match.
fn find_occurrences(source: &str, name: &str) -> Vec<Range> {
    if name.is_empty() {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut in_block_comment = false;
    let mut in_string = false;
    let mut interp_depth = 0usize;

    for (line_index, line) in source.lines().enumerate() {
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if in_block_comment {
                if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    in_block_comment = false;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            if in_string && interp_depth == 0 {
                match bytes[i] {
                    b'\\' => i = (i + 2).min(bytes.len()),
                    b'"' => {
                        in_string = false;
                        i += 1;
                    }
                    b'{' => {
                        interp_depth = 1;
                        i += 1;
                    }
                    _ => i += 1,
                }
                continue;
            }
            // Outside comments and plain string text (either top-level code or
            // inside `{...}` string interpolation).
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                break;
            }
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                in_block_comment = true;
                i += 2;
                continue;
            }
            if in_string && interp_depth > 0 {
                if bytes[i] == b'{' {
                    interp_depth += 1;
                    i += 1;
                    continue;
                }
                if bytes[i] == b'}' {
                    interp_depth -= 1;
                    i += 1;
                    continue;
                }
            }
            if bytes[i] == b'"' {
                in_string = true;
                i += 1;
                continue;
            }
            if is_ident_byte(bytes[i]) {
                let start = i;
                while i < bytes.len() && is_ident_byte(bytes[i]) {
                    i += 1;
                }
                if &line[start..i] == name {
                    ranges.push(Range::new(
                        Position::new(line_index, utf16_units(&line[..start])),
                        Position::new(line_index, utf16_units(&line[..i])),
                    ));
                }
            } else {
                i += 1;
            }
        }
    }
    ranges
}

fn is_valid_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(is_ident_byte)
}

// ---------------------------------------------------------------------------
// REQ-572a: context-aware completion.
// ---------------------------------------------------------------------------

/// Built-in declaration/structural keywords offered at the document root.
pub const KEYWORDS: &[&str] = &[
    "app",
    "window",
    "view",
    "state",
    "bind",
    "action",
    "component",
    "record",
    "theme",
    "breakpoint",
    "if",
    "for",
];
/// Type names offered after a `:` annotation (plus declared `record` names).
pub const TYPES: &[&str] = &["Int", "Float", "Bool", "String", "List", "Record"];
/// Widget catalogue offered at the root and inside expressions.
pub const WIDGETS: &[&str] = &[
    "VStack",
    "HStack",
    "Grid",
    "GridSpan",
    "NamedGrid",
    "Responsive",
    "AdaptiveGrid",
    "AdaptiveLabel",
    "Card",
    "Overlay",
    "Tree",
    "Table",
    "Column",
    "DragSource",
    "DropTarget",
    "Indent",
    "ScrollView",
    "HorizontalScrollView",
    "Spacer",
    "Text",
    "Title",
    "Caption",
    "Button",
    "TextField",
    "TextArea",
    "Checkbox",
    "Slider",
    "Tabs",
    "ProgressBar",
    "Svg",
    "Icon",
    "Image",
    "If",
    "ForEach",
    "VirtualList",
    "DockWorkspace",
    "DockSplit",
    "DockTabs",
    "DockPane",
    "frosted",
];
/// Common member/field names offered after a `.` access.
pub const MEMBERS: &[&str] = &[
    "text", "count", "title", "size", "spacing", "columns", "value", "action",
];
/// Declarative modifiers offered at the root.
pub const MODIFIERS: &[&str] = &[
    "padding",
    "card",
    "max_width",
    "frame",
    "grow",
    "align",
    "font_size",
    "secondary",
    "accent",
    "dialog",
    "grid_area",
];

/// Which candidate pool applies at a position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionContext {
    /// Top level: keywords + widgets + modifiers.
    Root,
    /// After a `:` annotation: type names (plus declared record names).
    Type,
    /// After a `.`: member names only.
    Member,
    /// Inside `(...)`, after `=`, or after a comma/operator: document symbols + widgets.
    Expression,
    /// Inside a string literal: no candidates at all.
    StringLiteral,
}

/// Semantic class of a completion candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Keyword,
    Type,
    Widget,
    Modifier,
    Field,
    Variable,
    Constant,
    Function,
    Component,
}

/// One completion candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionCandidate {
    pub label: String,
    pub kind: CompletionKind,
}

impl CompletionCandidate {
    pub fn new(label: impl Into<String>, kind: CompletionKind) -> Self {
        Self {
            label: label.into(),
            kind,
        }
    }
}

fn candidates(names: &[&str], kind: CompletionKind) -> Vec<CompletionCandidate> {
    names
        .iter()
        .map(|name| CompletionCandidate::new(*name, kind))
        .collect()
}

fn append_unique(pool: &mut Vec<CompletionCandidate>, extra: &[CompletionCandidate]) {
    for candidate in extra {
        if !pool
            .iter()
            .any(|existing| existing.label == candidate.label)
        {
            pool.push(candidate.clone());
        }
    }
}

/// Returns the trailing identifier the cursor is completing.
pub fn prefix_at(source: &str, position: Position) -> String {
    let Some(line) = source.lines().nth(position.line) else {
        return String::new();
    };
    let byte = byte_for_column_clamped(line, position.character);
    let before = &line[..byte];
    let mut start = byte;
    while start > 0 && is_ident_byte(before.as_bytes()[start - 1]) {
        start -= 1;
    }
    before[start..].to_owned()
}

/// Detects the completion context from the text before the cursor.
pub fn context_at(source: &str, position: Position) -> CompletionContext {
    let Some(line) = source.lines().nth(position.line) else {
        return CompletionContext::Root;
    };
    let byte = byte_for_column_clamped(line, position.character);
    let before = &line[..byte];

    // Unterminated string literal before the cursor -> no completion at all.
    let mut in_string = false;
    let mut escaped = false;
    for ch in before.chars() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            in_string = !in_string;
        }
    }
    if in_string {
        return CompletionContext::StringLiteral;
    }

    let prefix = prefix_at(source, position);
    let head = before[..before.len() - prefix.len()].trim_end();
    if head.ends_with('.') {
        CompletionContext::Member
    } else if head.ends_with(':') {
        let trimmed = before.trim_start();
        let in_signature = trimmed.starts_with("component ") || trimmed.starts_with("fn ");
        let inside_parens = unmatched_open_parens(head) > 0;
        if inside_parens && !in_signature {
            CompletionContext::Expression
        } else {
            CompletionContext::Type
        }
    } else if matches!(
        head.chars().last(),
        Some('(' | '=' | ',' | '+' | '-' | '*' | '/')
    ) {
        CompletionContext::Expression
    } else {
        CompletionContext::Root
    }
}

fn unmatched_open_parens(text: &str) -> usize {
    let mut depth = 0usize;
    for ch in text.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth
}

/// Declaration on one line, as `(kind, name)`.
fn declaration(line: &str) -> Option<(CompletionKind, String)> {
    let trimmed = line.trim_start();
    let (kind, rest) = [
        ("state ", CompletionKind::Variable),
        ("bind ", CompletionKind::Variable),
        ("constant ", CompletionKind::Constant),
        ("action ", CompletionKind::Function),
        ("component ", CompletionKind::Component),
        ("record ", CompletionKind::Type),
        ("app ", CompletionKind::Component),
    ]
    .into_iter()
    .find_map(|(prefix, kind)| trimmed.strip_prefix(prefix).map(|rest| (kind, rest)))?;
    let name: String = rest.chars().take_while(|ch| is_ident_char(*ch)).collect();
    (!name.is_empty()).then_some((kind, name))
}

/// Context-aware completion engine. Built-in pools are fixed; document symbols
/// are learned from declarations and offered in expression/type contexts.
#[derive(Debug, Clone)]
pub struct CompletionEngine {
    keywords: Vec<CompletionCandidate>,
    types: Vec<CompletionCandidate>,
    widgets: Vec<CompletionCandidate>,
    members: Vec<CompletionCandidate>,
    modifiers: Vec<CompletionCandidate>,
    symbols: Vec<CompletionCandidate>,
}

impl Default for CompletionEngine {
    fn default() -> Self {
        Self {
            keywords: candidates(KEYWORDS, CompletionKind::Keyword),
            types: candidates(TYPES, CompletionKind::Type),
            widgets: candidates(WIDGETS, CompletionKind::Widget),
            members: candidates(MEMBERS, CompletionKind::Field),
            modifiers: candidates(MODIFIERS, CompletionKind::Modifier),
            symbols: Vec::new(),
        }
    }
}

impl CompletionEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds an engine that has already learned the declarations in `source`.
    pub fn for_source(source: &str) -> Self {
        let mut engine = Self::new();
        engine.learn(source);
        engine
    }

    /// Learns declaration names from `source` (idempotent, declaration order).
    pub fn learn(&mut self, source: &str) {
        for line in source.lines() {
            if let Some((kind, name)) = declaration(line) {
                let candidate = CompletionCandidate::new(name, kind);
                if !self.symbols.contains(&candidate) {
                    self.symbols.push(candidate);
                }
            }
        }
    }

    /// Adds explicit symbol candidates (host-provided, e.g. cross-file symbols).
    pub fn with_symbols(mut self, symbols: impl IntoIterator<Item = CompletionCandidate>) -> Self {
        for candidate in symbols {
            if !self.symbols.contains(&candidate) {
                self.symbols.push(candidate);
            }
        }
        self
    }

    /// Document symbols learned so far.
    pub fn symbols(&self) -> &[CompletionCandidate] {
        &self.symbols
    }

    /// Candidates for `position`, filtered by the preceding identifier.
    ///
    /// Filtering is a case-insensitive *prefix* match; a position whose line is
    /// out of range or that lies inside a string literal yields no candidates.
    pub fn complete(&self, source: &str, position: Position) -> Vec<CompletionCandidate> {
        let line_count = source.lines().count();
        let trailing_empty_line =
            position.line == line_count && (line_count == 0 || source.ends_with('\n'));
        if position.line >= line_count && !trailing_empty_line {
            return Vec::new();
        }
        let context = context_at(source, position);
        if context == CompletionContext::StringLiteral {
            return Vec::new();
        }
        let mut pool: Vec<CompletionCandidate> = match context {
            CompletionContext::Root => {
                let mut pool = Vec::new();
                append_unique(&mut pool, &self.keywords);
                append_unique(&mut pool, &self.widgets);
                append_unique(&mut pool, &self.modifiers);
                pool
            }
            CompletionContext::Type => {
                let mut pool = Vec::new();
                append_unique(&mut pool, &self.types);
                append_unique(
                    &mut pool,
                    &self
                        .symbols
                        .iter()
                        .filter(|symbol| symbol.kind == CompletionKind::Type)
                        .cloned()
                        .collect::<Vec<_>>(),
                );
                pool
            }
            CompletionContext::Member => self.members.clone(),
            CompletionContext::Expression => {
                let mut pool = Vec::new();
                append_unique(&mut pool, &self.symbols);
                append_unique(&mut pool, &self.widgets);
                pool
            }
            CompletionContext::StringLiteral => unreachable!(),
        };

        let prefix = prefix_at(source, position).to_ascii_lowercase();
        pool.retain(|candidate| candidate.label.to_ascii_lowercase().starts_with(&prefix));
        pool
    }
}

// REQ-572: rename + incremental sync split for the 800-line budget.
#[path = "lsp_features_more.rs"]
mod lsp_features_more;
pub use lsp_features_more::*;
