//! Recursive parser for `CommandPalette` entries: `Command`, `If`, `ForEach` (#116).

use super::super::*;

impl Parser {
    pub(super) fn parse_command_palette_nodes(
        &mut self,
        ids: &mut HashSet<String>,
    ) -> Result<Vec<CommandNodeSpec>, Diagnostic> {
        let mut commands = Vec::new();
        while !self.at_symbol('}') {
            let (command_line, command_column) = self.location();
            let kw = self.take_ident("`Command`, `If`, or `ForEach`")?;
            match kw.as_str() {
                "Command" => {
                    self.expect_symbol('(')?;
                    let id = self.take_string("command ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("command label")?;
                    let mut hint = None;
                    let mut disabled = None;
                    let mut category = None;
                    let mut icon = None;
                    while self.at_symbol(',') {
                        self.advance();
                        let opt = self.take_ident(
                            "command option (`hint`, `disabled`, `category`, or `icon`)",
                        )?;
                        self.expect_symbol(':')?;
                        match opt.as_str() {
                            "hint" => {
                                if hint.is_some() {
                                    return Err(self.error_here("duplicate `hint` option"));
                                }
                                hint = Some(self.take_string("command hint")?);
                            }
                            "disabled" => {
                                if disabled.is_some() {
                                    return Err(self.error_here("duplicate `disabled` option"));
                                }
                                disabled = Some(self.parse_expression()?);
                            }
                            "category" => {
                                if category.is_some() {
                                    return Err(self.error_here("duplicate `category` option"));
                                }
                                category = Some(self.take_string("command category")?);
                            }
                            "icon" => {
                                if icon.is_some() {
                                    return Err(self.error_here("duplicate `icon` option"));
                                }
                                icon = Some(self.take_string("command icon")?);
                            }
                            other => {
                                return Err(
                                    self.error_here(format!("unknown Command option `{other}`"))
                                );
                            }
                        }
                    }
                    self.expect_symbol(')')?;
                    if id.trim().is_empty() || id.chars().count() > 256 {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            "command IDs must contain 1–256 characters",
                        ));
                    }
                    if label.trim().is_empty() || label.chars().count() > 1024 {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            "command labels must contain 1–1024 characters",
                        ));
                    }
                    if hint
                        .as_ref()
                        .is_some_and(|hint| hint.trim().is_empty() || hint.chars().count() > 256)
                    {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            "command hints must contain 1–256 characters",
                        ));
                    }
                    if !id.contains('{') && !ids.insert(id.clone()) {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            format!("duplicate command ID `{id}`"),
                        ));
                    }
                    if icon
                        .as_ref()
                        .is_some_and(|i| i.trim().is_empty() || i.chars().count() > 64)
                    {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            "command icons must contain 1–64 characters",
                        ));
                    }
                    commands.push(CommandNodeSpec::Command {
                        id,
                        label,
                        hint,
                        disabled,
                        category,
                        icon,
                    });
                }
                "If" => {
                    self.expect_symbol('(')?;
                    let condition = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let then_items = self.parse_command_palette_nodes(ids)?;
                    self.expect_symbol('}')?;
                    let else_items = if self.at_keyword("else") {
                        self.advance();
                        self.expect_symbol('{')?;
                        let branch = self.parse_command_palette_nodes(ids)?;
                        self.expect_symbol('}')?;
                        branch
                    } else {
                        Vec::new()
                    };
                    commands.push(CommandNodeSpec::If {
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
                    let body = self.parse_command_palette_nodes(ids)?;
                    self.expect_symbol('}')?;
                    self.visible_types = previous_visible_types;
                    commands.push(CommandNodeSpec::ForEach {
                        item_name,
                        index_name,
                        items_expr: Expr::Variable(collection),
                        body,
                    });
                }
                other => {
                    return Err(self.error_at(
                        command_line,
                        command_column,
                        format!("expected `Command`, `If`, or `ForEach`, found `{other}`"),
                    ));
                }
            }
            if commands.len() > 1024 {
                return Err(self.error_at(
                    command_line,
                    command_column,
                    "CommandPalette supports at most 1024 commands",
                ));
            }
        }
        Ok(commands)
    }
}
