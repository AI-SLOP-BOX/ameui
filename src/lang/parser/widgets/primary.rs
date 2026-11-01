use super::*;

impl Parser {
    pub(super) fn parse_widget_primary(&mut self) -> Result<Widget, Diagnostic> {
        let (line, column) = self.location();
        let symbol_token = self.current().clone();
        let kind = self.take_ident("widget")?;
        if let Some(result) = self.parse_layout_widget(&kind, line, column) {
            return result;
        }
        if let Some(result) = self.parse_control_widget(&kind, line, column) {
            return result;
        }
        if let Some(result) = self.parse_structural_widget(&kind, line, column) {
            return result;
        }
        if self.at_symbol('(') {
            return self.parse_component_widget(kind, line, column, symbol_token);
        }
        Err(self.error_at(line, column, format!("unknown widget `{kind}`")))
    }

    fn parse_component_widget(
        &mut self,
        kind: String,
        line: usize,
        column: usize,
        symbol_token: Token,
    ) -> Result<Widget, Diagnostic> {
        match kind.as_str() {
            _ if self.at_symbol('(') => {
                self.record_symbol(&kind, super::SymbolKind::Component, &symbol_token, false);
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
                    Some(Box::new(self.parse_widget_block()?))
                } else {
                    None
                };
                Ok(Widget::ComponentCall {
                    name: kind,
                    arguments,
                    children,
                })
            }
            _ => Err(self.error_at(
                line,
                column,
                format!("unknown widget or component `{kind}`"),
            )),
        }
    }
}
