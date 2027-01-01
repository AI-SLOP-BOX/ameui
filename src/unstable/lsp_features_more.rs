//! REQ-572: rename plans and incremental document sync.

use super::*;

// ---------------------------------------------------------------------------
// REQ-572b: whole-reference rename planning.
// ---------------------------------------------------------------------------

/// A complete, ordered plan to rename one symbol. `edits` are `(document, edit)`
/// pairs: documents in input order, edits within a document in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenamePlan {
    old_name: String,
    new_name: String,
    edits: Vec<(String, TextEdit)>,
}

impl RenamePlan {
    /// Renames the identifier at `position` in a single document, whose edits
    /// carry the empty document key.
    pub fn build(source: &str, position: Position, new_name: &str) -> Option<Self> {
        Self::build_in("", source, position, new_name)
    }

    /// Same as [`RenamePlan::build`] with an explicit document key.
    pub fn build_in(
        document: &str,
        source: &str,
        position: Position,
        new_name: &str,
    ) -> Option<Self> {
        let old_name = word_at(source, position)?;
        if !is_valid_identifier(new_name) {
            return None;
        }
        let edits = find_occurrences(source, &old_name)
            .into_iter()
            .map(|range| {
                (
                    document.to_owned(),
                    TextEdit::new(range, new_name.to_owned()),
                )
            })
            .collect();
        Some(Self {
            old_name,
            new_name: new_name.to_owned(),
            edits,
        })
    }

    /// Collects references to the target symbol across all `documents`. The
    /// target is the identifier at `position` in `target_document`.
    pub fn build_across<'a>(
        documents: impl IntoIterator<Item = (&'a str, &'a str)>,
        target_document: &str,
        position: Position,
        new_name: &str,
    ) -> Option<Self> {
        let documents: Vec<(&str, &str)> = documents.into_iter().collect();
        let source = documents
            .iter()
            .find(|(key, _)| *key == target_document)
            .map(|(_, source)| *source)?;
        let old_name = word_at(source, position)?;
        if !is_valid_identifier(new_name) {
            return None;
        }
        let mut edits = Vec::new();
        for (key, text) in documents {
            for range in find_occurrences(text, &old_name) {
                edits.push((key.to_owned(), TextEdit::new(range, new_name.to_owned())));
            }
        }
        Some(Self {
            old_name,
            new_name: new_name.to_owned(),
            edits,
        })
    }

    pub fn old_name(&self) -> &str {
        &self.old_name
    }

    pub fn new_name(&self) -> &str {
        &self.new_name
    }

    /// All `(document, edit)` pairs in deterministic order.
    pub fn edits(&self) -> &[(String, TextEdit)] {
        &self.edits
    }

    /// Edits belonging to one document key, in source order.
    pub fn edits_for(&self, document: &str) -> Vec<&TextEdit> {
        self.edits
            .iter()
            .filter(|(key, _)| key == document)
            .map(|(_, edit)| edit)
            .collect()
    }

    pub fn len(&self) -> usize {
        self.edits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }
}

// ---------------------------------------------------------------------------
// REQ-572c: versioned incremental document sync.
// ---------------------------------------------------------------------------

/// One `textDocument/didChange` content change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextChange {
    /// Full-document replacement (sync kind 1).
    Full(String),
    /// Incremental range replacement (sync kind 2).
    Range { range: Range, text: String },
}

impl TextChange {
    pub fn full(text: impl Into<String>) -> Self {
        Self::Full(text.into())
    }

    pub fn range(range: Range, text: impl Into<String>) -> Self {
        Self::Range {
            range,
            text: text.into(),
        }
    }
}

impl From<String> for TextChange {
    fn from(text: String) -> Self {
        Self::Full(text)
    }
}

/// Why a change batch could not be applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    LineOutOfRange { line: usize },
    ColumnOutOfRange { line: usize, character: usize },
    InsideChar { line: usize, character: usize },
    InvalidRange,
    VersionRegression { current: i64, attempted: i64 },
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LineOutOfRange { line } => write!(f, "line {line} is out of range"),
            Self::ColumnOutOfRange { line, character } => {
                write!(f, "column {character} on line {line} is out of range")
            }
            Self::InsideChar { line, character } => {
                write!(f, "column {character} on line {line} splits a character")
            }
            Self::InvalidRange => write!(f, "range start comes after its end"),
            Self::VersionRegression { current, attempted } => {
                write!(f, "document version {attempted} does not advance {current}")
            }
        }
    }
}

impl Error for ApplyError {}

fn apply_one(text: &mut String, change: &TextChange) -> Result<(), ApplyError> {
    match change {
        TextChange::Full(new_text) => *text = new_text.clone(),
        TextChange::Range {
            range,
            text: new_text,
        } => {
            let (start, end) = range_offsets(text, *range)?;
            text.replace_range(start..end, new_text);
        }
    }
    Ok(())
}

/// A versioned text document with atomic, ordered incremental sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncrementalDocument {
    text: String,
    version: i64,
}

impl IncrementalDocument {
    pub fn new(text: impl Into<String>, version: i64) -> Self {
        Self {
            text: text.into(),
            version,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn version(&self) -> i64 {
        self.version
    }

    /// Applies one change as a new version.
    pub fn apply(&mut self, version: i64, change: TextChange) -> Result<(), ApplyError> {
        self.apply_changes(version, [change])
    }

    /// Applies a batch of changes as one new version. Changes are applied in
    /// order, each against the text produced by the previous change. The batch
    /// is atomic: on any error, neither text nor version changes.
    pub fn apply_changes(
        &mut self,
        version: i64,
        changes: impl IntoIterator<Item = TextChange>,
    ) -> Result<(), ApplyError> {
        if version <= self.version {
            return Err(ApplyError::VersionRegression {
                current: self.version,
                attempted: version,
            });
        }
        let changes: Vec<TextChange> = changes.into_iter().collect();
        let mut next = self.text.clone();
        for change in &changes {
            apply_one(&mut next, change)?;
        }
        self.text = next;
        self.version = version;
        Ok(())
    }

    /// Full-document sync shortcut.
    pub fn replace_full(
        &mut self,
        version: i64,
        text: impl Into<String>,
    ) -> Result<(), ApplyError> {
        self.apply(version, TextChange::full(text))
    }

    pub fn line(&self, line: usize) -> Option<&str> {
        if let Some(found) = self.text.lines().nth(line) {
            return Some(found);
        }
        if self.text.ends_with('\n') && line == self.text.lines().count() {
            return Some("");
        }
        None
    }

    /// Identifier at `position` in the current text (shared with rename).
    pub fn word_at(&self, position: Position) -> Option<String> {
        word_at(&self.text, position)
    }
}

// ---------------------------------------------------------------------------
// Pins.
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "lsp_features/tests.rs"]
mod lsp_features_tests;

#[cfg(test)]
mod dock_completion_tests {
    use super::*;

    #[test]
    fn declarative_dock_keywords_are_offered_by_lsp_completion() {
        for name in ["DockWorkspace", "DockSplit", "DockTabs", "DockPane"] {
            assert!(
                WIDGETS.contains(&name),
                "{name} must be offered by LSP completion"
            );
        }
    }
}

#[cfg(test)]
mod trailing_empty_line_tests {
    use super::*;

    #[test]
    fn line_lookup_returns_trailing_empty_line() {
        let mut doc = IncrementalDocument::new("hello\n", 1);
        assert_eq!(doc.line(1), Some(""));
        let p = Position::new(1, 0);
        assert!(
            doc.apply(2, TextChange::range(Range::new(p, p), "world"))
                .is_ok()
        );
        assert_eq!(doc.text(), "hello\nworld");
    }
}
