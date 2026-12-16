//! Application configuration declarations parsing (selection, accessibility, material, setting, window_snap, workspace, shortcut, translations).

use super::*;

pub(super) struct AppConfigContext<'a> {
    pub(super) undo: &'a mut super::UndoSpec,
    pub(super) selection_models: &'a mut HashMap<String, super::SelectionModel>,
    pub(super) accessibility: &'a mut super::AccessibilityAdaptation,
    pub(super) materials: &'a mut HashMap<String, super::MaterialSpec>,
    pub(super) settings: &'a mut HashMap<String, super::SettingSpec>,
    pub(super) window_snap: &'a mut super::WindowSnapRules,
    pub(super) workspace_restore: &'a mut super::WorkspaceRestoreSpec,
    pub(super) shortcut_conflict: &'a mut super::ShortcutConflictSpec,
    pub(super) shortcuts: &'a mut Vec<Shortcut>,
    pub(super) native_menus: &'a mut Vec<NativeMenu>,
    pub(super) translations: &'a mut HashMap<String, HashMap<String, super::TranslationEntry>>,
    pub(super) translation_locale_binding: &'a mut Option<String>,
    pub(super) translation_literal_locale: &'a mut Option<String>,
    pub(super) translation_fallback_locale: &'a mut Option<String>,
}

impl Parser {
    pub(super) fn parse_app_config_declaration(
        &mut self,
        declaration: &str,
        ctx: &mut AppConfigContext,
        line: usize,
        column: usize,
    ) -> Result<bool, Diagnostic> {
        let selection_models = &mut *ctx.selection_models;
        let accessibility = &mut *ctx.accessibility;
        let materials = &mut *ctx.materials;
        let settings = &mut *ctx.settings;
        let window_snap = &mut *ctx.window_snap;
        let workspace_restore = &mut *ctx.workspace_restore;
        let shortcut_conflict = &mut *ctx.shortcut_conflict;
        let shortcuts = &mut *ctx.shortcuts;
        let native_menus = &mut *ctx.native_menus;
        let translations = &mut *ctx.translations;
        let translation_locale_binding = &mut *ctx.translation_locale_binding;
        let translation_literal_locale = &mut *ctx.translation_literal_locale;
        let undo = &mut *ctx.undo;
        let translation_fallback_locale = &mut *ctx.translation_fallback_locale;

        match declaration {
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
                            "exit_retention" => {
                                accessibility.exit_retention = self.take_bool("exit_retention")?;
                            }
                            "layout_motion" => {
                                accessibility.layout_motion = self.take_bool("layout_motion")?;
                            }
                            "focus_ring" => {
                                accessibility.focus_ring = self.take_bool("focus_ring")?;
                            }
                            other => return Err(self.error_here(format!("unknown accessibility option `{other}`; expected `high_contrast`, `reduced_motion`, `exit_retention`, `layout_motion`, or `focus_ring`"))),
                        }
                    if self.at_symbol(';') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
            }
            "undo" => {
                self.expect_symbol('{')?;
                while !self.at_symbol('}') {
                    let key = self.take_ident("undo option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "limit" => {
                            undo.limit = Some(self.take_u32("undo limit")? as usize);
                        }
                        "byte_budget" => {
                            undo.byte_budget = Some(self.take_u64("undo byte_budget")? as usize);
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown undo option `{other}`; expected `limit` or `byte_budget`",
                            )));
                        }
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
                            spec.refraction = self.take_u32("refraction percent")? as f32 / 100.0
                        }
                        "specular_border" | "border" => {
                            spec.specular_border = self.take_u32("specular_border")? as f32
                        }
                        "iridescence" => {
                            spec.iridescence = self.take_u32("iridescence")? as f32 / 100.0
                        }
                        "intensity" => spec.intensity = self.take_u32("intensity")? as f32 / 100.0,
                        "radius" => spec.radius = self.take_u32("radius")? as f32,
                        "elevation" => spec.elevation = self.take_u32("elevation")? as f32,
                        "light_angle" => spec.light_angle = self.take_u32("light_angle")? as f32,
                        "roughness" => spec.roughness = self.take_u32("roughness")? as f32 / 100.0,
                        "grain_density" | "grain" => {
                            spec.grain_density = self.take_u32("grain_density")? as f32 / 100.0
                        }
                        "border_width" => spec.border_width = self.take_u32("border_width")? as f32,
                        "drift" => spec.drift = self.take_u32("drift")? as f32 / 100.0,
                        "tint" => {
                            let raw = self.take_string("material tint hex color (e.g. #0b101b)")?;
                            spec.tint = Some(parse_material_hex_color(&raw).ok_or_else(|| {
                                self.error_here(format!(
                                    "material `tint` expects `#RRGGBB` or `#RRGGBBAA`, got `{raw}`"
                                ))
                            })?);
                        }
                        "colors" | "stops" => {
                            self.expect_symbol('[')?;
                            let mut colors = Vec::new();
                            while !self.at_symbol(']') {
                                let raw = self.take_string("material color hex (e.g. #F28B3C)")?;
                                let rgba = parse_material_hex_color(&raw).ok_or_else(|| {
                                    self.error_here(format!(
                                        "material `{prop}` expects `#RRGGBB` or `#RRGGBBAA`, got `{raw}`"
                                    ))
                                })?;
                                colors.push(rgba);
                                if self.at_symbol(',') {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                            self.expect_symbol(']')?;
                            if colors.is_empty() || colors.len() > 16 {
                                return Err(self.error_here(format!(
                                    "material `{prop}` requires between 1 and 16 colors"
                                )));
                            }
                            spec.colors = colors;
                        }
                        "wgsl" => {
                            // REQ-427: validate the source at check time; a bad
                            // shader must be a diagnostic, never a runtime panic.
                            let source = self.take_string("WGSL shader source")?;
                            if let Err(message) = crate::wgsl_check::validate_wgsl(&source) {
                                return Err(self.error_here(format!("invalid WGSL: {message}")));
                            }
                            spec.wgsl = Some(source);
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
                                return Err(
                                    self.error_here(format!("unknown setting property `{prop}`"))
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
                            return Err(
                                self.error_here(format!("unknown window_snap option `{other}`"))
                            );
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
                            workspace_restore.restore_on_launch = restore_trigger == "on_launch";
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
                            shortcut_conflict.strategy = self.take_ident("conflict strategy")?;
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
                self.optional_symbol(';');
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
                            return Err(self.error_at(line, column, "duplicate keyboard shortcut"));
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
                if translation_locale_binding.is_some() || translation_literal_locale.is_some() {
                    return Err(self.error_at(line, column, "duplicate `translations` block"));
                }
                let (locale_binding, literal_locale, fallback_locale, parsed_translations) =
                    self.parse_translations_block()?;
                *translation_locale_binding = locale_binding;
                *translation_literal_locale = literal_locale;
                *translation_fallback_locale = Some(fallback_locale);
                *translations = parsed_translations;
            }

            _ => return Ok(false),
        }
        Ok(true)
    }

    #[allow(clippy::type_complexity)]
    pub(super) fn parse_translations_block(
        &mut self,
    ) -> Result<
        (
            Option<String>,
            Option<String>,
            String,
            HashMap<String, HashMap<String, super::TranslationEntry>>,
        ),
        Diagnostic,
    > {
        let mut translations = HashMap::new();
        self.expect_symbol('(')?;
        self.expect_keyword("locale")?;
        self.expect_symbol(':')?;
        let (locale_binding, literal_locale) =
            if matches!(self.current().kind, TokenKind::String(_)) {
                let literal = self.take_string("locale tag")?;
                if !valid_locale_tag(&literal) {
                    return Err(self
                        .error_here("locale tags must be 1–64 ASCII letters, digits, or hyphens"));
                }
                (None, Some(literal))
            } else {
                (
                    Some(self.take_ident("locale String binding or string literal")?),
                    None,
                )
            };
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
                return Err(
                    self.error_here("locale tags must be 1–64 ASCII letters, digits, or hyphens")
                );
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
                let entry = if self.at_keyword("plural") {
                    self.expect_keyword("plural")?;
                    self.expect_symbol('{')?;
                    let mut zero = None;
                    let mut one = None;
                    let mut two = None;
                    let mut few = None;
                    let mut many = None;
                    let mut other = None;
                    while !self.at_symbol('}') {
                        let (selector_line, selector_column) = self.location();
                        let selector = self.take_ident("plural selector")?;
                        self.expect_symbol(':')?;
                        let value = self.take_string("plural template")?;
                        self.optional_symbol(';');
                        let slot: &mut Option<String> = match selector.as_str() {
                            "zero" => &mut zero,
                            "one" => &mut one,
                            "two" => &mut two,
                            "few" => &mut few,
                            "many" => &mut many,
                            "other" => &mut other,
                            _ => {
                                return Err(self.error_at(
                                            selector_line,
                                            selector_column,
                                            "plural selectors are `zero`, `one`, `two`, `few`, `many`, and `other`",
                                        ));
                            }
                        };
                        if slot.is_some() {
                            return Err(self.error_at(
                                selector_line,
                                selector_column,
                                format!("duplicate plural selector `{selector}`"),
                            ));
                        }
                        *slot = Some(value);
                    }
                    self.expect_symbol('}')?;
                    self.optional_symbol(';');
                    let other = other.ok_or_else(|| {
                        self.error_at(key_line, key_column, "plural requires an `other` branch")
                    })?;
                    super::TranslationEntry::Plural(super::PluralForms {
                        zero,
                        one: one.or_else(|| Some(other.clone())),
                        two,
                        few,
                        many,
                        other,
                    })
                } else {
                    let value = self.take_string("translated string")?;
                    self.optional_symbol(';');
                    super::TranslationEntry::Plain(value)
                };
                if entries.insert(key.clone(), entry).is_some() {
                    return Err(self.error_at(
                        key_line,
                        key_column,
                        format!("duplicate translation key `{key}` in locale `{locale}`"),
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
        Ok((
            locale_binding,
            literal_locale,
            fallback_locale,
            translations,
        ))
    }
}

fn parse_material_hex_color(raw: &str) -> Option<[f32; 4]> {
    let digits = raw.strip_prefix('#')?;
    if !digits.is_ascii() || (digits.len() != 6 && digits.len() != 8) {
        return None;
    }
    let r = u8::from_str_radix(&digits[0..2], 16).ok()? as f32 / 255.0;
    let g = u8::from_str_radix(&digits[2..4], 16).ok()? as f32 / 255.0;
    let b = u8::from_str_radix(&digits[4..6], 16).ok()? as f32 / 255.0;
    let a = if digits.len() == 8 {
        u8::from_str_radix(&digits[6..8], 16).ok()? as f32 / 255.0
    } else {
        1.0
    };
    Some([r, g, b, a])
}
