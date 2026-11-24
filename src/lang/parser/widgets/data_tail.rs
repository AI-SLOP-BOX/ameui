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
            kind @ ("DropTarget" | "ReorderTarget") => {
                self.expect_symbol('(')?;
                let mut action = None;
                let mut accepts = if kind == "ReorderTarget" {
                    vec!["internal".to_owned()]
                } else {
                    Vec::new()
                };
                let mut preview = (kind == "ReorderTarget").then(|| "insertion_marker".to_owned());
                let mut bind = None;
                let mut key = None;
                let mut group = None;
                let mut selected = None;
                let mut insertion = None;

                while !self.at_symbol(')') {
                    let option = self.take_ident(
                        "drop target option (action, accepts, preview, bind, key, group, selected, insertion)",
                    )?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "key" => {
                            if key.replace(self.parse_expression()?).is_some() {
                                return Err(
                                    self.error_here("DropTarget property `key` is repeated")
                                );
                            }
                        }
                        "selected" => {
                            if selected.replace(self.parse_expression()?).is_some() {
                                return Err(
                                    self.error_here("DropTarget property `selected` is repeated")
                                );
                            }
                        }
                        "group" => {
                            if group.replace(self.take_ident("selection group")?).is_some() {
                                return Err(
                                    self.error_here("DropTarget property `group` is repeated")
                                );
                            }
                        }
                        "insertion" => {
                            let value =
                                self.take_ident("insertion position (before, inside, after)")?;
                            if crate::selection::reorder::Insertion::parse(&value).is_none() {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    format!("unknown insertion position `{value}`; expected before, inside, or after"),
                                ));
                            }
                            if insertion.replace(value).is_some() {
                                return Err(
                                    self.error_here("DropTarget property `insertion` is repeated")
                                );
                            }
                        }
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
                                format!("unknown drop target option `{other}`; expected `action`, `accepts`, `preview`, `bind`, `key`, `group`, `selected`, or `insertion`"),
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
                    key,
                    group,
                    selected,
                    insertion,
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
        Ok(Some(self.parse_reorder_suffix(widget?)?))
    }

    /// REQ-544: `.reorderable(action: ..., key: ..., group: ...)`
    ///
    /// Parsed here (inside the data widget family) so no generic modifier
    /// dispatch is needed. On a `ForEach`/`VirtualList` the modifier wraps the
    /// per-row body in a `ReorderTarget`; on a drop target it fills in the
    /// reorder options; on any other widget it wraps the subtree directly.
    pub(super) fn parse_reorder_suffix(&mut self, widget: Widget) -> Result<Widget, Diagnostic> {
        if !self.at_symbol('.') {
            return Ok(widget);
        }
        let is_reorderable = matches!(
            self.tokens.get(self.cursor + 1),
            Some(Token {
                kind: TokenKind::Ident(name),
                ..
            }) if name == "reorderable"
        );
        if !is_reorderable {
            return Ok(widget);
        }
        let (line, column) = self.location();
        self.advance();
        let _ = self.take_ident("modifier name")?;
        self.expect_symbol('(')?;
        let mut action = None;
        let mut key = None;
        let mut group = None;
        let mut selected = None;
        let mut insertion = None;
        while !self.at_symbol(')') {
            let option = self.take_ident("reorderable option")?;
            self.expect_symbol(':')?;
            match option.as_str() {
                "action" => {
                    if action.replace(self.take_ident("reorder action")?).is_some() {
                        return Err(self.error_here("`.reorderable()` option `action` is repeated"));
                    }
                }
                "key" => {
                    if key.replace(self.parse_expression()?).is_some() {
                        return Err(self.error_here("`.reorderable()` option `key` is repeated"));
                    }
                }
                "group" => {
                    if group.replace(self.take_ident("selection group")?).is_some() {
                        return Err(self.error_here("`.reorderable()` option `group` is repeated"));
                    }
                }
                "selected" => {
                    if selected.replace(self.parse_expression()?).is_some() {
                        return Err(
                            self.error_here("`.reorderable()` option `selected` is repeated")
                        );
                    }
                }
                "insertion" => {
                    let value = self.take_ident("insertion position (before, inside, after)")?;
                    if crate::selection::reorder::Insertion::parse(&value).is_none() {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("unknown insertion position `{value}`; expected before, inside, or after"),
                        ));
                    }
                    if insertion.replace(value).is_some() {
                        return Err(
                            self.error_here("`.reorderable()` option `insertion` is repeated")
                        );
                    }
                }
                other => {
                    return Err(self.error_here(format!(
                        "unknown `.reorderable()` option `{other}`; expected action, key, group, selected, or insertion"
                    )));
                }
            }
            if self.at_symbol(',') {
                self.advance();
            } else {
                break;
            }
        }
        self.expect_symbol(')')?;
        let action = action
            .or_else(|| match &widget {
                Widget::DropTarget { action, .. } if !action.is_empty() => Some(action.clone()),
                _ => None,
            })
            .ok_or_else(|| {
                self.error_at(line, column, "`.reorderable()` requires `action: <name>`")
            })?;
        let key = key.ok_or_else(|| {
            self.error_at(
                line,
                column,
                "`.reorderable()` requires `key: <stable key expression>`",
            )
        })?;
        let mut widget = widget;
        if let Widget::DropTarget {
            action: existing_action,
            key: existing_key,
            group: existing_group,
            selected: existing_selected,
            insertion: existing_insertion,
            preview,
            accepts,
            ..
        } = &mut widget
        {
            if existing_action.is_empty() {
                *existing_action = action;
            }
            if existing_key.is_none() {
                *existing_key = Some(key);
            }
            if existing_group.is_none() {
                *existing_group = group;
            }
            if existing_selected.is_none() {
                *existing_selected = selected;
            }
            if existing_insertion.is_none() {
                *existing_insertion = insertion;
            }
            if preview.is_none() {
                *preview = Some("insertion_marker".to_owned());
            }
            if accepts.is_empty() {
                *accepts = vec!["internal".to_owned()];
            }
            return Ok(widget);
        }
        if let Widget::ForEach { body, .. } | Widget::VirtualList { body, .. } = &mut widget {
            let inner = std::mem::replace(body.as_mut(), Widget::Spacer);
            **body = wrap_reorder_target(
                action,
                key,
                group.clone(),
                selected.clone(),
                insertion.clone(),
                inner,
            );
            return Ok(widget);
        }
        Ok(wrap_reorder_target(
            action, key, group, selected, insertion, widget,
        ))
    }
}

/// Builds the AST node produced by `.reorderable(...)`.
fn wrap_reorder_target(
    action: String,
    key: Expr,
    group: Option<String>,
    selected: Option<Expr>,
    insertion: Option<String>,
    child: Widget,
) -> Widget {
    Widget::DropTarget {
        action,
        accepts: vec!["internal".to_owned()],
        preview: Some("insertion_marker".to_owned()),
        bind: None,
        key: Some(key),
        group,
        selected,
        insertion,
        child: Box::new(child),
    }
}
