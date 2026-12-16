use super::*;

impl Parser {
    #[allow(dead_code)]
    pub(crate) fn parse(self, edition: super::AmeEdition) -> Result<AmeRuntime, Diagnostic> {
        self.parse_with_translations(edition, None)
    }

    pub(crate) fn parse_with_translations(
        mut self,
        edition: super::AmeEdition,
        external_translations: Option<&super::ExternalTranslations>,
    ) -> Result<AmeRuntime, Diagnostic> {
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
        for name in super::VIEWPORT_DIMENSIONS {
            states.insert(name.to_owned(), Value::Float(0.0));
            state_types.insert(name.to_owned(), AmeType::Float);
            self.visible_types.insert(name.to_owned(), AmeType::Float);
        }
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
        let mut translation_literal_locale = None;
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
                "breakpoint" => {
                    let name_token = self.current().clone();
                    let name = self.take_ident("breakpoint name")?;
                    self.record_symbol(&name, super::SymbolKind::Constant, &name_token, true);
                    if self.breakpoints.contains_key(&name) || states.contains_key(&name) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate state, binding, constant, or breakpoint `{name}`"),
                        ));
                    }
                    self.expect_symbol('=')?;
                    let width = self.take_u32("breakpoint width")?;
                    if !(96..=16384).contains(&width) {
                        return Err(self.error_at(
                            line,
                            column,
                            "breakpoint width must be between 96 and 16384 logical pixels",
                        ));
                    }
                    self.breakpoints.insert(name.clone(), width);
                    self.constants
                        .insert(name.clone(), Value::Int(i64::from(width)));
                    self.visible_types.insert(name.clone(), AmeType::Int);
                    state_types.insert(name.clone(), AmeType::Int);
                    states.insert(name, Value::Int(i64::from(width)));
                    self.optional_symbol(';');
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
                "svg" | "svg_asset" => {
                    let name_token = self.current().clone();
                    let name = self.take_ident("SVG asset name")?;
                    self.record_symbol(&name, super::SymbolKind::Constant, &name_token, true);
                    if self.svg_assets.contains_key(&name)
                        || self.constants.contains_key(&name)
                        || states.contains_key(&name)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate state, binding, constant, or SVG asset `{name}`"),
                        ));
                    }
                    self.expect_symbol('=')?;
                    let source = self.resolve_svg_source("SVG asset source")?;
                    crate::cap_policy::validate_svg_source_len(source.len())
                        .map_err(|err| self.error_at(line, column, err))?;
                    self.svg_assets.insert(name, source);
                    self.optional_symbol(';');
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
                        translation_literal_locale: &mut translation_literal_locale,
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
        for (name, size) in super::VIEWPORT_DIMENSIONS
            .into_iter()
            .zip([window.width, window.height])
        {
            states.insert(name.to_owned(), Value::Float(size));
        }
        let view = view.ok_or_else(|| self.error_here("missing `view` block"))?;

        if let Some(ext) = external_translations {
            for (locale, entries) in &ext.catalogs {
                translations
                    .entry(locale.clone())
                    .or_default()
                    .extend(entries.clone());
            }
            if translation_locale_binding.is_none() && translation_literal_locale.is_none() {
                translation_locale_binding = ext.locale_binding.clone();
                translation_literal_locale = ext.literal_locale.clone();
            }
            if translation_fallback_locale.is_none() {
                translation_fallback_locale = ext.fallback_locale.clone();
            }
        }

        self.validate_translations_and_menus(
            super::validation::TranslationMenuValidationSpec {
                translation_locale_binding: translation_locale_binding.as_deref(),
                translation_literal_locale: translation_literal_locale.as_deref(),
                translation_fallback_locale: translation_fallback_locale.as_deref(),
                window_title: &window.title,
                translations: &translations,
                state_types: &state_types,
                view: &view,
                components: &components,
                shortcuts: &shortcuts,
                native_menus: &native_menus,
                actions: &actions,
            },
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
        // REQ-471: diagnose ambiguous static gradient initializers at check
        // time instead of letting headless layout fail during `amec measure`.
        super::lower::validate_gradient_picker_literals(&view, &states)
            .map_err(|message| self.validation_error(message))?;
        // REQ-491: diagnose semicolon-separated CurveEditor points at check
        // time instead of failing later when the view tree is lowered.
        super::lower::validate_curve_editor_literals(&view, &states)
            .map_err(|message| self.validation_error(message))?;
        self.validate_view_and_components(super::validation::ViewValidationCtx {
            view: &view,
            components: &components,
            state_types: &state_types,
            actions: &actions,
            host_actions: &host_actions,
            host_action_types: &mut host_action_types,
            bindings: &bindings,
            records: &records,
            collection_types: &collection_types,
        })?;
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
        // `ame-vl-{index}-{ordinal}` IDs, stable across rebuilds regardless of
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
        let host_action_types: HashMap<String, Vec<AmeType>> = host_action_types;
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
        let mut static_entries = Vec::new();
        let mut binding_handles = HashMap::new();
        let mut binding_handle_names = HashMap::new();
        let mut sorted_bindings: Vec<&String> = bindings.iter().collect();
        sorted_bindings.sort();
        for name in sorted_bindings {
            if let Some(val) = states.get(name) {
                let slot = static_entries.len() as u32;
                let handle = crate::retained_tree::BindingHandle::static_slot(slot);
                static_entries.push((
                    crate::retained_tree::StatePath::from_dotted(name),
                    val.clone(),
                ));
                binding_handles.insert(name.clone(), handle);
                binding_handle_names.insert(handle, name.clone());
            }
        }
        let binding_arena = crate::retained_tree::BindingArena::with_static_slots(static_entries);
        let mut runtime = AmeRuntime {
            binding_arena,
            binding_handles,
            binding_handle_names,
            assets: crate::asset::AssetStore::default(),
            lowering_notes: std::cell::RefCell::new(Vec::new()),
            last_valid_select_ids: std::cell::RefCell::new(HashMap::new()),
            undoable_bindings,
            persist_bindings: std::mem::take(&mut self.persist_bindings),
            undoable_log,
            app_name,
            window,
            edition,
            theme,
            font_profile,
            theme_mode,
            system_dark: None,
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
            async_guards: crate::async_guard::AsyncActionGuard::default(),
            field_validations: HashMap::new(),
            validation_errors: HashMap::new(),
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
            translation_literal_locale,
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
        };
        // A host-declared window locale (Rust builder or `.ame` window block)
        // is negotiated once here so the translations binding starts on the
        // catalog the app actually has, before its first view tree is lowered.
        runtime.apply_host_locale();
        Ok(runtime)
    }
}
