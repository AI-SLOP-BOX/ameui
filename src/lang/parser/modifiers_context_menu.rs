//! Recursive parser for `.context_menu() { ... }` (#109).

use super::*;

impl Parser {
    pub(super) fn parse_context_menu_items(
        &mut self,
    ) -> Result<Vec<ContextMenuNodeSpec>, Diagnostic> {
        let mut items = Vec::new();
        while !self.at_symbol('}') {
            let (item_line, item_column) = self.location();
            let kw = self.take_ident(
                "context menu entry (`Item`, `Separator`, `Submenu`, `If`, or `ForEach`)",
            )?;
            match kw.as_str() {
                "Item" => {
                    self.expect_symbol('(')?;
                    let label = self.take_string("context menu item label")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("context menu action")?;
                    let mut disabled = None;
                    let mut checked = None;
                    while self.at_symbol(',') {
                        self.advance();
                        let opt =
                            self.take_ident("context menu option (`disabled` or `checked`)")?;
                        self.expect_symbol(':')?;
                        match opt.as_str() {
                            "disabled" => {
                                if disabled.is_some() {
                                    return Err(self.error_here("duplicate `disabled` option"));
                                }
                                disabled = Some(self.parse_expression()?);
                            }
                            "checked" => {
                                if checked.is_some() {
                                    return Err(self.error_here("duplicate `checked` option"));
                                }
                                checked = Some(self.parse_expression()?);
                            }
                            other => {
                                return Err(self.error_here(format!(
                                    "unknown context menu Item option `{other}`"
                                )));
                            }
                        }
                    }
                    self.expect_symbol(')')?;
                    if label.trim().is_empty() || label.chars().count() > 256 {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            "context menu labels must contain 1–256 characters",
                        ));
                    }
                    items.push(ContextMenuNodeSpec::Item {
                        label,
                        action,
                        disabled,
                        checked,
                    });
                }
                "Separator" => {
                    if self.at_symbol('(') {
                        self.advance();
                        self.expect_symbol(')')?;
                    }
                    items.push(ContextMenuNodeSpec::Separator);
                }
                "Submenu" => {
                    self.expect_symbol('(')?;
                    let label = self.take_string("submenu label")?;
                    self.expect_symbol(')')?;
                    if label.trim().is_empty() || label.chars().count() > 256 {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            "submenu labels must contain 1–256 characters",
                        ));
                    }
                    self.expect_symbol('{')?;
                    let sub_items = self.parse_context_menu_items()?;
                    self.expect_symbol('}')?;
                    items.push(ContextMenuNodeSpec::Submenu {
                        label,
                        items: sub_items,
                    });
                }
                "If" => {
                    self.expect_symbol('(')?;
                    let condition = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let then_items = self.parse_context_menu_items()?;
                    self.expect_symbol('}')?;
                    let else_items = if self.at_keyword("else") {
                        self.advance();
                        self.expect_symbol('{')?;
                        let branch = self.parse_context_menu_items()?;
                        self.expect_symbol('}')?;
                        branch
                    } else {
                        Vec::new()
                    };
                    items.push(ContextMenuNodeSpec::If {
                        condition,
                        then_items,
                        else_items,
                    });
                }
                "ForEach" => {
                    self.expect_symbol('(')?;
                    let collection = self.take_ident("collection binding")?;
                    self.expect_symbol(',')?;
                    let item_name = self.take_ident("item name")?;
                    let mut index_name = None;
                    while self.at_symbol(',') {
                        self.advance();
                        let opt = self.take_ident("ForEach option (`key` or `index`)")?;
                        self.expect_symbol(':')?;
                        match opt.as_str() {
                            "key" => {
                                let _key_field = self.take_ident("stable key field")?;
                            }
                            "index" => {
                                if index_name.is_some() {
                                    return Err(
                                        self.error_here("duplicate `index` option in ForEach")
                                    );
                                }
                                index_name = Some(self.take_ident("index binding name")?);
                            }
                            other => {
                                return Err(self.error_here(format!(
                                    "unknown ForEach option `{other}`; expected `key` or `index`"
                                )));
                            }
                        }
                    }
                    self.expect_symbol(')')?;
                    let previous_visible_types = self.visible_types.clone();
                    if let Some(idx_name) = &index_name {
                        self.visible_types.insert(idx_name.clone(), AmeType::Int);
                    }
                    if let Some(record_name) = self.collection_records.get(&collection).cloned()
                        && let Some(row_fields) = self.record_fields.get(&record_name).cloned()
                    {
                        self.visible_types
                            .insert(item_name.clone(), AmeType::ListRecord);
                        for (field, ty) in row_fields {
                            self.visible_types
                                .insert(format!("{item_name}.{field}"), ty);
                        }
                    }
                    self.expect_symbol('{')?;
                    let body = self.parse_context_menu_items()?;
                    self.expect_symbol('}')?;
                    self.visible_types = previous_visible_types;
                    items.push(ContextMenuNodeSpec::ForEach {
                        item_name,
                        index_name,
                        items_expr: Expr::Variable(collection),
                        body,
                    });
                }
                other => {
                    return Err(self.error_at(
                        item_line,
                        item_column,
                        format!("expected `Item`, `Separator`, `Submenu`, `If`, or `ForEach`, found `{other}`"),
                    ));
                }
            }
            if items.len() > 64 {
                return Err(self.error_at(
                    item_line,
                    item_column,
                    "context menus support at most 64 items",
                ));
            }
        }
        Ok(items)
    }
}
