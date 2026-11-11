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
#[path = "parser/declarations.rs"]
mod declarations;
#[path = "parser/actions.rs"]
mod actions;
#[path = "parser/expressions.rs"]
mod expressions;
#[path = "parser/modifiers.rs"]
mod modifiers;
#[path = "parser/widgets.rs"]
mod widgets;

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
        // Imports are expanded before the app body; defer component bodies so they can
        // resolve root records and bindings declared later in the app.
        let mut deferred_components = Vec::new();
        let mut deferred_component_names = HashSet::new();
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
                && !value_matches_type(&ty, None, value, &records, &enum_variants)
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
                super::validate_virtual_list_keys(&items, key_field).map_err(|message| {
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

    pub(super) fn take_string(&mut self, label: &str) -> Result<String, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::String(value) => {
                self.advance();
                Ok(value)
            }
            _ => Err(self.error_here(format!("expected {label}"))),
        }
    }

    pub(super) fn take_u32(&mut self, label: &str) -> Result<u32, Diagnostic> {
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

    pub(super) fn take_i32(&mut self, label: &str) -> Result<i32, Diagnostic> {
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

    pub(super) fn take_bool(&mut self, label: &str) -> Result<bool, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Ident(value) if value == "true" || value == "false" => {
                self.advance();
                Ok(value == "true")
            }
            _ => Err(self.error_here(format!("expected true or false for {label}"))),
        }
    }

    pub(super) fn take_f64(&mut self, label: &str) -> Result<f64, Diagnostic> {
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

    pub(super) fn take_u32_after_comma(&mut self, label: &str) -> Result<u32, Diagnostic> {
        self.expect_symbol(',')?;
        self.take_u32(label)
    }

    pub(super) fn take_ident(&mut self, label: &str) -> Result<String, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Ident(value) => {
                self.advance();
                Ok(value)
            }
            _ => Err(self.error_here(format!("expected {label}"))),
        }
    }

    pub(super) fn take_path(&mut self, label: &str) -> Result<String, Diagnostic> {
        let mut path = self.take_ident(label)?;
        while self.at_symbol('.') {
            self.advance();
            path.push('.');
            path.push_str(&self.take_ident("field name after `.`")?);
        }
        Ok(path)
    }

    pub(super) fn expect_keyword(&mut self, keyword: &str) -> Result<(), Diagnostic> {
        match &self.current().kind {
            TokenKind::Ident(value) if value == keyword => {
                self.advance();
                Ok(())
            }
            _ => Err(self.error_here(format!("expected `{keyword}`"))),
        }
    }

    pub(super) fn expect_symbol(&mut self, symbol: char) -> Result<(), Diagnostic> {
        if self.at_symbol(symbol) {
            self.advance();
            Ok(())
        } else {
            Err(self.error_here(format!("expected `{symbol}`")))
        }
    }

    pub(super) fn expect_type_angle(&mut self, angle: CompareOp) -> Result<(), Diagnostic> {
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

    pub(super) fn at_symbol(&self, symbol: char) -> bool {
        self.current().kind == TokenKind::Symbol(symbol)
    }

    pub(super) fn current(&self) -> &Token {
        &self.tokens[self.cursor]
    }

    pub(super) fn location(&self) -> (usize, usize) {
        (self.current().line, self.current().column)
    }

    pub(super) fn advance(&mut self) {
        if self.current().kind != TokenKind::Eof {
            self.cursor += 1;
        }
    }

    pub(super) fn error_here(&self, message: impl Into<String>) -> Diagnostic {
        let (line, column) = self.location();
        self.error_at(line, column, message)
    }

    /// Semantic validation runs after parsing, so the cursor is at EOF. Recover
    /// the location of a named token from the diagnostic instead of pointing
    /// users at the end of the file.
    pub(super) fn validation_error(&self, message: String) -> Diagnostic {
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

    pub(super) fn error_at(&self, line: usize, column: usize, message: impl Into<String>) -> Diagnostic {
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
#[path = "parser/tests.rs"]
mod tests;
