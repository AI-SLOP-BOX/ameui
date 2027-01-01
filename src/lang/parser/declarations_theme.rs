use super::*;

impl Parser {
    pub(crate) fn parse_font_profile(&mut self) -> Result<crate::font::FontProfile, Diagnostic> {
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

    pub(crate) fn parse_theme_block(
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
                "background"
                | "surface"
                | "surface_border"
                | "text"
                | "secondary_text"
                | "placeholder_text"
                | "input_background"
                | "input_border"
                | "accent"
                | "selection"
                | "focus_ring"
                | "accent_hover"
                | "accent_pressed"
                | "accent_text"
                | "secondary_button"
                | "secondary_button_hover"
                | "secondary_button_pressed"
                | "secondary_button_text"
                | "destructive_button"
                | "destructive_button_hover"
                | "destructive_button_pressed"
                | "destructive_text"
                | "disabled_button"
                | "disabled_text"
                | "ime_underline" => {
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
        // Density scales the default radii and padding. Apply it before any
        // explicit numeric token so a radius or padding override keeps the
        // literal value the app declared regardless of declaration order.
        for override_value in &overrides {
            if let Override::Density(density) = override_value {
                theme = theme.with_density(*density);
            }
        }
        for override_value in overrides {
            match override_value {
                Override::Density(_) => {}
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
                        "secondary_button" => theme.secondary_button = color,
                        "secondary_button_hover" => theme.secondary_button_hover = color,
                        "secondary_button_pressed" => theme.secondary_button_pressed = color,
                        "secondary_button_text" => theme.secondary_button_text = color,
                        "destructive_button" => theme.destructive_button = color,
                        "destructive_button_hover" => theme.destructive_button_hover = color,
                        "destructive_button_pressed" => theme.destructive_button_pressed = color,
                        "destructive_text" => theme.destructive_text = color,
                        "disabled_button" => theme.disabled_button = color,
                        "disabled_text" => theme.disabled_text = color,
                        "ime_underline" => theme.ime_underline = color,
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
}
