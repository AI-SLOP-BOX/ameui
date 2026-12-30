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
                    "GestureSurface",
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
                    "SvgAsset",
                    "Icon",
                    "Image",
                    "AssetImage",
                    "If",
                    "ForEach",
                    "VirtualList",
                    "Badge",
                    "HitArea",
                    "Accordion",
                    "Stepper",
                    "Pagination",
                    "IconButton",
                    "EmptyState",
                    "ManagedOverlay",
                    "DropdownButton",
                    "CommandPalette",
                    "DatePicker",
                    "CurveEditor",
                    "SelectableText",
                    "Tabs",
                ],
            )
            .map(|name| format!("hint: unknown widget; did you mean `{name}`?"))
            .unwrap_or_else(|| "hint: check the widget name and its capitalization".to_owned())
        } else if self.message.starts_with("unknown material property") {
            suggest_from_list(
                &self.message,
                &[
                    "kind",
                    "blur",
                    "refraction",
                    "specular_border",
                    "border",
                    "iridescence",
                    "intensity",
                    "radius",
                    "elevation",
                    "light_angle",
                    "roughness",
                    "grain_density",
                    "grain",
                    "border_width",
                    "drift",
                ],
            )
            .map(|name| format!("hint: unknown material property; did you mean `{name}`?"))
            .unwrap_or_else(|| {
                "hint: known material properties are kind, blur, refraction, specular_border, iridescence, intensity, radius, elevation, light_angle, roughness, grain_density, border_width, drift"
                    .to_owned()
            })
        } else if self.message.starts_with("unknown material `") {
            suggest_from_source(&self.message, source_text, &["material"])
                .map(|name| format!("hint: unknown material; did you mean `{name}`?"))
                .unwrap_or_else(|| {
                    "hint: declare the material in this app or an imported file".to_owned()
                })
        } else if self.message.contains("unknown record type") {
            suggest_from_source(&self.message, source_text, &["record"])
                .map(|name| format!("hint: unknown record type; did you mean `{name}`?"))
                .unwrap_or_else(|| {
                    "hint: declare the record in this app or an imported file".to_owned()
                })
        } else if self.message.starts_with("unknown type") {
            suggest_from_source(&self.message, source_text, &["record", "enum"])
                .map(|name| format!("hint: unknown type; did you mean `{name}`?"))
                .unwrap_or_else(|| "hint: declare the record or enum in this app".to_owned())
        } else if self.message.starts_with("unknown theme token") {
            suggest_from_list(
                &self.message,
                &[
                    "mode",
                    "density",
                    "panel_radius",
                    "control_radius",
                    "input_radius",
                    "panel_padding_x",
                    "panel_padding_y",
                    "body_font_size",
                    "title_font_size",
                    "caption_font_size",
                    "background",
                    "surface",
                    "surface_border",
                    "text",
                    "secondary_text",
                    "placeholder_text",
                    "input_background",
                    "input_border",
                    "accent",
                ],
            )
            .map(|name| format!("hint: unknown theme token; did you mean `{name}`?"))
            .unwrap_or_else(|| {
                "hint: theme tokens are radii (panel/control/input), panel padding, font sizes, colors, mode, density"
                    .to_owned()
            })
        } else if self.message.starts_with("duplicate material") {
            "hint: only one material with this name can be declared per app".to_owned()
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
        } else if self.message.contains("must be Bool") {
            "hint: compare values explicitly, for example `count > 0`".to_owned()
        } else if self.message.contains("cannot assign")
            || self.message.contains(" expects ")
            || self.message.contains(" must be ")
            || self.message.contains("requires matching")
        {
            "hint: check that the value's type matches the state, binding, or component parameter"
                .to_owned()
        } else if self.message.starts_with("expected") {
            "hint: check the nearby parentheses, commas, and braces".to_owned()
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
        .filter(|(distance, _)| *distance <= 3 && *distance >= 1)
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

#[cfg(test)]
mod hint_tests {
    use super::*;

    fn diag(message: &str) -> Diagnostic {
        Diagnostic {
            source: "app.ame".to_owned(),
            line: 1,
            column: 1,
            message: message.to_owned(),
            related: Vec::new(),
        }
    }

    #[test]
    fn unknown_material_suggests_class_name() {
        let source = "material GlassCard {}\napp Glass {\n  window { title: \"T\" size: 400, 300 min_size: 300, 200 }\n  view {\n    Card {\n      Text(\"hi\")\n    }\n    .material(GlasCard)\n  }\n}\n";
        let rendered = diag("unknown material `GlasCard`").render_with_source(source);
        assert!(
            rendered.contains("did you mean `GlassCard`?"),
            "{}",
            rendered
        );
    }

    #[test]
    fn unknown_theme_token_suggests_valid_name() {
        let rendered = diag("unknown theme token `panal_radius`")
            .render_with_source("theme {\n  panal_radius: 8\n}");
        assert!(
            rendered.contains("did you mean `panel_radius`?"),
            "{}",
            rendered
        );
    }

    #[test]
    fn unknown_record_type_suggests_declared_record() {
        let source = "record Asset {\n  id: Int\n}\n";
        let rendered = diag("unknown record type `Asse`").render_with_source(source);
        assert!(rendered.contains("did you mean `Asset`?"), "{}", rendered);
    }

    #[test]
    fn unknown_material_property_suggests_valid_property() {
        let rendered =
            diag("unknown material property `blur_radus`").render_with_source("intensity: 55");
        assert!(
            rendered.contains("hint: known material properties"),
            "{}",
            rendered
        );
    }

    #[test]
    fn bool_mismatch_uses_the_bool_specific_hint() {
        let rendered =
            diag("if condition must be Bool, got Int").render_with_source("if count { }");
        assert!(
            rendered.contains("compare values explicitly"),
            "{}",
            rendered
        );
    }
}
