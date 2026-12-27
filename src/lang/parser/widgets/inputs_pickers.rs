use super::*;

impl Parser {
    pub(super) fn parse_inputs_pickers(
        &mut self,
        kind: &str,
    ) -> Result<Option<Widget>, Diagnostic> {
        let widget = match kind {
            "UnitPicker" => {
                self.expect_symbol('(')?;
                let value_binding = self.take_control_binding("Float value binding")?;
                self.expect_symbol(',')?;
                let unit_binding = self.take_control_binding("String unit binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("UnitPicker minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("UnitPicker maximum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("value_action")?;
                self.expect_symbol(':')?;
                let value_action = self.take_ident("UnitPicker value change action")?;
                self.expect_symbol(',')?;
                self.expect_keyword("unit_action")?;
                self.expect_symbol(':')?;
                let unit_action = self.take_ident("UnitPicker unit change action")?;
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "UnitPicker requires finite bounds representable as f32, with min < max",
                    ));
                }
                self.expect_symbol('{')?;
                let mut options = Vec::new();
                let mut ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (option_line, option_column) = self.location();
                    self.expect_keyword("Option")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("unit ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("unit label")?;
                    self.expect_symbol(')')?;
                    if id.trim().is_empty() || id.chars().count() > 64 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "unit IDs must contain 1–64 characters",
                        ));
                    }
                    if !ids.insert(id.clone()) {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate unit ID `{id}`"),
                        ));
                    }
                    options.push(SelectOption::new(id, label));
                    if options.len() > 64 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "UnitPicker supports at most 64 units",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if options.is_empty() {
                    return Err(self.error_here("UnitPicker requires at least one Option"));
                }
                self.drag_value_actions.insert(value_action.clone());
                Ok(Widget::UnitPicker {
                    value_binding,
                    unit_binding,
                    min,
                    max,
                    value_action,
                    unit_action,
                    options,
                })
            }
            "ColorSwatches" => {
                self.expect_symbol('(')?;
                self.expect_keyword("selected")?;
                self.expect_symbol(':')?;
                let binding = self.take_control_binding("String color binding")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut colors = Vec::new();
                let mut seen = HashSet::new();
                while !self.at_symbol('}') {
                    let (line, column) = self.location();
                    self.expect_keyword("Swatch")?;
                    self.expect_symbol('(')?;
                    let color = self.take_string("#RRGGBB swatch color")?;
                    self.expect_symbol(')')?;
                    if parse_theme_color(&color).is_none() {
                        return Err(self.error_at(line, column, "Swatch color must be #RRGGBB"));
                    }
                    if !seen.insert(color.to_ascii_uppercase()) {
                        return Err(self.error_at(line, column, "duplicate ColorSwatches color"));
                    }
                    colors.push(color);
                    if colors.len() > 32 {
                        return Err(self.error_at(
                            line,
                            column,
                            "ColorSwatches supports at most 32 colors",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if colors.is_empty() {
                    return Err(self.error_here("ColorSwatches requires at least one Swatch"));
                }
                Ok(Widget::ColorSwatches { binding, colors })
            }
            "ShortcutEditor" => {
                self.expect_symbol('(')?;
                self.expect_keyword("category")?;
                self.expect_symbol(':')?;
                let category_binding = self.take_control_binding("String category binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("search")?;
                self.expect_symbol(':')?;
                let search_binding = self.take_control_binding("String search binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("reset_action")?;
                self.expect_symbol(':')?;
                let reset_action = self.take_ident("reset action")?;
                self.expect_symbol(',')?;
                self.expect_keyword("import_action")?;
                self.expect_symbol(':')?;
                let import_action = self.take_ident("import action")?;
                self.expect_symbol(',')?;
                self.expect_keyword("export_action")?;
                self.expect_symbol(':')?;
                let export_action = self.take_ident("export action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut categories = Vec::new();
                let mut category_ids = HashSet::new();
                let mut binding_ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (line, column) = self.location();
                    self.expect_keyword("ShortcutCategory")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("shortcut category ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("shortcut category label")?;
                    self.expect_symbol(')')?;
                    if id.trim().is_empty() || id == "all" || id.chars().count() > 64 {
                        return Err(self.error_at(
                            line,
                            column,
                            "shortcut category IDs must contain 1–64 characters and cannot be `all`",
                        ));
                    }
                    if !category_ids.insert(id.clone()) {
                        return Err(self.error_at(line, column, "duplicate shortcut category ID"));
                    }
                    let mut groups = Vec::new();
                    self.expect_symbol('{')?;
                    while !self.at_symbol('}') {
                        let (group_line, group_column) = self.location();
                        self.expect_keyword("ShortcutGroup")?;
                        self.expect_symbol('(')?;
                        let title = self.take_string("shortcut group title")?;
                        self.expect_symbol(')')?;
                        let mut bindings = Vec::new();
                        self.expect_symbol('{')?;
                        while !self.at_symbol('}') {
                            let (binding_line, binding_column) = self.location();
                            self.expect_keyword("Keybinding")?;
                            self.expect_symbol('(')?;
                            let binding_id = self.take_string("keybinding ID")?;
                            self.expect_symbol(',')?;
                            let binding_label = self.take_string("keybinding label")?;
                            self.expect_symbol(',')?;
                            let binding = self.take_control_binding("String shortcut binding")?;
                            self.shortcut_bindings.insert(binding.clone());
                            self.expect_symbol(',')?;
                            self.expect_keyword("record_action")?;
                            self.expect_symbol(':')?;
                            let record_action = self.take_ident("key recording action")?;
                            self.expect_symbol(')')?;
                            if binding_id.trim().is_empty()
                                || binding_id.chars().count() > 128
                                || !binding_ids.insert(binding_id.clone())
                            {
                                return Err(self.error_at(
                                    binding_line,
                                    binding_column,
                                    "keybinding IDs must be unique and contain 1–128 characters",
                                ));
                            }
                            if binding_label.trim().is_empty()
                                || binding_label.chars().count() > 256
                            {
                                return Err(self.error_at(
                                    binding_line,
                                    binding_column,
                                    "keybinding labels must contain 1–256 characters",
                                ));
                            }
                            bindings.push(ShortcutEditorBinding {
                                id: binding_id,
                                label: binding_label,
                                binding,
                                record_action,
                            });
                        }
                        self.expect_symbol('}')?;
                        if title.trim().is_empty()
                            || title.chars().count() > 128
                            || bindings.is_empty()
                        {
                            return Err(self.error_at(
                                group_line,
                                group_column,
                                "shortcut groups need a 1–128 character title and at least one Keybinding",
                            ));
                        }
                        groups.push(ShortcutEditorGroup { title, bindings });
                    }
                    self.expect_symbol('}')?;
                    if label.trim().is_empty() || label.chars().count() > 128 || groups.is_empty() {
                        return Err(self.error_at(
                            line,
                            column,
                            "shortcut categories need a 1–128 character label and at least one group",
                        ));
                    }
                    categories.push(ShortcutEditorCategory { id, label, groups });
                    if categories.len() > 64 {
                        return Err(self.error_at(
                            line,
                            column,
                            "ShortcutEditor supports at most 64 categories",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if categories.is_empty() {
                    return Err(
                        self.error_here("ShortcutEditor requires at least one ShortcutCategory")
                    );
                }
                Ok(Widget::ShortcutEditor {
                    category_binding,
                    search_binding,
                    reset_action,
                    import_action,
                    export_action,
                    categories,
                })
            }
            "AdaptiveLabel" => {
                self.expect_symbol('(')?;
                let full_label = self.take_string("full adaptive label")?;
                self.expect_symbol(',')?;
                self.expect_keyword("compact")?;
                self.expect_symbol(':')?;
                let compact_label = self.take_string("compact adaptive label")?;
                let breakpoint = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("breakpoint")?;
                    self.expect_symbol(':')?;
                    self.take_breakpoint("adaptive label breakpoint")?
                } else {
                    240
                };
                self.expect_symbol(')')?;
                if !(96..=2048).contains(&breakpoint) {
                    return Err(self.error_here(
                        "AdaptiveLabel breakpoint must be between 96 and 2048 logical pixels",
                    ));
                }
                if full_label.trim().is_empty()
                    || compact_label.trim().is_empty()
                    || full_label.chars().count() > 256
                    || compact_label.chars().count() > 256
                {
                    return Err(self.error_here(
                        "AdaptiveLabel full and compact labels must contain 1–256 characters",
                    ));
                }
                Ok(Widget::AdaptiveLabel {
                    full_label,
                    compact_label,
                    breakpoint,
                })
            }
            // DropdownButton is a semantic alias for Select: it communicates
            // command-style choices while reusing the same runtime behavior.
            "Select" | "DropdownButton" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String selection binding")?;
                let mut action = None;
                let mut options_source = None;
                let mut searchable = false;
                let mut seen_searchable = false;
                let mut disabled = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Select option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "action" if action.is_none() => {
                            let name = self.take_ident("selection change action")?;
                            if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                            }
                            action = Some(name);
                        }
                        "options" if options_source.is_none() => {
                            options_source = Some(self.parse_expression()?);
                        }
                        "searchable" if !seen_searchable => {
                            searchable = self.take_bool("Select searchable")?;
                            seen_searchable = true;
                        }
                        "disabled" if disabled.is_none() => {
                            disabled = Some(self.parse_expression()?);
                        }
                        "action" | "options" | "searchable" | "disabled" => {
                            return Err(
                                self.error_here(format!("Select option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(
                                self.error_here(format!("unknown Select option `{option}`"))
                            );
                        }
                    }
                }
                let action = match action {
                    Some(action) => action,
                    None if self.host_bindings.contains(&binding) => {
                        format!("{}{binding}", super::IMPLICIT_BINDING_ACTION_PREFIX)
                    }
                    None => {
                        return Err(self.error_here(format!(
                            "selection change action is required unless `{binding}` is a top-level `bind`; use `action: changed` for a row field or local state"
                        )));
                    }
                };
                self.expect_symbol(')')?;
                let options = if options_source.is_some() {
                    if self.at_symbol('{') {
                        return Err(self.error_here(
                            "Select cannot specify both `options:` and a `{ ... }` option block",
                        ));
                    }
                    Vec::new()
                } else {
                    self.expect_symbol('{')?;
                    let mut ids = HashSet::new();
                    let options = self.parse_select_option_nodes(&mut ids)?;
                    self.expect_symbol('}')?;
                    if options.is_empty() {
                        return Err(self.error_here("Select requires at least one Option"));
                    }
                    options
                };
                Ok(Widget::Select {
                    binding,
                    action,
                    options,
                    options_source,
                    searchable,
                    disabled,
                })
            }
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }

    fn parse_select_option_nodes(
        &mut self,
        ids: &mut HashSet<String>,
    ) -> Result<Vec<SelectOptionNode>, Diagnostic> {
        let mut options = Vec::new();
        while !self.at_symbol('}') {
            let (option_line, option_column) = self.location();
            let kw = self.take_ident("`Option`, `If`, or `ForEach`")?;
            match kw.as_str() {
                "Option" => {
                    self.expect_symbol('(')?;
                    let id = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let label = self.parse_expression()?;
                    let mut disabled = None;
                    while self.at_symbol(',') {
                        self.advance();
                        let opt = self.take_ident("`disabled`")?;
                        if opt != "disabled" {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("unknown Option parameter `{opt}`"),
                            ));
                        }
                        self.expect_symbol(':')?;
                        disabled = Some(self.parse_expression()?);
                    }
                    self.expect_symbol(')')?;
                    if let Expr::Literal(Value::String(id_str)) = &id {
                        if id_str.trim().is_empty() || id_str.chars().count() > 256 {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                "option IDs must contain 1–256 characters",
                            ));
                        }
                        if !id_str.contains('{') && !ids.insert(id_str.clone()) {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("duplicate option ID `{id_str}`"),
                            ));
                        }
                    }
                    if let Expr::Literal(Value::String(label_str)) = &label
                        && (label_str.trim().is_empty() || label_str.chars().count() > 1024)
                    {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "option labels must contain 1–1024 characters",
                        ));
                    }
                    options.push(SelectOptionNode::Option {
                        id,
                        label,
                        disabled,
                    });
                }
                "If" => {
                    self.expect_symbol('(')?;
                    let condition = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let then_items = self.parse_select_option_nodes(ids)?;
                    self.expect_symbol('}')?;
                    let else_items = if self.at_keyword("else") {
                        self.advance();
                        self.expect_symbol('{')?;
                        let branch = self.parse_select_option_nodes(ids)?;
                        self.expect_symbol('}')?;
                        branch
                    } else {
                        Vec::new()
                    };
                    options.push(SelectOptionNode::If {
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
                    } else if matches!(
                        self.visible_types.get(&collection),
                        Some(AmeType::ListRecord)
                    ) {
                        self.visible_types
                            .insert(item_name.clone(), AmeType::ListRecord);
                    }
                    self.expect_symbol('{')?;
                    let body = self.parse_select_option_nodes(ids)?;
                    self.expect_symbol('}')?;
                    self.visible_types = previous_visible_types;
                    options.push(SelectOptionNode::ForEach {
                        item_name,
                        index_name,
                        items_expr: Expr::Variable(collection),
                        body,
                    });
                }
                other => {
                    return Err(self.error_at(
                        option_line,
                        option_column,
                        format!("expected `Option`, `If`, or `ForEach`, found `{other}`"),
                    ));
                }
            }
            if options.len() > 256 {
                return Err(self.error_at(
                    option_line,
                    option_column,
                    "Select supports at most 256 options",
                ));
            }
        }
        Ok(options)
    }
}
