use super::*;

impl Parser {
    pub(super) fn parse_action_declaration(
        &mut self,
        _action_name: &str,
    ) -> Result<(Option<super::ActionMetadata>, Vec<ActionStatement>), Diagnostic> {
        if self.at_symbol(';') {
            self.advance();
            return Ok((None, Vec::new()));
        }
        self.expect_symbol('{')?;
        // Check if this block defines metadata or statement assignments
        // Metadata fields: shortcut, palette, context_menu, label, description
        let mut meta = super::ActionMetadata::default();
        let mut has_meta = false;
        let mut statements = Vec::new();
        let mut file_dialog_operation = None;
        let mut file_dialog_binding = None;
        let mut file_dialog_title = None;
        let mut file_dialog_filter = None;
        let mut file_dialog_extensions = Vec::new();
        let mut file_dialog_directory = None;
        let mut file_dialog_file_name = None;
        let mut file_read = None;
        let mut file_write = None;

        let prev = self.allow_modifier_expressions;
        self.allow_modifier_expressions = true;
        let previous_visible_types = self.visible_types.clone();

        while !self.at_symbol('}') {
            // Peek next token to determine if metadata option or assignment
            let is_meta_field = if let TokenKind::Ident(ref id) = self.current().kind {
                matches!(
                    id.as_str(),
                    "shortcut"
                        | "palette"
                        | "context_menu"
                        | "label"
                        | "description"
                        | "undo"
                        | "redo"
                        | "file_dialog"
                        | "file_read"
                        | "file_write"
                        | "bind"
                        | "title"
                        | "filter"
                        | "extensions"
                        | "directory"
                        | "file_name"
                )
            } else {
                false
            };

            if is_meta_field
                && self
                    .tokens
                    .get(self.cursor + 1)
                    .map(|t| t.kind == TokenKind::Symbol(':'))
                    .unwrap_or(false)
            {
                let key = self.take_ident("metadata key")?;
                self.expect_symbol(':')?;
                has_meta = true;
                match key.as_str() {
                    "shortcut" => {
                        let sc = self.take_string("shortcut specification")?;
                        meta.shortcut = Some(sc);
                    }
                    "label" => {
                        let lbl = self.take_string("action label")?;
                        meta.label = Some(lbl);
                    }
                    "description" => {
                        let desc = self.take_string("action description")?;
                        meta.description = Some(desc);
                    }
                    "undo" => {
                        let undo_act = self.take_ident("undo action name")?;
                        meta.undo_action = Some(undo_act);
                    }
                    "redo" => {
                        let redo_act = self.take_ident("redo action name")?;
                        meta.redo_action = Some(redo_act);
                    }
                    "file_dialog" => {
                        file_dialog_operation =
                            Some(match self.take_ident("file dialog operation")?.as_str() {
                                "pick_file" => super::FileDialogOperation::PickFile,
                                "save_file" => super::FileDialogOperation::SaveFile,
                                "pick_folder" => super::FileDialogOperation::PickFolder,
                                _ => {
                                    return Err(self.error_here(
                                        "file_dialog must be pick_file, save_file, or pick_folder",
                                    ));
                                }
                            });
                    }
                    "bind" => {
                        file_dialog_binding = Some(self.take_path("file dialog result binding")?);
                    }
                    "title" => file_dialog_title = Some(self.take_string("file dialog title")?),
                    "filter" => {
                        file_dialog_filter = Some(self.take_string("file dialog filter name")?);
                    }
                    "extensions" => {
                        file_dialog_extensions = self
                            .take_string("comma-separated file extensions")?
                            .split(',')
                            .map(|extension| extension.trim().trim_start_matches('.').to_owned())
                            .filter(|extension| !extension.is_empty())
                            .collect();
                        if file_dialog_extensions.iter().any(|extension| {
                            !extension.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
                            })
                        }) {
                            return Err(self.error_here(
                                "file dialog extensions must contain only ASCII letters, digits, `_`, or `-`",
                            ));
                        }
                    }
                    "directory" => {
                        file_dialog_directory = Some(self.take_string("initial directory")?);
                    }
                    "file_name" => {
                        file_dialog_file_name = Some(self.take_string("default file name")?);
                    }
                    "file_read" => {
                        self.expect_symbol('{')?;
                        let mut path = None;
                        let mut into = None;
                        while !self.at_symbol('}') {
                            let key = self.take_ident("file_read field")?;
                            self.expect_symbol(':')?;
                            match key.as_str() {
                                "path" => path = Some(self.take_path("file_read path binding")?),
                                "into" => into = Some(self.take_path("file_read into binding")?),
                                other => {
                                    return Err(self.error_here(format!(
                                        "unknown file_read field `{other}`; expected path and into"
                                    )));
                                }
                            }
                            if self.at_symbol(',') {
                                self.advance();
                            }
                        }
                        self.expect_symbol('}')?;
                        let path = path.ok_or_else(|| {
                            self.error_here("file_read requires `path: <String state>`")
                        })?;
                        let into = into.ok_or_else(|| {
                            self.error_here("file_read requires `into: <String? state>`")
                        })?;
                        file_read = Some(super::FileReadAction { path, into });
                    }
                    "file_write" => {
                        self.expect_symbol('{')?;
                        let mut path = None;
                        let mut from = None;
                        let mut status = None;
                        while !self.at_symbol('}') {
                            let key = self.take_ident("file_write field")?;
                            self.expect_symbol(':')?;
                            match key.as_str() {
                                "path" => path = Some(self.take_path("file_write path binding")?),
                                "from" => from = Some(self.take_path("file_write source binding")?),
                                "status" => {
                                    status = Some(self.take_path("file_write status binding")?)
                                }
                                other => {
                                    return Err(self.error_here(format!(
                                        "unknown file_write field `{other}`; expected path, from, and optional status"
                                    )));
                                }
                            }
                            if self.at_symbol(',') {
                                self.advance();
                            }
                        }
                        self.expect_symbol('}')?;
                        let path = path.ok_or_else(|| {
                            self.error_here("file_write requires `path: <String state>`")
                        })?;
                        let from = from.ok_or_else(|| {
                            self.error_here("file_write requires `from: <String state>`")
                        })?;
                        file_write = Some(super::FileWriteAction { path, from, status });
                    }
                    "palette" => {
                        meta.palette = self.take_bool("palette")?;
                    }
                    "context_menu" => {
                        meta.context_menu = self.take_bool("context_menu")?;
                    }
                    _ => unreachable!(),
                }
                // Semicolon is optional in metadata blocks
                if self.at_symbol(';') {
                    self.advance();
                }
            } else {
                statements.push(self.parse_action_statement()?);
            }
        }
        self.expect_symbol('}')?;
        self.allow_modifier_expressions = prev;
        self.visible_types = previous_visible_types;
        if let Some(spec) = file_read {
            if !statements.is_empty() {
                return Err(self.error_here("file_read actions may contain metadata only"));
            }
            if !self.host_bindings.contains(&spec.path) {
                return Err(self.error_here(format!(
                    "file_read path `{}` must be a top-level `bind`",
                    spec.path
                )));
            }
            if !self.host_bindings.contains(&spec.into) {
                return Err(self.error_here(format!(
                    "file_read result `{}` must be a top-level `bind`",
                    spec.into
                )));
            }
            match self.visible_types.get(&spec.into) {
                Some(AmeType::Optional(ScalarType::String) | AmeType::String) => {}
                _ => {
                    return Err(self.error_here(format!(
                        "file_read result `{}` must have type String? or String",
                        spec.into
                    )));
                }
            }
            match self.visible_types.get(&spec.path) {
                Some(AmeType::String | AmeType::Optional(ScalarType::String)) => {}
                _ => {
                    return Err(self.error_here(format!(
                        "file_read path `{}` must have type String or String?",
                        spec.path
                    )));
                }
            }
            meta.file_read = Some(spec);
            has_meta = true;
        }
        if let Some(spec) = file_write {
            if !statements.is_empty() {
                return Err(self.error_here("file_write actions may contain metadata only"));
            }
            for binding in [&spec.path, &spec.from] {
                if !self.host_bindings.contains(binding) {
                    return Err(self.error_here(format!(
                        "file_write binding `{binding}` must be a top-level `bind`"
                    )));
                }
            }
            for (binding, label, types) in [
                (&spec.path, "path", "String or String?"),
                (&spec.from, "source", "String or String?"),
            ] {
                match self.visible_types.get(binding) {
                    Some(AmeType::String) => {}
                    Some(AmeType::Optional(ScalarType::String)) => {}
                    _ => {
                        return Err(self.error_here(format!(
                            "file_write {label} `{binding}` must have type {types}"
                        )));
                    }
                }
            }
            if let Some(status) = &spec.status {
                if !self.host_bindings.contains(status) {
                    return Err(self.error_here(format!(
                        "file_write status `{status}` must be a top-level `bind`"
                    )));
                }
                match self.visible_types.get(status) {
                    Some(AmeType::Optional(ScalarType::Bool) | AmeType::Bool) => {}
                    _ => {
                        return Err(self.error_here(format!(
                            "file_write status `{status}` must have type Bool? or Bool"
                        )));
                    }
                }
            }
            meta.file_write = Some(spec);
            has_meta = true;
        }
        if let Some(operation) = file_dialog_operation {
            if !statements.is_empty() {
                return Err(self.error_here("native file dialog actions may contain metadata only"));
            }
            let binding = file_dialog_binding.ok_or_else(|| {
                self.error_here("file_dialog action requires `bind: result_path`")
            })?;
            if !self.host_bindings.contains(&binding) {
                return Err(self.error_here(format!(
                    "file dialog result `{binding}` must be a top-level `bind`"
                )));
            }
            let Some(AmeType::Optional(ScalarType::String)) = self.visible_types.get(&binding)
            else {
                return Err(self.error_here(format!(
                    "file dialog result `{binding}` must have type String?"
                )));
            };
            if matches!(
                operation,
                super::FileDialogOperation::PickFile | super::FileDialogOperation::SaveFile
            ) && (file_dialog_filter.is_some() != !file_dialog_extensions.is_empty())
            {
                return Err(self.error_here("file filters require both `filter` and `extensions`"));
            }
            if operation == super::FileDialogOperation::PickFolder
                && (file_dialog_filter.is_some() || !file_dialog_extensions.is_empty())
            {
                return Err(self.error_here("pick_folder does not accept file filters"));
            }
            meta.file_dialog = Some(super::FileDialogAction {
                operation,
                binding,
                title: file_dialog_title,
                filter_name: file_dialog_filter,
                extensions: file_dialog_extensions,
                directory: file_dialog_directory,
                file_name: file_dialog_file_name,
            });
            has_meta = true;
        } else if file_dialog_binding.is_some()
            || file_dialog_title.is_some()
            || file_dialog_filter.is_some()
            || !file_dialog_extensions.is_empty()
            || file_dialog_directory.is_some()
            || file_dialog_file_name.is_some()
        {
            return Err(self.error_here("file dialog options require `file_dialog: ...`"));
        }
        Ok((if has_meta { Some(meta) } else { None }, statements))
    }

    pub(super) fn parse_action_body_after_open(
        &mut self,
    ) -> Result<Vec<ActionStatement>, Diagnostic> {
        let previous = self.allow_modifier_expressions;
        self.allow_modifier_expressions = true;
        let previous_visible_types = self.visible_types.clone();
        let mut statements = Vec::new();
        let result = (|| {
            while !self.at_symbol('}') {
                statements.push(self.parse_action_statement()?);
            }
            self.expect_symbol('}')?;
            Ok(statements)
        })();
        self.allow_modifier_expressions = previous;
        self.visible_types = previous_visible_types;
        result
    }

    pub(super) fn parse_action_statement(&mut self) -> Result<ActionStatement, Diagnostic> {
        if matches!(&self.current().kind, TokenKind::Ident(keyword) if keyword == "const") {
            return self.parse_local_binding();
        }
        if !matches!(&self.current().kind, TokenKind::Ident(keyword) if keyword == "if") {
            return self.parse_assignment().map(ActionStatement::Assignment);
        }
        if self.recursion_depth >= 128 {
            return Err(self.error_here("action nesting exceeds the 128-level limit"));
        }
        self.recursion_depth += 1;
        let result = self.parse_if_action_statement();
        self.recursion_depth -= 1;
        result
    }

    /// `const name = expression;` — a temporary binding scoped to the
    /// enclosing action invocation. See `ActionStatement::LocalBinding`.
    pub(super) fn parse_local_binding(&mut self) -> Result<ActionStatement, Diagnostic> {
        self.expect_keyword("const")?;
        let (line, column) = self.location();
        let name = self.take_ident("local binding name")?;
        if name.contains('.') {
            return Err(self.error_at(
                line,
                column,
                "local action bindings must be bare names, use `state = ...` for nested paths",
            ));
        }
        self.expect_symbol('=')?;
        let value = self.parse_expression()?;
        let ty = check_expression(&value, &self.visible_types).ok();
        if let Some(ty) = ty {
            self.visible_types.insert(name.clone(), ty);
        }
        self.optional_symbol(';');
        Ok(ActionStatement::LocalBinding { name, value, ty })
    }

    pub(super) fn parse_if_action_statement(&mut self) -> Result<ActionStatement, Diagnostic> {
        self.expect_keyword("if")?;
        let condition = self.parse_expression()?;
        let branch_types = self.visible_types.clone();
        let then_branch = self.parse_action_statement_block()?;
        self.visible_types = branch_types.clone();
        let else_branch = if matches!(&self.current().kind, TokenKind::Ident(keyword) if keyword == "else")
        {
            self.advance();
            if matches!(&self.current().kind, TokenKind::Ident(keyword) if keyword == "if") {
                vec![self.parse_action_statement()?]
            } else {
                self.parse_action_statement_block()?
            }
        } else {
            Vec::new()
        };
        self.visible_types = branch_types;
        Ok(ActionStatement::If {
            condition,
            then_branch,
            else_branch,
        })
    }

    pub(super) fn parse_action_statement_block(
        &mut self,
    ) -> Result<Vec<ActionStatement>, Diagnostic> {
        self.expect_symbol('{')?;
        let mut statements = Vec::new();
        while !self.at_symbol('}') {
            statements.push(self.parse_action_statement()?);
        }
        self.expect_symbol('}')?;
        Ok(statements)
    }

    pub(super) fn parse_assignment(&mut self) -> Result<Assignment, Diagnostic> {
        let name = self.take_ident("state name")?;
        let value = if self.at_symbol('=') {
            self.advance();
            self.parse_expression()?
        } else if self.current().kind == TokenKind::PlusEqual {
            self.advance();
            Expr::Arithmetic {
                op: ArithmeticOp::Add,
                left: Box::new(Expr::Variable(name.clone())),
                right: Box::new(self.parse_expression()?),
            }
        } else {
            return Err(self.error_here("expected `=` or `+=` after state name"));
        };
        self.optional_symbol(';');
        Ok(Assignment { name, value })
    }

    pub(super) fn skip_component_declaration(&mut self) -> Result<usize, Diagnostic> {
        self.expect_symbol('(')?;
        let mut parentheses = 1usize;
        while parentheses > 0 {
            match self.current().kind {
                TokenKind::Symbol('(') => parentheses += 1,
                TokenKind::Symbol(')') => parentheses -= 1,
                TokenKind::Eof => {
                    return Err(self.error_here("unterminated component parameters"));
                }
                _ => {}
            }
            self.advance();
        }
        self.expect_symbol('{')?;
        let mut braces = 1usize;
        while braces > 0 {
            match self.current().kind {
                TokenKind::Symbol('{') => braces += 1,
                TokenKind::Symbol('}') => braces -= 1,
                TokenKind::Eof => return Err(self.error_here("unterminated component body")),
                _ => {}
            }
            self.advance();
        }
        Ok(self.cursor)
    }

    pub(super) fn parse_component(&mut self) -> Result<Component, Diagnostic> {
        self.expect_symbol('(')?;
        let mut parameters = Vec::new();
        let mut names = HashSet::new();
        if !self.at_symbol(')') {
            loop {
                let (line, column) = self.location();
                let name = self.take_ident("component parameter")?;
                if !names.insert(name.clone()) {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("duplicate component parameter `{name}`"),
                    ));
                }
                self.expect_symbol(':')?;
                let (ty, record_name) = self.take_component_parameter_type()?;
                let default = if self.at_symbol('=') {
                    if ty == AmeType::Action {
                        return Err(self.error_here(
                            "Action component parameters cannot declare default values",
                        ));
                    }
                    self.advance();
                    Some(self.parse_expression()?)
                } else {
                    None
                };
                parameters.push(ComponentParameter {
                    name,
                    ty,
                    record_name,
                    default,
                });
                if !self.at_symbol(',') {
                    break;
                }
                self.advance();
                if self.at_symbol(')') {
                    break;
                }
            }
        }
        self.expect_symbol(')')?;
        let previous_types = std::mem::take(&mut self.visible_types);
        self.visible_types = previous_types.clone();
        for parameter in &parameters {
            self.visible_types
                .insert(parameter.name.clone(), parameter.ty);
            insert_record_path_types(
                &parameter.name,
                parameter.ty,
                &self.record_fields,
                &mut self.visible_types,
            );
        }
        let previous_collection_records = self.collection_records.clone();
        for parameter in &parameters {
            if let Some(record_name) = &parameter.record_name {
                self.collection_records
                    .insert(parameter.name.clone(), record_name.clone());
            }
        }
        self.expect_symbol('{')?;
        let previous_slot_allowed = std::mem::replace(&mut self.component_slot_allowed, true);
        let parsed_children = self.parse_widget_block_children_after_open();
        self.component_slot_allowed = previous_slot_allowed;
        self.collection_records = previous_collection_records;
        self.visible_types = previous_types;
        let children = parsed_children?;
        let body = Widget::Stack {
            axis: StackAxis::Vertical,
            spacing: 0,
            align_items: None,
            children,
        };
        let mut slots = Vec::new();
        if let Err(message) = collect_component_slots(&body, &mut slots) {
            return Err(self.error_here(message));
        }
        if slots.len() > 1 && slots.iter().any(|slot| slot.name == "children") {
            return Err(
                self.error_here("a component cannot mix the default `slot` with named slots")
            );
        }
        Ok(Component {
            parameters,
            body,
            slots,
        })
    }

    pub(super) fn parse_function(&mut self) -> Result<PureFunction, Diagnostic> {
        self.expect_symbol('(')?;
        let mut parameters = Vec::new();
        let mut names = HashSet::new();
        if !self.at_symbol(')') {
            loop {
                let (line, column) = self.location();
                let name = self.take_ident("function parameter")?;
                if !names.insert(name.clone()) {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("duplicate parameter `{name}`"),
                    ));
                }
                self.expect_symbol(':')?;
                let ty = self.take_declared_scalar_type("function parameter type")?;
                if ty == AmeType::ListRecord {
                    return Err(self.error_here("functions currently accept scalar parameters"));
                }
                parameters.push(ComponentParameter {
                    name,
                    ty,
                    record_name: None,
                    default: None,
                });
                if !self.at_symbol(',') {
                    break;
                }
                self.advance();
                if self.at_symbol(')') {
                    break;
                }
            }
        }
        self.expect_symbol(')')?;
        self.expect_symbol(':')?;
        let result_type = self.take_declared_scalar_type("function return type")?;
        if result_type == AmeType::ListRecord {
            return Err(self.error_here("functions currently return scalar values"));
        }
        self.expect_symbol('{')?;
        let previous_types = std::mem::take(&mut self.visible_types);
        self.visible_types
            .extend(self.constants.keys().filter_map(|name| {
                previous_types
                    .get(name)
                    .copied()
                    .map(|ty| (name.clone(), ty))
            }));
        for parameter in &parameters {
            self.visible_types
                .insert(parameter.name.clone(), parameter.ty);
        }
        let parsed_body = self.parse_expression();
        let body_result = parsed_body.and_then(|body| {
            self.expect_symbol('}')?;
            Ok(body)
        });
        self.visible_types = previous_types;
        let mut body = body_result?;
        if is_null_literal(&body) && matches!(result_type, AmeType::Optional(_)) {
            body = Expr::TypedNull(result_type);
        }
        let mut function_types = self
            .constants
            .keys()
            .filter_map(|name| {
                self.visible_types
                    .get(name)
                    .copied()
                    .map(|ty| (name.clone(), ty))
            })
            .collect::<HashMap<_, _>>();
        function_types.extend(
            parameters
                .iter()
                .map(|parameter| (parameter.name.clone(), parameter.ty)),
        );
        let actual = check_expression(&body, &function_types)
            .map_err(|message| self.error_here(format!("invalid function body: {message}")))?;
        if actual != result_type
            && !(matches!(result_type, AmeType::Optional(_)) && is_null_literal(&body))
        {
            return Err(self.error_here(format!(
                "function body returns {}, but `{}` was declared",
                actual.name(),
                result_type.name()
            )));
        }
        Ok(PureFunction { parameters, body })
    }
}
