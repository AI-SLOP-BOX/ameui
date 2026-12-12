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
                Ok(Widget::ScrollView {
                    height,
                    follow_binding,
                    scroll_binding,
                    scrollbar,
                    children,
                })
            }
            "HorizontalScrollView" => {
                let mut scroll_binding = None;
                let mut scrollbar = crate::view::ScrollbarVisibility::Auto;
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
                        } else if opt == "scroll_to" {
                            let binding = self.take_ident("HorizontalScrollView binding")?;
                            if scroll_binding.replace(binding).is_some() {
                                return Err(self.error_at(
                                    opt_line,
                                    opt_col,
                                    "duplicate HorizontalScrollView option `scroll_to`".to_owned(),
                                ));
                            }
                        } else {
                            return Err(self.error_at(
                                opt_line,
                                opt_col,
                                format!("unknown HorizontalScrollView option `{opt}`"),
                            ));
                        }
                    }
                    self.expect_symbol(')')?;
                    width
                } else {
                    0
                };
                let children = self.parse_widget_block_children()?;
                Ok(Widget::HorizontalScrollView {
                    width,
                    scroll_binding,
                    scrollbar,
                    children,
                })
            }
            "slot" if self.component_slot_allowed => Ok(Widget::Slot),
            "slot" => Err(self.error_at(
                line,
                column,
                "`slot` is only valid in a component declaration",
            )),
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
