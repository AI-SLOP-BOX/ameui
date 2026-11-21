use super::*;

impl Parser {
    /// Tail of the widget dispatch table (800-line file budget).
    pub(super) fn parse_data_tail(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
        token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        let _ = (line, column, token);
        let widget = match kind {
            "GestureSurface" => {
                self.expect_symbol('(')?;
                let mut pinch = None;
                let mut pan_x = None;
                let mut pan_y = None;

                while !self.at_symbol(')') {
                    let key = self.take_ident("gesture surface option (pinch, pan_x, pan_y)")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "pinch" => {
                            if pinch.replace(self.take_ident("pinch binding")?).is_some() {
                                return Err(
                                    self.error_here("GestureSurface option `pinch` is repeated")
                                );
                            }
                        }
                        "pan_x" => {
                            if pan_x.replace(self.take_ident("pan x binding")?).is_some() {
                                return Err(
                                    self.error_here("GestureSurface option `pan_x` is repeated")
                                );
                            }
                        }
                        "pan_y" => {
                            if pan_y.replace(self.take_ident("pan y binding")?).is_some() {
                                return Err(
                                    self.error_here("GestureSurface option `pan_y` is repeated")
                                );
                            }
                        }
                        other => {
                            return Err(self.error_here(
                                format!("unknown gesture surface option `{other}`; expected `pinch`, `pan_x`, or `pan_y`"),
                            ));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                if pinch.is_none() && pan_x.is_none() && pan_y.is_none() {
                    return Err(self.error_here(
                        "GestureSurface requires at least one binding (`pinch`, `pan_x`, or `pan_y`)",
                    ));
                }
                let child = self.parse_widget_block()?;
                Ok(Widget::GestureSurface {
                    pinch,
                    pan_x,
                    pan_y,
                    child: Box::new(child),
                })
            }
            "DragSource" => {
                self.expect_symbol('(')?;
                let payload = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("drag start action")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::DragSource {
                    payload,
                    action,
                    child: Box::new(child),
                })
            }
            "DropTarget" => {
                self.expect_symbol('(')?;
                let mut action = None;
                let mut accepts = Vec::new();
                let mut preview = None;
                let mut bind = None;

                while !self.at_symbol(')') {
                    let key =
                        self.take_ident("drop target option (action, accepts, preview, bind)")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "bind" => {
                            if bind
                                .replace(self.take_ident("drop payload binding")?)
                                .is_some()
                            {
                                return Err(
                                    self.error_here("DropTarget property `bind` is repeated")
                                );
                            }
                        }
                        "action" => {
                            action = Some(self.take_ident("drop action")?);
                        }
                        "accepts" => {
                            if self.at_symbol('[') {
                                self.advance();
                                while !self.at_symbol(']') {
                                    accepts.push(self.take_ident("accepted type")?);
                                    if self.at_symbol(',') {
                                        self.advance();
                                    } else {
                                        break;
                                    }
                                }
                                self.expect_symbol(']')?;
                            } else {
                                accepts.push(self.take_ident("accepted type")?);
                            }
                        }
                        "preview" => {
                            preview = Some(
                                self.take_ident("preview style (e.g. insertion_marker, ghost)")?,
                            );
                        }
                        other => {
                            return Err(self.error_here(
                                format!("unknown drop target option `{other}`; expected `action`, `accepts`, `preview`, or `bind`"),
                            ));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                if action.is_none() && bind.is_none() {
                    return Err(self
                        .error_here("DropTarget requires `action: <name>` or `bind: <binding>`"));
                }
                if action.is_some() && bind.is_some() {
                    return Err(self.error_here(
                        "DropTarget `action` and `bind` are mutually exclusive (use `bind` to write the path into a binding directly, or `action` to invoke a declared host action)",
                    ));
                }
                let child = self.parse_widget_block()?;
                Ok(Widget::DropTarget {
                    action: action.unwrap_or_default(),
                    accepts,
                    preview,
                    bind,
                    child: Box::new(child),
                })
            }
            "HorizontalVirtualList" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection binding")?;
                self.expect_symbol(',')?;
                let item_name = self.take_ident("item name")?;
                self.expect_symbol(',')?;
                self.expect_keyword("key")?;
                self.expect_symbol(':')?;
                let key_field = self.take_ident("stable key field")?;
                self.expect_symbol(',')?;
                self.expect_keyword("width")?;
                self.expect_symbol(':')?;
                let width = self.take_u32("horizontal virtual list viewport width")?;
                self.expect_symbol(',')?;
                self.expect_keyword("height")?;
                self.expect_symbol(':')?;
                let height = self.take_u32("horizontal virtual list row height")?;
                self.expect_symbol(',')?;
                self.expect_keyword("item_width")?;
                self.expect_symbol(':')?;
                // Accept either a fixed item_width: N or the `auto` sentinel
                // to enable variable-width rows whose natural width is measured.
                let (item_width, variable_width) = if matches!(
                    &self.current().kind,
                    TokenKind::Ident(word) if word == "auto"
                ) {
                    self.advance();
                    (None, true)
                } else {
                    (
                        Some(self.take_u32("horizontal virtual list item width")?),
                        false,
                    )
                };
                self.expect_symbol(',')?;
                self.expect_keyword("overscan")?;
                self.expect_symbol(':')?;
                let overscan = self.take_u32("horizontal virtual list overscan")?;
                let mut lazy = false;
                let mut filter: Option<Expr> = None;
                let mut sort_by: Option<String> = None;
                let mut sort_descending = false;
                // REQ-409: an optional explicit stable identifier for the
                // lowered ViewKind::HorizontalVirtualList source_id.
                let mut explicit_id: Option<String> = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option_line = self.current().line;
                    let option_column = self.current().column;
                    let option = self.take_ident(
                        "horizontal virtual list option (id, lazy, where, sort_by, sort_order)",
                    )?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "id" if explicit_id.is_none() => {
                            explicit_id = Some(self.take_string("horizontal virtual list id")?);
                        }
                        "lazy" => {
                            lazy = self.take_bool("lazy VirtualList window flag")?;
                        }
                        "where" if filter.is_none() => filter = Some(self.parse_expression()?),
                        "sort_by" if sort_by.is_none() => {
                            sort_by = Some(self.take_path("sort field")?);
                        }
                        "sort_order" => {
                            sort_descending = match self.take_ident("sort order")?.as_str() {
                                "ascending" => false,
                                "descending" => true,
                                other => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        format!(
                                            "sort_order must be `ascending` or `descending`, got `{other}`"
                                        ),
                                    ));
                                }
                            };
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown horizontal virtual list option `{other}`; expected `lazy`, `where`, `sort_by`, or `sort_order`"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let body = self.parse_widget_block()?;
                let source_id = format!("ame_hvirtual_list_{}", self.next_tree_source);
                self.next_tree_source += 1;
                Ok(Widget::HorizontalVirtualList {
                    collection,
                    item_name,
                    key_field,
                    width,
                    height,
                    item_width,
                    variable_width,
                    overscan,
                    filter,
                    sort_by,
                    sort_descending,
                    lazy,
                    source_id,
                    id: explicit_id,
                    body: Box::new(body),
                })
            }
            "VirtualList" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection binding")?;
                self.expect_symbol(',')?;
                let item_name = self.take_ident("item name")?;
                self.expect_symbol(',')?;
                self.expect_keyword("key")?;
                self.expect_symbol(':')?;
                let key_field = self.take_ident("stable key field")?;
                self.expect_symbol(',')?;
                self.expect_keyword("height")?;
                self.expect_symbol(':')?;
                let height = self.take_u32("virtual list height")?;
                self.expect_symbol(',')?;
                self.expect_keyword("row_height")?;
                self.expect_symbol(':')?;
                let row_height = self.take_u32("virtual row height")?;
                self.expect_symbol(',')?;
                self.expect_keyword("overscan")?;
                self.expect_symbol(':')?;
                let overscan = self.take_u32("virtual list overscan")?;
                let mut adaptive_grid = None;
                let mut variable_height: Option<Expr> = None;
                let mut lazy = false;
                let mut filter: Option<Expr> = None;
                let mut sort_by: Option<String> = None;
                let mut sort_descending = false;
                let mut empty: Option<Box<Widget>> = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option_line = self.current().line;
                    let option_column = self.current().column;
                    let option = self.take_ident(
                        "virtual list option (empty, min_item_width, max_columns, max_item_width, spacing, variable_height, where, sort_by, sort_order)",
                    )?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "where" if filter.is_none() => filter = Some(self.parse_expression()?),
                        "sort_by" if sort_by.is_none() => {
                            sort_by = Some(self.take_path("sort field")?);
                        }
                        "sort_order" => {
                            sort_descending = match self.take_ident("sort order")?.as_str() {
                                "ascending" => false,
                                "descending" => true,
                                other => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        format!(
                                            "sort_order must be `ascending` or `descending`, got `{other}`"
                                        ),
                                    ));
                                }
                            };
                        }
                        "variable_height" => {
                            variable_height = Some(self.parse_expression()?);
                            continue;
                        }
                        "empty" => {
                            // REQ-473: an optional child widget rendered when the
                            // collection is empty. Parsed as a full widget so it
                            // may carry its own block and modifiers.
                            empty = Some(Box::new(self.parse_widget()?));
                            continue;
                        }
                        "lazy" => {
                            lazy = self.take_bool("lazy VirtualList window flag")?;
                            continue;
                        }
                        "min_item_width" => {
                            let min_item_width = self.take_u32("minimum item width")?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width,
                                    max_item_width: None,
                                    max_columns: 8,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .min_item_width = min_item_width;
                        }
                        "max_columns" => {
                            let max_columns = self.take_u32("maximum grid columns")?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width: 160,
                                    max_item_width: None,
                                    max_columns,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .max_columns = max_columns;
                        }
                        "max_item_width" => {
                            let max_item_width = self.take_u32("maximum item width")?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width: 160,
                                    max_item_width: None,
                                    max_columns: 8,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .max_item_width = Some(max_item_width);
                        }
                        "spacing" => {
                            let spacing = self.parse_expression()?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width: 160,
                                    max_item_width: None,
                                    max_columns: 8,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .spacing = spacing;
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown virtual list option `{other}`; expected empty, min_item_width, max_columns, max_item_width, spacing, or variable_height"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let body = self.parse_widget_block()?;
                let source_id = format!("ame_virtual_list_{}", self.next_tree_source);
                self.next_tree_source += 1;
                Ok(Widget::VirtualList {
                    collection,
                    item_name,
                    key_field,
                    height,
                    row_height,
                    overscan,
                    filter,
                    sort_by,
                    sort_descending,
                    adaptive_grid,
                    variable_height,
                    lazy,
                    source_id,
                    body: Box::new(body),
                    empty,
                })
            }
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
