//! Primary widget parser for the Ame language.

use super::*;

#[path = "widgets/control_flow.rs"]
mod control_flow;
#[path = "widgets/data.rs"]
mod data;
#[path = "widgets/data_tail.rs"]
mod data_tail;
#[path = "widgets/display.rs"]
mod display;
#[path = "widgets/dock.rs"]
mod dock;
#[path = "widgets/inputs.rs"]
mod inputs;
#[path = "widgets/inputs_tail.rs"]
mod inputs_tail;
#[path = "widgets/layout.rs"]
mod layout;
#[path = "widgets/layout_nav_settings.rs"]
mod layout_nav_settings;
#[path = "widgets/layout_tail.rs"]
mod layout_tail;
#[path = "widgets/menu.rs"]
mod menu;
#[path = "widgets/scroll.rs"]
mod scroll;

impl Parser {
    pub(super) fn parse_widget_primary(&mut self) -> Result<Widget, Diagnostic> {
        let (line, column) = self.location();
        let symbol_token = self.current().clone();
        let kind = self.take_ident("widget")?;

        if let Some(w) = self.parse_layout_widget(&kind, line, column, &symbol_token)? {
            return Ok(w);
        }
        if let Some(w) = self.parse_scroll_widget(&kind, line, column, &symbol_token)? {
            return Ok(w);
        }
        if let Some(w) = self.parse_input_widget(&kind, line, column, &symbol_token)? {
            return Ok(w);
        }
        if let Some(w) = self.parse_display_widget(&kind, line, column, &symbol_token)? {
            return Ok(w);
        }
        if let Some(w) = self.parse_control_flow_widget(&kind, line, column, &symbol_token)? {
            return Ok(w);
        }
        if let Some(w) = self.parse_data_widget(&kind, line, column, &symbol_token)? {
            return Ok(w);
        }
        if let Some(w) = self.parse_menu_widget(&kind, line, column, &symbol_token)? {
            return Ok(w);
        }

        match kind.as_str() {
            _ if self.at_symbol('(') => {
                self.advance();
                let mut arguments = Vec::new();
                if !self.at_symbol(')') {
                    let starts_named_argument = matches!(self.current().kind, TokenKind::Ident(_))
                        && self
                            .tokens
                            .get(self.cursor + 1)
                            .is_some_and(|token| token.kind == TokenKind::Symbol(':'));
                    if !starts_named_argument {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("unknown widget or component `{kind}`"),
                        ));
                    }
                    loop {
                        let arg_name = self.take_ident("component argument name")?;
                        self.expect_symbol(':')?;
                        let expression = self.parse_expression()?;
                        arguments.push((arg_name, expression));
                        if !self.at_symbol(',') {
                            break;
                        }
                        self.advance();
                    }
                }
                self.expect_symbol(')')?;
                let children = if self.at_symbol('{') {
                    let previous = std::mem::replace(&mut self.call_slot_allowed, true);
                    let parsed = self.parse_widget_block();
                    self.call_slot_allowed = previous;
                    Some(Box::new(parsed?))
                } else {
                    None
                };
                self.record_symbol(&kind, super::SymbolKind::Component, &symbol_token, false);
                Ok(Widget::ComponentCall {
                    name: kind,
                    arguments,
                    children,
                })
            }
            _ => Err(self.error_at(line, column, format!("unknown widget `{kind}`"))),
        }
    }

    pub(super) fn parse_widget_block(&mut self) -> Result<Widget, Diagnostic> {
        self.expect_symbol('{')?;
        let children = self.parse_widget_block_children_after_open()?;
        Ok(Widget::Stack {
            axis: StackAxis::Vertical,
            spacing: 0,
            align_items: None,
            children,
        })
    }

    pub(super) fn parse_widget_block_children(&mut self) -> Result<Vec<Widget>, Diagnostic> {
        self.expect_symbol('{')?;
        self.parse_widget_block_children_after_open()
    }

    pub(super) fn parse_widget_block_children_after_open(
        &mut self,
    ) -> Result<Vec<Widget>, Diagnostic> {
        let mut children = Vec::new();
        while !self.at_symbol('}') {
            children.push(self.parse_widget()?);
            if self.at_symbol(';') {
                if self.edition == super::AmeEdition::Legacy {
                    return Err(self.error_here(
                        "`;` is not a widget separator in the legacy edition; use edition 2026",
                    ));
                }
                // Edition 2026 treats a semicolon after a widget as an optional
                // separator, matching declaration and action blocks.
                self.advance();
            }
        }
        self.expect_symbol('}')?;
        Ok(children)
    }
}
