//! Token reader and cursor helpers for the Ame parser.

use super::*;

impl Parser {
    pub(super) fn take_string(&mut self, label: &str) -> Result<String, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::String(value) => {
                self.advance();
                Ok(value)
            }
            _ => Err(self.error_here(format!("expected {label}"))),
        }
    }

    pub(super) fn resolve_svg_source(&mut self, label: &str) -> Result<String, Diagnostic> {
        let tok = self.current().clone();
        match tok.kind.clone() {
            TokenKind::String(value) => {
                self.advance();
                Ok(value)
            }
            TokenKind::Ident(name) => {
                if let Some(source) = self.svg_assets.get(&name).cloned() {
                    self.record_symbol(&name, super::SymbolKind::Constant, &tok, false);
                    self.advance();
                    return Ok(source);
                }
                match self.constants.get(&name).cloned() {
                    Some(Value::String(source)) => {
                        self.record_symbol(&name, super::SymbolKind::Constant, &tok, false);
                        self.advance();
                        Ok(source)
                    }
                    Some(_) => Err(self.error_here(format!(
                        "constant `{name}` is not a String for {label}"
                    ))),
                    None => Err(self.error_here(format!(
                        "unknown SVG asset `{name}`; declare `svg {name} = \"<svg...>\"` or `const {name}: String = \"...\"`"
                    ))),
                }
            }
            _ => Err(self.error_here(format!("expected {label}"))),
        }
    }

    pub(super) fn take_breakpoint(&mut self, label: &str) -> Result<u32, Diagnostic> {
        let tok = self.current().clone();
        match tok.kind.clone() {
            TokenKind::Int(value) if value >= 0 && value <= u32::MAX as i64 => {
                self.advance();
                Ok(value as u32)
            }
            TokenKind::Ident(name) => {
                if let Some(&width) = self.breakpoints.get(&name) {
                    self.record_symbol(&name, super::SymbolKind::Constant, &tok, false);
                    self.advance();
                    return Ok(width);
                }
                match self.constants.get(&name).cloned() {
                    Some(Value::Int(value)) if value >= 0 && value <= i64::from(u32::MAX) => {
                        self.record_symbol(&name, super::SymbolKind::Constant, &tok, false);
                        self.advance();
                        Ok(value as u32)
                    }
                    Some(_) => Err(self.error_here(format!(
                        "constant `{name}` is not a non-negative integer for {label}"
                    ))),
                    None => Err(self.error_here(format!(
                        "unknown breakpoint `{name}`; declare `breakpoint {name} = <width>` or pass a pixel integer"
                    ))),
                }
            }
            _ => Err(self.error_here(format!("expected {label} or named breakpoint"))),
        }
    }

    pub(super) fn take_u32(&mut self, label: &str) -> Result<u32, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Int(value) if value >= 0 && value <= u32::MAX as i64 => {
                self.advance();
                Ok(value as u32)
            }
            TokenKind::Ident(name) => match self.constants.get(&name).cloned() {
                Some(Value::Int(value)) if value >= 0 && value <= i64::from(u32::MAX) => {
                    self.advance();
                    Ok(value as u32)
                }
                Some(_) => Err(self.error_here(format!(
                    "constant `{name}` is not a non-negative integer for {label}"
                ))),
                None => Err(self.error_here(format!("expected non-negative {label}"))),
            },
            _ => Err(self.error_here(format!("expected non-negative {label}"))),
        }
    }

    pub(super) fn take_u64(&mut self, label: &str) -> Result<u64, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Int(value) if value >= 0 => {
                self.advance();
                Ok(value as u64)
            }
            TokenKind::Ident(name) => match self.constants.get(&name).cloned() {
                Some(Value::Int(value)) if value >= 0 => {
                    self.advance();
                    Ok(value as u64)
                }
                Some(_) => Err(self.error_here(format!(
                    "constant `{name}` is not a non-negative integer for {label}"
                ))),
                None => Err(self.error_here(format!("expected non-negative {label}"))),
            },
            _ => Err(self.error_here(format!("expected non-negative {label}"))),
        }
    }

    pub(super) fn take_i32(&mut self, label: &str) -> Result<i32, Diagnostic> {
        let negative = self.at_symbol('-');
        if negative {
            self.advance();
        }
        match self.current().kind.clone() {
            TokenKind::Int(value) => {
                let signed = if negative {
                    value.checked_neg()
                } else {
                    Some(value)
                };
                let Some(signed) = signed
                    .filter(|value| (i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(value))
                else {
                    return Err(self.error_here(format!("integer {label} is out of range")));
                };
                self.advance();
                Ok(signed as i32)
            }
            _ => Err(self.error_here(format!("expected integer {label}"))),
        }
    }

    pub(super) fn take_bool(&mut self, label: &str) -> Result<bool, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Ident(value) if value == "true" || value == "false" => {
                self.advance();
                Ok(value == "true")
            }
            _ => Err(self.error_here(format!("expected true or false for {label}"))),
        }
    }

    pub(super) fn take_f64(&mut self, label: &str) -> Result<f64, Diagnostic> {
        let negative = if self.at_symbol('-') {
            self.advance();
            true
        } else {
            false
        };
        let value = match self.current().kind.clone() {
            TokenKind::Float(value) => {
                self.advance();
                value
            }
            TokenKind::Int(value) => {
                self.advance();
                value as f64
            }
            TokenKind::Ident(name) => match self.constants.get(&name).cloned() {
                Some(Value::Float(value)) => {
                    self.advance();
                    value
                }
                Some(Value::Int(value)) => {
                    self.advance();
                    value as f64
                }
                Some(_) => {
                    return Err(
                        self.error_here(format!("constant `{name}` is not numeric for {label}"))
                    );
                }
                None => return Err(self.error_here(format!("expected finite {label}"))),
            },
            _ => return Err(self.error_here(format!("expected finite {label}"))),
        };
        let value = if negative { -value } else { value };
        if !value.is_finite() {
            return Err(self.error_here(format!("{label} must be finite")));
        }
        Ok(value)
    }

    /// Optional `duration_ms:`-style argument: `.name(duration_ms: 600)`,
    /// `.name()` or bare `.name` all yield the default when `label`-scoped.
    /// Returns `default` but validates the explicit value into `(0, 10_000]`.
    pub(super) fn optional_duration_ms(
        &mut self,
        label: &str,
        default: u32,
    ) -> Result<u32, Diagnostic> {
        if !self.at_symbol('(') {
            return Ok(default);
        }
        self.advance();
        if self.at_symbol(')') {
            self.advance();
            return Ok(default);
        }
        self.expect_keyword("duration_ms")?;
        self.expect_symbol(':')?;
        let value = self.take_u32(label)?;
        self.expect_symbol(')')?;
        if value == 0 || value > 10_000 {
            return Err(self.error_here(format!(
                "{label} duration must be in (0, 10000] milliseconds"
            )));
        }
        Ok(value)
    }

    pub(super) fn take_u32_after_comma(&mut self, label: &str) -> Result<u32, Diagnostic> {
        self.expect_symbol(',')?;
        self.take_u32(label)
    }

    pub(super) fn take_ident(&mut self, label: &str) -> Result<String, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Ident(value) => {
                self.advance();
                Ok(value)
            }
            _ => Err(self.error_here(format!("expected {label}"))),
        }
    }

    pub(super) fn take_path(&mut self, label: &str) -> Result<String, Diagnostic> {
        let mut path = self.take_ident(label)?;
        while self.at_symbol('.') {
            self.advance();
            path.push('.');
            path.push_str(&self.take_ident("field name after `.`")?);
        }
        Ok(path)
    }

    pub(super) fn expect_keyword(&mut self, keyword: &str) -> Result<(), Diagnostic> {
        match &self.current().kind {
            TokenKind::Ident(value) if value == keyword => {
                self.advance();
                Ok(())
            }
            _ => Err(self.error_here(format!("expected `{keyword}`"))),
        }
    }

    pub(super) fn expect_symbol(&mut self, symbol: char) -> Result<(), Diagnostic> {
        if self.at_symbol(symbol) {
            self.advance();
            Ok(())
        } else {
            Err(self.error_here(format!("expected `{symbol}`")))
        }
    }

    pub(super) fn expect_type_angle(&mut self, angle: CompareOp) -> Result<(), Diagnostic> {
        if self.current().kind == TokenKind::Compare(angle) {
            self.advance();
            Ok(())
        } else {
            Err(self.error_here(match angle {
                CompareOp::Less => "expected `<` in List<Type>",
                CompareOp::Greater => "expected `>` in List<Type>",
                _ => "invalid internal type delimiter",
            }))
        }
    }

    /// Read-only check for a keyword at the current position; used for
    /// optional alternate branches that share the `key: value` shape.
    pub(super) fn at_keyword(&self, keyword: &str) -> bool {
        matches!(&self.current().kind, TokenKind::Ident(value) if value == keyword)
    }

    pub(super) fn at_symbol(&self, symbol: char) -> bool {
        self.current().kind == TokenKind::Symbol(symbol)
    }

    /// Consumes a trailing `;` when present. REQ-175: semicolons are
    /// optional statement terminators; the parser accepts both with and
    /// without.
    pub(super) fn optional_symbol(&mut self, symbol: char) {
        if self.at_symbol(symbol) {
            self.advance();
        }
    }

    pub(super) fn current(&self) -> &Token {
        &self.tokens[self.cursor]
    }

    pub(super) fn location(&self) -> (usize, usize) {
        (self.current().line, self.current().column)
    }

    pub(super) fn advance(&mut self) {
        if self.current().kind != TokenKind::Eof {
            self.cursor += 1;
        }
    }

    pub(super) fn error_here(&self, message: impl Into<String>) -> Diagnostic {
        let (line, column) = self.location();
        self.error_at(line, column, message)
    }

    /// Semantic validation runs after parsing, so the cursor is at EOF. Recover
    /// the location of a named token from the diagnostic instead of pointing
    /// users at the end of the file.
    pub(super) fn translation_error(&self, key: &str, message: String) -> Diagnostic {
        if let Some(token) = self.tokens.iter().find(|token| {
            matches!(
                &token.kind,
                TokenKind::String(source)
                    if super::localization_references(source).contains(&key)
            )
        }) {
            return self.error_at(token.line, token.column, message);
        }
        self.error_here(message)
    }

    pub(super) fn validation_error(&self, message: String) -> Diagnostic {
        let identifiers: Vec<String> = message
            .split('`')
            .skip(1)
            .step_by(2)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        for identifier in &identifiers {
            if let Some(token) = self
                .tokens
                .iter()
                .find(|token| matches!(&token.kind, TokenKind::Ident(name) if name == identifier))
            {
                return self.error_at(token.line, token.column, message);
            }
        }
        for identifier in &identifiers {
            if let Some(token) = self.tokens.iter().find(|token| {
                matches!(
                    &token.kind,
                    TokenKind::String(source) if template_references_identifier(source, identifier)
                )
            }) {
                return self.error_at(token.line, token.column, message);
            }
        }
        for identifier in &identifiers {
            let last = identifier.rsplit('.').next().unwrap_or(identifier);
            if let Some(token) = self
                .tokens
                .iter()
                .find(|token| matches!(&token.kind, TokenKind::Ident(name) if name == last))
            {
                return self.error_at(token.line, token.column, message);
            }
        }
        self.error_here(message)
    }

    pub(super) fn error_at(
        &self,
        line: usize,
        column: usize,
        message: impl Into<String>,
    ) -> Diagnostic {
        Diagnostic {
            source: self.source_name.clone(),
            line,
            column,
            message: message.into(),
            related: Vec::new(),
        }
    }

    pub(super) fn declaration_location(&self, name: &str) -> Option<(usize, usize)> {
        self.tokens.windows(2).find_map(|pair| {
            let TokenKind::Ident(candidate) = &pair[1].kind else {
                return None;
            };
            if candidate != name {
                return None;
            }
            let TokenKind::Ident(keyword) = &pair[0].kind else {
                return None;
            };
            matches!(
                keyword.as_str(),
                "state"
                    | "bind"
                    | "const"
                    | "undoable"
                    | "record"
                    | "enum"
                    | "component"
                    | "fn"
                    | "action"
                    | "command"
            )
            .then(|| (pair[1].line, pair[1].column))
        })
    }
}

fn template_references_identifier(source: &str, identifier: &str) -> bool {
    let last = identifier.rsplit('.').next().unwrap_or(identifier);
    let mut remainder = source;
    while let Some(start) = remainder.find('{') {
        let after_open = &remainder[start + 1..];
        if let Some(stripped) = after_open.strip_prefix('{') {
            remainder = stripped;
            continue;
        }
        let Some(end) = after_open.find('}') else {
            break;
        };
        let placeholder = after_open[..end].trim();
        let name = placeholder.split(':').next().unwrap_or(placeholder);
        let name = name.split('[').next().unwrap_or(name).trim();
        let candidate = name.strip_prefix("t.").unwrap_or(name);
        if candidate == identifier || candidate == last {
            return true;
        }
        remainder = &after_open[end + 1..];
    }
    false
}

pub(crate) fn widget_templates(widget: &Widget) -> Vec<&str> {
    let mut templates = Vec::new();
    match widget {
        Widget::Text(value)
        | Widget::Markdown(value)
        | Widget::SelectableText(value)
        | Widget::TextSecondary(value)
        | Widget::TextAccent(value)
        | Widget::Title(value)
        | Widget::Caption(value) => templates.push(value.as_str()),
        Widget::TextSecondarySized(value, _)
        | Widget::TextAccentSized(value, _)
        | Widget::TextSized {
            template: value, ..
        }
        | Widget::Badge {
            template: value, ..
        } => templates.push(value.as_str()),
        Widget::Button { label, tooltip, .. } => {
            templates.push(label.as_str());
            if let Some(tooltip) = tooltip.as_deref() {
                templates.push(tooltip);
            }
        }
        Widget::Checkbox { label, .. }
        | Widget::Switch { label, .. }
        | Widget::AttachedButton { label, .. }
        | Widget::Accordion { header: label, .. } => {
            templates.push(label.as_str());
        }
        Widget::Tooltip { text, shortcut, .. } => {
            templates.push(text.as_str());
            if let Some(shortcut) = shortcut.as_deref() {
                templates.push(shortcut);
            }
        }
        Widget::MenuBar { menus } => {
            for (label, items) in menus {
                templates.push(label.as_str());
                templates.extend(items.iter().map(|(item_label, _)| item_label.as_str()));
            }
        }
        Widget::Diff { old, new, .. } => {
            for source in [old, new] {
                if let super::DiffSource::Template(template) = source {
                    templates.push(template.as_str());
                }
            }
        }
        Widget::DockPanel { title, .. } => templates.push(title.as_str()),
        Widget::Misc(misc) => match misc.as_ref() {
            crate::lang::WidgetMisc::Chip { label, .. }
            | crate::lang::WidgetMisc::Avatar { label, .. } => {
                templates.push(label.as_str());
            }
            crate::lang::WidgetMisc::AccessibilityLabel { name, .. } => {
                templates.push(name.as_str());
            }
            _ => {}
        },
        Widget::TextField { placeholder, .. } | Widget::TextArea { placeholder, .. } => {
            templates.push(placeholder.as_str());
        }
        Widget::Select { options, .. } => {
            for option in options {
                option.collect_templates(&mut templates);
            }
        }
        Widget::RadioGroup { options, .. } => {
            templates.extend(options.iter().map(|(_, label)| label.as_str()));
        }
        Widget::CommandPalette {
            commands,
            placeholder,
            ..
        } => {
            if let Some(p) = placeholder.as_deref() {
                templates.push(p);
            }
            for cmd in commands {
                cmd.collect_templates(&mut templates);
            }
        }
        Widget::Tabs { tabs, .. } => {
            templates.extend(tabs.iter().map(|tab| tab.label.as_str()));
        }
        Widget::Table { columns, .. } => {
            templates.extend(columns.iter().map(|column| column.label.as_str()));
        }
        Widget::ContextMenu { items, .. } => {
            for item in items {
                item.collect_templates(&mut templates);
            }
        }
        _ => {}
    }
    for child in super::validation::validation_children(widget) {
        templates.extend(widget_templates(child));
    }
    templates
}
