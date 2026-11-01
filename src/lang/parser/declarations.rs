//! Declaration, window, command, and component parsing.

use super::*;

impl Parser {
    pub(super) fn parse_selection_model(
        &mut self,
    ) -> Result<(String, super::super::SelectionModel), Diagnostic> {
        let target_name = self.take_ident("selection target name")?;
        self.expect_symbol('{')?;
        let mut model = super::super::SelectionModel::default();
        while !self.at_symbol('}') {
            let key = self.take_ident("selection option")?;
            self.expect_symbol(':')?;
            match key.as_str() {
                "mode" => {
                    model.mode = match self.take_ident("selection mode")?.as_str() {
                        "single" => super::super::SelectionMode::Single,
                        "multiple" => super::super::SelectionMode::Multiple,
                        _ => {
                            return Err(
                                self.error_here("selection mode must be `single` or `multiple`")
                            );
                        }
                    };
                }
                "keyboard_nav" => model.keyboard_nav = self.take_bool("keyboard_nav")?,
                "range_key_shift" => model.range_key_shift = self.take_bool("range_key_shift")?,
                "toggle_key_primary" => {
                    model.toggle_key_primary = self.take_bool("toggle_key_primary")?;
                }
                _ => return Err(self.error_here(format!("unknown selection option `{key}`"))),
            }
            if self.at_symbol(';') {
                self.advance();
            }
        }
        self.expect_symbol('}')?;
        Ok((target_name, model))
    }

    pub(super) fn parse_accessibility_adaptation(
        &mut self,
        accessibility: &mut super::super::AccessibilityAdaptation,
    ) -> Result<(), Diagnostic> {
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
                other => {
                    return Err(self.error_here(format!(
                        "unknown accessibility option `{other}`; expected `high_contrast` or `reduced_motion`"
                    )));
                }
            }
            if self.at_symbol(';') {
                self.advance();
            }
        }
        self.expect_symbol('}')?;
        Ok(())
    }

    pub(super) fn parse_material(
        &mut self,
    ) -> Result<(String, super::super::MaterialSpec), Diagnostic> {
        let material_name = self.take_ident("material name")?;
        self.expect_symbol('{')?;
        let mut spec = super::super::MaterialSpec::default();
        while !self.at_symbol('}') {
            let property_line = self.current().line;
            let property_column = self.current().column;
            let property = self.take_ident("material property")?;
            self.expect_symbol(':')?;
            match property.as_str() {
                "tint" => {
                    let line = self.current().line;
                    let column = self.current().column;
                    let [red, green, blue] = self.take_theme_color(line, column)?;
                    spec.tint = Some([
                        f32::from(red) / 255.0,
                        f32::from(green) / 255.0,
                        f32::from(blue) / 255.0,
                        0.55,
                    ]);
                }
                "kind" => {
                    let kind_name = self.take_ident(
                        "material kind (e.g. liquid_glass, bloom, neumorphic, mesh_gradient)",
                    )?;
                    spec.kind = match kind_name.as_str() {
                        "liquid_glass" | "glass" => super::super::MaterialKind::LiquidGlass,
                        "neumorphic" | "soft" => super::super::MaterialKind::Neumorphic,
                        "bloom" | "neon" => super::super::MaterialKind::Bloom,
                        "mesh_gradient" | "mesh" => super::super::MaterialKind::MeshGradient,
                        "iridescent" | "hologram" => super::super::MaterialKind::Iridescent,
                        "liquid_shape" | "liquid" => super::super::MaterialKind::LiquidShape,
                        "grain" | "noise" => super::super::MaterialKind::Grain,
                        "gradient_border" => super::super::MaterialKind::GradientBorder,
                        other => {
                            return Err(self.error_at(
                                property_line,
                                property_column,
                                format!(
                                    "material kind `{other}` is not supported by the native renderer yet"
                                ),
                            ));
                        }
                    };
                    if matches!(spec.kind, super::super::MaterialKind::Grain) {
                        return Err(self.error_at(
                            property_line,
                            property_column,
                            "material kind `grain` is not implemented by the native renderer yet",
                        ));
                    }
                }
                "blur" => {
                    spec.blur = self.take_u32("blur")? as f32;
                    if spec.blur > 0.0 {
                        return Err(self.error_at(
                            property_line,
                            property_column,
                            "material property `blur` is not implemented by the native renderer yet",
                        ));
                    }
                }
                "refraction" => {
                    spec.refraction = self.take_u32("refraction percent")? as f32 / 100.0;
                    if spec.refraction > 0.0 {
                        return Err(self.error_at(
                            property_line,
                            property_column,
                            "material property `refraction` is not implemented by the native renderer yet",
                        ));
                    }
                }
                "specular_border" | "border" => {
                    spec.specular_border = self.take_u32("specular_border")? as f32;
                }
                "iridescence" => spec.iridescence = self.take_u32("iridescence")? as f32 / 100.0,
                "intensity" => spec.intensity = self.take_u32("intensity")? as f32 / 100.0,
                "radius" => spec.radius = self.take_u32("radius")? as f32,
                "elevation" => spec.elevation = self.take_u32("elevation")? as f32,
                "light_angle" => spec.light_angle = self.take_u32("light_angle")? as f32,
                "roughness" => spec.roughness = self.take_u32("roughness")? as f32 / 100.0,
                "grain_density" | "grain" => {
                    spec.grain_density = self.take_u32("grain_density")? as f32 / 100.0;
                    if spec.grain_density > 0.0 {
                        return Err(self.error_at(
                            property_line,
                            property_column,
                            "material property `grain_density` is not implemented by the native renderer yet",
                        ));
                    }
                }
                "border_width" => spec.border_width = self.take_u32("border_width")? as f32,
                _ => {
                    return Err(self.error_here(format!("unknown material property `{property}`")));
                }
            }
            if self.at_symbol(';') {
                self.advance();
            }
        }
        self.expect_symbol('}')?;
        if !spec.is_valid() {
            return Err(self.error_here("material values must stay within their supported ranges"));
        }
        Ok((material_name, spec))
    }

    pub(super) fn parse_setting(&mut self) -> Result<super::super::SettingSpec, Diagnostic> {
        let key = self.take_ident("setting key")?;
        self.expect_symbol(':')?;
        let ty = self.take_declared_scalar_type("setting type")?;
        let mut label = None;
        let mut min = None;
        let mut max = None;
        let mut default_value = None;

        if matches!(&self.current().kind, TokenKind::Ident(word) if word == "in") {
            self.advance();
            let min_value = self.parse_literal()?;
            self.expect_symbol('.')?;
            self.expect_symbol('.')?;
            let max_value = self.parse_literal()?;
            min = match min_value {
                super::super::Value::Float(value) => Some(value),
                super::super::Value::Int(value) => Some(value as f64),
                _ => None,
            };
            max = match max_value {
                super::super::Value::Float(value) => Some(value),
                super::super::Value::Int(value) => Some(value as f64),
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
                let property = self.take_ident("setting property")?;
                self.expect_symbol(':')?;
                match property.as_str() {
                    "label" => label = Some(self.take_string("setting label")?),
                    _ => {
                        return Err(
                            self.error_here(format!("unknown setting property `{property}`"))
                        );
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

        Ok(super::super::SettingSpec {
            key,
            ty_name: format!("{ty:?}"),
            label,
            min,
            max,
            default_value,
        })
    }

    pub(super) fn parse_window_snap(
        &mut self,
        rules: &mut super::super::WindowSnapRules,
    ) -> Result<(), Diagnostic> {
        self.expect_symbol('{')?;
        while !self.at_symbol('}') {
            let property = self.take_ident("window_snap property")?;
            self.expect_symbol(':')?;
            match property.as_str() {
                "snap_to" => {
                    self.expect_symbol('[')?;
                    while !self.at_symbol(']') {
                        rules.snap_to.push(self.take_ident("snap target")?);
                        if self.at_symbol(',') {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_symbol(']')?;
                }
                "gap" => rules.gap = self.take_u32("snap gap")?,
                other => {
                    return Err(self.error_here(format!("unknown window_snap option `{other}`")));
                }
            }
            if self.at_symbol(';') {
                self.advance();
            }
        }
        self.expect_symbol('}')
    }

    pub(super) fn parse_workspace_restore(
        &mut self,
        restore: &mut super::super::WorkspaceRestoreSpec,
    ) -> Result<(), Diagnostic> {
        self.expect_symbol('{')?;
        while !self.at_symbol('}') {
            let property = self.take_ident("workspace property")?;
            self.expect_symbol(':')?;
            match property.as_str() {
                "persist" => {
                    self.expect_symbol('[')?;
                    while !self.at_symbol(']') {
                        restore.persist_items.push(self.take_ident("persist item")?);
                        if self.at_symbol(',') {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_symbol(']')?;
                }
                "restore" => {
                    let trigger = self.take_ident("restore trigger (e.g. on_launch)")?;
                    restore.restore_on_launch = trigger == "on_launch";
                }
                other => {
                    return Err(self.error_here(format!("unknown workspace option `{other}`")));
                }
            }
            if self.at_symbol(';') {
                self.advance();
            }
        }
        self.expect_symbol('}')
    }

    pub(super) fn parse_window(&mut self) -> Result<WindowConfig, Diagnostic> {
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
            max_size: None,
            titlebar_hidden: titlebar_hidden.unwrap_or(false),
            transparent: transparent.unwrap_or(false),
            always_on_top: always_on_top.unwrap_or(false),
        })
    }

    pub(super) fn parse_native_menu(&mut self) -> Result<NativeMenu, Diagnostic> {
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
            let shortcut = if matches!(
                &self.current().kind,
                TokenKind::Ident(keyword) if keyword == "shortcut"
            ) {
                self.advance();
                Some(self.take_string("native menu shortcut")?)
            } else {
                None
            };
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
            let mut item = NativeMenuItem::new(action_id, label);
            if let Some(shortcut) = shortcut {
                item = item.shortcut(&shortcut).map_err(|error| {
                    self.error_at(
                        line,
                        column,
                        format!("invalid native menu shortcut: {error}"),
                    )
                })?;
            }
            items.push(item);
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

    pub(super) fn parse_state(
        &mut self,
        kind: super::SymbolKind,
    ) -> Result<(String, AmeType, Value, Option<String>), Diagnostic> {
        let symbol_token = self.current().clone();
        let name = self.take_ident("state name")?;
        self.record_symbol(&name, kind, &symbol_token, true);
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

    pub(super) fn parse_record(&mut self) -> Result<HashMap<String, AmeType>, Diagnostic> {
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

    pub(super) fn parse_enum_variants(&mut self) -> Result<HashSet<String>, Diagnostic> {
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

    pub(super) fn parse_enum_literal(&mut self, enum_id: u32) -> Result<Value, Diagnostic> {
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

    pub(super) fn parse_shortcut_spec(spec: &str, action_name: &str) -> Option<super::Shortcut> {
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
            binding: None,
        })
    }

    pub(super) fn parse_action_declaration(
        &mut self,
        _action_name: &str,
    ) -> Result<(Option<super::ActionMetadata>, Vec<Assignment>), Diagnostic> {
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
                    "palette" => {
                        meta.palette = self.take_bool("palette")?;
                    }
                    "context_menu" => {
                        meta.context_menu = self.take_bool("context_menu")?;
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
                        file_dialog_binding = Some(self.take_path("file dialog result binding")?)
                    }
                    "title" => file_dialog_title = Some(self.take_string("file dialog title")?),
                    "filter" => {
                        file_dialog_filter = Some(self.take_string("file dialog filter name")?)
                    }
                    "extensions" => {
                        let extensions = self.take_string("comma-separated file extensions")?;
                        file_dialog_extensions = extensions
                            .split(',')
                            .map(|extension| extension.trim().trim_start_matches('.').to_owned())
                            .filter(|extension| !extension.is_empty())
                            .collect();
                        if file_dialog_extensions.iter().any(|extension| {
                            !extension.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
                            })
                        }) {
                            return Err(self.error_here("file dialog extensions must contain only ASCII letters, digits, `_`, or `-`"));
                        }
                    }
                    "directory" => {
                        file_dialog_directory = Some(self.take_string("initial directory")?)
                    }
                    "file_name" => {
                        file_dialog_file_name = Some(self.take_string("default file name")?)
                    }
                    _ => unreachable!(),
                }
                // Semicolon is optional in metadata blocks
                if self.at_symbol(';') {
                    self.advance();
                }
            } else {
                statements.push(self.parse_assignment()?);
            }
        }
        self.expect_symbol('}')?;
        self.allow_modifier_expressions = prev;
        if let Some(operation) = file_dialog_operation {
            if !statements.is_empty() {
                return Err(self.error_here("native file dialog actions may contain metadata only"));
            }
            let binding = file_dialog_binding.ok_or_else(|| {
                self.error_here("file_dialog action requires `bind: result_path`")
            })?;
            if matches!(
                operation,
                super::FileDialogOperation::PickFile | super::FileDialogOperation::SaveFile
            ) && (file_dialog_filter.is_some() != !file_dialog_extensions.is_empty())
            {
                return Err(self.error_here("file filters require both `filter` and `extensions`"));
            }
            if matches!(operation, super::FileDialogOperation::PickFolder)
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

    pub(super) fn parse_action_body_after_open(&mut self) -> Result<Vec<Assignment>, Diagnostic> {
        let previous = self.allow_modifier_expressions;
        self.allow_modifier_expressions = true;
        let mut statements = Vec::new();
        let result = (|| {
            while !self.at_symbol('}') {
                statements.push(self.parse_assignment()?);
            }
            self.expect_symbol('}')?;
            Ok(statements)
        })();
        self.allow_modifier_expressions = previous;
        result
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
        self.expect_symbol(';')?;
        Ok(Assignment { name, value })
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
            spacing: Expr::Literal(Value::Int(0)),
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

    pub(super) fn parse_dock_layout(
        &mut self,
        depth: usize,
    ) -> Result<crate::docking::DockLayout, Diagnostic> {
        if depth >= 64 {
            return Err(self.error_here("DockSpace initial layout exceeds 64 split levels"));
        }
        let constructor = self.take_ident("DockTabs or DockSplit")?;
        match constructor.as_str() {
            "DockTabs" => {
                self.expect_symbol('(')?;
                self.expect_keyword("id")?;
                self.expect_symbol(':')?;
                let id = self.take_string("dock tab-group ID")?;
                let active = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("active")?;
                    self.expect_symbol(':')?;
                    Some(self.take_string("active dock panel ID")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut panels = Vec::new();
                while !self.at_symbol('}') {
                    self.expect_keyword("DockTab")?;
                    self.expect_symbol('(')?;
                    panels.push(self.take_string("dock panel ID")?);
                    self.expect_symbol(')')?;
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                crate::docking::DockLayout::tabs(id, panels, active)
                    .map_err(|error| self.error_here(format!("invalid DockTabs: {error}")))
            }
            "DockSplit" => {
                self.expect_symbol('(')?;
                self.expect_keyword("id")?;
                self.expect_symbol(':')?;
                let id = self.take_string("dock split ID")?;
                self.expect_symbol(',')?;
                self.expect_keyword("axis")?;
                self.expect_symbol(':')?;
                let axis = match self
                    .take_ident("horizontal or vertical split axis")?
                    .as_str()
                {
                    "horizontal" => crate::view::StackAxis::Horizontal,
                    "vertical" => crate::view::StackAxis::Vertical,
                    _ => {
                        return Err(
                            self.error_here("DockSplit axis must be horizontal or vertical")
                        );
                    }
                };
                self.expect_symbol(',')?;
                self.expect_keyword("ratio")?;
                self.expect_symbol(':')?;
                let ratio = self.take_f64("split ratio")? as f32;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let first = self.parse_dock_layout(depth + 1)?;
                let second = self.parse_dock_layout(depth + 1)?;
                self.expect_symbol('}')?;
                crate::docking::DockLayout::split(id, axis, ratio, first, second)
                    .map_err(|error| self.error_here(format!("invalid DockSplit: {error}")))
            }
            other => Err(self.error_here(format!(
                "unknown DockSpace layout node `{other}`; expected DockTabs or DockSplit"
            ))),
        }
    }
}
