use super::*;

#[path = "declarations_theme.rs"]
mod declarations_theme;

impl Parser {
    /// Shared parser for Padding blocks and `.padding(...)` so both forms have
    /// identical shorthand, axis defaults, duplicate checks, and diagnostics.
    pub(super) fn parse_padding_values(&mut self) -> Result<(u32, u32), Diagnostic> {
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

    pub(super) fn parse_window(&mut self) -> Result<WindowConfig, Diagnostic> {
        self.expect_symbol('{')?;
        let mut title = None;
        let mut size = None;
        let mut min_size = None;
        let mut titlebar_hidden = None;
        let mut transparent = None;
        let mut always_on_top = None;
        let mut default_cursor: Option<String> = None;
        let mut locale: Option<String> = None;
        let mut modified_binding: Option<String> = None;
        let mut zoom_binding: Option<String> = None;
        let mut safe_area: Option<[u32; 4]> = None;
        let mut close_action: Option<String> = None;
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
                "cursor" if default_cursor.is_none() => {
                    let name = self.take_string("default cursor name")?;
                    if name.is_empty()
                        || name.chars().count() > 64
                        || !name
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    {
                        return Err(self.error_here(format!(
                            "default cursor name `{name}` must be 1-64 chars of [a-zA-Z0-9_-]"
                        )));
                    }
                    default_cursor = Some(name);
                }
                "always_on_top" if always_on_top.is_none() => {
                    always_on_top = Some(self.take_bool("always_on_top")?);
                }
                "locale" if locale.is_none() => {
                    let tag = self.take_string("locale preference")?;
                    if crate::app::preferred_locales(Some(&tag)).is_empty() {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("invalid locale preference `{tag}`"),
                        ));
                    }
                    locale = Some(tag);
                }
                "modified" if modified_binding.is_none() => {
                    modified_binding = Some(self.take_string("modified binding name")?);
                }
                "zoom" if zoom_binding.is_none() => {
                    zoom_binding = Some(self.take_string("zoom binding name")?);
                }
                "safe_area" if safe_area.is_none() => {
                    let top = self.take_u32("safe-area top")?;
                    let right = self.take_u32_after_comma("safe-area right")?;
                    let bottom = self.take_u32_after_comma("safe-area bottom")?;
                    let left = self.take_u32_after_comma("safe-area left")?;
                    safe_area = Some([top, right, bottom, left]);
                }
                "close_action" if close_action.is_none() => {
                    close_action = Some(self.take_string("close-permission binding name")?);
                }
                "title" | "size" | "min_size" | "titlebar" | "transparent" | "always_on_top"
                | "cursor" | "locale" | "modified" | "zoom" | "safe_area" | "close_action" => {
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
            // CSD is opt-in and unavailable from the `.ame` grammar; keep the
            // native-chrome defaults so parsed apps behave exactly as before.
            csd: false,
            csd_corner_radius: 14.0,
            csd_shadow: true,
            transparent: transparent.unwrap_or(false),
            always_on_top: always_on_top.unwrap_or(false),
            default_cursor,
            placement: crate::app::WindowPlacement::Current,
            locale,
            modified_binding,
            zoom_binding,
            safe_area,
            close_action,
            pause_when_occluded: true,
            cursor_hittest: true,
            nonactivating: false,
            icon: None,
            text_direction: crate::rtl_layout::TextDirection::Ltr,
            present_mode: crate::app::PresentModePreference::AutoVsync,
            restore_geometry: None,
            aspect_ratio: None,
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
            self.expect_keyword("action")?;
            let action_id = self.take_ident("native menu action name")?;
            self.optional_symbol(';');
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

    /// REQ-509: consume an optional trailing `persist("key")` modifier on a
    /// `bind` / `state` initializer and validate its key.
    pub(super) fn parse_persist_suffix(&mut self) -> Result<Option<String>, Diagnostic> {
        if !self.at_keyword("persist") {
            return Ok(None);
        }
        self.advance();
        self.expect_symbol('(')?;
        let key = self.take_string("persist key")?;
        self.expect_symbol(')')?;
        crate::persist::validate_key(&key)
            .map_err(|error| self.error_here(format!("invalid persist key: {error}")))?;
        Ok(Some(key))
    }

    pub(super) fn parse_state(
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
        // Direct lazy declaration for host-owned lists:
        //   bind layers: List<Layer> = lazy;
        // The initial binding is an empty slice; the host pushes windows
        // afterwards with AmeRuntime::set_virtual_list_window.
        let lazy_initial = matches!(&self.current().kind, TokenKind::Ident(name) if name == "lazy")
            && matches!(&declared_type, Some(AmeType::ListRecord));
        let mut value = if lazy_initial {
            self.advance();
            self.lazy_bindings.insert(name.clone());
            Value::List(Vec::new())
        } else if let Some(AmeType::Enum(enum_id)) = declared_type {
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
        // REQ-509: `bind x: T = value persist("ui.key");` records the key for
        // the host to save/restore; constants do not take a persist modifier.
        if let Some(key) = self.parse_persist_suffix()? {
            match symbol_kind {
                super::SymbolKind::State | super::SymbolKind::Binding => {
                    self.persist_bindings.insert(name.clone(), key);
                }
                _ => {
                    return Err(self.error_here(
                        "`persist(...)` is only valid on `bind` and `state` declarations",
                    ));
                }
            }
        }
        self.optional_symbol(';');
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
            self.optional_symbol(';');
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
        })
    }
}

#[cfg(test)]
mod window_zoom_binding_tests {
    /// `window { zoom: "binding" }` stores the Float binding name so the
    /// runtime's `App::zoom_scale()` hook can read it each frame.
    #[test]
    fn window_zoom_binding_parses_into_config() {
        let source = r#"
app ZoomParseProbe {
  window { title: "Z" size: 320, 240 min_size: 280, 200 zoom: "cam_zoom" }
  bind cam_zoom: Float = 1.0;
  view { Text("x") }
}
"#;
        let runtime = crate::lang::compile("zoom_parse.ame", source).expect("source compiles");
        assert_eq!(runtime.window.zoom_binding.as_deref(), Some("cam_zoom"));

        let duplicated = source.replace("zoom: \"cam_zoom\"", "zoom: \"cam_zoom\" zoom: \"other\"");
        assert!(
            crate::lang::compile("zoom_parse_dup.ame", &duplicated).is_err(),
            "duplicate `zoom` window setting must be rejected"
        );
    }
}
