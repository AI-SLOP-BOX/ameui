//! Scroll and slot widget parser.

use super::*;

impl Parser {
    pub(super) fn parse_scroll_widget(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
        _symbol_token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        let widget = match kind {
            "ScrollView" => {
                let mut follow_binding = None;
                let mut scroll_binding = None;
                let mut scrollbar = crate::view::ScrollbarVisibility::Auto;
                let mut observer = crate::view::ScrollObserver::default();
                let height = if self.at_symbol('(') {
                    self.advance();
                    let height = if matches!(
                        &self.tokens[self.cursor].kind,
                        TokenKind::Ident(name) if name == "fill"
                    ) {
                        self.advance();
                        0
                    } else {
                        let h = self.take_u32("scroll view height")?;
                        if h == 0 {
                            return Err(self.error_here(
                                "ScrollView height must be between 1 and 16384 (or use `fill`)",
                            ));
                        }
                        h
                    };
                    while self.at_symbol(',') {
                        self.advance();
                        let (option_line, option_column) = self.location();
                        let option = self.take_ident("ScrollView option")?;
                        self.expect_symbol(':')?;
                        if option == "scrollbar" {
                            let mode = self.take_ident(
                                "scrollbar visibility (`auto`, `always`, or `never`)",
                            )?;
                            scrollbar = match mode.as_str() {
                                "auto" => crate::view::ScrollbarVisibility::Auto,
                                "always" => crate::view::ScrollbarVisibility::Always,
                                "never" => crate::view::ScrollbarVisibility::Never,
                                _ => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        format!("unknown scrollbar visibility `{mode}`"),
                                    ));
                                }
                            };
                            continue;
                        }
                        let binding = self.take_ident("ScrollView binding")?;
                        let target = match option.as_str() {
                            "follow_bottom" => &mut follow_binding,
                            "scroll_to" => &mut scroll_binding,
                            "offset" => &mut observer.offset_binding,
                            "max_offset" => &mut observer.max_offset_binding,
                            "viewport" => &mut observer.viewport_binding,
                            "at_end" => &mut observer.at_end_binding,
                            "on_scroll" => &mut observer.on_scroll,
                            _ => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    format!("unknown ScrollView option `{option}`"),
                                ));
                            }
                        };
                        if target.replace(binding).is_some() {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("duplicate ScrollView option `{option}`"),
                            ));
                        }
                    }
                    self.expect_symbol(')')?;
                    height
                } else {
                    0
                };
                self.expect_symbol('{')?;
                let mut children = Vec::new();
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                }
                self.expect_symbol('}')?;
                let scroll_observer = (!observer.is_empty()).then_some(observer);
                Ok(Widget::ScrollView {
                    height,
                    follow_binding,
                    scroll_binding,
                    scrollbar,
                    scroll_observer,
                    children,
                })
            }
            "HorizontalScrollView" => {
                let mut scroll_binding = None;
                let mut scrollbar = crate::view::ScrollbarVisibility::Auto;
                let mut observer = crate::view::ScrollObserver::default();
                let width = if self.at_symbol('(') {
                    self.advance();
                    let width = if matches!(
                        &self.tokens[self.cursor].kind,
                        TokenKind::Ident(name) if name == "fill"
                    ) {
                        self.advance();
                        0
                    } else {
                        let w = self.take_u32("horizontal scroll view width")?;
                        if w == 0 {
                            return Err(self.error_here(
                                "HorizontalScrollView width must be between 1 and 32768 (or use `fill`)",
                            ));
                        }
                        w
                    };
                    while self.at_symbol(',') {
                        self.advance();
                        let (opt_line, opt_col) = self.location();
                        let opt = self.take_ident("HorizontalScrollView option")?;
                        self.expect_symbol(':')?;
                        if opt == "scrollbar" {
                            let mode = self.take_ident(
                                "scrollbar visibility (`auto`, `always`, or `never`)",
                            )?;
                            scrollbar = match mode.as_str() {
                                "auto" => crate::view::ScrollbarVisibility::Auto,
                                "always" => crate::view::ScrollbarVisibility::Always,
                                "never" => crate::view::ScrollbarVisibility::Never,
                                _ => {
                                    return Err(self.error_at(
                                        opt_line,
                                        opt_col,
                                        format!("unknown scrollbar visibility `{mode}`"),
                                    ));
                                }
                            };
                        } else {
                            let binding = self.take_ident("HorizontalScrollView binding")?;
                            let target = match opt.as_str() {
                                "scroll_to" => &mut scroll_binding,
                                "offset" => &mut observer.offset_binding,
                                "max_offset" => &mut observer.max_offset_binding,
                                "viewport" => &mut observer.viewport_binding,
                                "at_end" => &mut observer.at_end_binding,
                                "on_scroll" => &mut observer.on_scroll,
                                _ => {
                                    return Err(self.error_at(
                                        opt_line,
                                        opt_col,
                                        format!("unknown HorizontalScrollView option `{opt}`"),
                                    ));
                                }
                            };
                            if target.replace(binding).is_some() {
                                return Err(self.error_at(
                                    opt_line,
                                    opt_col,
                                    format!("duplicate HorizontalScrollView option `{opt}`"),
                                ));
                            }
                        }
                    }
                    self.expect_symbol(')')?;
                    width
                } else {
                    0
                };
                let children = self.parse_widget_block_children()?;
                let scroll_observer = (!observer.is_empty()).then_some(observer);
                Ok(Widget::HorizontalScrollView {
                    width,
                    scroll_binding,
                    scrollbar,
                    scroll_observer,
                    children,
                })
            }
            "slot"
                if self.call_slot_allowed
                    && matches!(
                        self.tokens.get(self.cursor),
                        Some(token)
                            if token.line == line && matches!(token.kind, TokenKind::Ident(_))
                    ) =>
            {
                let name = self.take_ident("slot name")?;
                let child = self.parse_widget_block()?;
                Ok(Widget::SlotContent {
                    name,
                    child: Box::new(child),
                })
            }
            "slot" if self.component_slot_allowed => {
                let (name, required) = self.parse_slot_name(line);
                Ok(Widget::Slot { name, required })
            }
            "slot" => Err(self.error_at(
                line,
                column,
                "`slot` is only valid in a component declaration or call-site slot content",
            )),
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }

    /// Reads an optional slot name and `required`/`optional` marker from the
    /// rest of the declaration line; a bare `slot` is the required default
    /// `children` slot.
    fn parse_slot_name(&mut self, line: usize) -> (String, bool) {
        let mut name = "children".to_owned();
        let mut required = true;
        if let Some(token) = self.tokens.get(self.cursor)
            && token.line == line
            && let TokenKind::Ident(ident) = &token.kind
        {
            name = ident.clone();
            self.advance();
            if let Some(token) = self.tokens.get(self.cursor)
                && token.line == line
                && let TokenKind::Ident(marker) = &token.kind
            {
                match marker.as_str() {
                    "required" => self.advance(),
                    "optional" => {
                        required = false;
                        self.advance();
                    }
                    _ => {}
                }
            }
        }
        (name, required)
    }
}
