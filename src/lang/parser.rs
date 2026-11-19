/// Widget keywords reserved from user declarations.
///
/// `.ame` builtin widgets dispatch by keyword before the component-call
/// fallback, so a user component or function named like a builtin would be
/// silently unreachable at call sites. Reject those names at declaration
/// time with a diagnostic instead.
pub(crate) const RESERVED_WIDGET_NAMES: &[&str] = &[
    "Accordion",
    "Adaptive",
    "AdaptiveGrid",
    "AdaptiveLabel",
    "Align",
    "AnimatedVisibility",
    "AssetImage",
    "Async",
    "AsyncBoundary",
    "AttachedButton",
    "Badge",
    "Breadcrumb",
    "Button",
    "Canvas",
    "Pressable",
    "Caption",
    "Card",
    "Center",
    "Checkbox",
    "ColorPicker",
    "ColorSwatches",
    "Column",
    "Command",
    "CommandPalette",
    "CompositeInput",
    "CurveEditor",
    "DatePicker",
    "Diff",
    "Divider",
    "DragSource",
    "DragValue",
    "DropTarget",
    "GestureSurface",
    "DropdownButton",
    "EditableText",
    "EmptyState",
    "FontPicker",
    "ForEach",
    "FormField",
    "Grid",
    "GridSpan",
    "Grow",
    "HStack",
    "HitArea",
    "Horizontal",
    "HorizontalScrollView",
    "HorizontalVirtualList",
    "Ledger",
    "Icon",
    "IconButton",
    "If",
    "Image",
    "Indent",
    "Keybinding",
    "Label",
    "ManagedOverlay",
    "Markdown",
    "MaxWidth",
    "MinWidth",
    "Modal",
    "MultiSplit",
    "NavigationItem",
    "Option",
    "Overlay",
    "Padding",
    "Pagination",
    "Positioned",
    "ProgressBar",
    "Rating",
    "Responsive",
    "ScrollView",
    "Select",
    "SelectableText",
    "SettingsCard",
    "SettingsRow",
    "SettingsSection",
    "ShortcutCategory",
    "ShortcutEditor",
    "ShortcutGroup",
    "Slider",
    "Spacer",
    "SplitPane",
    "Stepper",
    "Surface",
    "Svg",
    "Swatch",
    "Switch",
    "SyncScroll",
    "Tab",
    "Table",
    "Tabs",
    "Text",
    "TextArea",
    "TextField",
    "Timeline",
    "Title",
    "Tree",
    "UnitPicker",
    "VStack",
    "ValueSlider",
    "Vertical",
    "VirtualList",
    "Wrap",
    "ZStack",
    "DockSpace",
    "DockPanel",
];

pub(crate) fn reserved_widget_name(name: &str) -> bool {
    RESERVED_WIDGET_NAMES.contains(&name)
}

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

#[path = "parser/lexer.rs"]
mod lexer;
use lexer::*;
#[path = "parser/actions.rs"]
mod actions;
#[path = "parser/app_config.rs"]
mod app_config;
#[path = "parser/declarations.rs"]
mod declarations;
#[path = "parser/expressions.rs"]
mod expressions;
#[path = "parser/modifiers.rs"]
mod modifiers;
#[path = "parser/reader.rs"]
mod reader;
#[path = "parser/validation.rs"]
pub(crate) mod validation;
#[path = "parser/widgets.rs"]
mod widgets;
pub(crate) use validation::*;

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
    lazy_bindings: HashSet<String>,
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

    /// Component parameters accept the scalar/record types of
    /// `take_declared_scalar_type` plus `List<RecordType>` for list-row
    /// parameters (`component UserCard(items: List<ItemRow>) { ForEach(items, item, key: id) { ... } }`).
    fn take_component_parameter_type(&mut self) -> Result<(AmeType, Option<String>), Diagnostic> {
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
        let ty = self.take_declared_scalar_type("component parameter type")?;
        Ok((ty, None))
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
        let mut undoable_bindings: HashSet<String> = HashSet::new();
        let mut records = HashMap::new();
        let mut enum_variants = HashMap::new();
        let mut collection_types = HashMap::new();
        let mut view = None;
        let mut components = HashMap::new();
        // Imports are expanded before the app body; defer component bodies so they can
        // resolve root records and bindings declared later in the app.
        let mut deferred_components = Vec::new();
        let mut deferred_component_names = HashSet::new();
        let mut actions = HashMap::new();
        let mut action_metadata: HashMap<String, super::ActionMetadata> = HashMap::new();
        let mut selection_models: HashMap<String, super::SelectionModel> = HashMap::new();
        let mut undo_spec = super::UndoSpec::default();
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
        let mut translations: HashMap<String, HashMap<String, super::TranslationEntry>> =
            HashMap::new();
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
                        self.optional_symbol(';');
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
                "undoable" => {
                    self.expect_keyword("bind")?;
                    let (name, ty, value, item_type) =
                        self.parse_state(super::SymbolKind::Binding)?;
                    if states.contains_key(&name) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate state or binding `{name}`"),
                        ));
                    }
                    if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                        return Err(self.error_at(
                            line,
                            column,
                            "binding names beginning with `__ame_binding_update_` are reserved",
                        ));
                    }
                    undoable_bindings.insert(name.clone());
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
                    if reserved_widget_name(&name) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("`{name}` is a built-in widget name and cannot be used for a component; choose another name"),
                        ));
                    }
                    self.record_symbol(&name, super::SymbolKind::Component, &symbol_token, true);
                    if components.contains_key(&name)
                        || deferred_component_names.contains(&name)
                        || self.functions.contains_key(&name)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate declaration `{name}`; function and component names share one namespace"),
                        ));
                    }
                    let start = self.cursor;
                    let end = self.skip_component_declaration()?;
                    deferred_component_names.insert(name.clone());
                    deferred_components.push((name, start, end));
                }
                "fn" => {
                    let symbol_token = self.current().clone();
                    let name = self.take_ident("function name")?;
                    self.record_symbol(&name, super::SymbolKind::Function, &symbol_token, true);
                    if self.functions.contains_key(&name)
                        || components.contains_key(&name)
                        || deferred_component_names.contains(&name)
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
                    if stmts.is_empty() && !is_file_dialog && name != "undo" && name != "redo" {
                        host_actions.insert(name.clone());
                    }
                    actions.insert(name, stmts);
                }
                _ => {
                    let mut config_ctx = app_config::AppConfigContext {
                        undo: &mut undo_spec,
                        selection_models: &mut selection_models,
                        accessibility: &mut accessibility,
                        materials: &mut materials,
                        settings: &mut settings,
                        window_snap: &mut window_snap,
                        workspace_restore: &mut workspace_restore,
                        shortcut_conflict: &mut shortcut_conflict,
                        shortcuts: &mut shortcuts,
                        native_menus: &mut native_menus,
                        translations: &mut translations,
                        translation_locale_binding: &mut translation_locale_binding,
                        translation_fallback_locale: &mut translation_fallback_locale,
                    };
                    if !self.parse_app_config_declaration(
                        declaration.as_str(),
                        &mut config_ctx,
                        line,
                        column,
                    )? {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("unknown app declaration `{declaration}`"),
                        ));
                    }
                }
            }
        }
        self.expect_symbol('}')?;
        let after_app = self.cursor;
        for (name, start, end) in deferred_components {
            self.cursor = start;
            let component = self.parse_component()?;
            if self.cursor != end {
                return Err(self.error_here(format!(
                    "component `{name}` did not consume its complete declaration"
                )));
            }
            components.insert(name, component);
        }
        self.cursor = after_app;
        self.symbol_occurrences
            .sort_by_key(|symbol| (symbol.range.start_line, symbol.range.start_character));
        if self.current().kind != TokenKind::Eof {
            return Err(self.error_here("unexpected content after app declaration"));
        }
        let window = window.ok_or_else(|| self.error_here("missing `window` block"))?;
        let view = view.ok_or_else(|| self.error_here("missing `view` block"))?;

        self.validate_translations_and_menus(
            translation_locale_binding.as_deref(),
            translation_fallback_locale.as_deref(),
            &translations,
            &state_types,
            &view,
            &components,
            &shortcuts,
            &native_menus,
            &actions,
        )?;
        self.validate_state_and_collection_types(
            &collection_types,
            &states,
            &state_types,
            &records,
            &enum_variants,
        )?;
        actions.extend(std::mem::take(&mut self.inline_actions));
        action_lines.extend(std::mem::take(&mut self.inline_action_lines));

        self.validate_actions_and_assignments(&actions, &action_lines, &state_types)?;
        self.validate_view_and_components(
            &view,
            &components,
            &state_types,
            &actions,
            &host_actions,
            &mut host_action_types,
            &bindings,
            &records,
            &collection_types,
        )?;
        let mut virtual_list_key_fields = HashMap::new();
        super::collect_virtual_list_key_fields(&view, &mut virtual_list_key_fields);
        let mut select_option_ids = HashMap::new();
        super::collect_select_option_ids(&view, &mut select_option_ids);
        let mut action_toasts = HashMap::new();
        super::collect_toast_proposals(&view, &mut action_toasts);
        for component in components.values() {
            super::collect_toast_proposals(&component.body, &mut action_toasts);
        }
        for component in components.values() {
            super::collect_virtual_list_key_fields(&component.body, &mut virtual_list_key_fields);
        }
        // Virtual-list source IDs are unique per widget occurrence
        // (`ame_virtual_list_N` / `ame_hvirtual_list_N`), allocated in AST
        // declaration order. Collecting them here — both branches of every
        // If included — makes the sorted source table, and therefore the
        // `ame-vl-{index}-0` IDs, stable across rebuilds regardless of
        // which branches lower (REQ-374/REQ-379).
        let mut virtual_tree_sources = Vec::new();
        super::collect_virtual_tree_sources(&view, &mut virtual_tree_sources);
        for component in components.values() {
            super::collect_virtual_tree_sources(&component.body, &mut virtual_tree_sources);
        }
        let mut virtual_list_sources: Vec<_> = virtual_tree_sources;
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
        let undoable_initial: Vec<(String, Value)> = undoable_bindings
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    states
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| Value::String(String::new())),
                )
            })
            .collect();
        let undo_limit = undo_spec.limit.unwrap_or(100);
        // The validation tracks (payload type, first widget) per host action
        // to produce actionable mismatch diagnostics (REQ-182); the runtime
        // keeps only the payload type.
        let host_action_types: HashMap<String, AmeType> = host_action_types
            .into_iter()
            .map(|(name, (ty, _))| (name, ty))
            .collect();
        let lazy_bindings = std::mem::take(&mut self.lazy_bindings);
        let undoable_log = match undo_spec.byte_budget {
            Some(budget) => crate::undo::UndoHistory::with_memory_budget(
                undoable_initial,
                undo_limit,
                budget,
                super::value::undoable_snapshot_estimated_bytes,
            ),
            None => crate::undo::UndoHistory::new(undoable_initial, undo_limit),
        };
        Ok(AmeRuntime {
            assets: crate::asset::AssetStore::default(),
            lowering_notes: std::cell::RefCell::new(Vec::new()),
            last_valid_select_ids: std::cell::RefCell::new(HashMap::new()),
            undoable_bindings,
            undoable_log,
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
            select_option_ids,
            action_toasts,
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
            toast_queue: crate::notification::ToastQueue::default(),
            backup_history: crate::backup::BackupHistory::default(),
            search_registry: crate::search::SavedSearchRegistry::default(),
            backup_failure_notify: false,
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
            component_memo: std::cell::RefCell::new(HashMap::new()),
            component_dependency_scans: std::cell::RefCell::new(HashMap::new()),
            component_memo_hits: std::cell::Cell::new(0),
            component_memo_misses: std::cell::Cell::new(0),
            current_modifiers: crate::event::KeyModifiers::default(),
            pending_actions: Vec::new(),
            pending_shortcut_capture: None,
            virtual_list_ranges: HashMap::new(),
            virtual_list_totals: HashMap::new(),
            virtual_list_window_starts: HashMap::new(),
            layout_motion_interpolation: false,
            haptic_sink: None,
            pending_haptics: Vec::new(),
            cached_view_tree: std::cell::RefCell::new(None),
            view_binding_dependencies: std::cell::RefCell::new(HashSet::new()),
            virtual_list_key_fields,
            binding_generations,
            validated_virtual_list_generations,
            binding_spans,
            lazy_bindings,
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
#[path = "parser/tests.rs"]
mod tests;
