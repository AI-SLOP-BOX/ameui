//! REQ-479: `Chip` and `Avatar` DSL widgets. Kept in a dedicated parser file
//! so the shared display-widget dispatch stays under its size budget.

use super::*;
use crate::lang::WidgetMisc;

impl Parser {
    pub(crate) fn parse_chip_avatar_widget(
        &mut self,
        kind: &str,
    ) -> Result<Option<Widget>, Diagnostic> {
        match kind {
            "Chip" => {
                self.expect_symbol('(')?;
                let label = self.take_string("chip label")?;
                let mut selected = None;
                let mut closable = None;
                let mut on_select = None;
                let mut on_close = None;
                while self.at_symbol(',') {
                    self.advance();
                    let (line, column) = self.location();
                    let property = self
                        .take_ident("Chip option (`selected`, `closable`, `action`, `on_close`)")?;
                    self.expect_symbol(':')?;
                    match property.as_str() {
                        "selected" => {
                            if selected.is_some() {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "Chip `selected` is repeated",
                                ));
                            }
                            selected = Some(self.parse_expression()?);
                        }
                        "closable" => {
                            if closable.is_some() {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "Chip `closable` is repeated",
                                ));
                            }
                            closable = Some(self.take_bool("Chip closable")?);
                        }
                        "action" | "on_select" => {
                            if on_select.is_some() {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "Chip selection action is repeated",
                                ));
                            }
                            on_select = Some(self.take_ident("Chip selection action")?);
                        }
                        "on_close" => {
                            if on_close.is_some() {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "Chip `on_close` is repeated",
                                ));
                            }
                            on_close = Some(self.take_ident("Chip close action")?);
                        }
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown Chip option `{other}`"),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if label.trim().is_empty() || label.chars().count() > 64 {
                    return Err(self.error_here("Chip label must be 1-64 characters"));
                }
                Ok(Some(Widget::Misc(Box::new(WidgetMisc::Chip {
                    label,
                    selected,
                    closable: closable.unwrap_or(on_close.is_some()),
                    on_select,
                    on_close,
                }))))
            }
            "Avatar" => {
                self.expect_symbol('(')?;
                let label = self.take_string("avatar initials")?;
                let mut image = None;
                let mut size = 32_u32;
                while self.at_symbol(',') {
                    self.advance();
                    let (line, column) = self.location();
                    let property = self.take_ident("Avatar option (`image`, `size`)")?;
                    self.expect_symbol(':')?;
                    match property.as_str() {
                        "image" => {
                            if image.is_some() {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "Avatar `image` is repeated",
                                ));
                            }
                            let value = self.take_string("avatar image source")?;
                            if value.trim().is_empty() {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "Avatar image cannot be empty",
                                ));
                            }
                            image = Some(value);
                        }
                        "size" => {
                            size = self.take_u32("avatar size")?;
                        }
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown Avatar option `{other}`"),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if label.trim().is_empty() || label.chars().count() > 4 {
                    return Err(self.error_here("Avatar initials must be 1-4 characters"));
                }
                if !(8..=256).contains(&size) {
                    return Err(self.error_here("Avatar size must be between 8 and 256"));
                }
                Ok(Some(Widget::Misc(Box::new(WidgetMisc::Avatar {
                    label,
                    image,
                    size,
                }))))
            }
            _ => Ok(None),
        }
    }
}
