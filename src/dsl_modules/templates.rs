use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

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
