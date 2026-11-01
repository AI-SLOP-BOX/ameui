use unicode_width::UnicodeWidthChar;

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
        let mut caret_prefix = String::new();
        let mut display_column = 0;
        for character in source_line.chars().take(caret_column) {
            let width = if character == '\t' {
                8 - display_column % 8
            } else {
                UnicodeWidthChar::width(character).unwrap_or(0)
            };
            caret_prefix.push_str(&" ".repeat(width));
            display_column += width;
        }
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
                    "AdaptiveGrid",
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
                    "Divider",
                    "DividerVertical",
                    "Spacer",
                    "Text",
                    "Title",
                    "Caption",
                    "Button",
                    "TextField",
                    "SearchInput",
                    "UnderlineInput",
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
            source_line,
            "",
            caret_prefix,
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

pub(super) fn closest_suggestion<'a>(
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

#[cfg(test)]
mod tests {
    use super::Diagnostic;

    #[test]
    fn source_caret_uses_tab_stops_and_display_width_for_unicode() {
        let diagnostic = Diagnostic {
            source: "main.ame".to_owned(),
            line: 1,
            column: 3,
            message: "unexpected token".to_owned(),
            related: Vec::new(),
        };

        let rendered = diagnostic.render_with_source("\t界x");
        let caret_line = rendered.lines().nth(3).unwrap();

        assert!(caret_line.ends_with("           ^"), "{caret_line:?}");
    }

    #[test]
    fn source_diagnostic_suggests_a_nearby_widget_name() {
        let diagnostic = Diagnostic {
            source: "main.ame".to_owned(),
            line: 1,
            column: 1,
            message: "unknown widget `Buton`".to_owned(),
            related: Vec::new(),
        };

        let rendered = diagnostic.render_with_source("Buton {}");

        assert!(rendered.contains("did you mean `Button`?"));
    }
}
