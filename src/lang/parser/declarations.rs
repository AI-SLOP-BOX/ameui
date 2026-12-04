use super::*;

impl Parser {
    pub(super) fn parse_font_profile(&mut self) -> Result<crate::font::FontProfile, Diagnostic> {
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
                self.optional_symbol(';');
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
            self.optional_symbol(';');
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

    pub(super) fn parse_theme_block(
        &mut self,
    ) -> Result<(ThemeMode, crate::theme::Theme), Diagnostic> {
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
                | "placeholder_text" | "input_background" | "input_border" | "accent"
                | "selection" | "focus_ring" | "accent_hover" | "accent_pressed"
                | "accent_text" => {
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
            self.optional_symbol(';');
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
                        // Text selection keeps the shipped 70/255 tint unless a
                        // theme asks for its own hue; focus_ring is an opaque
                        // token so a monochrome app can drop the accent ring.
                        "selection" => {
                            let tint = color.to_rgba8();
                            theme.selection =
                                vello::peniko::Color::from_rgba8(tint.r, tint.g, tint.b, 70);
                        }
                        "focus_ring" => theme.focus_ring = color,
                        // REQ-711 residual: `with_accent` derives hover/pressed
                        // with a flat +22/-25 step, which saturates to white on
                        // a bright accent. Apps can pin the real ramp instead.
                        "accent_hover" => theme.accent_hover = color,
                        "accent_pressed" => theme.accent_pressed = color,
                        "accent_text" => theme.accent_text = color,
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
            icon: None,
            text_direction: crate::rtl_layout::TextDirection::Ltr,
            present_mode: crate::app::PresentModePreference::AutoVsync,
            restore_geometry: None,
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
