use super::*;

impl Parser {
    pub(crate) fn take_control_binding(&mut self, context: &str) -> Result<String, Diagnostic> {
        if matches!(&self.current().kind, TokenKind::Ident(name) if name == "bind") {
            self.advance();
            self.expect_symbol(':')?;
        }
        self.take_path(context)
    }

    pub(crate) fn take_control_action(
        &mut self,
        binding: &str,
        context: &str,
    ) -> Result<String, Diagnostic> {
        if self.at_symbol(',') {
            self.advance();
            self.expect_keyword("action")?;
            self.expect_symbol(':')?;
            let action = self.take_ident(context)?;
            if action.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                return Err(self.error_here(
                    "action IDs with the `__ame_binding_update_` prefix are reserved",
                ));
            }
            return Ok(action);
        }
        if self.host_bindings.contains(binding) {
            return Ok(format!(
                "{}{binding}",
                super::IMPLICIT_BINDING_ACTION_PREFIX
            ));
        }
        Err(self.error_here(format!(
            "{context} is required unless `{binding}` is a top-level `bind`; use `action: changed` for a row field or local state"
        )))
    }

    pub(crate) fn take_declared_scalar_type(
        &mut self,
        context: &str,
    ) -> Result<AmeType, Diagnostic> {
        let type_name = self.take_ident(context)?;
        self.take_declared_scalar_type_after_name(type_name, context)
    }

    /// Component parameters accept the scalar/record types of
    /// `take_declared_scalar_type` plus `List<RecordType>` for list-row
    /// parameters (`component UserCard(items: List<ItemRow>) { ForEach(items, item, key: id) { ... } }`).
    pub(crate) fn take_component_parameter_type(
        &mut self,
    ) -> Result<(AmeType, Option<String>), Diagnostic> {
        if matches!(&self.current().kind, TokenKind::Ident(word) if word == "List")
            && self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|token| matches!(token.kind, TokenKind::Compare(CompareOp::Less)))
        {
            self.advance();
            self.expect_type_angle(CompareOp::Less)?;
            let (line, column) = self.location();
            let item_type = self.take_ident("list record parameter type")?;
            self.expect_type_angle(CompareOp::Greater)?;
            if !self.record_ids.contains_key(&item_type) {
                return Err(self.error_at(
                    line,
                    column,
                    format!("unknown record type `{item_type}` in List parameter"),
                ));
            }
            return Ok((AmeType::ListRecord, Some(item_type)));
        }
        // REQ-632: `component PillButton(label: String, on_press: Action)`.
        // The body wires the parameter name into `action:`-taking widgets and
        // each call site passes a real app or host action name. `Action` is
        // not a state or constant type, so it is accepted here only.
        if matches!(&self.current().kind, TokenKind::Ident(word) if word == "Action") {
            self.advance();
            if self.at_symbol('?') {
                return Err(
                    self.error_here("`Action?` is not valid; Action parameters cannot be optional")
                );
            }
            return Ok((AmeType::Action, None));
        }
        let ty = self.take_declared_scalar_type("component parameter type")?;
        Ok((ty, None))
    }

    pub(crate) fn take_declared_scalar_type_after_name(
        &mut self,
        type_name: String,
        _context: &str,
    ) -> Result<AmeType, Diagnostic> {
        let optional = if self.at_symbol('?') {
            self.advance();
            true
        } else {
            false
        };
        let ty = self
            .enum_ids
            .get(&type_name)
            .copied()
            .map(AmeType::Enum)
            .or_else(|| {
                self.record_ids
                    .get(&type_name)
                    .copied()
                    .map(AmeType::Record)
            })
            .or_else(|| AmeType::from_name(&type_name))
            .ok_or_else(|| self.error_here(format!("unknown type `{type_name}`")))?;
        if !optional {
            return Ok(ty);
        }
        let scalar = match ty {
            AmeType::Int => ScalarType::Int,
            AmeType::Float => ScalarType::Float,
            AmeType::Bool => ScalarType::Bool,
            AmeType::String => ScalarType::String,
            AmeType::Enum(_) => return Err(self.error_here("enum types cannot be optional yet")),
            _ => return Err(self.error_here("optional types currently require a scalar type")),
        };
        Ok(AmeType::Optional(scalar))
    }

    /// Records a declaration or reference for the language server. The range
    /// uses zero-based UTF-16 positions per the LSP.
    pub(crate) fn record_symbol(
        &mut self,
        name: &str,
        kind: super::SymbolKind,
        token: &Token,
        declaration: bool,
    ) {
        if name.is_empty() {
            return;
        }
        self.symbol_occurrences.push(super::SymbolOccurrence {
            name: name.to_owned(),
            kind,
            range: super::SymbolRange {
                start_line: token.line.saturating_sub(1) as u32,
                start_character: token.utf16_column.saturating_sub(1) as u32,
                end_line: token.line.saturating_sub(1) as u32,
                end_character: token.utf16_column.saturating_sub(1) as u32
                    + name.encode_utf16().count() as u32,
            },
            declaration,
        });
    }

    pub(crate) fn has_later_function(&self, name: &str) -> bool {
        self.tokens[self.cursor..].windows(2).any(|pair| {
            matches!(&pair[0].kind, TokenKind::Ident(keyword) if keyword == "fn")
                && matches!(&pair[1].kind, TokenKind::Ident(candidate) if candidate == name)
        })
    }

    pub(crate) fn new(source_name: String, tokens: Vec<Token>) -> Self {
        Self {
            source_name,
            tokens,
            cursor: 0,
            symbol_occurrences: Vec::new(),
            edition: super::AmeEdition::Legacy,
            inline_actions: HashMap::new(),
            inline_action_lines: HashMap::new(),
            next_inline_action: 0,
            next_tree_source: 0,
            recursion_depth: 0,
            expression_parse_depth: 0,
            visible_types: HashMap::new(),
            constants: HashMap::new(),
            svg_assets: HashMap::new(),
            breakpoints: HashMap::new(),
            host_bindings: HashSet::new(),
            lazy_bindings: HashSet::new(),
            record_fields: HashMap::new(),
            collection_records: HashMap::new(),
            functions: HashMap::new(),
            enum_ids: HashMap::new(),
            record_ids: HashMap::new(),
            enum_names: HashMap::new(),
            enum_variants: HashMap::new(),
            next_enum_id: 0,
            drag_value_actions: HashSet::new(),
            allow_modifier_expressions: false,
            component_slot_allowed: false,
            call_slot_allowed: false,
            shortcut_bindings: HashSet::new(),
            persist_bindings: HashMap::new(),
        }
    }
}
