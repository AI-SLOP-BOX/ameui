use super::*;

fn parse_theme_color(value: &str) -> Option<vello::peniko::Color> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |range| u8::from_str_radix(&hex[range], 16).ok();
    Some(vello::peniko::Color::from_rgb8(
        channel(0..2)?,
        channel(2..4)?,
        channel(4..6)?,
    ))
}

pub(super) fn insert_record_path_types(
    path: &str,
    ty: AmeType,
    records: &HashMap<String, HashMap<String, AmeType>>,
    output: &mut HashMap<String, AmeType>,
) {
    let AmeType::Record(record_id) = ty else {
        return;
    };
    let Some(fields) = records.get(&record_schema_key(record_id)) else {
        return;
    };
    for (field, field_type) in fields {
        let field_path = format!("{path}.{field}");
        output.insert(field_path.clone(), *field_type);
        insert_record_path_types(&field_path, *field_type, records, output);
    }
}

fn insert_record_binding_paths(
    path: &str,
    record_id: u32,
    records: &HashMap<String, HashMap<String, AmeType>>,
    binding_types: &mut HashMap<String, AmeType>,
    bindings: &mut HashSet<String>,
    host_bindings: &mut HashSet<String>,
) {
    let Some(fields) = records.get(&record_schema_key(record_id)) else {
        return;
    };
    for (field, field_type) in fields {
        let field_path = format!("{path}.{field}");
        binding_types.insert(field_path.clone(), *field_type);
        bindings.insert(field_path.clone());
        host_bindings.insert(field_path.clone());
        if let AmeType::Record(nested) = field_type {
            insert_record_binding_paths(
                &field_path,
                *nested,
                records,
                binding_types,
                bindings,
                host_bindings,
            );
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum TokenKind {
    Ident(String),
    Int(i64),
    Float(f64),
    String(String),
    Symbol(char),
    PlusEqual,
    Coalesce,
    Logical(LogicalOp),
    Compare(CompareOp),
    Not,
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    line: usize,
    column: usize,
    utf16_column: usize,
}

struct Lexer<'a> {
    source_name: &'a str,
    source: &'a str,
    bytes: &'a [u8],
    offset: usize,
    line: usize,
    column: usize,
    utf16_column: usize,
}

impl<'a> Lexer<'a> {
    fn new(source_name: &'a str, source: &'a str) -> Self {
        Self {
            source_name,
            source,
            bytes: source.as_bytes(),
            offset: 0,
            line: 1,
            column: 1,
            utf16_column: 1,
        }
    }

    fn lex(mut self) -> Result<Vec<Token>, Diagnostic> {
        let mut tokens = Vec::new();
        while self.offset < self.bytes.len() {
            let byte = self.bytes[self.offset];
            if byte.is_ascii_whitespace() {
                self.advance_byte();
                continue;
            }
            if byte == b'/' && self.peek_byte(1) == Some(b'/') {
                while self.offset < self.bytes.len() && self.bytes[self.offset] != b'\n' {
                    self.advance_byte();
                }
                continue;
            }
            let (line, column, utf16_column) = (self.line, self.column, self.utf16_column);
            let kind = if byte == b'"' {
                TokenKind::String(self.string_literal(line, column)?)
            } else if byte.is_ascii_digit() {
                let start = self.offset;
                let integer = self.integer(line, column)?;
                if self.bytes.get(self.offset) == Some(&b'.')
                    && self
                        .bytes
                        .get(self.offset + 1)
                        .is_some_and(u8::is_ascii_digit)
                {
                    self.advance_byte();
                    while self.offset < self.bytes.len() && self.bytes[self.offset].is_ascii_digit()
                    {
                        self.advance_byte();
                    }
                    let value = self.source[start..self.offset]
                        .parse::<f64>()
                        .map_err(|_| {
                            self.error(line, column, "invalid floating-point literal".to_owned())
                        })?;
                    if !value.is_finite() {
                        return Err(self.error(
                            line,
                            column,
                            "floating-point literal must be finite".to_owned(),
                        ));
                    }
                    TokenKind::Float(value)
                } else {
                    TokenKind::Int(integer)
                }
            } else if byte == b'_' || byte.is_ascii_alphabetic() {
                TokenKind::Ident(self.identifier())
            } else if byte == b'+' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::PlusEqual
            } else if byte == b'?' && self.peek_byte(1) == Some(b'?') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Coalesce
            } else if byte == b'=' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Compare(CompareOp::Equal)
            } else if byte == b'!' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Compare(CompareOp::NotEqual)
            } else if byte == b'<' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Compare(CompareOp::LessEqual)
            } else if byte == b'>' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Compare(CompareOp::GreaterEqual)
            } else if byte == b'<' || byte == b'>' {
                self.advance_byte();
                TokenKind::Compare(if byte == b'<' {
                    CompareOp::Less
                } else {
                    CompareOp::Greater
                })
            } else if (byte == b'&' || byte == b'|') && self.peek_byte(1) == Some(byte) {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Logical(if byte == b'&' {
                    LogicalOp::And
                } else {
                    LogicalOp::Or
                })
            } else if byte == b'!' {
                self.advance_byte();
                TokenKind::Not
            } else if b"{}[]():,=+;.-<>*/%?".contains(&byte) {
                self.advance_byte();
                TokenKind::Symbol(byte as char)
            } else {
                let unexpected = self.source[self.offset..]
                    .chars()
                    .next()
                    .unwrap_or(char::REPLACEMENT_CHARACTER);
                return Err(self.error(
                    line,
                    column,
                    format!("unexpected character `{unexpected}`"),
                ));
            };
            tokens.push(Token {
                kind,
                line,
                column,
                utf16_column,
            });
        }
        tokens.push(Token {
            kind: TokenKind::Eof,
            line: self.line,
            column: self.column,
            utf16_column: self.utf16_column,
        });
        let _ = self.source;
        Ok(tokens)
    }

    fn integer(&mut self, line: usize, column: usize) -> Result<i64, Diagnostic> {
        let start = self.offset;
        while self.offset < self.bytes.len() && self.bytes[self.offset].is_ascii_digit() {
            self.advance_byte();
        }
        self.source[start..self.offset]
            .parse()
            .map_err(|_| self.error(line, column, "integer literal is out of range".to_owned()))
    }

    fn identifier(&mut self) -> String {
        let start = self.offset;
        while self.offset < self.bytes.len()
            && (self.bytes[self.offset] == b'_' || self.bytes[self.offset].is_ascii_alphanumeric())
        {
            self.advance_byte();
        }
        self.source[start..self.offset].to_owned()
    }

    fn string_literal(&mut self, line: usize, column: usize) -> Result<String, Diagnostic> {
        self.advance_byte();
        let mut output = String::new();
        while self.offset < self.bytes.len() {
            let Some(ch) = self.source[self.offset..].chars().next() else {
                return Err(self.error(
                    line,
                    column,
                    "invalid source position while reading a string literal".to_owned(),
                ));
            };
            match ch {
                '"' => {
                    self.advance_char(ch);
                    return Ok(output);
                }
                '\\' => {
                    self.advance_char(ch);
                    let Some(escaped) = self.source[self.offset..].chars().next() else {
                        return Err(self.error(
                            line,
                            column,
                            "unterminated string escape".to_owned(),
                        ));
                    };
                    self.advance_char(escaped);
                    output.push(match escaped {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '"' => '"',
                        '\\' => '\\',
                        _ => {
                            return Err(self.error(
                                line,
                                column,
                                format!("unsupported escape `\\{escaped}`"),
                            ));
                        }
                    });
                }
                '\n' => {
                    return Err(self.error(line, column, "newline in string literal".to_owned()));
                }
                _ => {
                    output.push(ch);
                    self.advance_char(ch);
                }
            }
        }
        Err(self.error(line, column, "unterminated string literal".to_owned()))
    }

    fn peek_byte(&self, distance: usize) -> Option<u8> {
        self.bytes.get(self.offset + distance).copied()
    }

    fn advance_byte(&mut self) {
        let byte = self.bytes[self.offset];
        self.offset += 1;
        if byte == b'\n' {
            self.line += 1;
            self.column = 1;
            self.utf16_column = 1;
        } else {
            self.column += 1;
            self.utf16_column += 1;
        }
    }

    fn advance_char(&mut self, ch: char) {
        self.offset += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.column = 1;
            self.utf16_column = 1;
        } else {
            self.column += 1;
            self.utf16_column += if (ch as u32) > 0xFFFF { 2 } else { 1 };
        }
    }

    fn error(&self, line: usize, column: usize, message: String) -> Diagnostic {
        Diagnostic {
            source: self.source_name.to_owned(),
            line,
            column,
            message,
            related: Vec::new(),
        }
    }
}

fn supports_text_decoration(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::Text(_)
            | Widget::TextExpression(_)
            | Widget::TextSecondary(_)
            | Widget::TextExpressionSecondary(_)
            | Widget::TextAccent(_)
            | Widget::TextExpressionAccent(_)
            | Widget::Title(_)
            | Widget::Caption(_)
    )
}

fn text_role_for_decoration(widget: &Widget) -> Option<crate::view::TextRole> {
    match widget {
        Widget::Title(_) => Some(crate::view::TextRole::Title),
        Widget::Caption(_)
        | Widget::TextSecondary(_)
        | Widget::TextExpressionSecondary(_)
        | Widget::TextSecondarySized(..)
        | Widget::TextExpressionSecondarySized(..) => Some(crate::view::TextRole::Caption),
        Widget::TextAccent(_)
        | Widget::TextExpressionAccent(_)
        | Widget::TextAccentSized(..)
        | Widget::TextExpressionAccentSized(..) => Some(crate::view::TextRole::Accent),
        _ => None,
    }
}

struct Parser {
    source_name: String,
    tokens: Vec<Token>,
    cursor: usize,
    symbol_occurrences: Vec<super::SymbolOccurrence>,
    edition: super::AmeEdition,
    inline_actions: HashMap<String, Vec<ActionStatement>>,
    inline_action_lines: HashMap<String, (usize, usize)>,
    next_inline_action: usize,
    next_tree_source: usize,
    recursion_depth: usize,
    expression_parse_depth: usize,
    visible_types: HashMap<String, AmeType>,
    constants: HashMap<String, Value>,
    host_bindings: HashSet<String>,
    record_fields: HashMap<String, HashMap<String, AmeType>>,
    collection_records: HashMap<String, String>,
    functions: HashMap<String, PureFunction>,
    enum_ids: HashMap<String, u32>,
    record_ids: HashMap<String, u32>,
    enum_names: HashMap<u32, String>,
    enum_variants: HashMap<u32, HashSet<String>>,
    next_enum_id: u32,
    drag_value_actions: HashSet<String>,
    allow_modifier_expressions: bool,
    component_slot_allowed: bool,
    shortcut_bindings: HashSet<String>,
}

impl Parser {
    fn take_control_binding(&mut self, context: &str) -> Result<String, Diagnostic> {
        if matches!(&self.current().kind, TokenKind::Ident(name) if name == "bind") {
            self.advance();
            self.expect_symbol(':')?;
        }
        self.take_path(context)
    }

    fn take_control_action(&mut self, binding: &str, context: &str) -> Result<String, Diagnostic> {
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

    fn take_declared_scalar_type(&mut self, context: &str) -> Result<AmeType, Diagnostic> {
        let type_name = self.take_ident(context)?;
        self.take_declared_scalar_type_after_name(type_name, context)
    }

    fn take_declared_scalar_type_after_name(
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
    fn record_symbol(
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

    fn has_later_function(&self, name: &str) -> bool {
        self.tokens[self.cursor..].windows(2).any(|pair| {
            matches!(&pair[0].kind, TokenKind::Ident(keyword) if keyword == "fn")
                && matches!(&pair[1].kind, TokenKind::Ident(candidate) if candidate == name)
        })
    }

    fn new(source_name: String, tokens: Vec<Token>) -> Self {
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
            host_bindings: HashSet::new(),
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
            shortcut_bindings: HashSet::new(),
        }
    }

    fn parse(mut self, edition: super::AmeEdition) -> Result<AmeRuntime, Diagnostic> {
        self.edition = edition;
        self.expect_keyword("app")?;
        let symbol_token = self.current().clone();
        let app_name = self.take_ident("application name")?;
        self.record_symbol(&app_name, super::SymbolKind::App, &symbol_token, true);
        self.expect_symbol('{')?;
        let mut window = None;
        let mut theme = crate::theme::Theme::light();
        let mut theme_mode = ThemeMode::Light;
        let mut theme_seen = false;
        let mut font_profile = None;
        let mut states = HashMap::new();
        let mut state_types = HashMap::new();
        let mut bindings = HashSet::new();
        let mut binding_types = HashMap::new();
        let mut binding_spans = HashMap::new();
        let mut records = HashMap::new();
        let mut enum_variants = HashMap::new();
        let mut collection_types = HashMap::new();
        let mut view = None;
        let mut components = HashMap::new();
        let mut actions = HashMap::new();
        let mut action_metadata: HashMap<String, super::ActionMetadata> = HashMap::new();
        let mut selection_models: HashMap<String, super::SelectionModel> = HashMap::new();
        let mut accessibility = super::AccessibilityAdaptation::default();
        let mut materials: HashMap<String, super::MaterialSpec> = HashMap::new();
        let mut settings: HashMap<String, super::SettingSpec> = HashMap::new();
        let mut window_snap = super::WindowSnapRules::default();
        let mut workspace_restore = super::WorkspaceRestoreSpec::default();
        let mut shortcut_conflict = super::ShortcutConflictSpec::default();
        let mut host_actions = HashSet::new();
        let mut host_action_types = HashMap::new();
        let mut action_lines = HashMap::new();
        let mut shortcuts: Vec<Shortcut> = Vec::new();
        let mut native_menus: Vec<NativeMenu> = Vec::new();
        let mut translations: HashMap<String, HashMap<String, String>> = HashMap::new();
        let mut translation_locale_binding = None;
        let mut translation_fallback_locale = None;

        while !self.at_symbol('}') {
            let (line, column) = self.location();
            let declaration = self.take_ident("app declaration")?;
            match declaration.as_str() {
                "window" => {
                    if window.is_some() {
                        return Err(self.error_at(line, column, "duplicate `window` block"));
                    }
                    window = Some(self.parse_window()?);
                }
                "theme" => {
                    if theme_seen {
                        return Err(self.error_at(line, column, "duplicate `theme` declaration"));
                    }
                    if self.at_symbol('{') {
                        (theme_mode, theme) = self.parse_theme_block()?;
                    } else {
                        (theme_mode, theme) = match self.take_ident("theme name")?.as_str() {
                            "light" => (ThemeMode::Light, crate::theme::Theme::light()),
                            "dark" => (ThemeMode::Dark, crate::theme::Theme::dark()),
                            name => return Err(self.error_at(line, column, format!("unknown theme `{name}`; expected `light`, `dark`, or a theme block"))),
                        };
                        self.expect_symbol(';')?;
                    }
                    theme_seen = true;
                }
                "fonts" => {
                    if font_profile.is_some() {
                        return Err(self.error_at(line, column, "duplicate `fonts` block"));
                    }
                    font_profile = Some(self.parse_font_profile()?);
                }
                "state" => {
                    let (name, ty, value, item_type) =
                        self.parse_state(super::SymbolKind::State)?;
                    if states.contains_key(&name) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate state `{name}`"),
                        ));
                    }
                    states.insert(name.clone(), value);
                    if let Some(item_type) = item_type {
                        self.collection_records
                            .insert(name.clone(), item_type.clone());
                        collection_types.insert(name.clone(), item_type);
                    }
                    self.visible_types.insert(name.clone(), ty);
                    state_types.insert(name.clone(), ty);
                    insert_record_path_types(
                        &name,
                        ty,
                        &self.record_fields,
                        &mut self.visible_types,
                    );
                    insert_record_path_types(&name, ty, &self.record_fields, &mut state_types);
                }
                "const" => {
                    let (name, ty, value, item_type) =
                        self.parse_state(super::SymbolKind::Constant)?;
                    if item_type.is_some() || ty == AmeType::ListRecord {
                        return Err(self.error_at(
                            line,
                            column,
                            "constants must use scalar or enum types",
                        ));
                    }
                    if states.contains_key(&name) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate state, binding, or constant `{name}`"),
                        ));
                    }
                    self.constants.insert(name.clone(), value.clone());
                    self.visible_types.insert(name.clone(), ty);
                    state_types.insert(name.clone(), ty);
                    states.insert(name, value);
                }
                "bind" => {
                    let (name, ty, value, item_type) =
                        self.parse_state(super::SymbolKind::Binding)?;
                    if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                        return Err(self.error_at(
                            line,
                            column,
                            "binding names beginning with `__ame_binding_update_` are reserved",
                        ));
                    }
                    if states.contains_key(&name) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate state or binding `{name}`"),
                        ));
                    }
                    bindings.insert(name.clone());
                    binding_spans.insert(name.clone(), (line, column));
                    self.host_bindings.insert(name.clone());
                    binding_types.insert(name.clone(), ty);
                    if let Some(item_type) = item_type {
                        self.collection_records
                            .insert(name.clone(), item_type.clone());
                        collection_types.insert(name.clone(), item_type);
                    }
                    self.visible_types.insert(name.clone(), ty);
                    states.insert(name.clone(), value);
                    state_types.insert(name.clone(), ty);
                    insert_record_path_types(
                        &name,
                        ty,
                        &self.record_fields,
                        &mut self.visible_types,
                    );
                    insert_record_path_types(&name, ty, &self.record_fields, &mut state_types);
                    if let AmeType::Record(record_id) = ty {
                        binding_types.insert(name.clone(), ty);
                        bindings.insert(name.clone());
                        insert_record_binding_paths(
                            &name,
                            record_id,
                            &self.record_fields,
                            &mut binding_types,
                            &mut bindings,
                            &mut self.host_bindings,
                        );
                    }
                }
                "record" => {
                    let symbol_token = self.current().clone();
                    let name = self.take_ident("record type name")?;
                    self.record_symbol(&name, super::SymbolKind::Record, &symbol_token, true);
                    if records.contains_key(&name)
                        || self.enum_ids.contains_key(&name)
                        || self.record_ids.contains_key(&name)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate record type `{name}`"),
                        ));
                    }
                    let fields = self.parse_record()?;
                    let id = self.next_enum_id;
                    self.next_enum_id = self
                        .next_enum_id
                        .checked_add(1)
                        .ok_or_else(|| self.error_at(line, column, "too many record types"))?;
                    self.record_ids.insert(name.clone(), id);
                    self.record_fields.insert(name.clone(), fields.clone());
                    self.record_fields
                        .insert(record_schema_key(id), fields.clone());
                    records.insert(name, fields.clone());
                    records.insert(record_schema_key(id), fields);
                }
                "enum" => {
                    let symbol_token = self.current().clone();
                    let name = self.take_ident("enum name")?;
                    self.record_symbol(&name, super::SymbolKind::Enum, &symbol_token, true);
                    if self.enum_ids.contains_key(&name)
                        || records.contains_key(&name)
                        || matches!(name.as_str(), "Int" | "Float" | "Bool" | "String" | "List")
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate type `{name}`"),
                        ));
                    }
                    let id = self.next_enum_id;
                    self.next_enum_id = self
                        .next_enum_id
                        .checked_add(1)
                        .ok_or_else(|| self.error_at(line, column, "too many enum types"))?;
                    let variants = self.parse_enum_variants()?;
                    self.enum_ids.insert(name.clone(), id);
                    self.enum_names.insert(id, name);
                    self.enum_variants.insert(id, variants.clone());
                    enum_variants.insert(id, variants);
                }
                "view" => {
                    if view.is_some() {
                        return Err(self.error_at(line, column, "duplicate `view` block"));
                    }
                    self.expect_symbol('{')?;
                    let root = self.parse_widget()?;
                    self.expect_symbol('}')?;
                    view = Some(root);
                }
                "component" => {
                    let symbol_token = self.current().clone();
                    let name = self.take_ident("component name")?;
                    self.record_symbol(&name, super::SymbolKind::Component, &symbol_token, true);
                    if components.contains_key(&name) || self.functions.contains_key(&name) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate declaration `{name}`; function and component names share one namespace"),
                        ));
                    }
                    components.insert(name, self.parse_component()?);
                }
                "fn" => {
                    let symbol_token = self.current().clone();
                    let name = self.take_ident("function name")?;
                    self.record_symbol(&name, super::SymbolKind::Function, &symbol_token, true);
                    if self.functions.contains_key(&name)
                        || components.contains_key(&name)
                        || name == "Length"
                        || name == "Count"
                        || name.starts_with("__ame_inline_")
                        || name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate or reserved function `{name}`"),
                        ));
                    }
                    let function = self.parse_function()?;
                    self.functions.insert(name, function);
                }
                "command" | "action" => {
                    let symbol_token = self.current().clone();
                    let name = self.take_ident("action name")?;
                    self.record_symbol(&name, super::SymbolKind::Action, &symbol_token, true);
                    if name.starts_with("__ame_inline_")
                        || name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            "action names beginning with an internal `__ame_` prefix are reserved",
                        ));
                    }
                    if actions.contains_key(&name) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate action `{name}`"),
                        ));
                    }
                    action_lines.insert(name.clone(), (line, column));
                    let (meta, stmts) = self.parse_action_declaration(&name)?;
                    let is_file_dialog = meta.as_ref().is_some_and(|metadata| {
                        metadata.file_dialog.is_some()
                            || metadata.file_read.is_some()
                            || metadata.file_write.is_some()
                    });
                    if let Some(m) = meta {
                        if let Some(ref sc) = m.shortcut {
                            // Automatically synthesize shortcut if parseable
                            if let Some(s) = Self::parse_shortcut_spec(sc, &name) {
                                shortcuts.push(s);
                            }
                        }
                        action_metadata.insert(name.clone(), m);
                    }
                    if stmts.is_empty() && !is_file_dialog {
                        host_actions.insert(name.clone());
                    }
                    actions.insert(name, stmts);
                }
                "selection" => {
                    let target_name = self.take_ident("selection target name")?;
                    self.expect_symbol('{')?;
                    let mut model = super::SelectionModel::default();
                    while !self.at_symbol('}') {
                        let key = self.take_ident("selection option")?;
                        self.expect_symbol(':')?;
                        match key.as_str() {
                            "mode" => {
                                let m = self.take_ident("selection mode")?;
                                match m.as_str() {
                                    "single" => model.mode = super::SelectionMode::Single,
                                    "multiple" => model.mode = super::SelectionMode::Multiple,
                                    _ => {
                                        return Err(self.error_here(
                                            "selection mode must be `single` or `multiple`",
                                        ));
                                    }
                                }
                            }
                            "keyboard_nav" => {
                                model.keyboard_nav = self.take_bool("keyboard_nav")?;
                            }
                            "range_key_shift" => {
                                model.range_key_shift = self.take_bool("range_key_shift")?;
                            }
                            "toggle_key_primary" => {
                                model.toggle_key_primary = self.take_bool("toggle_key_primary")?;
                            }
                            _ => {
                                return Err(
                                    self.error_here(format!("unknown selection option `{key}`"))
                                );
                            }
                        }
                        if self.at_symbol(';') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                    selection_models.insert(target_name, model);
                }
                "accessibility" => {
                    self.expect_symbol('{')?;
                    while !self.at_symbol('}') {
                        let key = self.take_ident("accessibility adaptation option")?;
                        self.expect_symbol(':')?;
                        match key.as_str() {
                            "high_contrast" => {
                                accessibility.high_contrast = self.take_bool("high_contrast")?;
                            }
                            "reduced_motion" => {
                                accessibility.reduced_motion = self.take_bool("reduced_motion")?;
                            }
                            other => return Err(self.error_here(format!("unknown accessibility option `{other}`; expected `high_contrast` or `reduced_motion`"))),
                        }
                        if self.at_symbol(';') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                }
                "material" => {
                    let material_name = self.take_ident("material name")?;
                    self.expect_symbol('{')?;
                    let mut spec = super::MaterialSpec::default();
                    while !self.at_symbol('}') {
                        let prop = self.take_ident("material property")?;
                        self.expect_symbol(':')?;
                        match prop.as_str() {
                            "kind" => {
                                let kind_name = self.take_ident("material kind (e.g. liquid_glass, bloom, neumorphic, mesh_gradient)")?;
                                spec.kind = match kind_name.as_str() {
                                    "liquid_glass" | "glass" => super::MaterialKind::LiquidGlass,
                                    "neumorphic" | "soft" => super::MaterialKind::Neumorphic,
                                    "bloom" | "neon" => super::MaterialKind::Bloom,
                                    "mesh_gradient" | "mesh" => super::MaterialKind::MeshGradient,
                                    "iridescent" | "hologram" => super::MaterialKind::Iridescent,
                                    "liquid_shape" | "liquid" => super::MaterialKind::LiquidShape,
                                    "grain" | "noise" => super::MaterialKind::Grain,
                                    "gradient_border" => super::MaterialKind::GradientBorder,
                                    other => super::MaterialKind::Custom(other.to_owned()),
                                };
                            }
                            "blur" => spec.blur = self.take_u32("blur")? as f32,
                            "refraction" => {
                                spec.refraction =
                                    self.take_u32("refraction percent")? as f32 / 100.0
                            }
                            "specular_border" | "border" => {
                                spec.specular_border = self.take_u32("specular_border")? as f32
                            }
                            "iridescence" => {
                                spec.iridescence = self.take_u32("iridescence")? as f32 / 100.0
                            }
                            "intensity" => {
                                spec.intensity = self.take_u32("intensity")? as f32 / 100.0
                            }
                            "radius" => spec.radius = self.take_u32("radius")? as f32,
                            "elevation" => spec.elevation = self.take_u32("elevation")? as f32,
                            "light_angle" => {
                                spec.light_angle = self.take_u32("light_angle")? as f32
                            }
                            "roughness" => {
                                spec.roughness = self.take_u32("roughness")? as f32 / 100.0
                            }
                            "grain_density" | "grain" => {
                                spec.grain_density = self.take_u32("grain_density")? as f32 / 100.0
                            }
                            "border_width" => {
                                spec.border_width = self.take_u32("border_width")? as f32
                            }
                            _ => {
                                return Err(
                                    self.error_here(format!("unknown material property `{prop}`"))
                                );
                            }
                        }
                        if self.at_symbol(';') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                    materials.insert(material_name, spec);
                }
                "setting" => {
                    let key = self.take_ident("setting key")?;
                    self.expect_symbol(':')?;
                    let ty = self.take_declared_scalar_type("setting type")?;
                    let mut label = None;
                    let mut min = None;
                    let mut max = None;
                    let mut default_value = None;

                    if matches!(&self.current().kind, TokenKind::Ident(w) if w == "in") {
                        self.advance();
                        let min_val = self.parse_literal()?;
                        self.expect_symbol('.')?;
                        self.expect_symbol('.')?;
                        let max_val = self.parse_literal()?;
                        min = match min_val {
                            super::Value::Float(f) => Some(f),
                            super::Value::Int(i) => Some(i as f64),
                            _ => None,
                        };
                        max = match max_val {
                            super::Value::Float(f) => Some(f),
                            super::Value::Int(i) => Some(i as f64),
                            _ => None,
                        };
                    }

                    if self.at_symbol('=') {
                        self.advance();
                        default_value = Some(self.parse_literal()?);
                    }

                    if self.at_symbol('{') {
                        self.advance();
                        while !self.at_symbol('}') {
                            let prop = self.take_ident("setting property")?;
                            self.expect_symbol(':')?;
                            match prop.as_str() {
                                "label" => label = Some(self.take_string("setting label")?),
                                _ => {
                                    return Err(self
                                        .error_here(format!("unknown setting property `{prop}`")));
                                }
                            }
                            if self.at_symbol(';') {
                                self.advance();
                            }
                        }
                        self.expect_symbol('}')?;
                    } else if self.at_symbol(';') {
                        self.advance();
                    }

                    settings.insert(
                        key.clone(),
                        super::SettingSpec {
                            key,
                            ty_name: format!("{ty:?}"),
                            label,
                            min,
                            max,
                            default_value,
                        },
                    );
                }
                "window_snap" => {
                    self.expect_symbol('{')?;
                    while !self.at_symbol('}') {
                        let prop = self.take_ident("window_snap property")?;
                        self.expect_symbol(':')?;
                        match prop.as_str() {
                            "snap_to" => {
                                self.expect_symbol('[')?;
                                while !self.at_symbol(']') {
                                    window_snap.snap_to.push(self.take_ident("snap target")?);
                                    if self.at_symbol(',') {
                                        self.advance();
                                    } else {
                                        break;
                                    }
                                }
                                self.expect_symbol(']')?;
                            }
                            "gap" => {
                                window_snap.gap = self.take_u32("snap gap")?;
                            }
                            other => {
                                return Err(self
                                    .error_here(format!("unknown window_snap option `{other}`")));
                            }
                        }
                        if self.at_symbol(';') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                }
                "workspace" => {
                    self.expect_symbol('{')?;
                    while !self.at_symbol('}') {
                        let prop = self.take_ident("workspace property")?;
                        self.expect_symbol(':')?;
                        match prop.as_str() {
                            "persist" => {
                                self.expect_symbol('[')?;
                                while !self.at_symbol(']') {
                                    workspace_restore
                                        .persist_items
                                        .push(self.take_ident("persist item")?);
                                    if self.at_symbol(',') {
                                        self.advance();
                                    } else {
                                        break;
                                    }
                                }
                                self.expect_symbol(']')?;
                            }
                            "restore" => {
                                let restore_trigger =
                                    self.take_ident("restore trigger (e.g. on_launch)")?;
                                workspace_restore.restore_on_launch =
                                    restore_trigger == "on_launch";
                            }
                            other => {
                                return Err(
                                    self.error_here(format!("unknown workspace option `{other}`"))
                                );
                            }
                        }
                        if self.at_symbol(';') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                }
                "shortcut_conflict" => {
                    self.expect_symbol('{')?;
                    while !self.at_symbol('}') {
                        let prop = self.take_ident("shortcut_conflict property")?;
                        self.expect_symbol(':')?;
                        match prop.as_str() {
                            "strategy" => {
                                shortcut_conflict.strategy =
                                    self.take_ident("conflict strategy")?;
                            }
                            "log_conflicts" => {
                                shortcut_conflict.log_conflicts =
                                    self.take_bool("log_conflicts boolean")?;
                            }
                            other => {
                                return Err(self.error_here(format!(
                                    "unknown shortcut_conflict option `{}`",
                                    other
                                )));
                            }
                        }
                        if self.at_symbol(';') {
                            self.advance();
                        }
                    }
                    self.expect_symbol('}')?;
                }
                "shortcut" => {
                    let mut modifiers = ShortcutModifiers::default();
                    loop {
                        if self.at_symbol('+') {
                            self.advance();
                        }
                        let TokenKind::Ident(name) = &self.current().kind else {
                            break;
                        };
                        let slot = match name.as_str() {
                            "Primary" => Some(&mut modifiers.primary),
                            "Shift" => Some(&mut modifiers.shift),
                            "Alt" => Some(&mut modifiers.alt),
                            "Control" => Some(&mut modifiers.control),
                            "Super" => Some(&mut modifiers.super_key),
                            _ => None,
                        };
                        let Some(slot) = slot else { break };
                        if *slot {
                            return Err(
                                self.error_here(format!("duplicate shortcut modifier `{name}`"))
                            );
                        }
                        *slot = true;
                        self.advance();
                    }
                    let key = self.take_string("shortcut key")?;
                    if key.trim().is_empty() || key.len() > 32 {
                        return Err(self.error_here("shortcut key must contain 1 to 32 characters"));
                    }
                    self.expect_keyword("action")?;
                    let action = self.take_ident("shortcut action name")?;
                    self.expect_symbol(';')?;
                    let existing_index = shortcuts.iter().position(|existing| {
                        existing.key.eq_ignore_ascii_case(&key)
                            && existing.modifiers.primary == modifiers.primary
                            && existing.modifiers.shift == modifiers.shift
                            && existing.modifiers.alt == modifiers.alt
                            && existing.modifiers.control == modifiers.control
                            && existing.modifiers.super_key == modifiers.super_key
                    });
                    if let Some(idx) = existing_index {
                        match shortcut_conflict.strategy.as_str() {
                            "last_wins" => {
                                shortcuts[idx] = Shortcut {
                                    key,
                                    modifiers,
                                    action,
                                };
                            }
                            "first_wins" => {
                                // Keep existing
                            }
                            _ => {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "duplicate keyboard shortcut",
                                ));
                            }
                        }
                    } else {
                        shortcuts.push(Shortcut {
                            key,
                            modifiers,
                            action,
                        });
                    }
                }
                "menu" => {
                    let menu = self.parse_native_menu()?;
                    if native_menus
                        .iter()
                        .any(|existing| existing.title == menu.title)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate native menu `{}`", menu.title),
                        ));
                    }
                    native_menus.push(menu);
                }
                "translations" => {
                    if translation_locale_binding.is_some() {
                        return Err(self.error_at(line, column, "duplicate `translations` block"));
                    }
                    self.expect_symbol('(')?;
                    self.expect_keyword("locale")?;
                    self.expect_symbol(':')?;
                    let locale_binding = self.take_ident("locale String binding")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("fallback")?;
                    self.expect_symbol(':')?;
                    let fallback_locale = self.take_string("fallback locale")?;
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    while !self.at_symbol('}') {
                        self.expect_keyword("locale")?;
                        let locale = self.take_string("locale tag")?;
                        if !valid_locale_tag(&locale) {
                            return Err(self.error_here(
                                "locale tags must be 1–64 ASCII letters, digits, or hyphens",
                            ));
                        }
                        if translations.contains_key(&locale) {
                            return Err(self.error_here(format!("duplicate locale `{locale}`")));
                        }
                        self.expect_symbol('{')?;
                        let mut entries = HashMap::new();
                        while !self.at_symbol('}') {
                            let (key_line, key_column) = self.location();
                            let key = self.take_ident("translation key")?;
                            if key.len() > 128 {
                                return Err(self.error_at(
                                    key_line,
                                    key_column,
                                    "translation keys may not exceed 128 bytes",
                                ));
                            }
                            self.expect_symbol(':')?;
                            let value = self.take_string("translated string")?;
                            self.expect_symbol(';')?;
                            if entries.insert(key.clone(), value).is_some() {
                                return Err(self.error_at(
                                    key_line,
                                    key_column,
                                    format!(
                                        "duplicate translation key `{key}` in locale `{locale}`"
                                    ),
                                ));
                            }
                        }
                        self.expect_symbol('}')?;
                        translations.insert(locale, entries);
                    }
                    self.expect_symbol('}')?;
                    if !translations.contains_key(&fallback_locale) {
                        return Err(self.error_here(format!(
                            "fallback locale `{fallback_locale}` is not declared in translations"
                        )));
                    }
                    translation_locale_binding = Some(locale_binding);
                    translation_fallback_locale = Some(fallback_locale);
                }
                _ => {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("unknown app declaration `{declaration}`"),
                    ));
                }
            }
        }
        self.expect_symbol('}')?;
        if self.current().kind != TokenKind::Eof {
            return Err(self.error_here("unexpected content after app declaration"));
        }
        let window = window.ok_or_else(|| self.error_here("missing `window` block"))?;
        let view = view.ok_or_else(|| self.error_here("missing `view` block"))?;

        if let Some(locale_binding) = translation_locale_binding.as_deref()
            && state_types.get(locale_binding) != Some(&AmeType::String)
        {
            return Err(self.error_here(format!(
                "translations locale `{locale_binding}` must name a String state or binding"
            )));
        }

        for template in translations.values().flat_map(|entries| entries.values()) {
            validate_template(template, &state_types)
                .map_err(|error| self.validation_error(error.to_string()))?;
        }
        let fallback_locale = translation_fallback_locale.as_deref();
        let templates = translations
            .values()
            .flat_map(|entries| entries.values().map(String::as_str))
            .chain(
                std::iter::once(&view)
                    .chain(components.values().map(|component| &component.body))
                    .flat_map(widget_templates),
            );
        for template in templates {
            for key in localization_references(template) {
                if translation_locale_binding.is_none() {
                    return Err(self.error_here(format!(
                        "localized template `{key}` requires a `translations` block"
                    )));
                }
                if !fallback_locale
                    .and_then(|locale| translations.get(locale))
                    .is_some_and(|entries| entries.contains_key(key))
                {
                    return Err(self.error_here(format!(
                        "translation key `{key}` is missing from the fallback locale"
                    )));
                }
            }
        }

        for shortcut in &shortcuts {
            if !actions.contains_key(&shortcut.action) {
                return Err(self.error_here(format!(
                    "shortcut refers to unknown action `{}`",
                    shortcut.action
                )));
            }
        }

        let mut native_menu_actions = HashSet::new();
        for menu in &native_menus {
            for item in &menu.items {
                if !actions.contains_key(&item.id) {
                    return Err(self.error_here(format!(
                        "native menu item `{}` refers to unknown action `{}`",
                        item.label, item.id
                    )));
                }
                if !native_menu_actions.insert(item.id.clone()) {
                    return Err(self.error_here(format!(
                        "native menu action id `{}` is used more than once",
                        item.id
                    )));
                }
            }
        }

        for (collection, record_name) in &collection_types {
            let Some(fields) = records.get(record_name) else {
                return Err(self.error_here(format!(
                    "unknown record type `{record_name}` for `{collection}`"
                )));
            };
            if let Some(value) = states.get(collection)
                && !value_matches_type(
                    &AmeType::ListRecord,
                    Some(record_name),
                    value,
                    &records,
                    &enum_variants,
                )
            {
                return Err(self.error_here(format!(
                    "initial value for `{collection}` does not match List<{record_name}>"
                )));
            }
            let _ = fields;
        }
        for (name, ty) in &state_types {
            if let AmeType::Record(record_id) = ty
                && let Some(value) = states.get(name)
                && !value_matches_type(ty, None, value, &records, &enum_variants)
            {
                return Err(self.error_here(format!(
                    "initial value for `{name}` does not match record type #{record_id}"
                )));
            }
        }

        actions.extend(std::mem::take(&mut self.inline_actions));
        action_lines.extend(std::mem::take(&mut self.inline_action_lines));

        let mut action_diagnostics = Vec::new();
        // Actions live in a HashMap for fast lookup at runtime. Validate them in
        // source order so the primary diagnostic stays stable across builds.
        let mut action_names: Vec<_> = actions.keys().collect();
        action_names.sort_by_key(|name| action_lines.get(*name).copied().unwrap_or_default());
        for action_name in action_names {
            let statements = &actions[action_name];
            let mut assignments = Vec::new();
            let mut conditions = Vec::new();
            collect_action_statements(statements, &mut assignments, &mut conditions);
            for condition in conditions {
                match check_expression(condition, &state_types) {
                    Ok(AmeType::Bool) => {}
                    Ok(actual) => {
                        let (line, column) = action_lines[action_name];
                        action_diagnostics.push(self.error_at(
                            line,
                            column,
                            format!("if condition must be Bool, got {}", actual.name()),
                        ));
                    }
                    Err(message) => {
                        let (line, column) = action_lines[action_name];
                        action_diagnostics.push(self.error_at(line, column, message.to_string()));
                    }
                }
            }
            for statement in assignments {
                if self.constants.contains_key(&statement.name) {
                    let (line, column) = action_lines[action_name];
                    action_diagnostics.push(self.error_at(
                        line,
                        column,
                        format!("cannot assign to immutable constant `{}`", statement.name),
                    ));
                    continue;
                }
                let Some(expected) = state_types.get(&statement.name) else {
                    action_diagnostics
                        .push(self.validation_error(format!("unknown state `{}`", statement.name)));
                    continue;
                };
                let actual = match check_expression(&statement.value, &state_types) {
                    Ok(actual) => actual,
                    Err(message) => {
                        let (line, column) = action_lines[action_name];
                        action_diagnostics.push(self.error_at(line, column, message.to_string()));
                        continue;
                    }
                };
                if actual != *expected
                    && !(matches!(expected, AmeType::Optional(_))
                        && is_null_literal(&statement.value))
                    && !matches!(
                        (expected, actual),
                        (AmeType::Optional(ScalarType::Int), AmeType::Int)
                            | (AmeType::Optional(ScalarType::Float), AmeType::Float)
                            | (AmeType::Optional(ScalarType::Bool), AmeType::Bool)
                            | (AmeType::Optional(ScalarType::String), AmeType::String)
                    )
                {
                    let (line, column) = action_lines[action_name];
                    action_diagnostics.push(self.error_at(
                        line,
                        column,
                        format!(
                            "cannot assign {} to {} state `{}`",
                            actual.name(),
                            expected.name(),
                            statement.name
                        ),
                    ));
                }
            }
        }
        if !action_diagnostics.is_empty() {
            let mut primary = action_diagnostics.remove(0);
            primary.related = action_diagnostics;
            return Err(primary);
        }
        if let Err(message) = super::lower::validate_widget(
            &view,
            &state_types,
            &actions,
            &host_actions,
            &mut host_action_types,
            &bindings,
            &components,
            &mut Vec::new(),
            &records,
            &collection_types,
        ) {
            let mut diagnostics = self.collect_widget_diagnostics(
                &view,
                &state_types,
                &actions,
                &host_actions,
                &host_action_types,
                &bindings,
                &components,
                &records,
                &collection_types,
            );
            if diagnostics.is_empty() {
                diagnostics.push(self.validation_error(message));
            }
            if let Some(primary) = diagnostics_into_primary(diagnostics) {
                return Err(primary);
            }
        }
        let mut component_diagnostics = Vec::new();
        // Keep validation order deterministic; otherwise which component error
        // becomes primary can vary with randomized HashMap iteration order.
        let mut component_names: Vec<_> = components.keys().collect();
        component_names.sort();
        for component_name in component_names {
            let component = &components[component_name];
            let mut component_types = state_types.clone();
            for parameter in &component.parameters {
                if component_types
                    .insert(parameter.name.clone(), parameter.ty)
                    .is_some()
                {
                    return Err(self.error_here(format!(
                        "component parameter `{}` shadows app state",
                        parameter.name
                    )));
                }
            }
            if let Err(message) = super::lower::validate_widget(
                &component.body,
                &component_types,
                &actions,
                &host_actions,
                &mut host_action_types,
                &bindings,
                &components,
                &mut Vec::new(),
                &records,
                &collection_types,
            ) {
                let mut diagnostics = self.collect_widget_diagnostics(
                    &component.body,
                    &component_types,
                    &actions,
                    &host_actions,
                    &host_action_types,
                    &bindings,
                    &components,
                    &records,
                    &collection_types,
                );
                if diagnostics.is_empty() {
                    diagnostics.push(self.validation_error(message));
                }
                component_diagnostics.extend(diagnostics);
            }
            if component_diagnostics.len() >= 32 {
                component_diagnostics.truncate(32);
                break;
            }
        }
        if let Some(primary) = diagnostics_into_primary(component_diagnostics) {
            return Err(primary);
        }
        let mut virtual_list_key_fields = HashMap::new();
        super::collect_virtual_list_key_fields(&view, &mut virtual_list_key_fields);
        for component in components.values() {
            super::collect_virtual_list_key_fields(&component.body, &mut virtual_list_key_fields);
        }
        let mut virtual_tree_sources = Vec::new();
        super::collect_virtual_tree_sources(&view, &mut virtual_tree_sources);
        for component in components.values() {
            super::collect_virtual_tree_sources(&component.body, &mut virtual_tree_sources);
        }
        let mut virtual_list_sources: Vec<_> = virtual_list_key_fields.keys().cloned().collect();
        virtual_list_sources.extend(virtual_tree_sources);
        virtual_list_sources.sort();
        virtual_list_sources.dedup();
        let virtual_list_source_indices = virtual_list_sources
            .into_iter()
            .enumerate()
            .map(|(index, source)| (source, index))
            .collect();
        for (collection, key_fields) in &virtual_list_key_fields {
            let Some(Value::List(items)) = states.get(collection) else {
                continue;
            };
            for key_field in key_fields {
                super::validate_virtual_list_keys(items, key_field).map_err(|message| {
                    self.validation_error(format!("binding `{collection}`: {message}"))
                })?;
            }
        }
        let binding_generations = bindings.iter().map(|name| (name.clone(), 0)).collect();
        let default_bindings = bindings
            .iter()
            .filter_map(|name| states.get(name).cloned().map(|value| (name.clone(), value)))
            .collect();
        let validated_virtual_list_generations = virtual_list_key_fields
            .iter()
            .flat_map(|(collection, key_fields)| {
                key_fields
                    .iter()
                    .map(move |key_field| ((collection.clone(), key_field.clone()), 0))
            })
            .collect();
        Ok(AmeRuntime {
            app_name,
            window,
            edition,
            theme,
            font_profile,
            theme_mode,
            states,
            state_types,
            bindings,
            default_bindings,
            shortcut_bindings: self.shortcut_bindings,
            view,
            components,
            binding_types,
            records,
            enum_variants,
            enum_names: self.enum_names,
            record_names: self
                .record_ids
                .iter()
                .map(|(name, id)| (*id, name.clone()))
                .collect(),
            collection_types,
            actions,
            command_history: super::CommandHistory::new(100),
            action_metadata,
            app_event_sender: None,
            selection_models,
            accessibility_adaptation: accessibility,
            materials,
            settings,
            window_snap,
            workspace_restore,
            shortcut_conflict,
            shortcuts,
            native_menus,
            translations,
            translation_locale_binding,
            translation_fallback_locale,
            host_actions,
            host_action_types,
            drag_value_actions: self.drag_value_actions,
            current_modifiers: crate::event::KeyModifiers::default(),
            pending_actions: Vec::new(),
            pending_shortcut_capture: None,
            virtual_list_ranges: HashMap::new(),
            cached_view_tree: std::cell::RefCell::new(None),
            view_binding_dependencies: std::cell::RefCell::new(HashSet::new()),
            virtual_list_key_fields,
            binding_generations,
            validated_virtual_list_generations,
            binding_spans,
            tree_visibility_cache: std::cell::RefCell::new(HashMap::new()),
            foreach_selection_cache: std::cell::RefCell::new(HashMap::new()),
            virtual_list_source_indices,
            frame_metrics_output: false,
            layout_inspector_output: false,
            symbols: std::mem::take(&mut self.symbol_occurrences),
            task_manager: None,
            task_status_bindings: HashMap::new(),
            task_result_bindings: HashMap::new(),
            source: self.source_name,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_widget_diagnostics(
        &self,
        widget: &Widget,
        state_types: &HashMap<String, AmeType>,
        actions: &HashMap<String, Vec<ActionStatement>>,
        host_actions: &HashSet<String>,
        host_action_types: &HashMap<String, AmeType>,
        bindings: &HashSet<String>,
        components: &HashMap<String, Component>,
        records: &HashMap<String, HashMap<String, AmeType>>,
        collection_types: &HashMap<String, String>,
    ) -> Vec<Diagnostic> {
        const MAX_DIAGNOSTICS: usize = 32;
        let mut local_host_types = host_action_types.clone();
        let result = super::lower::validate_widget(
            widget,
            state_types,
            actions,
            host_actions,
            &mut local_host_types,
            bindings,
            components,
            &mut Vec::new(),
            records,
            collection_types,
        );
        let Err(message) = result else {
            return Vec::new();
        };

        let mut nested = Vec::new();
        match widget {
            Widget::ForEach {
                collection,
                item_name,
                body,
                ..
            }
            | Widget::VirtualList {
                collection,
                item_name,
                body,
                ..
            } => {
                if let Some(fields) = collection_types
                    .get(collection)
                    .and_then(|record_name| records.get(record_name))
                {
                    let mut item_types = state_types.clone();
                    item_types.insert(item_name.clone(), AmeType::ListRecord);
                    for (field, ty) in fields {
                        item_types.insert(format!("{item_name}.{field}"), *ty);
                    }
                    nested.extend(self.collect_widget_diagnostics(
                        body,
                        &item_types,
                        actions,
                        host_actions,
                        host_action_types,
                        bindings,
                        components,
                        records,
                        collection_types,
                    ));
                }
            }
            _ => {}
        }
        for child in validation_children(widget) {
            nested.extend(self.collect_widget_diagnostics(
                child,
                state_types,
                actions,
                host_actions,
                host_action_types,
                bindings,
                components,
                records,
                collection_types,
            ));
            if nested.len() >= MAX_DIAGNOSTICS {
                nested.truncate(MAX_DIAGNOSTICS);
                break;
            }
        }

        // A container normally returns its first child's error. When that
        // same error is found below, report the leaf errors once; retain a
        // distinct container error (for example invalid dimensions) too.
        if nested.is_empty()
            || !nested
                .iter()
                .any(|diagnostic| diagnostic.message == message)
        {
            nested.insert(0, self.validation_error(message));
        }
        nested.truncate(MAX_DIAGNOSTICS);
        nested
    }

    fn parse_font_profile(&mut self) -> Result<crate::font::FontProfile, Diagnostic> {
        self.expect_symbol('{')?;
        let mut profile = crate::font::FontProfile::default();
        let mut seen = HashSet::new();
        while !self.at_symbol('}') {
            let (line, column) = self.location();
            let key = self
                .take_ident("font script or `default`")?
                .to_ascii_lowercase();
            if !seen.insert(key.clone()) {
                return Err(self.error_at(
                    line,
                    column,
                    format!("duplicate font profile entry `{key}`"),
                ));
            }
            self.expect_symbol(':')?;
            let family = self.take_string("font family")?;
            if family.trim().is_empty()
                || family.len() > 128
                || family.chars().any(char::is_control)
            {
                return Err(self.error_at(
                    line,
                    column,
                    "font family must be a non-empty name of at most 128 bytes",
                ));
            }
            if key == "default" {
                profile.default_family = Some(family);
                self.expect_symbol(';')?;
                continue;
            }
            let script = match key.as_str() {
                "latin" => crate::font::FontScript::Latin,
                "japanese" | "ja" => crate::font::FontScript::Japanese,
                "chinese" | "han" | "zh" => crate::font::FontScript::Chinese,
                "korean" | "ko" => crate::font::FontScript::Korean,
                "arabic" | "ar" => crate::font::FontScript::Arabic,
                "hebrew" | "he" => crate::font::FontScript::Hebrew,
                "cyrillic" => crate::font::FontScript::Cyrillic,
                "greek" => crate::font::FontScript::Greek,
                "devanagari" => crate::font::FontScript::Devanagari,
                "thai" => crate::font::FontScript::Thai,
                _ => {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("unknown font script `{key}`"),
                    ));
                }
            };
            if profile.scripts.contains_key(&script) {
                return Err(self.error_at(
                    line,
                    column,
                    format!("font script `{key}` is configured more than once"),
                ));
            }
            let height_per_mille = if self.at_symbol(';') {
                1000
            } else {
                self.expect_keyword("height")?;
                self.expect_symbol(':')?;
                let ratio = self.take_f64("font height ratio")?;
                if !(0.5..=2.0).contains(&ratio) {
                    return Err(self.error_at(
                        line,
                        column,
                        "font height ratio must be between 0.5 and 2.0",
                    ));
                }
                (ratio * 1000.0).round() as u16
            };
            self.expect_symbol(';')?;
            profile.scripts.insert(
                script,
                crate::font::FontFaceSpec {
                    family,
                    height_per_mille,
                },
            );
        }
        self.expect_symbol('}')?;
        Ok(profile)
    }

    fn parse_theme_block(&mut self) -> Result<(ThemeMode, crate::theme::Theme), Diagnostic> {
        enum Override {
            Number(String, f64),
            Color(String, String),
            Density(crate::theme::UiDensity),
        }

        self.expect_symbol('{')?;
        let mut dark = false;
        let mut mode_seen = false;
        let mut seen = HashSet::new();
        let mut overrides = Vec::new();
        while !self.at_symbol('}') {
            let (line, column) = self.location();
            let field = self.take_ident("theme token")?;
            if !seen.insert(field.clone()) {
                return Err(self.error_at(
                    line,
                    column,
                    format!("duplicate theme token `{field}`"),
                ));
            }
            self.expect_symbol(':')?;
            match field.as_str() {
                "mode" => {
                    mode_seen = true;
                    dark = match self.take_ident("theme mode")?.as_str() {
                        "light" => false,
                        "dark" => true,
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown theme mode `{other}`; expected light or dark"),
                            ));
                        }
                    };
                }
                "panel_radius" | "control_radius" | "input_radius" | "panel_padding_x"
                | "panel_padding_y" | "body_font_size" | "title_font_size"
                | "caption_font_size" => {
                    overrides.push(Override::Number(field, self.take_f64("theme number")?));
                }
                "density" => {
                    let density = match self.take_ident("theme density")?.as_str() {
                        "compact" => crate::theme::UiDensity::Compact,
                        "standard" => crate::theme::UiDensity::Standard,
                        "comfortable" => crate::theme::UiDensity::Comfortable,
                        other => {
                            return Err(self.error_here(format!(
                                "unknown theme density `{other}`; expected compact, standard, or comfortable"
                            )));
                        }
                    };
                    overrides.push(Override::Density(density));
                }
                "background" | "surface" | "surface_border" | "text" | "secondary_text"
                | "placeholder_text" | "input_background" | "input_border" | "accent" => {
                    overrides.push(Override::Color(
                        field,
                        self.take_string("#RRGGBB theme color")?,
                    ));
                }
                _ => {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("unknown theme token `{field}`"),
                    ));
                }
            }
            self.expect_symbol(';')?;
        }
        self.expect_symbol('}')?;

        let mut theme = if mode_seen && dark {
            crate::theme::Theme::dark()
        } else {
            crate::theme::Theme::light()
        };
        for override_value in overrides {
            match override_value {
                Override::Density(density) => theme = theme.with_density(density),
                Override::Number(field, value) => {
                    let (minimum, maximum) = match field.as_str() {
                        "panel_radius" | "control_radius" | "input_radius" => (0.0, 32.0),
                        "panel_padding_x" | "panel_padding_y" => (0.0, 128.0),
                        "title_font_size" => (8.0, 72.0),
                        "body_font_size" | "caption_font_size" => (8.0, 32.0),
                        _ => unreachable!("all theme numeric tokens were classified"),
                    };
                    if !(minimum..=maximum).contains(&value) {
                        return Err(self.error_here(format!(
                            "theme token `{field}` must be between {minimum} and {maximum}"
                        )));
                    }
                    match field.as_str() {
                        "panel_radius" => theme.panel_radius = value,
                        "control_radius" => theme.control_radius = value,
                        "input_radius" => theme.input_radius = value,
                        "panel_padding_x" => theme.panel_padding_x = value,
                        "panel_padding_y" => theme.panel_padding_y = value,
                        "body_font_size" => theme.body_font_size = value as f32,
                        "title_font_size" => theme.title_font_size = value as f32,
                        "caption_font_size" => theme.caption_font_size = value as f32,
                        _ => unreachable!("theme number field was validated while parsing"),
                    }
                }
                Override::Color(field, value) => {
                    let color = parse_theme_color(&value).ok_or_else(|| {
                        self.error_here(format!("theme color `{field}` must be a #RRGGBB string"))
                    })?;
                    match field.as_str() {
                        "background" => theme.background = color,
                        "surface" => theme.surface = color,
                        "surface_border" => theme.surface_border = color,
                        "text" => theme.text = color,
                        "secondary_text" => theme.secondary_text = color,
                        "placeholder_text" => theme.placeholder_text = color,
                        "input_background" => theme.input_background = color,
                        "input_border" => theme.input_border = color,
                        // Derive hover/pressed/focus colors from the accent instead
                        // of leaving related semantic tokens inconsistent.
                        "accent" => theme = theme.with_accent(color),
                        _ => unreachable!("theme color field was validated while parsing"),
                    }
                }
            }
        }
        Ok((
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            theme,
        ))
    }

    /// Shared parser for Padding blocks and `.padding(...)` so both forms have
    /// identical shorthand, axis defaults, duplicate checks, and diagnostics.
    fn parse_padding_values(&mut self) -> Result<(u32, u32), Diagnostic> {
        let first = self.current().clone();
        let named = matches!(first.kind, TokenKind::Ident(_))
            && self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|token| token.kind == TokenKind::Symbol(':'));
        if !named {
            let amount = self.take_u32("padding amount")?;
            return Ok((amount, amount));
        }

        let mut horizontal = None;
        let mut vertical = None;
        while !self.at_symbol(')') {
            let (line, column) = self.location();
            let axis = self.take_ident("padding axis")?;
            self.expect_symbol(':')?;
            let value = self.take_u32("padding")?;
            let slot = match axis.as_str() {
                "horizontal" => &mut horizontal,
                "vertical" => &mut vertical,
                _ => {
                    return Err(self.error_at(
                        line,
                        column,
                        "Padding accepts `horizontal` and `vertical`",
                    ));
                }
            };
            if slot.replace(value).is_some() {
                return Err(self.error_at(
                    line,
                    column,
                    format!("duplicate Padding axis `{axis}`"),
                ));
            }
            if !self.at_symbol(')') {
                self.expect_symbol(',')?;
            }
        }
        Ok((horizontal.unwrap_or(0), vertical.unwrap_or(0)))
    }

    fn parse_window(&mut self) -> Result<WindowConfig, Diagnostic> {
        self.expect_symbol('{')?;
        let mut title = None;
        let mut size = None;
        let mut min_size = None;
        let mut titlebar_hidden = None;
        let mut transparent = None;
        let mut always_on_top = None;
        while !self.at_symbol('}') {
            let (line, column) = self.location();
            let field = self.take_ident("window setting")?;
            self.expect_symbol(':')?;
            match field.as_str() {
                "title" if title.is_none() => title = Some(self.take_string("window title")?),
                "size" if size.is_none() => {
                    size = Some((
                        self.take_u32("window width")?,
                        self.take_u32_after_comma("window height")?,
                    ))
                }
                "min_size" if min_size.is_none() => {
                    min_size = Some((
                        self.take_u32("minimum width")?,
                        self.take_u32_after_comma("minimum height")?,
                    ))
                }
                "titlebar" if titlebar_hidden.is_none() => {
                    titlebar_hidden = Some(match self.take_ident("titlebar mode")?.as_str() {
                        "hidden" => true,
                        "visible" => false,
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                "titlebar must be `visible` or `hidden`",
                            ));
                        }
                    });
                }
                "transparent" if transparent.is_none() => {
                    transparent = Some(self.take_bool("transparent")?);
                }
                "always_on_top" if always_on_top.is_none() => {
                    always_on_top = Some(self.take_bool("always_on_top")?);
                }
                "title" | "size" | "min_size" | "titlebar" | "transparent" | "always_on_top" => {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("duplicate window setting `{field}`"),
                    ));
                }
                _ => {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("unknown window setting `{field}`"),
                    ));
                }
            }
        }
        self.expect_symbol('}')?;
        let title = title.ok_or_else(|| self.error_here("window requires `title`"))?;
        let (width, height) = size.ok_or_else(|| self.error_here("window requires `size`"))?;
        let (min_width, min_height) =
            min_size.ok_or_else(|| self.error_here("window requires `min_size`"))?;
        if width == 0 || height == 0 || min_width == 0 || min_height == 0 {
            return Err(self.error_here("window sizes must be positive"));
        }
        if width < min_width || height < min_height {
            return Err(self.error_here("initial window size must be at least min_size"));
        }
        if [width, height, min_width, min_height]
            .into_iter()
            .any(|value| value > 16_384)
        {
            return Err(
                self.error_here("desktop window dimensions may not exceed 16384 logical pixels")
            );
        }
        Ok(WindowConfig {
            title,
            width: f64::from(width),
            height: f64::from(height),
            min_width: f64::from(min_width),
            min_height: f64::from(min_height),
            titlebar_hidden: titlebar_hidden.unwrap_or(false),
            transparent: transparent.unwrap_or(false),
            always_on_top: always_on_top.unwrap_or(false),
        })
    }

    fn parse_native_menu(&mut self) -> Result<NativeMenu, Diagnostic> {
        let title = self.take_string("native menu title")?;
        if title.trim().is_empty() || title.chars().count() > 64 {
            return Err(self.error_here("native menu titles must contain 1–64 characters"));
        }
        self.expect_symbol('{')?;
        let mut items = Vec::new();
        let mut action_ids = HashSet::new();
        while !self.at_symbol('}') {
            let (line, column) = self.location();
            self.expect_keyword("item")?;
            let label = self.take_string("native menu item label")?;
            if label.trim().is_empty() || label.chars().count() > 256 {
                return Err(self.error_at(
                    line,
                    column,
                    "native menu labels must contain 1–256 characters",
                ));
            }
            self.expect_keyword("action")?;
            let action_id = self.take_ident("native menu action name")?;
            self.expect_symbol(';')?;
            if !action_ids.insert(action_id.clone()) {
                return Err(self.error_at(
                    line,
                    column,
                    format!("duplicate native menu action `{action_id}`"),
                ));
            }
            items.push(NativeMenuItem::new(action_id, label));
            if items.len() > 64 {
                return Err(self.error_at(line, column, "native menus support at most 64 items"));
            }
        }
        self.expect_symbol('}')?;
        if items.is_empty() {
            return Err(self.error_here("native menu groups must contain at least one item"));
        }
        Ok(NativeMenu::new(title, items))
    }

    fn parse_state(
        &mut self,
        symbol_kind: super::SymbolKind,
    ) -> Result<(String, AmeType, Value, Option<String>), Diagnostic> {
        let symbol_token = self.current().clone();
        let name = self.take_ident("state name")?;
        self.record_symbol(&name, symbol_kind, &symbol_token, true);
        let (declared_type, item_type) = if self.at_symbol(':') {
            self.advance();
            let type_name = self.take_ident("state type")?;
            if type_name == "List" {
                self.expect_type_angle(CompareOp::Less)?;
                let item_type = self.take_ident("list record type")?;
                self.expect_type_angle(CompareOp::Greater)?;
                (Some(AmeType::ListRecord), Some(item_type))
            } else {
                let optional = if self.at_symbol('?') {
                    self.advance();
                    true
                } else {
                    false
                };
                let parsed = self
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
                    .ok_or_else(|| self.error_here(format!("unknown state type `{type_name}`")))?;
                let parsed = if optional {
                    let scalar = match parsed {
                        AmeType::Int => ScalarType::Int,
                        AmeType::Float => ScalarType::Float,
                        AmeType::Bool => ScalarType::Bool,
                        AmeType::String => ScalarType::String,
                        AmeType::Enum(_) => {
                            return Err(self.error_here("enum types cannot be optional yet"));
                        }
                        _ => {
                            return Err(
                                self.error_here("optional types currently require a scalar type")
                            );
                        }
                    };
                    AmeType::Optional(scalar)
                } else {
                    parsed
                };
                (Some(parsed), None)
            }
        } else {
            (None, None)
        };
        self.expect_symbol('=')?;
        let mut value = if let Some(AmeType::Enum(enum_id)) = declared_type {
            self.parse_enum_literal(enum_id)?
        } else {
            self.parse_literal()?
        };
        let ty = match declared_type {
            Some(ty) => ty,
            None => AmeType::from_value(&value).ok_or_else(|| {
                self.error_here(
                    "a `null` initializer needs an explicit optional type, such as `String?`",
                )
            })?,
        };
        if matches!(ty, AmeType::Optional(_)) {
            value = optionalize(ty, value);
        }
        if !matches!(
            (&ty, &value),
            (AmeType::Int, Value::Int(_))
                | (AmeType::Float, Value::Float(_))
                | (AmeType::Bool, Value::Bool(_))
                | (AmeType::String, Value::String(_))
                | (AmeType::Enum(_), Value::String(_))
                | (AmeType::Record(_), Value::Record(_))
                | (AmeType::Optional(_), Value::Optional(_))
                | (AmeType::ListRecord, Value::List(_))
        ) {
            return Err(self.error_here(format!(
                "state `{name}` has type {}, but its initial value is {}",
                ty.name(),
                value.type_name()
            )));
        }
        if ty == AmeType::ListRecord && item_type.is_none() {
            return Err(self.error_here(format!(
                "list state `{name}` requires an explicit List<Record> type"
            )));
        }
        self.expect_symbol(';')?;
        Ok((name, ty, value, item_type))
    }

    fn parse_record(&mut self) -> Result<HashMap<String, AmeType>, Diagnostic> {
        self.expect_symbol('{')?;
        let mut fields = HashMap::new();
        while !self.at_symbol('}') {
            let (line, column) = self.location();
            let name = self.take_ident("record field name")?;
            if fields.contains_key(&name) {
                return Err(self.error_at(
                    line,
                    column,
                    format!("duplicate record field `{name}`"),
                ));
            }
            self.expect_symbol(':')?;
            let type_name = self.take_ident("record field type")?;
            let ty = self.take_declared_scalar_type_after_name(type_name, "record field type")?;
            self.expect_symbol(';')?;
            fields.insert(name, ty);
        }
        self.expect_symbol('}')?;
        if fields.is_empty() {
            return Err(self.error_here("record types must declare at least one field"));
        }
        Ok(fields)
    }

    fn parse_enum_variants(&mut self) -> Result<HashSet<String>, Diagnostic> {
        self.expect_symbol('{')?;
        let mut variants = HashSet::new();
        while !self.at_symbol('}') {
            let (line, column) = self.location();
            let variant = self.take_ident("enum case")?;
            if matches!(variant.as_str(), "true" | "false" | "null") {
                return Err(self.error_at(
                    line,
                    column,
                    format!("`{variant}` is reserved and cannot be an enum case"),
                ));
            }
            if !variants.insert(variant.clone()) {
                return Err(self.error_at(
                    line,
                    column,
                    format!("duplicate enum case `{variant}`"),
                ));
            }
            if self.at_symbol(',') {
                self.advance();
            } else if !self.at_symbol('}') {
                return Err(self.error_here("expected `,` or `}` after enum case"));
            }
        }
        self.expect_symbol('}')?;
        if variants.is_empty() {
            return Err(self.error_here("an enum must declare at least one case"));
        }
        if self.at_symbol(';') {
            self.advance();
        }
        Ok(variants)
    }

    fn parse_enum_literal(&mut self, enum_id: u32) -> Result<Value, Diagnostic> {
        let (line, column) = self.location();
        let type_name = self.take_ident("enum type name")?;
        if self.enum_ids.get(&type_name).copied() != Some(enum_id) {
            return Err(self.error_at(
                line,
                column,
                format!(
                    "expected enum type `{}`",
                    self.enum_names
                        .get(&enum_id)
                        .map(String::as_str)
                        .unwrap_or("<unknown>")
                ),
            ));
        }
        self.expect_symbol('.')?;
        let case = self.take_ident("enum case")?;
        if !self
            .enum_variants
            .get(&enum_id)
            .is_some_and(|variants| variants.contains(&case))
        {
            return Err(self.error_at(
                line,
                column,
                format!("unknown case `{case}` for enum `{type_name}`"),
            ));
        }
        Ok(Value::String(case))
    }

    fn parse_shortcut_spec(spec: &str, action_name: &str) -> Option<super::Shortcut> {
        let parts: Vec<&str> = spec.split_whitespace().collect();
        if parts.is_empty() {
            return None;
        }
        let mut modifiers = super::ShortcutModifiers::default();
        let key_str = parts.last()?.trim_matches('"');
        for part in &parts[..parts.len() - 1] {
            match part.to_ascii_lowercase().as_str() {
                "primary" | "cmd" | "ctrl_or_cmd" => modifiers.primary = true,
                "shift" => modifiers.shift = true,
                "alt" | "opt" | "option" => modifiers.alt = true,
                "control" | "ctrl" => modifiers.control = true,
                "super" | "win" | "command" => modifiers.super_key = true,
                _ => {}
            }
        }
        Some(super::Shortcut {
            key: key_str.to_string(),
            modifiers,
            action: action_name.to_string(),
        })
    }

    fn parse_action_declaration(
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

        self.allow_modifier_expressions = true;
        let prev = self.allow_modifier_expressions;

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
                Some(AmeType::String) => {}
                _ => {
                    return Err(self.error_here(format!(
                        "file_read path `{}` must have type String",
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
                (&spec.path, "path", "String"),
                (&spec.from, "source", "String or String?"),
            ] {
                match self.visible_types.get(binding) {
                    Some(AmeType::String) => {}
                    Some(AmeType::Optional(ScalarType::String)) if label == "source" => {}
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

    fn parse_action_body_after_open(&mut self) -> Result<Vec<ActionStatement>, Diagnostic> {
        let previous = self.allow_modifier_expressions;
        self.allow_modifier_expressions = true;
        let mut statements = Vec::new();
        let result = (|| {
            while !self.at_symbol('}') {
                statements.push(self.parse_action_statement()?);
            }
            self.expect_symbol('}')?;
            Ok(statements)
        })();
        self.allow_modifier_expressions = previous;
        result
    }

    fn parse_action_statement(&mut self) -> Result<ActionStatement, Diagnostic> {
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

    fn parse_if_action_statement(&mut self) -> Result<ActionStatement, Diagnostic> {
        self.expect_keyword("if")?;
        let condition = self.parse_expression()?;
        let then_branch = self.parse_action_statement_block()?;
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
        Ok(ActionStatement::If {
            condition,
            then_branch,
            else_branch,
        })
    }

    fn parse_action_statement_block(&mut self) -> Result<Vec<ActionStatement>, Diagnostic> {
        self.expect_symbol('{')?;
        let mut statements = Vec::new();
        while !self.at_symbol('}') {
            statements.push(self.parse_action_statement()?);
        }
        self.expect_symbol('}')?;
        Ok(statements)
    }

    fn parse_assignment(&mut self) -> Result<Assignment, Diagnostic> {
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
        self.expect_symbol(';')?;
        Ok(Assignment { name, value })
    }

    fn parse_component(&mut self) -> Result<Component, Diagnostic> {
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
                let ty = self.take_declared_scalar_type("component parameter type")?;
                parameters.push(ComponentParameter { name, ty });
                if !self.at_symbol(',') {
                    break;
                }
                self.advance();
            }
        }
        self.expect_symbol(')')?;
        let previous_types = std::mem::take(&mut self.visible_types);
        self.visible_types = previous_types.clone();
        for parameter in &parameters {
            self.visible_types
                .insert(parameter.name.clone(), parameter.ty);
        }
        self.expect_symbol('{')?;
        let previous_slot_allowed = std::mem::replace(&mut self.component_slot_allowed, true);
        let parsed_children = self.parse_widget_block_children_after_open();
        self.component_slot_allowed = previous_slot_allowed;
        self.visible_types = previous_types;
        let children = parsed_children?;
        let body = Widget::Stack {
            axis: StackAxis::Vertical,
            spacing: 0,
            align_items: None,
            children,
        };
        let slot_count = count_slots(&body);
        if slot_count > 1 {
            return Err(self.error_here("a component may declare only one default `slot`"));
        }
        Ok(Component {
            parameters,
            has_children_slot: slot_count == 1,
            body,
        })
    }

    fn parse_function(&mut self) -> Result<PureFunction, Diagnostic> {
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
                parameters.push(ComponentParameter { name, ty });
                if !self.at_symbol(',') {
                    break;
                }
                self.advance();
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

    fn parse_widget(&mut self) -> Result<Widget, Diagnostic> {
        const MAX_PARSE_DEPTH: usize = 128;
        if self.recursion_depth >= MAX_PARSE_DEPTH {
            return Err(self.error_here("parser nesting exceeds the 128-level limit"));
        }
        self.recursion_depth += 1;
        let result = self.parse_widget_inner();
        self.recursion_depth -= 1;
        result
    }

    fn parse_widget_inner(&mut self) -> Result<Widget, Diagnostic> {
        let mut widget = self.parse_widget_primary()?;
        while self.at_symbol('.') {
            let (line, column) = self.location();
            self.advance();
            let modifier = self.take_ident("modifier name")?;
            if modifier == "context_menu" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut items: Vec<(String, String)> = Vec::new();
                while !self.at_symbol('}') {
                    let (item_line, item_column) = self.location();
                    self.expect_keyword("Item")?;
                    self.expect_symbol('(')?;
                    let label = self.take_string("context menu item label")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("context menu action")?;
                    self.expect_symbol(')')?;
                    if label.trim().is_empty() || label.chars().count() > 256 {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            "context menu labels must contain 1–256 characters",
                        ));
                    }
                    if items.iter().any(|(_, existing)| existing == &action) {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            format!("duplicate context menu action `{action}`"),
                        ));
                    }
                    items.push((label, action));
                    if items.len() > 64 {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            "context menus support at most 64 items",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if items.is_empty() {
                    return Err(self.error_here("context_menu requires at least one Item"));
                }
                widget = Widget::ContextMenu {
                    items,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "dialog" {
                self.expect_symbol('(')?;
                let open = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("dialog dismissal action")?;
                self.expect_symbol(')')?;
                let content = self.parse_widget_block()?;
                widget = Widget::Dialog {
                    open,
                    action,
                    base: Box::new(widget),
                    content: Box::new(content),
                };
                continue;
            }
            if modifier == "tooltip" {
                self.expect_symbol('(')?;
                let text = self.take_string("tooltip text")?;
                let mut shortcut = None;
                let mut delay_ms = None;
                while self.at_symbol(',') {
                    self.advance();
                    let key = self.take_ident("tooltip option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "shortcut" => {
                            shortcut = Some(self.take_string("tooltip shortcut")?);
                        }
                        "delay" | "delay_ms" => {
                            delay_ms = Some(self.take_u32("tooltip delay in milliseconds")?);
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown tooltip option `{other}`; expected `shortcut` or `delay`"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if text.trim().is_empty() || text.chars().count() > 512 {
                    return Err(self.error_at(
                        line,
                        column,
                        "tooltip text must contain 1–512 characters",
                    ));
                }
                match &mut widget {
                    Widget::Button { tooltip, .. } if tooltip.is_none() => {
                        *tooltip = Some(text);
                    }
                    Widget::Button { .. } => {
                        return Err(self.error_at(line, column, "button tooltip is repeated"));
                    }
                    other => {
                        *other = Widget::Tooltip {
                            text,
                            shortcut,
                            delay_ms,
                            child: Box::new(other.clone()),
                        };
                    }
                }
                continue;
            }
            if modifier == "animate" {
                self.expect_symbol('(')?;
                self.expect_keyword("duration_ms")?;
                self.expect_symbol(':')?;
                let duration_ms = self.take_u32("animation duration in milliseconds")?;
                if !(1..=10_000).contains(&duration_ms) {
                    return Err(self.error_here("animation duration must be 1–10,000 ms"));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("easing")?;
                self.expect_symbol(':')?;
                let (easing_line, easing_column) = self.location();
                let easing = match self.take_ident("animation easing")?.as_str() {
                    "linear" => Easing::Linear,
                    "ease_in" => Easing::EaseIn,
                    "ease_out" => Easing::EaseOut,
                    "ease_in_out" => Easing::EaseInOut,
                    "ease_in_out_cubic" => Easing::EaseInOutCubic,
                    "ease_out_cubic" => Easing::EaseOutCubic,
                    "ease_out_back" => Easing::EaseOutBack,
                    _ => {
                        return Err(self.error_at(
                            easing_line,
                            easing_column,
                            "easing must be linear, ease_in, ease_out, ease_in_out, ease_in_out_cubic, ease_out_cubic, or ease_out_back",
                        ));
                    }
                };
                self.expect_symbol(')')?;
                match &mut widget {
                    Widget::SplitPane { animation, .. } if animation.is_none() => {
                        *animation = Some(AnimationSpec::new(duration_ms, easing));
                    }
                    Widget::SplitPane { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Opacity { animation, .. } if animation.is_none() => {
                        *animation = Some(AnimationSpec::new(duration_ms, easing));
                    }
                    Widget::Opacity { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Scale { animation, .. } if animation.is_none() => {
                        *animation = Some(AnimationSpec::new(duration_ms, easing));
                    }
                    Widget::Scale { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Frame { animation, .. } if animation.is_none() => {
                        *animation = Some(AnimationSpec::new(duration_ms, easing));
                    }
                    Widget::Frame { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    _ => {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.animate(...)` currently applies to SplitPane, opacity, scale, or frame",
                        ));
                    }
                }
                continue;
            }
            if modifier == "scale" {
                self.expect_symbol('(')?;
                let factor = self.parse_expression()?;
                self.expect_symbol(')')?;
                widget = Widget::Scale {
                    factor,
                    animation: None,
                    child: Box::new(widget),
                };
                continue;
            }
            self.expect_symbol('(')?;
            match modifier.as_str() {
                "italic" | "underline" => {
                    self.expect_symbol(')')?;
                    let style = if modifier == "italic" {
                        crate::view::TextSpanStyle::Emphasis
                    } else {
                        crate::view::TextSpanStyle::Underline
                    };
                    if let Widget::TextDecoration { style: current, .. } = &mut widget {
                        // Keep italics and underlining independently composable so modifier order
                        // does not discard one of the requested text treatments.
                        *current = Some(match (*current, style) {
                            (None, style) => style,
                            (
                                Some(crate::view::TextSpanStyle::Emphasis),
                                crate::view::TextSpanStyle::Underline,
                            )
                            | (
                                Some(crate::view::TextSpanStyle::Underline),
                                crate::view::TextSpanStyle::Emphasis,
                            ) => crate::view::TextSpanStyle::EmphasisUnderline,
                            _ => {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "italic or underline is already specified",
                                ));
                            }
                        });
                    } else if supports_text_decoration(&widget) {
                        widget = Widget::TextDecoration {
                            style: Some(style),
                            letter_spacing: None,
                            font_family: None,
                            role: text_role_for_decoration(&widget),
                            child: Box::new(widget),
                        };
                    } else {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("`.{modifier}()` can only modify plain Text"),
                        ));
                    }
                }
                "letter_spacing" => {
                    let spacing = self.take_i32("letter spacing")?;
                    self.expect_symbol(')')?;
                    if !(-10..=100).contains(&spacing) {
                        return Err(self.error_at(
                            line,
                            column,
                            "letter spacing must be between -10 and 100 logical pixels",
                        ));
                    }
                    if let Widget::TextDecoration { letter_spacing, .. } = &mut widget {
                        if letter_spacing.is_some() {
                            return Err(self.error_at(
                                line,
                                column,
                                "letter spacing is already specified",
                            ));
                        }
                        *letter_spacing = Some(spacing as i16);
                    } else if supports_text_decoration(&widget) {
                        widget = Widget::TextDecoration {
                            style: None,
                            letter_spacing: Some(spacing as i16),
                            font_family: None,
                            role: text_role_for_decoration(&widget),
                            child: Box::new(widget),
                        };
                    } else {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.letter_spacing()` can only modify plain Text",
                        ));
                    }
                }
                "font_family" => {
                    let family = self.take_string("font family")?;
                    self.expect_symbol(')')?;
                    if family.trim().is_empty()
                        || family.len() > 128
                        || family.chars().any(char::is_control)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            "font family must be a non-empty name of at most 128 bytes",
                        ));
                    }
                    if let Widget::TextDecoration { font_family, .. } = &mut widget {
                        if font_family.is_some() {
                            return Err(self.error_at(
                                line,
                                column,
                                "font family is already specified",
                            ));
                        }
                        *font_family = Some(family);
                    } else if supports_text_decoration(&widget) {
                        widget = Widget::TextDecoration {
                            style: None,
                            letter_spacing: None,
                            font_family: Some(family),
                            role: text_role_for_decoration(&widget),
                            child: Box::new(widget),
                        };
                    } else {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.font_family()` can only modify plain Text",
                        ));
                    }
                }
                "card" => {
                    self.expect_symbol(')')?;
                    widget = Widget::Card(vec![widget]);
                }
                "padding" => {
                    let (horizontal, vertical) = self.parse_padding_values()?;
                    self.expect_symbol(')')?;
                    widget = Widget::PaddingXY {
                        horizontal,
                        vertical,
                        child: Box::new(widget),
                    };
                }
                "max_width" => {
                    let width = self.take_u32("maximum width")?;
                    self.expect_symbol(')')?;
                    widget = Widget::MaxWidth {
                        width,
                        child: Box::new(widget),
                    };
                }
                "frame" => {
                    let mut width = None;
                    let mut height = None;
                    while !self.at_symbol(')') {
                        let (field_line, field_column) = self.location();
                        let field = self.take_ident("frame dimension (width or height)")?;
                        self.expect_symbol(':')?;
                        let dimension = self.take_u32("frame dimension")?;
                        let slot = match field.as_str() {
                            "width" => &mut width,
                            "height" => &mut height,
                            _ => {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "frame only accepts `width` and `height`",
                                ));
                            }
                        };
                        if slot.replace(dimension).is_some() {
                            return Err(self.error_at(
                                field_line,
                                field_column,
                                format!("duplicate frame dimension `{field}`"),
                            ));
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    if width.is_none() && height.is_none() {
                        return Err(self.error_at(line, column, "frame requires width or height"));
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::Frame {
                        width,
                        height,
                        animation: None,
                        child: Box::new(widget),
                    };
                }
                "relative_frame" => {
                    let mut height = None;
                    let mut min_height = None;
                    let mut max_height = None;
                    while !self.at_symbol(')') {
                        let (field_line, field_column) = self.location();
                        let field = self.take_ident("relative frame dimension or height bound")?;
                        self.expect_symbol(':')?;
                        match field.as_str() {
                            "height" => {
                                if height.replace(self.parse_expression()?).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate relative frame dimension `height`",
                                    ));
                                }
                            }
                            "min_height" | "max_height" => {
                                let value = self.take_u32("relative frame height bound")?;
                                let slot = if field == "min_height" {
                                    &mut min_height
                                } else {
                                    &mut max_height
                                };
                                if slot.replace(value).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        format!("duplicate relative frame `{field}`"),
                                    ));
                                }
                            }
                            _ => {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "relative_frame currently accepts `height`, `min_height`, and `max_height`",
                                ));
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    let Some(height) = height else {
                        return Err(self.error_at(
                            line,
                            column,
                            "relative_frame requires `height`",
                        ));
                    };
                    if min_height.is_some_and(|value| value == 0 || value > 32_768)
                        || max_height.is_some_and(|value| value == 0 || value > 32_768)
                        || matches!((min_height, max_height), (Some(min), Some(max)) if min > max)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            "relative_frame height bounds must be 1..=32768 and min_height must not exceed max_height",
                        ));
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::RelativeFrame {
                        height,
                        min_height,
                        max_height,
                        child: Box::new(widget),
                    };
                }
                "opacity" => {
                    let binding = self.take_ident("opacity Float binding")?;
                    self.expect_symbol(')')?;
                    widget = Widget::Opacity {
                        binding,
                        animation: None,
                        child: Box::new(widget),
                    };
                }
                "min_width" => {
                    let width = self.take_u32("minimum width")?;
                    self.expect_symbol(')')?;
                    widget = Widget::MinWidth {
                        width,
                        child: Box::new(widget),
                    };
                }
                "grow" => {
                    let weight = self.take_u32("grow weight")?;
                    self.expect_symbol(')')?;
                    widget = Widget::Grow {
                        weight,
                        child: Box::new(widget),
                    };
                }
                "align" => {
                    let alignment = match self.take_ident("alignment")?.as_str() {
                        "start" => CrossAlignment::Start,
                        "center" => CrossAlignment::Center,
                        "end" => CrossAlignment::End,
                        "stretch" => CrossAlignment::Stretch,
                        "baseline" => CrossAlignment::Baseline,
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown alignment `{other}`"),
                            ));
                        }
                    };
                    self.expect_symbol(')')?;
                    widget = Widget::Align {
                        alignment,
                        child: Box::new(widget),
                    };
                }
                "font_size" => {
                    let size = self.take_u32("font size")?;
                    self.expect_symbol(')')?;
                    widget = match widget {
                        Widget::Text(template) => Widget::TextSized { template, size },
                        Widget::TextSized { template, .. } => Widget::TextSized { template, size },
                        Widget::TextExpression(expression) => {
                            Widget::TextExpressionSized { expression, size }
                        }
                        Widget::TextExpressionSized { expression, .. } => {
                            Widget::TextExpressionSized { expression, size }
                        }
                        Widget::TextSecondary(text) | Widget::TextSecondarySized(text, _) => {
                            Widget::TextSecondarySized(text, size)
                        }
                        Widget::TextExpressionSecondary(expression)
                        | Widget::TextExpressionSecondarySized(expression, _) => {
                            Widget::TextExpressionSecondarySized(expression, size)
                        }
                        Widget::TextAccent(text) | Widget::TextAccentSized(text, _) => {
                            Widget::TextAccentSized(text, size)
                        }
                        Widget::TextExpressionAccent(expression)
                        | Widget::TextExpressionAccentSized(expression, _) => {
                            Widget::TextExpressionAccentSized(expression, size)
                        }
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                "`.font_size(...)` can only modify Text",
                            ));
                        }
                    };
                }
                "weight" => {
                    let weight = match self.take_ident("font weight")?.as_str() {
                        "regular" => TextWeight::Regular,
                        "medium" => TextWeight::Medium,
                        "semibold" => TextWeight::Semibold,
                        "bold" => TextWeight::Bold,
                        other => return Err(self.error_at(line, column, format!("unknown text weight `{other}`; expected regular, medium, semibold, or bold"))),
                    };
                    self.expect_symbol(')')?;
                    if !matches!(
                        widget,
                        Widget::Text(_)
                            | Widget::TextSized { .. }
                            | Widget::TextSecondary(_)
                            | Widget::TextSecondarySized(..)
                            | Widget::TextAccent(_)
                            | Widget::TextAccentSized(..)
                            | Widget::TextExpression(_)
                            | Widget::TextExpressionSized { .. }
                            | Widget::TextExpressionSecondary(_)
                            | Widget::TextExpressionSecondarySized(..)
                            | Widget::TextExpressionAccent(_)
                            | Widget::TextExpressionAccentSized(..)
                            | Widget::TextContrast { .. }
                    ) {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.weight(...)` can only modify Text",
                        ));
                    }
                    // Keep weight as an explicit AST wrapper so the lowering
                    // path preserves the original text role and interpolation.
                    widget = Widget::TextWeight {
                        weight,
                        child: Box::new(widget),
                    };
                }
                "contrast" => {
                    let contrast =
                        match self.take_ident("text contrast")?.as_str() {
                            "high" => TextContrast::High,
                            "medium" => TextContrast::Medium,
                            "low" => TextContrast::Low,
                            other => return Err(self.error_at(
                                line,
                                column,
                                format!(
                                    "unknown text contrast `{other}`; expected high, medium, or low"
                                ),
                            )),
                        };
                    self.expect_symbol(')')?;
                    if !matches!(
                        widget,
                        Widget::Text(_)
                            | Widget::TextSized { .. }
                            | Widget::TextSecondary(_)
                            | Widget::TextSecondarySized(..)
                            | Widget::TextAccent(_)
                            | Widget::TextAccentSized(..)
                            | Widget::TextExpression(_)
                            | Widget::TextExpressionSized { .. }
                            | Widget::TextExpressionSecondary(_)
                            | Widget::TextExpressionSecondarySized(..)
                            | Widget::TextExpressionAccent(_)
                            | Widget::TextExpressionAccentSized(..)
                            | Widget::TextWeight { .. }
                    ) {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.contrast(...)` can only modify Text",
                        ));
                    }
                    widget = Widget::TextContrast {
                        contrast,
                        child: Box::new(widget),
                    };
                }
                "secondary" => {
                    self.expect_symbol(')')?;
                    widget = match widget {
                        Widget::TextDecoration {
                            style,
                            letter_spacing,
                            font_family,
                            child,
                            ..
                        } => Widget::TextDecoration {
                            style,
                            letter_spacing,
                            font_family,
                            // The semantic role must survive whether it appears
                            // before or after the inline text decorations.
                            role: Some(crate::view::TextRole::Caption),
                            child,
                        },
                        Widget::Text(text) | Widget::TextSecondary(text) => {
                            Widget::TextSecondary(text)
                        }
                        Widget::TextSized { template, size }
                        | Widget::TextSecondarySized(template, size) => {
                            Widget::TextSecondarySized(template, size)
                        }
                        Widget::TextExpression(expression)
                        | Widget::TextExpressionSecondary(expression) => {
                            Widget::TextExpressionSecondary(expression)
                        }
                        Widget::TextExpressionSized { expression, size }
                        | Widget::TextExpressionSecondarySized(expression, size) => {
                            Widget::TextExpressionSecondarySized(expression, size)
                        }
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                "`.secondary()` can only modify Text",
                            ));
                        }
                    };
                }
                "accent" => {
                    self.expect_symbol(')')?;
                    widget = match widget {
                        Widget::TextDecoration {
                            style,
                            letter_spacing,
                            font_family,
                            child,
                            ..
                        } => Widget::TextDecoration {
                            style,
                            letter_spacing,
                            font_family,
                            // Preserve the accent role across modifier order.
                            role: Some(crate::view::TextRole::Accent),
                            child,
                        },
                        Widget::Text(text) | Widget::TextAccent(text) => Widget::TextAccent(text),
                        Widget::TextSized { template, size }
                        | Widget::TextAccentSized(template, size) => {
                            Widget::TextAccentSized(template, size)
                        }
                        Widget::TextExpression(expression)
                        | Widget::TextExpressionAccent(expression) => {
                            Widget::TextExpressionAccent(expression)
                        }
                        Widget::TextExpressionSized { expression, size }
                        | Widget::TextExpressionAccentSized(expression, size) => {
                            Widget::TextExpressionAccentSized(expression, size)
                        }
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                "`.accent()` can only modify Text",
                            ));
                        }
                    };
                }

                "focus_scope" => {
                    let mut trap = false;
                    while !self.at_symbol(')') {
                        let key = self.take_ident("focus_scope option")?;
                        self.expect_symbol(':')?;
                        match key.as_str() {
                            "trap" => {
                                trap = self.take_bool("focus trap boolean")?;
                            }
                            other => {
                                return Err(self.error_here(format!(
                                    "unknown focus_scope option `{other}`; expected `trap`"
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
                    widget = Widget::FocusScope {
                        trap,
                        child: Box::new(widget),
                    };
                }
                "shared_element" => {
                    let key = self.take_string("shared element key")?;
                    self.expect_symbol(')')?;
                    widget = Widget::SharedElement {
                        key,
                        child: Box::new(widget),
                    };
                }
                "material" => {
                    let mat_name = self.take_ident("material name")?;
                    self.expect_symbol(')')?;
                    widget = Widget::Material {
                        material: mat_name,
                        child: Box::new(widget),
                    };
                }
                "offset" => {
                    let x = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let y = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    widget = Widget::Offset {
                        x,
                        y,
                        child: Box::new(widget),
                    };
                }
                "on_hover" => {
                    let mut enter_action = None;
                    let mut exit_action = None;
                    let mut exit_delay_ms = 0;
                    let mut hover_group = None;
                    let mut seen = HashSet::new();
                    while !self.at_symbol(')') {
                        let (line, column) = self.location();
                        let option = self.take_ident("hover option")?;
                        self.expect_symbol(':')?;
                        if !seen.insert(option.clone()) {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("hover option `{option}` is repeated"),
                            ));
                        }
                        match option.as_str() {
                            "enter" => enter_action = Some(self.take_ident("enter action")?),
                            "exit" => exit_action = Some(self.take_ident("exit action")?),
                            "exit_delay_ms" => exit_delay_ms = self.take_u32("exit_delay_ms")?,
                            "group" => hover_group = Some(self.take_ident("hover group")?),
                            _ => {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "hover options are `enter`, `exit`, `exit_delay_ms`, and `group`".to_owned(),
                                ));
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        }
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::HoverAction {
                        enter_action,
                        exit_action,
                        exit_delay_ms,
                        hover_group,
                        child: Box::new(widget),
                    };
                }
                "pointer_lighting" => {
                    let enabled = if self.at_symbol(')') {
                        true
                    } else {
                        self.take_bool("pointer_lighting enabled")?
                    };
                    self.expect_symbol(')')?;
                    widget = Widget::PointerLighting {
                        enabled,
                        child: Box::new(widget),
                    };
                }
                "transformable" => {
                    let mut handles = Vec::new();
                    let mut preserve_aspect = false;
                    let mut snap_grid = None;
                    while !self.at_symbol(')') {
                        let prop = self.take_ident(
                            "transformable option (handles, preserve_aspect, snap_grid)",
                        )?;
                        self.expect_symbol(':')?;
                        match prop.as_str() {
                            "handles" => {
                                self.expect_symbol('[')?;
                                while !self.at_symbol(']') {
                                    handles.push(self.take_ident("handle type")?);
                                    if self.at_symbol(',') {
                                        self.advance();
                                    } else {
                                        break;
                                    }
                                }
                                self.expect_symbol(']')?;
                            }
                            "aspect_ratio" | "preserve_aspect" => {
                                preserve_aspect = true;
                                if matches!(&self.current().kind, TokenKind::Ident(w) if w == "preserve")
                                {
                                    self.advance();
                                }
                            }
                            "snap" | "snap_grid" => {
                                snap_grid = Some(self.take_u32("snap grid size")?);
                            }
                            other => {
                                return Err(self.error_here(format!(
                                    "unknown transformable option `{other}`"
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
                    widget = Widget::Transformable {
                        handles,
                        preserve_aspect,
                        snap_grid,
                        child: Box::new(widget),
                    };
                }
                "toast" | "notification" => {
                    let mut on_success = None;
                    let mut on_failure = None;
                    while !self.at_symbol(')') {
                        let prop =
                            self.take_ident("notification option (on_success, on_failure)")?;
                        self.expect_symbol(':')?;
                        match prop.as_str() {
                            "on_success" => {
                                on_success = Some(self.take_string("success toast message")?)
                            }
                            "on_failure" => {
                                on_failure = Some(self.take_string("failure alert message")?)
                            }
                            other => {
                                return Err(self
                                    .error_here(format!("unknown notification option `{other}`")));
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::NotificationToast {
                        on_success,
                        on_failure,
                        child: Box::new(widget),
                    };
                }
                _ => {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("unknown modifier `.{modifier}`"),
                    ));
                }
            }
        }
        Ok(widget)
    }

    fn parse_widget_primary(&mut self) -> Result<Widget, Diagnostic> {
        let (line, column) = self.location();
        let symbol_token = self.current().clone();
        let kind = self.take_ident("widget")?;
        match kind.as_str() {
            "Canvas" => {
                self.expect_symbol('(')?;
                let canvas_id = self.take_string("canvas slot ID")?;
                self.expect_symbol(')')?;
                if canvas_id.trim().is_empty() || canvas_id.chars().count() > 128 {
                    return Err(self.error_at(
                        line,
                        column,
                        "canvas ID must contain 1–128 characters",
                    ));
                }
                Ok(Widget::Canvas(canvas_id))
            }
            "VStack" | "HStack" => {
                self.expect_symbol('(')?;
                self.expect_keyword("spacing")?;
                self.expect_symbol(':')?;
                let spacing = self.take_u32("stack spacing")?;
                let align_items = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("align_items")?;
                    self.expect_symbol(':')?;
                    Some(
                        match self.take_ident("stack cross-axis alignment")?.as_str() {
                            "start" | "top" | "leading" => CrossAlignment::Start,
                            "center" => CrossAlignment::Center,
                            "end" | "bottom" | "trailing" => CrossAlignment::End,
                            "stretch" => CrossAlignment::Stretch,
                            "baseline" => CrossAlignment::Baseline,
                            other => {
                                return Err(
                                    self.error_here(format!("unknown stack alignment `{other}`"))
                                );
                            }
                        },
                    )
                } else {
                    None
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut children = Vec::new();
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                }
                self.expect_symbol('}')?;
                Ok(Widget::Stack {
                    axis: if kind == "VStack" {
                        StackAxis::Vertical
                    } else {
                        StackAxis::Horizontal
                    },
                    spacing,
                    align_items,
                    children,
                })
            }
            "Wrap" => {
                self.expect_symbol('(')?;
                self.expect_keyword("item_spacing")?;
                self.expect_symbol(':')?;
                let item_spacing = self.take_u32("Wrap item spacing")?;
                self.expect_symbol(',')?;
                self.expect_keyword("line_spacing")?;
                self.expect_symbol(':')?;
                let line_spacing = self.take_u32("Wrap line spacing")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::Wrap {
                    item_spacing,
                    line_spacing,
                    children,
                })
            }
            "ZStack" => {
                let children = self.parse_widget_block_children()?;
                if children.is_empty() {
                    return Err(self.error_here("ZStack requires at least one child widget"));
                }
                Ok(Widget::ZStack(children))
            }
            "Positioned" => {
                self.expect_symbol('(')?;
                let (mut top, mut right, mut bottom, mut left) = (None, None, None, None);
                while !self.at_symbol(')') {
                    let (edge_line, edge_column) = self.location();
                    let edge = self.take_ident("position edge (top, right, bottom, or left)")?;
                    self.expect_symbol(':')?;
                    let offset = self.take_u32("position offset")?;
                    if offset > 32768 {
                        return Err(self.error_at(
                            edge_line,
                            edge_column,
                            "position offset must be at most 32768",
                        ));
                    }
                    let target = match edge.as_str() {
                        "top" => &mut top,
                        "right" => &mut right,
                        "bottom" => &mut bottom,
                        "left" => &mut left,
                        _ => {
                            return Err(self.error_at(
                                edge_line,
                                edge_column,
                                "unknown position edge; expected top, right, bottom, or left",
                            ));
                        }
                    };
                    if target.replace(offset).is_some() {
                        return Err(self.error_at(
                            edge_line,
                            edge_column,
                            format!("position edge `{edge}` is repeated"),
                        ));
                    }
                    if self.at_symbol(',') {
                        self.expect_symbol(',')?;
                    } else if !self.at_symbol(')') {
                        return Err(self.error_here("expected `,` or `)` after position offset"));
                    }
                }
                self.expect_symbol(')')?;
                if top.is_none() && right.is_none() && bottom.is_none() && left.is_none() {
                    return Err(self.error_here("Positioned requires at least one edge offset"));
                }
                let mut children = self.parse_widget_block_children()?;
                if children.len() != 1 {
                    return Err(self.error_here("Positioned requires exactly one child widget"));
                }
                Ok(Widget::Positioned {
                    top,
                    right,
                    bottom,
                    left,
                    child: Box::new(
                        children
                            .pop()
                            .ok_or_else(|| self.error_here("missing Positioned child"))?,
                    ),
                })
            }
            "SplitPane" => {
                self.expect_symbol('(')?;
                let axis_name = self.take_ident("split axis (Horizontal or Vertical)")?;
                let axis = match axis_name.as_str() {
                    "Horizontal" => StackAxis::Horizontal,
                    "Vertical" => StackAxis::Vertical,
                    _ => return Err(self.error_here("split axis must be Horizontal or Vertical")),
                };
                self.expect_symbol(',')?;
                let binding = self.take_ident("Float ratio binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("split ratio change action")?;
                self.expect_symbol(')')?;
                let mut children = self.parse_widget_block_children()?;
                if children.len() != 2 {
                    return Err(self.error_here("SplitPane requires exactly two child widgets"));
                }
                let second = children
                    .pop()
                    .ok_or_else(|| self.error_here("missing second SplitPane child"))?;
                let first = children
                    .pop()
                    .ok_or_else(|| self.error_here("missing first SplitPane child"))?;
                Ok(Widget::SplitPane {
                    axis,
                    binding,
                    action,
                    animation: None,
                    first: Box::new(first),
                    second: Box::new(second),
                })
            }
            "MultiSplit" => {
                self.expect_symbol('(')?;
                let axis = match self
                    .take_ident("multi-split axis (Horizontal or Vertical)")?
                    .as_str()
                {
                    "Horizontal" => StackAxis::Horizontal,
                    "Vertical" => StackAxis::Vertical,
                    _ => {
                        return Err(
                            self.error_here("multi-split axis must be Horizontal or Vertical")
                        );
                    }
                };
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("multi-split divider action")?;
                self.expect_symbol(',')?;
                self.expect_keyword("ratios")?;
                self.expect_symbol(':')?;
                self.expect_symbol('[')?;
                let mut ratio_bindings = Vec::new();
                let mut seen_ratios = HashSet::new();
                while !self.at_symbol(']') {
                    let binding = self.take_control_binding("Float divider ratio binding")?;
                    if !seen_ratios.insert(binding.clone()) {
                        return Err(self.error_here(format!(
                            "MultiSplit divider ratio binding `{binding}` is repeated"
                        )));
                    }
                    ratio_bindings.push(binding);
                    if self.at_symbol(']') {
                        break;
                    }
                    self.expect_symbol(',')?;
                }
                self.expect_symbol(']')?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                if children.len() < 2 {
                    return Err(self.error_here("MultiSplit requires at least two panes"));
                }
                if children.len() != ratio_bindings.len() + 1 {
                    return Err(self.error_here(format!(
                        "MultiSplit requires one fewer divider ratio than panes (got {} panes and {} ratios)",
                        children.len(),
                        ratio_bindings.len()
                    )));
                }
                Ok(Widget::MultiSplit {
                    axis,
                    action,
                    ratio_bindings,
                    children,
                })
            }
            "AttachedButton" => {
                self.expect_symbol('(')?;
                let label = self.take_string("attached button label")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("attached button action")?;
                self.expect_symbol(')')?;
                let mut children = self.parse_widget_block_children()?;
                if children.len() != 1 {
                    return Err(self.error_here(
                        "AttachedButton requires exactly one input or content widget",
                    ));
                }
                Ok(Widget::AttachedButton {
                    label,
                    action,
                    child: Box::new(
                        children
                            .pop()
                            .ok_or_else(|| self.error_here("missing AttachedButton child"))?,
                    ),
                })
            }
            "SettingsSection" => {
                self.expect_symbol('(')?;
                let title = self.take_string("settings section title")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::SettingsSection { title, children })
            }
            "SettingsCard" => {
                self.expect_symbol('(')?;
                let title = self.take_string("settings card title")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::SettingsCard { title, children })
            }
            "SettingsRow" => {
                self.expect_symbol('(')?;
                let label = self.take_string("settings row label")?;
                let mut label_width = 180;
                if !self.at_symbol(')') {
                    self.expect_symbol(',')?;
                    let (property_line, property_column) = self.location();
                    let property = self.take_ident("SettingsRow property (`label_width`)")?;
                    if property != "label_width" {
                        return Err(self.error_at(
                            property_line,
                            property_column,
                            format!("unknown SettingsRow property `{property}`"),
                        ));
                    }
                    self.expect_symbol(':')?;
                    label_width = self.take_u32("SettingsRow label width")?;
                    if !(48..=640).contains(&label_width) {
                        return Err(self.error_at(
                            property_line,
                            property_column,
                            "SettingsRow label_width must be between 48 and 640",
                        ));
                    }
                    if !self.at_symbol(')') {
                        return Err(self.error_here(
                            "SettingsRow accepts only one optional `label_width` property",
                        ));
                    }
                }
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::SettingsRow {
                    label,
                    label_width,
                    children,
                })
            }
            "Grid" => {
                self.expect_symbol('(')?;
                self.expect_keyword("columns")?;
                self.expect_symbol(':')?;
                let columns = self.take_u32("grid column count")?;
                self.expect_symbol(',')?;
                self.expect_keyword("spacing")?;
                self.expect_symbol(':')?;
                let spacing = self.take_u32("grid spacing")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut children = Vec::new();
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                }
                self.expect_symbol('}')?;
                Ok(Widget::Grid {
                    columns,
                    spacing,
                    children,
                })
            }
            "AdaptiveGrid" => {
                self.expect_symbol('(')?;
                self.expect_keyword("min_item_width")?;
                self.expect_symbol(':')?;
                let min_item_width = self.take_u32("minimum adaptive-grid item width")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max_columns")?;
                self.expect_symbol(':')?;
                let max_columns = self.take_u32("maximum adaptive-grid column count")?;
                self.expect_symbol(',')?;
                self.expect_keyword("spacing")?;
                self.expect_symbol(':')?;
                let spacing = self.take_u32("adaptive-grid spacing")?;
                let max_item_width = if self.at_symbol(',') {
                    self.expect_symbol(',')?;
                    self.expect_keyword("max_item_width")?;
                    self.expect_symbol(':')?;
                    Some(self.take_u32("maximum adaptive-grid item width")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let children = self.parse_widget_block_children_after_open()?;
                Ok(Widget::AdaptiveGrid {
                    min_item_width,
                    max_item_width,
                    max_columns,
                    spacing: Expr::Literal(Value::Int(spacing as i64)),
                    children,
                })
            }
            "GridSpan" => {
                self.expect_symbol('(')?;
                let mut column = None;
                let mut row = None;
                let mut columns = None;
                let mut rows = None;
                loop {
                    let property = self.take_ident("GridSpan property")?;
                    self.expect_symbol(':')?;
                    let value = self.take_u32("GridSpan value")?;
                    let slot = match property.as_str() {
                        "column" => &mut column,
                        "row" => &mut row,
                        "columns" => &mut columns,
                        "rows" => &mut rows,
                        _ => {
                            return Err(
                                self.error_here(format!("unknown GridSpan property `{property}`"))
                            );
                        }
                    };
                    if slot.replace(value).is_some() {
                        return Err(
                            self.error_here(format!("GridSpan property `{property}` is repeated"))
                        );
                    }
                    if !self.at_symbol(',') {
                        break;
                    }
                    self.expect_symbol(',')?;
                }
                self.expect_symbol(')')?;
                let columns =
                    columns.ok_or_else(|| self.error_here("GridSpan requires `columns`"))?;
                let rows = rows.ok_or_else(|| self.error_here("GridSpan requires `rows`"))?;
                let child = self.parse_widget_block()?;
                Ok(Widget::GridSpan {
                    column,
                    row,
                    columns,
                    rows,
                    child: Box::new(child),
                })
            }
            "Center" => Ok(Widget::Center(self.parse_widget_block_children()?)),
            "Card" | "Surface" => {
                let (
                    padding,
                    spacing,
                    hover_color,
                    hover_border_color,
                    hover_duration_ms,
                    hover_easing,
                    hover_elevation,
                    hover_strength,
                    hover_scale,
                    background_color,
                    border_color,
                    radius,
                    border,
                ) = if self.at_symbol('(') {
                    self.expect_symbol('(')?;
                    let mut padding = None;
                    let mut spacing = None;
                    let mut hover_color = None;
                    let mut hover_border_color = None;
                    let mut hover_duration_ms = None;
                    let mut hover_easing = None;
                    let mut hover_elevation = None;
                    let mut hover_strength = None;
                    let mut hover_scale = None;
                    let mut background_color = None;
                    let mut border_color = None;
                    let mut radius = None;
                    let mut border = None;
                    while !self.at_symbol(')') {
                        let property = self.take_ident("Card property")?;
                        self.expect_symbol(':')?;
                        match property.as_str() {
                            "padding" | "spacing" => {
                                let value = self.take_u32("Card dimension")?;
                                if value > 256 {
                                    return Err(self.error_here(
                                        "Card padding and spacing must be between 0 and 256",
                                    ));
                                }
                                let slot = if property == "padding" {
                                    &mut padding
                                } else {
                                    &mut spacing
                                };
                                if slot.replace(value).is_some() {
                                    return Err(self.error_here(format!(
                                        "Card property `{property}` is repeated"
                                    )));
                                }
                            }
                            "hover_color" => {
                                let value = self.take_string("#RRGGBB hover color")?;
                                if parse_theme_color(&value).is_none() {
                                    return Err(self
                                        .error_here("Card hover_color must be a #RRGGBB string"));
                                }
                                if hover_color.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `hover_color` is repeated")
                                    );
                                }
                            }
                            "hover_border_color" => {
                                let value = self.take_string("#RRGGBB hover border color")?;
                                if parse_theme_color(&value).is_none() {
                                    return Err(self.error_here(
                                        "Card hover_border_color must be a #RRGGBB string",
                                    ));
                                }
                                if hover_border_color.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `hover_border_color` is repeated",
                                    ));
                                }
                            }
                            "hover_duration_ms" => {
                                let value = self.take_u32("Card hover duration")?;
                                if !(1..=10_000).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_duration_ms must be between 1 and 10000",
                                    ));
                                }
                                if hover_duration_ms.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `hover_duration_ms` is repeated",
                                    ));
                                }
                            }
                            "hover_easing" => {
                                let (line, column) = self.location();
                                let easing = match self.take_ident("Card hover easing")?.as_str() {
                                    "linear" => Easing::Linear,
                                    "ease_in" => Easing::EaseIn,
                                    "ease_out" => Easing::EaseOut,
                                    "ease_in_out" => Easing::EaseInOut,
                                    "ease_in_out_cubic" => Easing::EaseInOutCubic,
                                    "ease_out_cubic" => Easing::EaseOutCubic,
                                    "ease_out_back" => Easing::EaseOutBack,
                                    _ => {
                                        return Err(self.error_at(
                                            line,
                                            column,
                                            "hover_easing must be linear, ease_in, ease_out, ease_in_out, ease_in_out_cubic, ease_out_cubic, or ease_out_back",
                                        ));
                                    }
                                };
                                if hover_easing.replace(easing).is_some() {
                                    return Err(
                                        self.error_here("Card property `hover_easing` is repeated")
                                    );
                                }
                            }
                            "hover_elevation" => {
                                let value = self.take_f64("Card hover elevation")? as f32;
                                if !value.is_finite() || !(0.0..=64.0).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_elevation must be between 0 and 64",
                                    ));
                                }
                                if hover_elevation.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `hover_elevation` is repeated",
                                    ));
                                }
                            }
                            "background" | "border_color" => {
                                let value = self.take_string("#RRGGBB surface color")?;
                                if parse_theme_color(&value).is_none() {
                                    return Err(self.error_here(format!(
                                        "Card {property} must be a #RRGGBB string"
                                    )));
                                }
                                let slot = if property == "background" {
                                    &mut background_color
                                } else {
                                    &mut border_color
                                };
                                if slot.replace(value).is_some() {
                                    return Err(self.error_here(format!(
                                        "Card property `{property}` is repeated"
                                    )));
                                }
                            }
                            "radius" => {
                                let value = self.take_f64("surface radius")? as f32;
                                if !value.is_finite() || !(0.0..=256.0).contains(&value) {
                                    return Err(
                                        self.error_here("Card radius must be between 0 and 256")
                                    );
                                }
                                if radius.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `radius` is repeated")
                                    );
                                }
                            }
                            "border" => {
                                let value = self.take_bool("surface border flag")?;
                                if border.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `border` is repeated")
                                    );
                                }
                            }
                            "hover_strength" => {
                                let value = self.take_f64("Card hover strength")? as f32;
                                if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_strength must be between 0.0 and 1.0",
                                    ));
                                }
                                if hover_strength.replace(value).is_some() {
                                    return Err(self
                                        .error_here("Card property `hover_strength` is repeated"));
                                }
                            }
                            "hover_scale" => {
                                let value = self.take_f64("Card hover scale")? as f32;
                                if !value.is_finite() || !(0.8..=1.2).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_scale must be between 0.8 and 1.2",
                                    ));
                                }
                                if hover_scale.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `hover_scale` is repeated")
                                    );
                                }
                            }
                            _ => {
                                return Err(
                                    self.error_here(format!("unknown Card property `{property}`"))
                                );
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    self.expect_symbol(')')?;
                    (
                        padding,
                        spacing,
                        hover_color,
                        hover_border_color,
                        hover_duration_ms,
                        hover_easing,
                        hover_elevation,
                        hover_strength,
                        hover_scale,
                        background_color,
                        border_color,
                        radius,
                        border,
                    )
                } else {
                    (
                        None, None, None, None, None, None, None, None, None, None, None, None,
                        None,
                    )
                };
                let children = self.parse_widget_block_children()?;
                if padding.is_some()
                    || spacing.is_some()
                    || hover_color.is_some()
                    || hover_border_color.is_some()
                    || hover_duration_ms.is_some()
                    || hover_easing.is_some()
                    || hover_elevation.is_some()
                    || hover_strength.is_some()
                    || hover_scale.is_some()
                    || background_color.is_some()
                    || border_color.is_some()
                    || radius.is_some()
                    || border.is_some()
                {
                    Ok(Widget::CardStyled {
                        children,
                        padding,
                        spacing,
                        hover_color,
                        hover_border_color,
                        hover_duration_ms,
                        hover_easing,
                        hover_elevation,
                        hover_strength,
                        hover_scale,
                        background_color,
                        border_color,
                        radius,
                        border,
                    })
                } else {
                    Ok(Widget::Card(children))
                }
            }
            "Overlay" => {
                let dismiss_action = if self.at_symbol('(') {
                    self.expect_symbol('(')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("overlay dismissal action")?;
                    self.expect_symbol(')')?;
                    Some(action)
                } else {
                    None
                };
                Ok(Widget::Overlay {
                    children: self.parse_widget_block_children()?,
                    dismiss_action,
                })
            }
            "Padding" => {
                self.expect_symbol('(')?;
                let (horizontal, vertical) = self.parse_padding_values()?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::PaddingXY {
                    horizontal,
                    vertical,
                    child: Box::new(child),
                })
            }
            "Indent" => {
                self.expect_symbol('(')?;
                let depth = self.parse_expression()?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Indent {
                    depth,
                    child: Box::new(child),
                })
            }
            "MaxWidth" => {
                self.expect_symbol('(')?;
                let width = self.take_u32("maximum width")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::MaxWidth {
                    width,
                    child: Box::new(child),
                })
            }
            "MinWidth" => {
                self.expect_symbol('(')?;
                let width = self.take_u32("minimum width")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::MinWidth {
                    width,
                    child: Box::new(child),
                })
            }
            "Grow" => {
                self.expect_symbol('(')?;
                let weight = self.take_u32("grow weight")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Grow {
                    weight,
                    child: Box::new(child),
                })
            }
            "Align" => {
                self.expect_symbol('(')?;
                let alignment = match self.take_ident("cross-axis alignment")?.as_str() {
                    "start" | "top" | "leading" => CrossAlignment::Start,
                    "center" => CrossAlignment::Center,
                    "end" | "bottom" | "trailing" => CrossAlignment::End,
                    "stretch" => CrossAlignment::Stretch,
                    other => {
                        return Err(self.error_here(format!(
                            "unknown alignment `{other}`; expected start, center, end, or stretch"
                        )));
                    }
                };
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Align {
                    alignment,
                    child: Box::new(child),
                })
            }
            "ScrollView" => {
                self.expect_symbol('(')?;
                let height = self.take_u32("scroll view height")?;
                let mut follow_binding = None;
                let mut scroll_binding = None;
                while self.at_symbol(',') {
                    self.advance();
                    let (option_line, option_column) = self.location();
                    let option = self.take_ident("ScrollView option")?;
                    self.expect_symbol(':')?;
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
                    children,
                })
            }
            "HorizontalScrollView" => {
                self.expect_symbol('(')?;
                let width = self.take_u32("horizontal scroll view width")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::HorizontalScrollView { width, children })
            }
            "slot" if self.component_slot_allowed => Ok(Widget::Slot),
            "slot" => Err(self.error_at(
                line,
                column,
                "`slot` is only valid in a component declaration",
            )),
            "Spacer" => Ok(Widget::Spacer),
            "ProgressBar" => {
                self.expect_symbol('(')?;
                let value = if matches!(&self.tokens[self.cursor].kind, TokenKind::Int(_)) {
                    let value = self.take_u32("progress percentage")?;
                    if value > 100 {
                        return Err(
                            self.error_here("progress percentage must be between 0 and 100")
                        );
                    }
                    ProgressBarValue::Literal(value as u8)
                } else {
                    ProgressBarValue::Binding(
                        self.take_ident("Int binding or progress percentage")?,
                    )
                };
                self.expect_symbol(')')?;
                Ok(Widget::ProgressBar(value))
            }
            "DatePicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("date picker binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("date change action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                Ok(Widget::DatePicker { binding, action })
            }
            "Accordion" => {
                self.expect_symbol('(')?;
                let header = self.take_string("accordion header")?;
                let mut expanded = None;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("expanded")?;
                    self.expect_symbol(':')?;
                    expanded = Some(self.parse_expression()?);
                }
                self.expect_symbol(')')?;
                let body = self.parse_widget_block()?;
                Ok(Widget::Accordion {
                    header,
                    expanded,
                    body: Box::new(body),
                })
            }
            "Pagination" => {
                self.expect_symbol('(')?;
                let page = self.take_control_binding("pagination page binding")?;
                self.expect_symbol(',')?;
                let total_pages = self.take_control_binding("pagination total binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("pagination change action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                Ok(Widget::Pagination {
                    page,
                    total_pages,
                    action,
                })
            }
            "Stepper" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("stepper binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("step")?;
                self.expect_symbol(':')?;
                let step = self.take_f64("stepper step")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("stepper minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("stepper maximum")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("stepper change action")?)
                } else {
                    self.expect_symbol(')')?;
                    None
                };
                if action.is_some() {
                    self.expect_symbol(')')?;
                }
                Ok(Widget::Stepper {
                    binding,
                    step,
                    min,
                    max,
                    action,
                })
            }
            "Timeline" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("timeline playhead binding")?;
                let mut duration: Option<f64> = None;
                let mut height: Option<u32> = None;
                let mut ruler_height: Option<u32> = None;
                let mut header_indent: Option<u32> = None;
                let mut bpm: Option<f64> = None;
                let mut time_signature: Option<(u32, u32)> = None;
                let mut beats_domain: Option<(u32, u32)> = None;
                let mut zoom: Option<f64> = None;
                let mut offset: Option<String> = None;
                let mut markers: Option<String> = None;
                let mut loop_start: Option<String> = None;
                let mut loop_end: Option<String> = None;
                let mut selection_start: Option<String> = None;
                let mut selection_end: Option<String> = None;
                let mut action: Option<String> = None;
                let mut seen: HashSet<&'static str> = HashSet::new();
                while self.at_symbol(',') {
                    self.advance();
                    let (line, column) = self.location();
                    let option = self.take_ident("timeline option")?;
                    self.expect_symbol(':')?;
                    let slot: &'static str = match option.as_str() {
                        "duration" => "duration",
                        "height" => "height",
                        "ruler_height" => "ruler_height",
                        "header_indent" => "header_indent",
                        "bpm" => "bpm",
                        "time_signature" => "time_signature",
                        "beats_domain" => "beats_domain",
                        "zoom" => "zoom",
                        "offset" => "offset",
                        "markers" => "markers",
                        "loop_start" => "loop_start",
                        "loop_end" => "loop_end",
                        "selection_start" => "selection_start",
                        "selection_end" => "selection_end",
                        "action" => "action",
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!(
                                    "unknown timeline option `{other}`; expected duration, height, ruler_height, header_indent, bpm, time_signature, beats_domain, zoom, offset, markers, loop_start, loop_end, selection_start, selection_end, or action"
                                ),
                            ));
                        }
                    };
                    if !seen.insert(slot) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("timeline option `{option}` is repeated"),
                        ));
                    }
                    match slot {
                        "duration" => duration = Some(self.take_f64("timeline duration")?),
                        "height" => height = Some(self.take_u32("timeline height")?),
                        "ruler_height" => {
                            ruler_height = Some(self.take_u32("timeline ruler height")?)
                        }
                        "header_indent" => {
                            header_indent = Some(self.take_u32("timeline header indent")?)
                        }
                        "bpm" => bpm = Some(self.take_f64("timeline bpm")?),
                        "time_signature" | "beats_domain" => {
                            let (num, denom) = if self.at_symbol('[') || self.at_symbol('(') {
                                let close = if self.at_symbol('[') { ']' } else { ')' };
                                self.advance();
                                let num = self.take_u32("time signature numerator")?;
                                self.expect_symbol(',')?;
                                let denom = self.take_u32("time signature denominator")?;
                                self.expect_symbol(close)?;
                                (num, denom)
                            } else {
                                let s = self.take_string("time signature (e.g. \"4/4\")")?;
                                let mut parts = s.split('/');
                                let num: u32 = parts
                                    .next()
                                    .and_then(|p| p.trim().parse().ok())
                                    .unwrap_or(4);
                                let denom: u32 = parts
                                    .next()
                                    .and_then(|p| p.trim().parse().ok())
                                    .unwrap_or(4);
                                (num, denom)
                            };
                            if slot == "time_signature" {
                                time_signature = Some((num, denom));
                            } else {
                                beats_domain = Some((num, denom));
                            }
                        }
                        "zoom" => zoom = Some(self.take_f64("timeline zoom")?),
                        "offset" => {
                            offset = Some(self.take_control_binding("timeline offset binding")?)
                        }
                        "markers" => {
                            markers = Some(self.take_control_binding("timeline markers binding")?)
                        }
                        "loop_start" => {
                            loop_start =
                                Some(self.take_control_binding("timeline loop start binding")?)
                        }
                        "loop_end" => {
                            loop_end = Some(self.take_control_binding("timeline loop end binding")?)
                        }
                        "selection_start" => {
                            selection_start =
                                Some(self.take_control_binding("timeline selection start binding")?)
                        }
                        "selection_end" => {
                            selection_end =
                                Some(self.take_control_binding("timeline selection end binding")?)
                        }
                        _ => action = Some(self.take_ident("timeline scrub action")?),
                    }
                }
                self.expect_symbol(')')?;
                let Some(duration) = duration else {
                    return Err(self.error_here("timeline requires `duration:`"));
                };
                if beats_domain.is_some() && (bpm.is_some() || time_signature.is_some()) {
                    return Err(self.error_here(
                        "timeline `beats_domain` is mutually exclusive with `bpm`/`time_signature`",
                    ));
                }
                Ok(Widget::Timeline {
                    binding,
                    duration,
                    height,
                    ruler_height,
                    header_indent,
                    bpm,
                    time_signature,
                    beats_domain,
                    zoom,
                    offset,
                    markers,
                    loop_start,
                    loop_end,
                    selection_start,
                    selection_end,
                    action,
                })
            }
            "ColorPicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("color picker binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("color change action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                Ok(Widget::ColorPicker { binding, action })
            }
            "Slider" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("Float binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("slider minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("slider maximum")?;
                let action = self.take_control_action(&binding, "slider change action")?;
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "Slider requires finite bounds representable as f32, with min < max",
                    ));
                }
                Ok(Widget::Slider {
                    binding,
                    min,
                    max,
                    action,
                })
            }
            "ValueSlider" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("Float binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("ValueSlider minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("ValueSlider maximum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("unit")?;
                self.expect_symbol(':')?;
                let unit = self.take_string("ValueSlider unit")?;
                self.expect_symbol(',')?;
                self.expect_keyword("precision")?;
                self.expect_symbol(':')?;
                let precision = self.take_u32("ValueSlider decimal precision")?;
                let action = self.take_control_action(&binding, "ValueSlider change action")?;
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "ValueSlider requires finite bounds representable as f32, with min < max",
                    ));
                }
                if precision > 3 {
                    return Err(self.error_here("ValueSlider precision must be between 0 and 3"));
                }
                if unit.chars().count() > 16 {
                    return Err(self.error_here("ValueSlider unit must be at most 16 characters"));
                }
                Ok(Widget::ValueSlider {
                    binding,
                    min,
                    max,
                    unit,
                    precision: precision as u8,
                    action,
                })
            }
            "DragValue" => {
                self.expect_symbol('(')?;
                let binding = self.take_path("Float binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("drag value minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("drag value maximum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("drag value change action")?;
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "DragValue requires finite bounds representable as f32, with min < max",
                    ));
                }
                self.drag_value_actions.insert(action.clone());
                Ok(Widget::DragValue {
                    binding,
                    min,
                    max,
                    action,
                })
            }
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
                    self.take_u32("adaptive label breakpoint")?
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
                // A top-level bind already has an implicit change action. Let
                // it pass through when the first optional argument is the
                // search flag instead of mistaking that flag for `action:`.
                let action = if self.at_symbol(',')
                    && matches!(
                        self.tokens.get(self.cursor + 1).map(|token| &token.kind),
                        Some(TokenKind::Ident(name)) if name == "searchable"
                    )
                    && self.host_bindings.contains(&binding)
                {
                    format!("{}{binding}", super::IMPLICIT_BINDING_ACTION_PREFIX)
                } else {
                    self.take_control_action(&binding, "selection change action")?
                };
                let searchable = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("searchable")?;
                    self.expect_symbol(':')?;
                    self.take_bool("Select searchable")?
                } else {
                    false
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut options = Vec::new();
                let mut ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (option_line, option_column) = self.location();
                    self.expect_keyword("Option")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("option ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("option label")?;
                    self.expect_symbol(')')?;
                    if id.trim().is_empty() || id.chars().count() > 256 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "option IDs must contain 1–256 characters",
                        ));
                    }
                    if !ids.insert(id.clone()) {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate option ID `{id}`"),
                        ));
                    }
                    options.push(SelectOption::new(id, label));
                    if options.len() > 256 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "Select supports at most 256 options",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if options.is_empty() {
                    return Err(self.error_here("Select requires at least one Option"));
                }
                Ok(Widget::Select {
                    binding,
                    action,
                    options,
                    searchable,
                })
            }
            "CurveEditor" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String curve points binding")?;
                let action = self.take_control_action(&binding, "curve edit action")?;
                self.expect_symbol(')')?;
                Ok(Widget::CurveEditor { binding, action })
            }
            "GradientPicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String gradient binding")?;
                let action = self.take_control_action(&binding, "gradient edit action")?;
                self.expect_symbol(')')?;
                Ok(Widget::GradientPicker { binding, action })
            }
            "FontPicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String font family binding")?;
                let action = self.take_control_action(&binding, "font choice action")?;
                self.expect_symbol(')')?;
                Ok(Widget::FontPicker { binding, action })
            }
            "Diff" => {
                let take_source = |parser: &mut Parser,
                                   label: &str|
                 -> Result<DiffSource, crate::lang::Diagnostic> {
                    if matches!(parser.current().kind, TokenKind::String(_)) {
                        Ok(DiffSource::Template(parser.take_string(label)?))
                    } else {
                        Ok(DiffSource::Expression(parser.parse_expression()?))
                    }
                };
                self.expect_symbol('(')?;
                let old = take_source(self, "diff old text template")?;
                self.expect_symbol(',')?;
                let new = take_source(self, "diff new text template")?;
                let mut mode = None;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("mode")?;
                    self.expect_symbol(':')?;
                    let name = self.take_ident("diff mode")?;
                    mode = Some(match name.as_str() {
                        "split" => crate::view::DiffMode::Split,
                        "unified" => crate::view::DiffMode::Unified,
                        other => {
                            return Err(self.error_here(format!(
                                "unknown diff mode `{other}`; expected split or unified"
                            )));
                        }
                    });
                }
                self.expect_symbol(')')?;
                Ok(Widget::Diff { old, new, mode })
            }
            "CommandPalette" => {
                self.expect_symbol('(')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("command selection action")?;
                let mut placeholder = None;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("placeholder")?;
                    self.expect_symbol(':')?;
                    let value = self.take_string("command palette placeholder")?;
                    if value.chars().count() > 256 {
                        return Err(self.error_here(
                            "command palette placeholders must contain at most 256 characters",
                        ));
                    }
                    placeholder = Some(value);
                }
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut commands = Vec::new();
                let mut ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (command_line, command_column) = self.location();
                    self.expect_keyword("Command")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("command ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("command label")?;
                    let mut hint = None;
                    if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("hint")?;
                        self.expect_symbol(':')?;
                        hint = Some(self.take_string("command hint")?);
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
                    if !ids.insert(id.clone()) {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            format!("duplicate command ID `{id}`"),
                        ));
                    }
                    commands.push(crate::view::CommandEntry { id, label, hint });
                    if commands.len() > 1024 {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            "CommandPalette supports at most 1024 commands",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if commands.is_empty() {
                    return Err(self.error_here("CommandPalette requires at least one Command"));
                }
                Ok(Widget::CommandPalette {
                    commands,
                    action,
                    placeholder,
                })
            }
            "Tabs" => {
                self.expect_symbol('(')?;
                let binding = self.take_ident("String selection binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("tab selection action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut tabs = Vec::new();
                let mut ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (tab_line, tab_column) = self.location();
                    self.expect_keyword("Tab")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("tab ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("tab label")?;
                    self.expect_symbol(')')?;
                    if id.is_empty()
                        || id.len() > 128
                        || !id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                    {
                        return Err(self.error_at(
                            tab_line,
                            tab_column,
                            "tab IDs must be 1–128 ASCII letters, digits, `_`, or `-`",
                        ));
                    }
                    if !ids.insert(id.clone()) {
                        return Err(self.error_at(
                            tab_line,
                            tab_column,
                            format!("duplicate tab ID `{id}`"),
                        ));
                    }
                    tabs.push(TabItem {
                        id,
                        label,
                        content: self.parse_widget_block()?,
                    });
                }
                self.expect_symbol('}')?;
                if tabs.is_empty() {
                    return Err(self.error_here("Tabs requires at least one Tab"));
                }
                Ok(Widget::Tabs {
                    binding,
                    action,
                    tabs,
                })
            }
            "SelectableText" => {
                self.expect_symbol('(')?;
                if !matches!(self.current().kind, TokenKind::String(_)) {
                    let expression = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    return Ok(Widget::SelectableTextExpression(expression));
                }
                let template = self.take_string("selectable text template")?;
                self.expect_symbol(')')?;
                Ok(Widget::SelectableText(template))
            }
            "Text" | "Title" | "Caption" => {
                self.expect_symbol('(')?;
                if kind == "Text" && !matches!(self.current().kind, TokenKind::String(_)) {
                    let expression = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    return Ok(Widget::TextExpression(expression));
                }
                let template = self.take_string("text template")?;
                if kind == "Text" && self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("size")?;
                    self.expect_symbol(':')?;
                    let size = self.take_u32("text size")?;
                    self.expect_symbol(')')?;
                    return Ok(Widget::TextSized { template, size });
                }
                self.expect_symbol(')')?;
                Ok(match kind.as_str() {
                    "Text" => Widget::Text(template),
                    "Title" => Widget::Title(template),
                    _ => Widget::Caption(template),
                })
            }
            "Markdown" => {
                self.expect_symbol('(')?;
                let template = self.take_string("Markdown text template")?;
                self.expect_symbol(')')?;
                Ok(Widget::Markdown(template))
            }
            "IconButton" => {
                self.expect_symbol('(')?;
                let icon_name = self.take_string("icon name")?;
                let mut tone = ButtonTone::Secondary;
                let mut size = ButtonSize::Regular;
                let mut disabled = None;
                let loading = None;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("action name")?;
                    let mut seen_options = HashSet::new();
                    while self.at_symbol(',') {
                        self.advance();
                        let (option_line, option_column) = self.location();
                        let option = self.take_ident("button option")?;
                        self.expect_symbol(':')?;
                        if !seen_options.insert(option.clone()) {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                "button option is repeated".to_string(),
                            ));
                        }
                        if option == "disabled" {
                            disabled = Some(self.parse_expression()?);
                            continue;
                        }
                        let value = self.take_ident("button option value")?;
                        match (option.as_str(), value.as_str()) {
                            ("tone", "primary") => tone = ButtonTone::Primary,
                            ("tone", "secondary") => tone = ButtonTone::Secondary,
                            ("tone", "destructive") => tone = ButtonTone::Destructive,
                            ("tone", "ghost") => tone = ButtonTone::Ghost,
                            ("tone", "overlay") => tone = ButtonTone::Overlay,
                            ("size", "small") => size = ButtonSize::Small,
                            ("size", "regular") => size = ButtonSize::Regular,
                            ("size", "large") => size = ButtonSize::Large,
                            ("tone", _) => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "button tone must be `primary`, `secondary`, `destructive`, `ghost`, or `overlay`",
                                ));
                            }
                            ("size", _) => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "button size must be `small`, `regular`, or `large`",
                                ));
                            }
                            _ => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "button options are `tone`, `size`, and `disabled`",
                                ));
                            }
                        }
                    }
                    self.expect_symbol(')')?;
                    action
                } else {
                    self.expect_symbol(')')?;
                    let (action_line, action_column) = self.location();
                    self.expect_symbol('{')?;
                    let statements = self.parse_action_body_after_open()?;
                    let action = format!("__ame_inline_{}", self.next_inline_action);
                    self.next_inline_action += 1;
                    self.inline_actions.insert(action.clone(), statements);
                    self.inline_action_lines
                        .insert(action.clone(), (action_line, action_column));
                    action
                };
                if !crate::icons::names().any(|known| known == icon_name) {
                    return Err(self.error_here(format!("unknown Ame icon `{icon_name}`")));
                }
                Ok(Widget::Button {
                    label: icon_name.clone(),
                    action,
                    tone,
                    size,
                    tooltip: None,
                    disabled,
                    loading,
                    icon_name: Some(icon_name),
                    content: None,
                })
            }
            "Button" => {
                self.expect_symbol('(')?;
                let label = self.take_string("button label")?;
                let mut tone = ButtonTone::Primary;
                let mut size = ButtonSize::Regular;
                let mut disabled = None;
                let mut loading = None;
                let mut icon_name: Option<String> = None;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("action name")?;
                    let mut seen_options = HashSet::new();
                    while self.at_symbol(',') {
                        self.advance();
                        let (option_line, option_column) = self.location();
                        let option = self.take_ident("button option")?;
                        self.expect_symbol(':')?;
                        if !seen_options.insert(option.clone()) {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("button option `{option}` is repeated"),
                            ));
                        }
                        if option == "disabled" {
                            disabled = Some(self.parse_expression()?);
                            continue;
                        }
                        if option == "loading" {
                            loading = Some(self.parse_expression()?);
                            continue;
                        }
                        if option == "icon" {
                            let (icon_line, icon_column) = self.location();
                            let name = self.take_string("icon name")?;
                            if !crate::icons::names().any(|known| known == name) {
                                return Err(self.error_at(
                                    icon_line,
                                    icon_column,
                                    format!("unknown Ame icon `{name}`"),
                                ));
                            }
                            icon_name = Some(name);
                            continue;
                        }
                        let value = self.take_ident("button option value")?;
                        match (option.as_str(), value.as_str()) {
                            ("tone", "primary") => tone = ButtonTone::Primary,
                            ("tone", "secondary") => tone = ButtonTone::Secondary,
                            ("tone", "destructive") => tone = ButtonTone::Destructive,
                            ("size", "small") => size = ButtonSize::Small,
                            ("size", "regular") => size = ButtonSize::Regular,
                            ("size", "large") => size = ButtonSize::Large,
                            ("tone", _) => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "button tone must be `primary`, `secondary`, `destructive`, `ghost`, or `overlay`",
                                ));
                            }
                            ("size", _) => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "button size must be `small`, `regular`, or `large`",
                                ));
                            }
                            _ => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "button options are `tone`, `size`, `disabled`, and `loading`",
                                ));
                            }
                        }
                    }
                    self.expect_symbol(')')?;
                    action
                } else {
                    self.expect_symbol(')')?;
                    let (action_line, action_column) = self.location();
                    self.expect_symbol('{')?;
                    let statements = self.parse_action_body_after_open()?;
                    let action = format!("__ame_inline_{}", self.next_inline_action);
                    self.next_inline_action += 1;
                    self.inline_actions.insert(action.clone(), statements);
                    self.inline_action_lines
                        .insert(action.clone(), (action_line, action_column));
                    action
                };
                let content = if self.at_symbol('{') {
                    self.advance();
                    let mut children = Vec::new();
                    while !self.at_symbol('}') {
                        if matches!(self.current().kind, TokenKind::Eof) {
                            return Err(self.error_here("unterminated Button content block"));
                        }
                        children.push(self.parse_widget()?);
                    }
                    self.expect_symbol('}')?;
                    if children.is_empty() {
                        return Err(self.error_here("Button content block must contain a view"));
                    }
                    Some(Box::new(if children.len() == 1 {
                        children.remove(0)
                    } else {
                        // Multiple direct children use the same compact horizontal
                        // arrangement as a native icon-and-label button.
                        Widget::Stack {
                            axis: StackAxis::Horizontal,
                            spacing: 8,
                            align_items: Some(CrossAlignment::Center),
                            children,
                        }
                    }))
                } else {
                    None
                };
                Ok(Widget::Button {
                    label,
                    action,
                    tone,
                    size,
                    tooltip: None,
                    disabled,
                    loading,
                    icon_name,
                    content,
                })
            }
            "FormField" => {
                self.expect_symbol('(')?;
                let label = self.take_string("form field label")?;
                let error_binding = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("error")?;
                    self.expect_symbol(':')?;
                    Some(self.take_control_binding("String error binding")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::FormField {
                    label,
                    error_binding,
                    child: Box::new(child),
                })
            }
            "TextField" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String binding or row field")?;
                self.expect_symbol(',')?;
                let placeholder = self.take_string("text field placeholder")?;
                let mut action = None;
                let mut submit_action = None;
                let mut invalid = None;
                let mut password = None;
                let mut allow_reveal = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("TextField option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "action" if action.is_none() => {
                            let name = self.take_ident("text change action")?;
                            if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                            }
                            action = Some(name);
                        }
                        "invalid" if invalid.is_none() => invalid = Some(self.parse_expression()?),
                        "password" if password.is_none() => {
                            password = Some(self.parse_expression()?)
                        }
                        "allow_reveal" if allow_reveal.is_none() => {
                            allow_reveal = Some(self.parse_expression()?)
                        }
                        "submit_action" if submit_action.is_none() => {
                            submit_action = Some(self.take_ident("text submit action")?);
                        }
                        "action" | "invalid" | "submit_action" | "password" | "allow_reveal" => {
                            return Err(
                                self.error_here(format!("TextField option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(
                                self.error_here(format!("unknown TextField option `{option}`"))
                            );
                        }
                    }
                }
                let action = match action {
                    Some(action) => action,
                    None => self.take_control_action(&binding, "text change action")?,
                };
                self.expect_symbol(')')?;
                Ok(Widget::TextField {
                    binding,
                    placeholder,
                    action,
                    submit_action,
                    invalid,
                    password,
                    allow_reveal,
                })
            }
            "TextArea" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String binding or row field")?;
                self.expect_symbol(',')?;
                let placeholder = self.take_string("text area placeholder")?;
                self.expect_symbol(',')?;
                let height = self.take_u32("text area height")?;
                let mut action = None;
                let mut submit_action = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("TextArea option")?;
                    self.expect_symbol(':')?;
                    let slot = match option.as_str() {
                        "action" => &mut action,
                        "submit_action" => &mut submit_action,
                        _ => {
                            return Err(
                                self.error_here(format!("unknown TextArea option `{option}`"))
                            );
                        }
                    };
                    if slot.is_some() {
                        return Err(
                            self.error_here(format!("TextArea option `{option}` is repeated"))
                        );
                    }
                    *slot = Some(self.take_ident("TextArea action")?);
                }
                let action = match action {
                    Some(action) => action,
                    None => self.take_control_action(&binding, "text change action")?,
                };
                self.expect_symbol(')')?;
                Ok(Widget::TextArea {
                    binding,
                    placeholder,
                    height,
                    action,
                    submit_action,
                })
            }
            "Svg" => {
                self.expect_symbol('(')?;
                let source = self.take_string("SVG source")?;
                self.expect_symbol(',')?;
                let width = self.take_u32("SVG width")?;
                let height = self.take_u32_after_comma("SVG height")?;
                self.expect_symbol(')')?;
                Ok(Widget::Svg {
                    source,
                    width,
                    height,
                })
            }
            "Icon" => {
                self.expect_symbol('(')?;
                let name = self.take_string("icon name")?;
                self.expect_symbol(',')?;
                let size = self.take_u32("icon size")?;
                let color = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("color")?;
                    self.expect_symbol(':')?;
                    let (color_line, color_column) = self.location();
                    let color = self.take_string("#RRGGBB icon color")?;
                    if color.len() != 7
                        || !color.starts_with('#')
                        || !color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
                    {
                        return Err(self.error_at(
                            color_line,
                            color_column,
                            "icon color must use #RRGGBB",
                        ));
                    }
                    Some(color)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                if !(8..=256).contains(&size) {
                    return Err(self.error_here("icon size must be between 8 and 256"));
                }
                if crate::icons::svg(&name, size).is_none() {
                    return Err(self.error_here(format!("unknown Ame icon `{name}`")));
                }
                Ok(Widget::Icon { name, size, color })
            }
            "Image" => {
                self.expect_symbol('(')?;
                let source = self.take_string("base64 image data URI")?;
                self.expect_symbol(',')?;
                let width = self.take_u32("image width")?;
                let height = self.take_u32_after_comma("image height")?;
                self.expect_symbol(')')?;
                Ok(Widget::Image {
                    source,
                    width,
                    height,
                })
            }
            "AssetImage" => {
                self.expect_symbol('(')?;
                let asset_id = self.take_string("asset ID")?;
                self.expect_symbol(',')?;
                let revision = u64::from(self.take_u32("asset revision")?);
                let width = self.take_u32_after_comma("image width")?;
                let height = self.take_u32_after_comma("image height")?;
                self.expect_symbol(')')?;
                Ok(Widget::AssetImage {
                    asset_id,
                    revision,
                    width,
                    height,
                })
            }
            "Checkbox" => {
                self.expect_symbol('(')?;
                let label = self.take_string("checkbox label")?;
                self.expect_symbol(',')?;
                let binding = self.take_control_binding("Bool binding or row field")?;
                let mut mixed = None;
                let mut action = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Checkbox option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "mixed" if mixed.is_none() => mixed = Some(self.parse_expression()?),
                        "action" if action.is_none() => {
                            let name = self.take_ident("checkbox change action")?;
                            if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                            }
                            action = Some(name);
                        }
                        "mixed" | "action" => {
                            return Err(
                                self.error_here(format!("Checkbox option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(
                                self.error_here(format!("unknown Checkbox option `{option}`"))
                            );
                        }
                    }
                }
                let action = match action {
                    Some(action) => action,
                    None => self.take_control_action(&binding, "checkbox change action")?,
                };
                self.expect_symbol(')')?;
                Ok(Widget::Checkbox {
                    label,
                    binding,
                    mixed,
                    action,
                })
            }
            "Rating" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("Int rating binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_u32("rating maximum")?;
                let action = self.take_control_action(&binding, "rating change action")?;
                self.expect_symbol(')')?;
                if !(1..=10).contains(&max) {
                    return Err(self.error_here("Rating max must be between 1 and 10"));
                }
                Ok(Widget::Rating {
                    binding,
                    max: max as u8,
                    action,
                })
            }
            "If" => {
                self.expect_symbol('(')?;
                let condition = self.parse_expression()?;
                self.expect_symbol(')')?;
                let then_widget = self.parse_widget_block()?;
                let else_widget = if matches!(&self.current().kind, TokenKind::Ident(word) if word == "else")
                {
                    self.advance();
                    Some(Box::new(self.parse_widget_block()?))
                } else {
                    None
                };
                Ok(Widget::If {
                    condition,
                    then_widget: Box::new(then_widget),
                    else_widget,
                })
            }
            "Responsive" | "Adaptive" => {
                self.expect_symbol('(')?;
                let mut breakpoint = 640;
                while !self.at_symbol(')') {
                    let key = self.take_ident("breakpoint option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "breakpoint" | "width" => {
                            breakpoint = self.take_u32("breakpoint width")?;
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown Responsive option `{other}`; expected `breakpoint`"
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
                self.expect_symbol('{')?;
                let mut narrow = None;
                let mut wide = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("Responsive branch (narrow or wide)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "narrow" => {
                            if narrow.is_some() {
                                return Err(
                                    self.error_here("duplicate `narrow:` branch in Responsive")
                                );
                            }
                            narrow = Some(widget);
                        }
                        "wide" => {
                            if wide.is_some() {
                                return Err(
                                    self.error_here("duplicate `wide:` branch in Responsive")
                                );
                            }
                            wide = Some(widget);
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown Responsive branch `{other}`; expected `narrow` or `wide`"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let narrow = narrow
                    .ok_or_else(|| self.error_here("Responsive requires `narrow: <Widget>`"))?;
                let wide =
                    wide.ok_or_else(|| self.error_here("Responsive requires `wide: <Widget>`"))?;
                Ok(Widget::Responsive {
                    breakpoint,
                    narrow: Box::new(narrow),
                    wide: Box::new(wide),
                })
            }
            "Async" | "AsyncBoundary" => {
                self.expect_symbol('(')?;
                let binding = self.take_ident("async binding identifier")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut loading = None;
                let mut error = None;
                let mut cancelled = None;
                let mut timeout = None;
                let mut content = None;
                while !self.at_symbol('}') {
                    let branch = self
                        .take_ident("async branch (loading, error, cancelled, timeout, content)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "loading" => {
                            if loading.is_some() {
                                return Err(self.error_here("duplicate `loading:` branch in Async"));
                            }
                            loading = Some(widget);
                        }
                        "error" => {
                            if error.is_some() {
                                return Err(self.error_here("duplicate `error:` branch in Async"));
                            }
                            error = Some(widget);
                        }
                        "cancelled" => {
                            if cancelled.is_some() {
                                return Err(
                                    self.error_here("duplicate `cancelled:` branch in Async")
                                );
                            }
                            cancelled = Some(widget);
                        }
                        "timeout" => {
                            if timeout.is_some() {
                                return Err(self.error_here("duplicate `timeout:` branch in Async"));
                            }
                            timeout = Some(widget);
                        }
                        "content" | "ready" => {
                            if content.is_some() {
                                return Err(self.error_here("duplicate `content:` branch in Async"));
                            }
                            content = Some(widget);
                        }
                        other => {
                            return Err(self.error_here(format!("unknown Async branch `{other}`; expected `loading`, `error`, `cancelled`, `timeout`, or `content`")));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let loading =
                    loading.ok_or_else(|| self.error_here("Async requires `loading: <Widget>`"))?;
                let content =
                    content.ok_or_else(|| self.error_here("Async requires `content: <Widget>`"))?;
                Ok(Widget::AsyncBoundary {
                    binding,
                    loading: Box::new(loading),
                    error: error.map(Box::new),
                    cancelled: cancelled.map(Box::new),
                    timeout: timeout.map(Box::new),
                    content: Box::new(content),
                })
            }
            "EditableText" => {
                self.expect_symbol('(')?;
                let binding = self.take_ident("editable text binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("commit action")?;
                let mut cancel_action = None;
                let mut non_empty = true;
                while self.at_symbol(',') {
                    self.advance();
                    let key = self.take_ident("editable text option (cancel_action, non_empty)")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "cancel" | "cancel_action" => {
                            cancel_action = Some(self.take_ident("cancel action")?);
                        }
                        "non_empty" => {
                            non_empty = self.take_bool("non_empty boolean")?;
                        }
                        other => {
                            return Err(
                                self.error_here(format!("unknown EditableText option `{other}`"))
                            );
                        }
                    }
                }
                self.expect_symbol(')')?;
                Ok(Widget::EditableText {
                    binding,
                    action,
                    cancel_action,
                    non_empty,
                })
            }
            "SyncScroll" => {
                self.expect_symbol('(')?;
                self.expect_symbol('[')?;
                let mut views = Vec::new();
                while !self.at_symbol(']') {
                    views.push(self.take_ident("synced view identifier")?);
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(']')?;
                let mut proportional = true;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("mode")?;
                    self.expect_symbol(':')?;
                    let mode = self.take_ident("scroll sync mode")?;
                    proportional = mode == "proportional";
                }
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::SyncScroll {
                    views,
                    proportional,
                    child: Box::new(child),
                })
            }
            "Modal" => {
                self.expect_symbol('(')?;
                self.expect_keyword("is_open")?;
                self.expect_symbol(':')?;
                let id = self.take_ident("modal Bool binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("on_close")?;
                self.expect_symbol(':')?;
                let dismiss_action = self.take_ident("modal close action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut base = None;
                let mut overlay = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("Modal branch (base, content)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "base" => base = Some(widget),
                        "content" | "overlay" => overlay = Some(widget),
                        other => {
                            return Err(self.error_here(format!(
                                "unknown Modal branch `{other}`; expected `base` or `content`"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let base =
                    base.ok_or_else(|| self.error_here("Modal requires `base: <Widget>`"))?;
                let overlay =
                    overlay.ok_or_else(|| self.error_here("Modal requires `content: <Widget>`"))?;
                // Keep modal rendering, focus restoration, and dismissal on the
                // established ManagedOverlay path; this syntax only packages
                // its common always-modal settings and explicit close action.
                Ok(Widget::ManagedOverlay {
                    id,
                    modal: true,
                    escape_dismiss: true,
                    focus_return: true,
                    dismiss_action: Some(dismiss_action),
                    base: Box::new(base),
                    overlay: Box::new(overlay),
                })
            }
            "ManagedOverlay" => {
                self.expect_symbol('(')?;
                let id = self.take_ident("overlay id")?;
                let mut modal = true;
                let mut escape_dismiss = true;
                let mut focus_return = true;
                let mut dismiss_action = None;
                while self.at_symbol(',') {
                    self.advance();
                    let key = self.take_ident(
                        "overlay option (modal, escape_dismiss, focus_return, dismiss_action)",
                    )?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "modal" | "modality" => modal = self.take_bool("modal boolean")?,
                        "escape" | "escape_dismiss" => {
                            escape_dismiss = self.take_bool("escape_dismiss boolean")?
                        }
                        "focus_return" => focus_return = self.take_bool("focus_return boolean")?,
                        "dismiss" | "dismiss_action" => {
                            dismiss_action = Some(self.take_ident("overlay dismiss action")?)
                        }
                        other => {
                            return Err(
                                self.error_here(format!("unknown ManagedOverlay option `{other}`"))
                            );
                        }
                    }
                }
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut base = None;
                let mut overlay = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("ManagedOverlay branch (base, overlay)")?;
                    self.expect_symbol(':')?;
                    let w = self.parse_widget()?;
                    match branch.as_str() {
                        "base" => base = Some(w),
                        "overlay" => overlay = Some(w),
                        other => {
                            return Err(
                                self.error_here(format!("unknown ManagedOverlay branch `{other}`"))
                            );
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let base = base
                    .ok_or_else(|| self.error_here("ManagedOverlay requires `base: <Widget>`"))?;
                let overlay = overlay.ok_or_else(|| {
                    self.error_here("ManagedOverlay requires `overlay: <Widget>`")
                })?;
                Ok(Widget::ManagedOverlay {
                    id,
                    modal,
                    escape_dismiss,
                    focus_return,
                    dismiss_action,
                    base: Box::new(base),
                    overlay: Box::new(overlay),
                })
            }
            "CompositeInput" => {
                self.expect_symbol('(')?;
                let label = if self.at_symbol(')') {
                    String::new()
                } else {
                    self.take_string("composite input label")?
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut children = Vec::new();
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                Ok(Widget::CompositeInput { label, children })
            }
            "EmptyState" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection identifier")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut on_empty = None;
                let mut content = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("EmptyState branch (empty, content)")?;
                    self.expect_symbol(':')?;
                    let w = self.parse_widget()?;
                    match branch.as_str() {
                        "empty" | "on_empty" | "onboarding" => on_empty = Some(w),
                        "content" | "items" => content = Some(w),
                        other => {
                            return Err(
                                self.error_here(format!("unknown EmptyState branch `{other}`"))
                            );
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let on_empty = on_empty
                    .ok_or_else(|| self.error_here("EmptyState requires `empty: <Widget>`"))?;
                let content = content
                    .ok_or_else(|| self.error_here("EmptyState requires `content: <Widget>`"))?;
                Ok(Widget::EmptyState {
                    collection,
                    on_empty: Box::new(on_empty),
                    content: Box::new(content),
                })
            }
            "ForEach" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection binding")?;
                self.expect_symbol(',')?;
                let item_name = self.take_ident("item name")?;
                self.expect_symbol(',')?;
                self.expect_keyword("key")?;
                self.expect_symbol(':')?;
                let key_field = self.take_ident("stable key field")?;
                let previous_visible_types = self.visible_types.clone();
                if self.visible_types.contains_key(&item_name) {
                    return Err(self.error_here(format!(
                        "ForEach item name `{item_name}` shadows an existing state or row"
                    )));
                }
                let record_name = self.collection_records.get(&collection).ok_or_else(|| {
                    self.error_here(format!(
                        "ForEach source `{collection}` must be a declared List<Record> state or binding"
                    ))
                })?;
                let row_fields = self.record_fields.get(record_name).ok_or_else(|| {
                    self.error_here(format!("unknown record type `{record_name}`"))
                })?;
                self.visible_types
                    .insert(item_name.clone(), AmeType::ListRecord);
                for (field, ty) in row_fields {
                    self.visible_types
                        .insert(format!("{item_name}.{field}"), *ty);
                    insert_record_path_types(
                        &format!("{item_name}.{field}"),
                        *ty,
                        &self.record_fields,
                        &mut self.visible_types,
                    );
                }
                let (mut filter, mut sort_by, mut sort_descending) = (None, None, false);
                let (mut height, mut row_height, mut overscan) = (None, None, None);
                let mut adaptive_grid: Option<AdaptiveGridOptions> = None;
                while self.at_symbol(',') {
                    self.advance();
                    let (option_line, option_column) = self.location();
                    let option = self.take_ident("ForEach option")?;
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
                                        format!("sort_order must be `ascending` or `descending`, got `{other}`"),
                                    ));
                                }
                            };
                        }
                        "min_item_width" | "max_columns" | "max_item_width" | "spacing" => {
                            if height.is_none() {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "grid options require `height`, `row_height`, and `overscan` first",
                                ));
                            }
                            match option.as_str() {
                                "min_item_width" => {
                                    let min_item_width =
                                        self.take_u32("minimum grid item width")?;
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
                                    let max_item_width =
                                        self.take_u32("maximum grid item width")?;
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
                                _ => {}
                            }
                        }
                        "height" | "row_height" | "overscan" => {
                            let target = match option.as_str() {
                                "height" => &mut height,
                                "row_height" => &mut row_height,
                                _ => &mut overscan,
                            };
                            if target.is_some() {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    format!("duplicate ForEach option `{option}`"),
                                ));
                            }
                            *target = Some(self.take_u32("ForEach window value")?);
                        }
                        "where" | "sort_by" => {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("duplicate ForEach option `{option}`"),
                            ));
                        }
                        _ => {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("unknown ForEach option `{option}`"),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let window_option_count = [height, row_height, overscan]
                    .into_iter()
                    .filter(Option::is_some)
                    .count();
                if window_option_count != 0 && window_option_count != 3 {
                    return Err(self.error_here(
                        "windowed ForEach requires `height`, `row_height`, and `overscan`",
                    ));
                }
                if let (Some(height), Some(row_height), Some(overscan)) =
                    (height, row_height, overscan)
                    && (height == 0
                        || height > 16_384
                        || row_height == 0
                        || row_height > 4096
                        || overscan > 64)
                {
                    return Err(self.error_here(
                        "ForEach height must be 1–16384, row_height 1–4096, and overscan at most 64",
                    ));
                }
                let source_id = format!("ame_foreach_{}", self.next_tree_source);
                self.next_tree_source += 1;
                let body = self.parse_widget_block()?;
                self.visible_types = previous_visible_types;
                Ok(Widget::ForEach {
                    collection,
                    item_name,
                    key_field,
                    filter,
                    sort_by,
                    sort_descending,
                    height,
                    row_height,
                    overscan,
                    adaptive_grid,
                    source_id,
                    body: Box::new(body),
                })
            }
            "Tree" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("tree row collection")?;
                let mut fields = HashMap::new();
                let mut actions = HashMap::new();
                let mut option_names = HashSet::new();
                let mut height = 360;
                let mut row_height = 28;
                let mut overscan = 3;
                while self.at_symbol(',') {
                    self.advance();
                    let (option_line, option_column) = self.location();
                    let option = self.take_ident("Tree field or action option")?;
                    if !option_names.insert(option.clone()) {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate Tree option `{option}`"),
                        ));
                    }
                    self.expect_symbol(':')?;
                    if option == "height" || option == "row_height" || option == "overscan" {
                        let value = self.take_u32("Tree layout value")?;
                        let target = match option.as_str() {
                            "height" => &mut height,
                            "row_height" => &mut row_height,
                            _ => &mut overscan,
                        };
                        *target = value;
                        continue;
                    }
                    let is_action = matches!(option.as_str(), "select_action" | "toggle_action");
                    let is_field = matches!(
                        option.as_str(),
                        "key" | "depth" | "label" | "has_children" | "expanded" | "selected"
                    );
                    if !is_action && !is_field {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("unknown Tree option `{option}`"),
                        ));
                    }
                    let value = self.take_ident("Tree field or action name")?;
                    let target = if is_action { &mut actions } else { &mut fields };
                    if target.insert(option.clone(), value).is_some() {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate Tree option `{option}`"),
                        ));
                    }
                }
                self.expect_symbol(')')?;
                if height == 0 || row_height == 0 || overscan > 64 {
                    return Err(self.error_here(
                        "Tree height and row_height must be positive; overscan must be 0–64",
                    ));
                }
                let source_id = format!("ame_tree_{}", self.next_tree_source);
                self.next_tree_source += 1;
                let required = |map: &HashMap<String, String>, key: &str| {
                    map.get(key)
                        .cloned()
                        .ok_or_else(|| self.error_here(format!("Tree requires `{key}: ...`")))
                };
                Ok(Widget::Tree {
                    collection,
                    height,
                    row_height,
                    overscan,
                    source_id,
                    key_field: required(&fields, "key")?,
                    depth_field: required(&fields, "depth")?,
                    label_field: required(&fields, "label")?,
                    has_children_field: required(&fields, "has_children")?,
                    expanded_field: required(&fields, "expanded")?,
                    selected_field: required(&fields, "selected")?,
                    select_action: required(&actions, "select_action")?,
                    toggle_action: required(&actions, "toggle_action")?,
                })
            }
            "Table" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("table row collection")?;
                let mut key_field = None;
                let mut height = 480;
                let mut row_height = 34;
                let mut overscan = 4;
                let mut horizontal_scroll = None;
                let mut frozen_columns = 0usize;
                let mut sort_action = None;
                let mut sort_field = None;
                let mut sort_descending = None;
                let mut filter = None;
                let mut selected_field = None;
                let mut select_action = None;
                let mut options = HashSet::new();
                while self.at_symbol(',') {
                    self.advance();
                    let (line, column) = self.location();
                    let option = self.take_ident("Table option")?;
                    if !options.insert(option.clone()) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate Table option `{option}`"),
                        ));
                    }
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "key" => key_field = Some(self.take_ident("stable row key field")?),
                        "height" => height = self.take_u32("Table height")?,
                        "row_height" => row_height = self.take_u32("Table row height")?,
                        "overscan" => overscan = self.take_u32("Table overscan")?,
                        "horizontal_scroll" => {
                            horizontal_scroll =
                                Some(self.take_u32("Table horizontal viewport width")?)
                        }
                        "frozen_columns" => {
                            frozen_columns = self.take_u32("Table frozen column count")? as usize
                        }
                        "sort_action" => sort_action = Some(self.take_ident("Table sort action")?),
                        "sort_field" => {
                            sort_field = Some(self.take_ident("Table sort field binding")?)
                        }
                        "sort_descending" => {
                            sort_descending = Some(self.take_ident("Table sort direction binding")?)
                        }
                        "filter" => filter = Some(self.take_ident("Table filter text binding")?),
                        "selected" => {
                            selected_field = Some(self.take_ident("Table selected field")?)
                        }
                        "select_action" => {
                            select_action = Some(self.take_ident("Table selection action")?)
                        }
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown Table option `{option}`"),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if height <= row_height || row_height == 0 || overscan > 64 {
                    return Err(self.error_here("Table height must exceed row_height; row_height must be positive and overscan 0–64"));
                }
                if horizontal_scroll.is_some_and(|width| width == 0 || width > 32768) {
                    return Err(
                        self.error_here("Table horizontal_scroll must be between 1 and 32768")
                    );
                }
                self.expect_symbol('{')?;
                let mut columns = Vec::new();
                let mut column_fields = HashSet::new();
                while !self.at_symbol('}') {
                    let (line, column) = self.location();
                    self.expect_keyword("Column")?;
                    self.expect_symbol('(')?;
                    let field = self.take_ident("Table record field")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("Table column heading")?;
                    let mut width = None;
                    if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("width")?;
                        self.expect_symbol(':')?;
                        width = Some(self.take_u32("Table column width")?);
                    }
                    self.expect_symbol(')')?;
                    if width == Some(0) || width.is_some_and(|width| width > 32768) {
                        return Err(self.error_at(
                            line,
                            column,
                            "Table column width must be between 1 and 32768",
                        ));
                    }
                    if !column_fields.insert(field.clone()) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate Table column field `{field}`"),
                        ));
                    }
                    if label.trim().is_empty() || label.chars().count() > 128 {
                        return Err(self.error_at(
                            line,
                            column,
                            "Table headings must contain 1–128 characters",
                        ));
                    }
                    columns.push(TableColumn {
                        field,
                        label,
                        width,
                    });
                    // Keep the DSL limit aligned with the public Rust table
                    // builder, while bounding per-row layout and hit-test work.
                    if columns.len() > 64 {
                        return Err(self.error_at(
                            line,
                            column,
                            "Table supports at most 64 columns",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if columns.is_empty() {
                    return Err(self.error_here("Table requires at least one Column"));
                }
                if frozen_columns > 0
                    && (horizontal_scroll.is_none() || frozen_columns >= columns.len())
                {
                    return Err(self.error_here(
                        "Table frozen_columns requires horizontal_scroll and must leave at least one scrollable column",
                    ));
                }
                let source_id = format!("ame_table_{}", self.next_tree_source);
                self.next_tree_source += 1;
                Ok(Widget::Table {
                    collection,
                    key_field: key_field
                        .ok_or_else(|| self.error_here("Table requires `key: field`"))?,
                    height,
                    row_height,
                    overscan,
                    horizontal_scroll,
                    source_id,
                    sort_action,
                    sort_field,
                    sort_descending,
                    filter,
                    selected_field,
                    select_action,
                    columns,
                    frozen_columns,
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

                while !self.at_symbol(')') {
                    let key = self.take_ident("drop target option (action, accepts, preview)")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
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
                                format!("unknown drop target option `{other}`; expected `action`, `accepts`, or `preview`"),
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
                let action = action
                    .ok_or_else(|| self.error_here("DropTarget requires `action: <name>`"))?;
                let child = self.parse_widget_block()?;
                Ok(Widget::DropTarget {
                    action,
                    accepts,
                    preview,
                    child: Box::new(child),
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
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident(
                        "virtual list option (min_item_width, max_columns, max_item_width, spacing, variable_height)",
                    )?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "variable_height" => {
                            variable_height = Some(self.parse_expression()?);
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
                                "unknown virtual list option `{other}`; expected min_item_width, max_columns, max_item_width, spacing, or variable_height"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let body = self.parse_widget_block()?;
                Ok(Widget::VirtualList {
                    collection,
                    item_name,
                    key_field,
                    height,
                    row_height,
                    overscan,
                    adaptive_grid,
                    variable_height,
                    body: Box::new(body),
                })
            }
            _ if self.at_symbol('(') => {
                self.advance();
                let mut arguments = Vec::new();
                if !self.at_symbol(')') {
                    let starts_named_argument = matches!(self.current().kind, TokenKind::Ident(_))
                        && self
                            .tokens
                            .get(self.cursor + 1)
                            .is_some_and(|token| token.kind == TokenKind::Symbol(':'));
                    if !starts_named_argument {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("unknown widget or component `{kind}`"),
                        ));
                    }
                    loop {
                        let arg_name = self.take_ident("component argument name")?;
                        self.expect_symbol(':')?;
                        let expression = self.parse_expression()?;
                        arguments.push((arg_name, expression));
                        if !self.at_symbol(',') {
                            break;
                        }
                        self.advance();
                    }
                }
                self.expect_symbol(')')?;
                let children = if self.at_symbol('{') {
                    Some(Box::new(self.parse_widget_block()?))
                } else {
                    None
                };
                self.record_symbol(&kind, super::SymbolKind::Component, &symbol_token, false);
                Ok(Widget::ComponentCall {
                    name: kind,
                    arguments,
                    children,
                })
            }
            _ => Err(self.error_at(line, column, format!("unknown widget `{kind}`"))),
        }
    }

    fn parse_expression(&mut self) -> Result<Expr, Diagnostic> {
        const MAX_PARSE_DEPTH: usize = 128;
        if self.recursion_depth >= MAX_PARSE_DEPTH {
            return Err(self.error_here("parser nesting exceeds the 128-level limit"));
        }
        let check_limits = self.expression_parse_depth == 0;
        self.expression_parse_depth += 1;
        self.recursion_depth += 1;
        let result = self.parse_expression_inner();
        self.recursion_depth -= 1;
        self.expression_parse_depth -= 1;
        match result {
            Ok(expression) if check_limits && !expression_within_limits(&expression) => {
                Err(self
                    .error_here("expression exceeds the 32,768-node or 128-level nesting limit"))
            }
            result => result,
        }
    }

    fn parse_expression_inner(&mut self) -> Result<Expr, Diagnostic> {
        let left = self.parse_or()?;
        let left = if self.current().kind == TokenKind::Coalesce {
            self.advance();
            Expr::Coalesce {
                left: Box::new(left),
                right: Box::new(self.parse_expression()?),
            }
        } else {
            left
        };
        if self.at_symbol('?') {
            self.advance();
            let mut when_true = self.parse_expression()?;
            self.expect_symbol(':')?;
            let mut when_false = self.parse_expression()?;
            let true_is_null = is_null_literal(&when_true);
            let false_is_null = is_null_literal(&when_false);
            if true_is_null ^ false_is_null {
                let value_branch = if true_is_null {
                    &when_false
                } else {
                    &when_true
                };
                if !expression_within_limits(value_branch) {
                    return Err(self.error_here(
                        "expression exceeds the 32,768-node or 128-level nesting limit",
                    ));
                }
                if let Ok(value_type) = check_expression(value_branch, &self.visible_types) {
                    let optional_type = match value_type {
                        AmeType::Optional(_) => Some(value_type),
                        AmeType::Int => Some(AmeType::Optional(ScalarType::Int)),
                        AmeType::Float => Some(AmeType::Optional(ScalarType::Float)),
                        AmeType::Bool => Some(AmeType::Optional(ScalarType::Bool)),
                        AmeType::String => Some(AmeType::Optional(ScalarType::String)),
                        _ => None,
                    };
                    if let Some(optional_type) = optional_type {
                        if true_is_null {
                            when_true = Expr::TypedNull(optional_type);
                            if !matches!(value_type, AmeType::Optional(_)) {
                                when_false = Expr::Optionalize(Box::new(when_false));
                            }
                        } else {
                            when_false = Expr::TypedNull(optional_type);
                            if !matches!(value_type, AmeType::Optional(_)) {
                                when_true = Expr::Optionalize(Box::new(when_true));
                            }
                        }
                    }
                }
            }
            return Ok(Expr::Conditional {
                condition: Box::new(left),
                when_true: Box::new(when_true),
                when_false: Box::new(when_false),
            });
        }
        Ok(left)
    }

    fn parse_or(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_and()?;
        while self.current().kind == TokenKind::Logical(LogicalOp::Or) {
            self.advance();
            expression = Expr::Logical {
                op: LogicalOp::Or,
                left: Box::new(expression),
                right: Box::new(self.parse_and()?),
            };
        }
        Ok(expression)
    }

    fn parse_and(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_comparison()?;
        while self.current().kind == TokenKind::Logical(LogicalOp::And) {
            self.advance();
            expression = Expr::Logical {
                op: LogicalOp::And,
                left: Box::new(expression),
                right: Box::new(self.parse_comparison()?),
            };
        }
        Ok(expression)
    }

    fn parse_comparison(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_sum()?;
        if let TokenKind::Compare(op) = self.current().kind {
            self.advance();
            let mut right = self.parse_sum()?;
            let left_is_null = is_null_literal(&expression);
            let right_is_null = is_null_literal(&right);
            if left_is_null ^ right_is_null {
                let value_branch = if left_is_null { &right } else { &expression };
                if !expression_within_limits(value_branch) {
                    return Err(self.error_here(
                        "expression exceeds the 32,768-node or 128-level nesting limit",
                    ));
                }
                if let Ok(AmeType::Optional(inner)) =
                    check_expression(value_branch, &self.visible_types)
                {
                    let null_type = AmeType::Optional(inner);
                    if left_is_null {
                        expression = Expr::TypedNull(null_type);
                    } else {
                        right = Expr::TypedNull(null_type);
                    }
                }
            }
            if matches!(self.current().kind, TokenKind::Compare(_)) {
                return Err(self.error_here("comparison operators cannot be chained"));
            }
            expression = Expr::Compare {
                op,
                left: Box::new(expression),
                right: Box::new(right),
            };
        }
        Ok(expression)
    }

    fn parse_sum(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_product()?;
        while self.at_symbol('+') || self.at_symbol('-') {
            let op = if self.at_symbol('+') {
                ArithmeticOp::Add
            } else {
                ArithmeticOp::Subtract
            };
            self.advance();
            expression = Expr::Arithmetic {
                op,
                left: Box::new(expression),
                right: Box::new(self.parse_product()?),
            };
        }
        Ok(expression)
    }

    fn parse_product(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_unary()?;
        while self.at_symbol('*') || self.at_symbol('/') || self.at_symbol('%') {
            let op = match self.current().kind {
                TokenKind::Symbol('*') => ArithmeticOp::Multiply,
                TokenKind::Symbol('/') => ArithmeticOp::Divide,
                _ => ArithmeticOp::Remainder,
            };
            self.advance();
            expression = Expr::Arithmetic {
                op,
                left: Box::new(expression),
                right: Box::new(self.parse_unary()?),
            };
        }
        Ok(expression)
    }

    fn parse_unary(&mut self) -> Result<Expr, Diagnostic> {
        const MAX_PARSE_DEPTH: usize = 128;
        if self.recursion_depth >= MAX_PARSE_DEPTH {
            return Err(self.error_here("parser nesting exceeds the 128-level limit"));
        }
        self.recursion_depth += 1;
        let result = self.parse_unary_inner();
        self.recursion_depth -= 1;
        result
    }

    fn parse_unary_inner(&mut self) -> Result<Expr, Diagnostic> {
        if self.at_symbol('-') {
            self.advance();
            return Ok(Expr::Negate(Box::new(self.parse_unary()?)));
        }
        if self.current().kind == TokenKind::Not {
            self.advance();
            return Ok(Expr::Not(Box::new(self.parse_unary()?)));
        }
        self.parse_atom()
    }

    fn parse_widget_block(&mut self) -> Result<Widget, Diagnostic> {
        self.expect_symbol('{')?;
        let children = self.parse_widget_block_children_after_open()?;
        Ok(Widget::Stack {
            axis: StackAxis::Vertical,
            spacing: 0,
            align_items: None,
            children,
        })
    }

    fn parse_widget_block_children(&mut self) -> Result<Vec<Widget>, Diagnostic> {
        self.expect_symbol('{')?;
        self.parse_widget_block_children_after_open()
    }

    fn parse_widget_block_children_after_open(&mut self) -> Result<Vec<Widget>, Diagnostic> {
        let mut children = Vec::new();
        while !self.at_symbol('}') {
            children.push(self.parse_widget()?);
            if self.at_symbol(';') {
                if self.edition == super::AmeEdition::Legacy {
                    return Err(self.error_here(
                        "`;` is not a widget separator in the legacy edition; use edition 2026",
                    ));
                }
                // Edition 2026 treats a semicolon after a widget as an optional
                // separator, matching declaration and action blocks.
                self.advance();
            }
        }
        self.expect_symbol('}')?;
        Ok(children)
    }

    fn parse_atom(&mut self) -> Result<Expr, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Symbol('(') => {
                self.advance();
                let expression = self.parse_expression()?;
                self.expect_symbol(')')?;
                Ok(expression)
            }
            TokenKind::Int(value) => {
                self.advance();
                Ok(Expr::Literal(Value::Int(value)))
            }
            TokenKind::Float(value) => {
                self.advance();
                Ok(Expr::Literal(Value::Float(value)))
            }
            TokenKind::Symbol('-') => {
                self.advance();
                match self.current().kind.clone() {
                    TokenKind::Int(value) => {
                        self.advance();
                        Ok(Expr::Literal(Value::Int(-value)))
                    }
                    TokenKind::Float(value) => {
                        self.advance();
                        Ok(Expr::Literal(Value::Float(-value)))
                    }
                    _ => Err(self.error_here("`-` must precede a numeric literal")),
                }
            }
            TokenKind::String(value) => {
                self.advance();
                Ok(Expr::Literal(Value::String(value)))
            }
            TokenKind::Ident(name) if name == "true" || name == "false" => {
                self.advance();
                Ok(Expr::Literal(Value::Bool(name == "true")))
            }
            TokenKind::Ident(name) if name == "null" => {
                self.advance();
                Ok(Expr::Literal(Value::Optional(None)))
            }
            TokenKind::Ident(name) => {
                let (line, column) = self.location();
                self.advance();
                let modifier = match name.as_str() {
                    "ShiftPressed" => Some(ModifierKey::Shift),
                    "ControlPressed" => Some(ModifierKey::Control),
                    "AltPressed" => Some(ModifierKey::Alt),
                    "SuperPressed" => Some(ModifierKey::Super),
                    _ => None,
                };
                if let Some(key) = modifier {
                    if !self.allow_modifier_expressions {
                        return Err(self.error_at(
                            line,
                            column,
                            "modifier state is only available inside action blocks".to_owned(),
                        ));
                    }
                    return Ok(Expr::Modifier(key));
                }
                if let Some(enum_id) = self.enum_ids.get(&name).copied() {
                    self.expect_symbol('.')?;
                    let (line, column) = self.location();
                    let case = self.take_ident("enum case")?;
                    if !self
                        .enum_variants
                        .get(&enum_id)
                        .is_some_and(|cases| cases.contains(&case))
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("unknown case `{case}` for enum `{name}`"),
                        ));
                    }
                    return Ok(Expr::EnumCase {
                        enum_id,
                        value: case,
                    });
                }
                if matches!(name.as_str(), "Length" | "Count") && self.at_symbol('(') {
                    self.advance();
                    let value = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    return Ok(if name == "Count" {
                        Expr::Count(Box::new(value))
                    } else {
                        Expr::Length(Box::new(value))
                    });
                }
                if self.at_symbol('(') {
                    return self.parse_function_call(&name);
                }
                let mut path = name;
                while self.at_symbol('.') {
                    self.advance();
                    path.push('.');
                    path.push_str(&self.take_ident("field name after `.`")?);
                }
                Ok(Expr::Variable(path))
            }
            _ => Err(self.error_here("expected a literal or state reference")),
        }
    }

    fn parse_function_call(&mut self, name: &str) -> Result<Expr, Diagnostic> {
        let (line, column) = self.location();
        self.expect_symbol('(')?;
        let mut arguments = Vec::new();
        if !self.at_symbol(')') {
            loop {
                arguments.push(self.parse_expression()?);
                if !self.at_symbol(',') {
                    break;
                }
                self.advance();
            }
        }
        self.expect_symbol(')')?;
        let function = self.functions.get(name).cloned().ok_or_else(|| {
            let message = if self.has_later_function(name) {
                format!(
                    "function `{name}` is declared later; move its `fn` declaration before this use"
                )
            } else if let Some(suggestion) =
                closest_suggestion(name, self.functions.keys().map(String::as_str))
            {
                format!("unknown function `{name}`; did you mean `{suggestion}`?")
            } else {
                format!("unknown function `{name}`")
            };
            self.error_at(line, column, message)
        })?;
        if arguments.len() != function.parameters.len() {
            return Err(self.error_at(
                line,
                column,
                format!(
                    "function `{name}` expects {} arguments, got {}",
                    function.parameters.len(),
                    arguments.len()
                ),
            ));
        }
        let mut normalized_arguments = arguments;
        for (argument, parameter) in normalized_arguments.iter_mut().zip(&function.parameters) {
            if is_null_literal(argument) && matches!(parameter.ty, AmeType::Optional(_)) {
                *argument = Expr::TypedNull(parameter.ty);
                continue;
            }
            let actual = check_expression(argument, &self.visible_types).map_err(|message| {
                self.error_at(
                    line,
                    column,
                    format!(
                        "invalid argument for function `{name}` parameter `{}`: {message}",
                        parameter.name
                    ),
                )
            })?;
            if actual == parameter.ty {
                continue;
            }
            if let (AmeType::Optional(inner), actual_scalar) = (parameter.ty, actual) {
                let matches_inner = matches!(
                    (inner, actual_scalar),
                    (ScalarType::Int, AmeType::Int)
                        | (ScalarType::Float, AmeType::Float)
                        | (ScalarType::Bool, AmeType::Bool)
                        | (ScalarType::String, AmeType::String)
                );
                if matches_inner {
                    *argument = Expr::Optionalize(Box::new(argument.clone()));
                    continue;
                }
            }
            return Err(self.error_at(
                line,
                column,
                format!(
                    "function `{name}` parameter `{}` expects {}, got {}",
                    parameter.name,
                    parameter.ty.name(),
                    actual.name()
                ),
            ));
        }
        const MAX_FUNCTION_EXPANSION_NODES: usize = 32_768;
        let argument_sizes = function
            .parameters
            .iter()
            .zip(&normalized_arguments)
            .map(|(parameter, argument)| {
                let size = expanded_expression_size(
                    argument,
                    &HashMap::new(),
                    0,
                    MAX_FUNCTION_EXPANSION_NODES,
                )
                .unwrap_or(MAX_FUNCTION_EXPANSION_NODES + 1);
                (parameter.name.as_str(), size)
            })
            .collect::<HashMap<_, _>>();
        if expanded_expression_size(
            &function.body,
            &argument_sizes,
            0,
            MAX_FUNCTION_EXPANSION_NODES,
        )
        .is_none()
        {
            return Err(self.error_at(
                line,
                column,
                format!(
                    "expanding function `{name}` exceeds the {}-node expression limit",
                    MAX_FUNCTION_EXPANSION_NODES
                ),
            ));
        }
        let substitutions = function
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .zip(normalized_arguments.iter())
            .collect::<HashMap<_, _>>();
        let expanded = substitute_expression(&function.body, &substitutions);
        Ok(expanded)
    }

    fn parse_literal(&mut self) -> Result<Value, Diagnostic> {
        if matches!(&self.current().kind, TokenKind::Ident(name) if name == "null") {
            self.advance();
            return Ok(Value::Optional(None));
        }
        if self.at_symbol('[') {
            self.advance();
            let mut items = Vec::new();
            if !self.at_symbol(']') {
                loop {
                    items.push(self.parse_literal()?);
                    if !self.at_symbol(',') {
                        break;
                    }
                    self.advance();
                    // A trailing comma before the closing bracket is accepted,
                    // matching JSON5 and every mainstream systems language.
                    if self.at_symbol(']') {
                        break;
                    }
                }
            }
            self.expect_symbol(']')?;
            return Ok(Value::List(items));
        }
        if self.at_symbol('{') {
            self.advance();
            let mut fields = BTreeMap::new();
            if !self.at_symbol('}') {
                loop {
                    let key = self.take_ident("record literal field")?;
                    self.expect_symbol(':')?;
                    let value = self.parse_literal()?;
                    if fields.insert(key.clone(), value).is_some() {
                        return Err(
                            self.error_here(format!("duplicate record literal field `{key}`"))
                        );
                    }
                    if !self.at_symbol(',') {
                        break;
                    }
                    self.advance();
                    if self.at_symbol('}') {
                        break;
                    }
                }
            }
            self.expect_symbol('}')?;
            return Ok(Value::Record(fields));
        }
        match self.parse_atom()? {
            Expr::Literal(value) => Ok(value),
            _ => Err(self.error_here("state initial value must be a literal")),
        }
    }

    fn take_string(&mut self, label: &str) -> Result<String, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::String(value) => {
                self.advance();
                Ok(value)
            }
            _ => Err(self.error_here(format!("expected {label}"))),
        }
    }

    fn take_u32(&mut self, label: &str) -> Result<u32, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Int(value) if value >= 0 && value <= u32::MAX as i64 => {
                self.advance();
                Ok(value as u32)
            }
            TokenKind::Ident(name) => match self.constants.get(&name).cloned() {
                Some(Value::Int(value)) if value >= 0 && value <= i64::from(u32::MAX) => {
                    self.advance();
                    Ok(value as u32)
                }
                Some(_) => Err(self.error_here(format!(
                    "constant `{name}` is not a non-negative integer for {label}"
                ))),
                None => Err(self.error_here(format!("expected non-negative {label}"))),
            },
            _ => Err(self.error_here(format!("expected non-negative {label}"))),
        }
    }

    fn take_i32(&mut self, label: &str) -> Result<i32, Diagnostic> {
        let negative = self.at_symbol('-');
        if negative {
            self.advance();
        }
        match self.current().kind.clone() {
            TokenKind::Int(value)
                if (!negative && value <= i32::MAX as i64)
                    || (negative && value <= i32::MAX as i64 + 1) =>
            {
                self.advance();
                let signed = if negative { -value } else { value };
                Ok(signed as i32)
            }
            _ => Err(self.error_here(format!("expected integer {label}"))),
        }
    }

    fn take_bool(&mut self, label: &str) -> Result<bool, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Ident(value) if value == "true" || value == "false" => {
                self.advance();
                Ok(value == "true")
            }
            _ => Err(self.error_here(format!("expected true or false for {label}"))),
        }
    }

    fn take_f64(&mut self, label: &str) -> Result<f64, Diagnostic> {
        let negative = if self.at_symbol('-') {
            self.advance();
            true
        } else {
            false
        };
        let value = match self.current().kind.clone() {
            TokenKind::Float(value) => {
                self.advance();
                value
            }
            TokenKind::Int(value) => {
                self.advance();
                value as f64
            }
            TokenKind::Ident(name) => match self.constants.get(&name).cloned() {
                Some(Value::Float(value)) => {
                    self.advance();
                    value
                }
                Some(Value::Int(value)) => {
                    self.advance();
                    value as f64
                }
                Some(_) => {
                    return Err(
                        self.error_here(format!("constant `{name}` is not numeric for {label}"))
                    );
                }
                None => return Err(self.error_here(format!("expected finite {label}"))),
            },
            _ => return Err(self.error_here(format!("expected finite {label}"))),
        };
        let value = if negative { -value } else { value };
        if !value.is_finite() {
            return Err(self.error_here(format!("{label} must be finite")));
        }
        Ok(value)
    }

    fn take_u32_after_comma(&mut self, label: &str) -> Result<u32, Diagnostic> {
        self.expect_symbol(',')?;
        self.take_u32(label)
    }

    fn take_ident(&mut self, label: &str) -> Result<String, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Ident(value) => {
                self.advance();
                Ok(value)
            }
            _ => Err(self.error_here(format!("expected {label}"))),
        }
    }

    fn take_path(&mut self, label: &str) -> Result<String, Diagnostic> {
        let mut path = self.take_ident(label)?;
        while self.at_symbol('.') {
            self.advance();
            path.push('.');
            path.push_str(&self.take_ident("field name after `.`")?);
        }
        Ok(path)
    }

    fn expect_keyword(&mut self, keyword: &str) -> Result<(), Diagnostic> {
        match &self.current().kind {
            TokenKind::Ident(value) if value == keyword => {
                self.advance();
                Ok(())
            }
            _ => Err(self.error_here(format!("expected `{keyword}`"))),
        }
    }

    fn expect_symbol(&mut self, symbol: char) -> Result<(), Diagnostic> {
        if self.at_symbol(symbol) {
            self.advance();
            Ok(())
        } else {
            Err(self.error_here(format!("expected `{symbol}`")))
        }
    }

    fn expect_type_angle(&mut self, angle: CompareOp) -> Result<(), Diagnostic> {
        if self.current().kind == TokenKind::Compare(angle) {
            self.advance();
            Ok(())
        } else {
            Err(self.error_here(match angle {
                CompareOp::Less => "expected `<` in List<Type>",
                CompareOp::Greater => "expected `>` in List<Type>",
                _ => "invalid internal type delimiter",
            }))
        }
    }

    fn at_symbol(&self, symbol: char) -> bool {
        self.current().kind == TokenKind::Symbol(symbol)
    }

    fn current(&self) -> &Token {
        &self.tokens[self.cursor]
    }

    fn location(&self) -> (usize, usize) {
        (self.current().line, self.current().column)
    }

    fn advance(&mut self) {
        if self.current().kind != TokenKind::Eof {
            self.cursor += 1;
        }
    }

    fn error_here(&self, message: impl Into<String>) -> Diagnostic {
        let (line, column) = self.location();
        self.error_at(line, column, message)
    }

    /// Semantic validation runs after parsing, so the cursor is at EOF. Recover
    /// the location of a named token from the diagnostic instead of pointing
    /// users at the end of the file.
    fn validation_error(&self, message: String) -> Diagnostic {
        let identifier = message.split('`').nth(1).filter(|name| !name.is_empty());
        if let Some(identifier) = identifier.and_then(|identifier| identifier.rsplit('.').next())
            && let Some(token) = self
                .tokens
                .iter()
                .find(|token| matches!(&token.kind, TokenKind::Ident(name) if name == identifier))
        {
            return self.error_at(token.line, token.column, message);
        }
        self.error_here(message)
    }

    fn error_at(&self, line: usize, column: usize, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            source: self.source_name.clone(),
            line,
            column,
            message: message.into(),
            related: Vec::new(),
        }
    }
}

fn diagnostics_into_primary(mut diagnostics: Vec<Diagnostic>) -> Option<Diagnostic> {
    if diagnostics.is_empty() {
        return None;
    }
    let mut primary = diagnostics.remove(0);
    primary.related.extend(diagnostics);
    Some(primary)
}

pub(super) fn validation_children(widget: &Widget) -> Vec<&Widget> {
    match widget {
        Widget::Stack { children, .. }
        | Widget::Wrap { children, .. }
        | Widget::ZStack(children)
        | Widget::Grid { children, .. }
        | Widget::Card(children)
        | Widget::CardStyled { children, .. }
        | Widget::MultiSplit { children, .. }
        | Widget::ScrollView { children, .. }
        | Widget::HorizontalScrollView { children, .. }
        | Widget::Overlay { children, .. } => children.iter().collect(),
        Widget::ForEach { body, .. }
        | Widget::VirtualList { body, .. }
        | Widget::FormField { child: body, .. }
        | Widget::GridSpan { child: body, .. }
        | Widget::DragSource { child: body, .. }
        | Widget::DropTarget { child: body, .. }
        | Widget::ContextMenu { child: body, .. } => vec![body],
        Widget::Positioned { child: body, .. } => vec![body],
        Widget::SplitPane { first, second, .. } => vec![first, second],
        Widget::Opacity { child, .. } | Widget::Scale { child, .. } => vec![child],
        Widget::PaddingXY { child, .. }
        | Widget::Indent { child, .. }
        | Widget::MaxWidth { child, .. }
        | Widget::Frame { child, .. }
        | Widget::MinWidth { child, .. }
        | Widget::Grow { child, .. }
        | Widget::Align { child, .. }
        | Widget::TextWeight { child, .. }
        | Widget::TextContrast { child, .. } => vec![child],
        Widget::Dialog { base, content, .. } => vec![base, content],
        Widget::If {
            then_widget,
            else_widget,
            ..
        } => std::iter::once(then_widget.as_ref())
            .chain(else_widget.iter().map(Box::as_ref))
            .collect(),
        Widget::Responsive { narrow, wide, .. } => vec![narrow.as_ref(), wide.as_ref()],
        Widget::Button {
            content: Some(child),
            ..
        } => vec![child.as_ref()],
        Widget::Tooltip { child, .. }
        | Widget::FocusScope { child, .. }
        | Widget::SharedElement { child, .. }
        | Widget::Material { child, .. }
        | Widget::PointerLighting { child, .. }
        | Widget::SyncScroll { child, .. }
        | Widget::Transformable { child, .. }
        | Widget::NotificationToast { child, .. } => vec![child.as_ref()],
        Widget::CompositeInput { children, .. } => children.iter().collect(),
        Widget::SettingsSection { children, .. } => children.iter().collect(),
        Widget::SettingsCard { children, .. } => children.iter().collect(),
        Widget::AttachedButton { child, .. } => vec![child.as_ref()],
        Widget::ManagedOverlay { base, overlay, .. } => vec![base.as_ref(), overlay.as_ref()],
        Widget::EmptyState {
            on_empty, content, ..
        } => vec![on_empty.as_ref(), content.as_ref()],
        Widget::AsyncBoundary {
            loading,
            error,
            cancelled,
            timeout,
            content,
            ..
        } => std::iter::once(loading.as_ref())
            .chain(error.iter().map(Box::as_ref))
            .chain(cancelled.iter().map(Box::as_ref))
            .chain(timeout.iter().map(Box::as_ref))
            .chain(std::iter::once(content.as_ref()))
            .collect(),
        Widget::Tabs { tabs, .. } => tabs.iter().map(|tab| &tab.content).collect(),
        Widget::ComponentCall { children, .. } => children.iter().map(Box::as_ref).collect(),
        _ => Vec::new(),
    }
}

fn count_slots(widget: &Widget) -> usize {
    usize::from(matches!(widget, Widget::Slot))
        + validation_children(widget)
            .into_iter()
            .map(count_slots)
            .sum::<usize>()
}

fn valid_locale_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !tag.starts_with('-')
        && !tag.ends_with('-')
}

fn localization_references(template: &str) -> Vec<&str> {
    let mut references = Vec::new();
    let mut remainder = template;
    while let Some(start) = remainder.find('{') {
        remainder = &remainder[start + 1..];
        let Some(end) = remainder.find('}') else {
            break;
        };
        if let Some(key) = remainder[..end].trim().strip_prefix("t.") {
            references.push(key);
        }
        remainder = &remainder[end + 1..];
    }
    references
}

fn collect_action_statements<'a>(
    statements: &'a [ActionStatement],
    assignments: &mut Vec<&'a Assignment>,
    conditions: &mut Vec<&'a Expr>,
) {
    for statement in statements {
        match statement {
            ActionStatement::Assignment(assignment) => assignments.push(assignment),
            ActionStatement::If {
                condition,
                then_branch,
                else_branch,
            } => {
                conditions.push(condition);
                collect_action_statements(then_branch, assignments, conditions);
                collect_action_statements(else_branch, assignments, conditions);
            }
        }
    }
}

fn widget_templates(widget: &Widget) -> Vec<&str> {
    let mut templates = Vec::new();
    match widget {
        Widget::Text(value)
        | Widget::Markdown(value)
        | Widget::SelectableText(value)
        | Widget::TextSecondary(value)
        | Widget::TextAccent(value)
        | Widget::Title(value)
        | Widget::Caption(value) => templates.push(value.as_str()),
        Widget::TextSecondarySized(value, _)
        | Widget::TextAccentSized(value, _)
        | Widget::TextSized {
            template: value, ..
        } => templates.push(value.as_str()),
        Widget::Button { label, .. } | Widget::Checkbox { label, .. } => {
            templates.push(label.as_str());
        }
        Widget::TextField { placeholder, .. } | Widget::TextArea { placeholder, .. } => {
            templates.push(placeholder.as_str());
        }
        Widget::Select { options, .. } => {
            templates.extend(options.iter().map(|option| option.label.as_str()));
        }
        Widget::Tabs { tabs, .. } => {
            templates.extend(tabs.iter().map(|tab| tab.label.as_str()));
        }
        Widget::Table { columns, .. } => {
            templates.extend(columns.iter().map(|column| column.label.as_str()));
        }
        Widget::ContextMenu { items, .. } => {
            templates.extend(items.iter().map(|(label, _)| label.as_str()));
        }
        _ => {}
    }
    for child in validation_children(widget) {
        templates.extend(widget_templates(child));
    }
    templates
}

#[cfg(test)]
pub(super) fn parse(source_name: String, source: &str) -> Result<AmeRuntime, Diagnostic> {
    parse_with_edition(source_name, source, super::AmeEdition::Legacy)
}

pub(super) fn parse_with_edition(
    source_name: String,
    source: &str,
    edition: super::AmeEdition,
) -> Result<AmeRuntime, Diagnostic> {
    let tokens = Lexer::new(&source_name, source).lex()?;
    Parser::new(source_name, tokens).parse(edition)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_composite_input_materials_and_shortcut_conflicts() {
        let src = r##"
app StudioAdvanced {
  window { title: "Advanced Studio" size: 800, 600 min_size: 400, 300 }
  theme dark;
  shortcut_conflict {
    strategy: last_wins
    log_conflicts: true
  }

  material LiquidStyle {
    kind: liquid_shape
    roughness: 45
    elevation: 12
  }
  material PaperTexture {
    kind: grain
    grain_density: 80
  }
  material CyberBorder {
    kind: gradient_border
    border_width: 2
  }

  shortcut Primary "S" action save_draft;
  shortcut Primary "S" action save_project;

  action save_draft {}
  action save_project {}

  view {
    VStack(spacing: 8) {
      CompositeInput("Position") {
        Text("X:")
        Text("100")
        Text("Y:")
        Text("200")
      }
      .material(LiquidStyle)
      Card {
        Text("Border Card")
      }
      .material(CyberBorder)
    }
  }
}
"##;
        let runtime =
            parse("advanced_test.ame".into(), src).expect("Advanced features should parse cleanly");
        assert_eq!(runtime.shortcut_conflict().strategy, "last_wins");
        assert!(runtime.shortcut_conflict().log_conflicts);
        assert_eq!(runtime.materials().len(), 3);
        let liquid = runtime.material("LiquidStyle").unwrap();
        assert_eq!(liquid.kind, super::super::MaterialKind::LiquidShape);
        assert_eq!(liquid.elevation, 12.0);

        let grain = runtime.material("PaperTexture").unwrap();
        assert_eq!(grain.kind, super::super::MaterialKind::Grain);

        let border = runtime.material("CyberBorder").unwrap();
        assert_eq!(border.kind, super::super::MaterialKind::GradientBorder);
        assert_eq!(border.border_width, 2.0);
    }

    #[test]
    fn parse_managed_overlay_empty_state_transformable_and_window_snap() {
        let src = r##"
app StudioWorkflow {
  window { title: "Studio" size: 800, 600 min_size: 400, 300 }
  theme dark;
  window_snap {
    snap_to: [screen_edges, sibling_windows]
    gap: 8
  }
  workspace {
    persist: [window_geometry, pane_sizes, open_documents]
    restore: on_launch
  }

  record Layer { id: Int; name: String; }
  bind layers: List<Layer> = [];

  view {
    VStack(spacing: 8) {
      ManagedOverlay(confirm_dialog, modal: true, escape: true, focus_return: true) {
        base: EmptyState(layers) {
          empty: Text("レイヤーがありません。新規作成してください。")
          content: Text("レイヤー一覧")
        }
        overlay: Card {
          Text("削除しますか？")
        }
      }
      Card {
        Text("Transform Box")
      }
      .transformable(handles: [corners, edges], aspect_ratio: preserve, snap: 8)
      .toast(on_success: "Saved successfully", on_failure: "Save failed")
    }
  }
}
"##;
        let runtime =
            parse("workflow_test.ame".into(), src).expect("Workflow declarations should parse");
        let snap = runtime.window_snap();
        assert_eq!(snap.gap, 8);
        assert_eq!(snap.snap_to.len(), 2);

        let ws = runtime.workspace_restore();
        assert!(ws.restore_on_launch);
        assert_eq!(ws.persist_items.len(), 3);
    }

    #[test]
    fn parse_settings_and_inline_editable_text_and_sync_scroll() {
        let src = r##"
app ConfigApp {
  window { title: "Settings" size: 800, 600 min_size: 400, 300 }
  theme dark;
  setting accent_color: String = "#00f0ff" { label: "アクセントカラー" }
  setting scale: Float in 0.8..1.5 = 1.0 { label: "UIスケール" }
  setting compact_mode: Bool = false;

  bind layer_name: String = "Shape 1";
  action rename_layer;
  action cancel_rename;

  view {
    VStack(spacing: 8) {
      EditableText(layer_name, action: rename_layer, cancel_action: cancel_rename, non_empty: true)
      SyncScroll([timeline_header, timeline_tracks], mode: proportional) {
        Text("Scroll synced tracks")
      }
    }
  }
}
"##;
        let runtime =
            parse("config_app.ame".into(), src).expect("Settings and EditableText should parse");
        let accent = runtime
            .setting("accent_color")
            .expect("accent_color setting exists");
        assert_eq!(accent.label.as_deref(), Some("アクセントカラー"));

        let scale = runtime.setting("scale").expect("scale setting exists");
        assert_eq!(scale.min, Some(0.8));
        assert_eq!(scale.max, Some(1.5));
    }

    #[test]
    fn parse_declarative_material_system_and_pointer_lighting() {
        let src = r#"
app MaterialShowcase {
  window { title: "Liquid Studio" size: 800, 600 min_size: 400, 300 }
  theme dark;
  material GlassCard {
    kind: liquid_glass
    blur: 24
    refraction: 35
    specular_border: 1
    iridescence: 15
  }
  material NeonGlow {
    kind: bloom
    intensity: 150
    radius: 12
  }
  material SoftButton {
    kind: neumorphic
    elevation: 4
    light_angle: 135
  }
  view {
    VStack(spacing: 12) {
      Card {
        Text("Liquid Glass Card")
      }
      .material(GlassCard)
      .pointer_lighting(true)

      Button("Neon Action", action: submit)
        .material(NeonGlow)
    }
  }
  action submit;
}
"#;
        let runtime =
            parse("material_test.ame".into(), src).expect("Material declarations should parse");
        let glass = runtime
            .material("GlassCard")
            .expect("GlassCard material should exist");
        assert_eq!(glass.kind, super::super::MaterialKind::LiquidGlass);
        assert_eq!(glass.blur, 24.0);
        assert_eq!(glass.refraction, 0.35);
        assert_eq!(glass.specular_border, 1.0);

        let neon = runtime
            .material("NeonGlow")
            .expect("NeonGlow material should exist");
        assert_eq!(neon.kind, super::super::MaterialKind::Bloom);
        assert_eq!(neon.intensity, 1.5);
        assert_eq!(neon.radius, 12.0);

        let soft = runtime
            .material("SoftButton")
            .expect("SoftButton material should exist");
        assert_eq!(soft.kind, super::super::MaterialKind::Neumorphic);
        assert_eq!(soft.elevation, 4.0);
        assert_eq!(soft.light_angle, 135.0);
    }

    #[test]
    fn parse_async_boundary_and_shared_element() {
        let src = r#"
app AsyncSharedTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  bind project_status: String = "loading";
  view {
    VStack(spacing: 8) {
      Async(project_status) {
        loading: Text("プロジェクト読込中...")
        error: Text("読込に失敗しました")
        content: Text("読込完了")
      }
      Card {
        Text("Hero Card")
      }.shared_element("hero_banner")
    }
  }
}
"#;
        let runtime = parse("async_test.ame".into(), src);
        assert!(
            runtime.is_ok(),
            "AsyncBoundary and SharedElement should parse successfully: {:?}",
            runtime.err()
        );
    }

    #[test]
    fn parse_accessibility_adaptation_block() {
        let src = r#"
app A11yTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  accessibility {
    high_contrast: true
    reduced_motion: false
  }
  view {
    Text("A11y Test")
  }
}
"#;
        let runtime =
            parse("a11y_test.ame".into(), src).expect("Accessibility adaptation should parse");
        let a11y = runtime.accessibility_adaptation();
        assert!(a11y.high_contrast);
        assert!(!a11y.reduced_motion);
    }

    #[test]
    fn parse_tooltip_and_focus_scope_modifiers() {
        let src = r#"
app TooltipFocusTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  view {
    VStack(spacing: 8) {
      Text("Hover me")
        .tooltip("ヘルプテキスト", shortcut: "Ctrl+H", delay: 500)
      Text("Modal panel")
        .focus_scope(trap: true)
    }
  }
}
"#;
        let runtime = parse("tooltip_focus_test.ame".into(), src);
        assert!(
            runtime.is_ok(),
            "Tooltip and FocusScope should parse successfully: {:?}",
            runtime.err()
        );
    }

    #[test]
    fn parse_responsive_layout_declaration() {
        let src = r#"
app ResponsiveTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  view {
    Responsive(breakpoint: 720) {
      narrow: VStack(spacing: 4) {
        Text("Mobile / Compact")
      }
      wide: HStack(spacing: 8) {
        Text("Desktop / Full")
      }
    }
  }
}
"#;
        let runtime = parse("responsive_test.ame".into(), src);
        assert!(
            runtime.is_ok(),
            "Responsive layout should parse successfully: {:?}",
            runtime.err()
        );
    }

    #[test]
    fn parse_semantic_drop_target_declaration() {
        let src = r#"
app DropTargetTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action import_asset;
  view {
    DropTarget(action: import_asset, accepts: [File, Image], preview: insertion_marker) {
      Text("Drop files here")
    }
  }
}
"#;
        let runtime = parse("drop_target_test.ame".into(), src);
        assert!(
            runtime.is_ok(),
            "Semantic DropTarget should parse successfully: {:?}",
            runtime.err()
        );
    }

    #[test]
    fn parse_command_with_undo_redo_and_history_recording() {
        let src = r#"
app CommandUndoTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action restore_previous_name;
  action reapply_name;
  command rename_item {
    label: "名前の変更"
    shortcut: "F2"
    undo: restore_previous_name
    redo: reapply_name
  }
  view {
    Text("Command Test")
  }
}
"#;
        let mut runtime =
            parse("command_test.ame".into(), src).expect("should parse command declaration");
        let meta = runtime
            .action_metadata("rename_item")
            .expect("rename_item meta exists");
        assert_eq!(meta.undo_action.as_deref(), Some("restore_previous_name"));
        assert_eq!(meta.redo_action.as_deref(), Some("reapply_name"));
        assert_eq!(meta.label.as_deref(), Some("名前の変更"));

        assert!(!runtime.can_undo());
        assert!(!runtime.can_redo());

        // Simulate invoking command and recording history
        runtime.record_history("rename_item");
        assert!(runtime.can_undo());
        assert!(!runtime.can_redo());

        // Perform undo
        let undo_act = runtime.undo();
        assert_eq!(undo_act.as_deref(), Some("restore_previous_name"));
        assert!(!runtime.can_undo());
        assert!(runtime.can_redo());

        // Perform redo
        let redo_act = runtime.redo();
        assert_eq!(redo_act.as_deref(), Some("reapply_name"));
        assert!(runtime.can_undo());
        assert!(!runtime.can_redo());
    }

    #[test]
    fn parse_selection_model_declaration() {
        let src = r#"
app SelectionModelTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  selection timeline_layers {
    mode: multiple
    keyboard_nav: true
    range_key_shift: true
    toggle_key_primary: true
  }
  selection active_tab {
    mode: single
    keyboard_nav: false
  }
  view {
    Text("Selection Model Test")
  }
}
"#;
        let runtime = parse("sel_test.ame".into(), src).expect("should parse selection models");
        let layers_sel = runtime
            .selection_model("timeline_layers")
            .expect("timeline_layers selection model exists");
        assert_eq!(layers_sel.mode, super::super::SelectionMode::Multiple);
        assert!(layers_sel.keyboard_nav);
        assert!(layers_sel.range_key_shift);
        assert!(layers_sel.toggle_key_primary);

        let tab_sel = runtime
            .selection_model("active_tab")
            .expect("active_tab selection model exists");
        assert_eq!(tab_sel.mode, super::super::SelectionMode::Single);
        assert!(!tab_sel.keyboard_nav);
    }

    #[test]
    fn parse_action_with_declarative_metadata_and_auto_shortcut() {
        let src = r#"
app ActionMetaTest {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action rename_item {
    label: "名前の変更"
    shortcut: "Primary R"
    palette: true
    context_menu: true
    description: "選択中のアイテム名をインライン編集"
  }
  action delete_item {
    label: "アイテムを削除"
    shortcut: "Delete"
    palette: true
    context_menu: true
  }
  action plain_action;
  view {
    Text("Action Discovery Test")
  }
}
"#;
        let runtime = parse("meta_test.ame".into(), src).expect("should parse successfully");
        let meta = runtime
            .action_metadata("rename_item")
            .expect("rename_item should have metadata");
        assert_eq!(meta.label.as_deref(), Some("名前の変更"));
        assert_eq!(meta.shortcut.as_deref(), Some("Primary R"));
        assert!(meta.palette);
        assert!(meta.context_menu);
        assert_eq!(
            meta.description.as_deref(),
            Some("選択中のアイテム名をインライン編集")
        );

        let palette = runtime.palette_actions();
        assert_eq!(palette.len(), 2);

        // Verify shortcut was synthesized automatically
        assert!(runtime.has_shortcuts());
    }

    #[test]
    fn parse_button_with_options_and_diagnostics() {
        let valid_src = r#"
app TestApp {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action submit;
  bind active: Bool = true;
  view {
    VStack(spacing: 8) {
      Button("Click Me", action: submit, tone: primary, size: small, disabled: !active)
      IconButton("play", action: submit, tone: secondary, size: large)
    }
  }
}
"#;
        let parsed = parse("test.ame".into(), valid_src);
        assert!(
            parsed.is_ok(),
            "Failed to parse valid button Ame source: {:?}",
            parsed.err()
        );

        let invalid_tone_src = r#"
app TestApp {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action submit;
  view {
    Button("Click Me", action: submit, tone: unknown_tone)
  }
}
"#;
        let err = parse("test.ame".into(), invalid_tone_src).unwrap_err();
        assert!(
            err.message.contains(
                "button tone must be `primary`, `secondary`, `destructive`, `ghost`, or `overlay`"
            ),
            "Expected tone diagnostic, got: {}",
            err.message
        );

        let invalid_option_src = r#"
app TestApp {
  window { title: "Test" size: 800, 600 min_size: 400, 300 }
  theme dark;
  action submit;
  view {
    Button("Click Me", action: submit, invalid_opt: true)
  }
}
"#;
        let err = parse("test.ame".into(), invalid_option_src).unwrap_err();
        assert!(
            err.message
                .contains("button options are `tone`, `size`, `disabled`, and `loading`"),
            "Expected options diagnostic, got: {}",
            err.message
        );
    }

    #[test]
    fn parse_offset_modifier_lower_to_view_tree() {
        let src = r#"
app OffsetDemo {
  window { title: "Offset" size: 640, 480 min_size: 400, 300 }
  bind shift_x: Int = 20;
  view {
    VStack(spacing: 8) {
      Button("Static", action: noop)
      Button("Moved", action: noop).offset(shift_x, 12)
    }
  }
  action noop;
}
"#;
        let mut runtime = parse("offset.ame".into(), src).expect("offset modifier should parse");
        fn find_button(node: &crate::view::ViewNode, label: &str) -> Option<crate::view::ViewId> {
            if matches!(&node.kind, crate::view::ViewKind::Button { label: value, .. } if value == label)
            {
                return Some(node.id);
            }
            node.children
                .iter()
                .find_map(|child| find_button(child, label))
        }
        fn find_offset(node: &crate::view::ViewNode) -> Option<(i32, i32)> {
            if let crate::view::ViewKind::Offset { x, y } = &node.kind {
                return Some((*x, *y));
            }
            node.children.iter().find_map(find_offset)
        }
        let tree = runtime.view_tree().unwrap();
        assert_eq!(find_offset(&tree.root), Some((20, 12)));

        runtime.set_binding("shift_x", Value::Int(64)).unwrap();
        let tree = runtime.view_tree().unwrap();
        assert_eq!(find_offset(&tree.root), Some((64, 12)));
        let moved = find_button(&tree.root, "Moved").unwrap();
        assert!(find_button(&tree.root, "Static").is_some());
        let _ = moved;
    }
}
