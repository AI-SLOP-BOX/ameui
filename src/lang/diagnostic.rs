use super::*;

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

pub(crate) fn suggest_from_source(
    message: &str,
    source_text: &str,
    declarations: &[&str],
) -> Option<String> {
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

pub(crate) fn suggest_from_list(message: &str, candidates: &[&str]) -> Option<String> {
    let unknown = message.split('`').nth(1)?.trim_start_matches('.');
    closest_suggestion(unknown, candidates.iter().copied())
}

pub(crate) fn closest_suggestion<'a>(
    unknown: &str,
    candidates: impl Iterator<Item = &'a str>,
) -> Option<String> {
    candidates
        .map(|candidate| (edit_distance(unknown, candidate), candidate))
        .filter(|(distance, _)| *distance <= 3)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate.to_owned())
}

pub(crate) fn edit_distance(left: &str, right: &str) -> usize {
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
