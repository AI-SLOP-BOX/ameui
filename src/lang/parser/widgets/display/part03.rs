use super::*;

impl Parser {
    /// Tail of the display-widget parser (SVG, Icon, Image, Checkbox, Switch,
    /// RadioGroup, Rating). Split out to keep each source file <= 800 lines.
    pub(crate) fn parse_display_widget_tail(
        &mut self,
        kind: &str,
        __symbol_token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        let widget = match kind {
            "Svg" => {
                self.expect_symbol('(')?;
                let source = self.resolve_svg_source("SVG source")?;
                self.expect_symbol(',')?;
                let width = self.take_u32("SVG width")?;
                let height = self.take_u32_after_comma("SVG height")?;
                // REQ-458: optional dynamic duotone tints, e.g.
                // `Svg(..., primary: icon_tint, secondary: "#94A3B8")`.
                let mut primary = None;
                let mut secondary = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Svg option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "primary" if primary.is_none() => {
                            primary = Some(self.parse_expression()?);
                        }
                        "secondary" if secondary.is_none() => {
                            secondary = Some(self.parse_expression()?);
                        }
                        "primary" | "secondary" => {
                            return Err(
                                self.error_here(format!("Svg option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(self.error_here(format!("unknown Svg option `{option}`")));
                        }
                    }
                }
                self.expect_symbol(')')?;
                Ok(Widget::Svg {
                    source,
                    width,
                    height,
                    primary,
                    secondary,
                })
            }
            "SvgAsset" => {
                self.expect_symbol('(')?;
                let source = self.resolve_svg_source("SVG asset name or source")?;
                let mut width = 24_u32;
                let mut height = 24_u32;
                let mut primary = None;
                let mut secondary = None;
                let mut seen_size = false;
                let mut seen_width = false;
                let mut seen_height = false;
                let mut seen_color = false;
                let mut seen_primary = false;
                let mut seen_secondary = false;
                if self.at_symbol(',') {
                    let after_comma = self.cursor + 1;
                    let is_named_option = self
                        .tokens
                        .get(after_comma)
                        .is_some_and(|t| matches!(t.kind, TokenKind::Ident(_)))
                        && self
                            .tokens
                            .get(after_comma + 1)
                            .is_some_and(|t| t.kind == TokenKind::Symbol(':'));
                    if !is_named_option {
                        self.advance();
                        width = self.take_u32("SVG asset width")?;
                        height = self.take_u32_after_comma("SVG asset height")?;
                        seen_width = true;
                        seen_height = true;
                    }
                }
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("SvgAsset option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "size" if !seen_size && !seen_width && !seen_height => {
                            let sz = self.take_u32("SVG asset size")?;
                            width = sz;
                            height = sz;
                            seen_size = true;
                        }
                        "width" if !seen_size && !seen_width => {
                            width = self.take_u32("SVG asset width")?;
                            seen_width = true;
                        }
                        "height" if !seen_size && !seen_height => {
                            height = self.take_u32("SVG asset height")?;
                            seen_height = true;
                        }
                        "color" if !seen_color && !seen_primary => {
                            primary = Some(self.parse_expression()?);
                            seen_color = true;
                        }
                        "primary" if !seen_color && !seen_primary => {
                            primary = Some(self.parse_expression()?);
                            seen_primary = true;
                        }
                        "secondary" if !seen_secondary => {
                            secondary = Some(self.parse_expression()?);
                            seen_secondary = true;
                        }
                        "size" | "width" | "height" => {
                            return Err(self.error_here(format!(
                                "SvgAsset option `{option}` conflicts with an earlier dimension option"
                            )));
                        }
                        "color" | "primary" => {
                            return Err(self.error_here(
                                "SvgAsset cannot specify `color` and `primary` together or repeat them",
                            ));
                        }
                        "secondary" => {
                            return Err(self.error_here("SvgAsset option `secondary` is repeated"));
                        }
                        _ => {
                            return Err(
                                self.error_here(format!("unknown SvgAsset option `{option}`"))
                            );
                        }
                    }
                }
                self.expect_symbol(')')?;
                Ok(Widget::Svg {
                    source,
                    width,
                    height,
                    primary,
                    secondary,
                })
            }
            "Icon" => {
                self.expect_symbol('(')?;
                let (icon_line, icon_column) = self.location();
                let name = self.parse_expression()?;
                self.expect_symbol(',')?;
                let size = self.take_u32("icon size")?;
                let mut color = None;
                let mut spin_ms = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Icon option (color, spin, spin_ms)")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "color" if color.is_none() => {
                            let (color_line, color_column) = self.location();
                            let value = self.take_string("#RRGGBB icon color")?;
                            if value.len() != 7
                                || !value.starts_with('#')
                                || !value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
                            {
                                return Err(self.error_at(
                                    color_line,
                                    color_column,
                                    "icon color must use #RRGGBB",
                                ));
                            }
                            color = Some(value);
                        }
                        "spin" if spin_ms.is_none() => {
                            if self.take_bool("icon spin")? {
                                spin_ms = Some(1000);
                            }
                        }
                        "spin_ms" if spin_ms.is_none() => {
                            let ms = self.take_u32("icon spin_ms")?;
                            if !(100..=60_000).contains(&ms) {
                                return Err(
                                    self.error_here("icon spin_ms must be between 100 and 60000")
                                );
                            }
                            spin_ms = Some(ms);
                        }
                        "color" => return Err(self.error_here("Icon option `color` is repeated")),
                        "spin" | "spin_ms" => {
                            return Err(self.error_here("Icon spin option is repeated"));
                        }
                        other => {
                            return Err(self.error_here(format!("unknown Icon option `{other}`")));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if !(8..=256).contains(&size) {
                    return Err(self.error_here("icon size must be between 8 and 256"));
                }
                if let Expr::Literal(Value::String(ref static_name)) = name
                    && !(static_name.contains('{') && static_name.contains('}'))
                    && crate::icons::svg(static_name, size).is_none()
                {
                    return Err(self.error_at(
                        icon_line,
                        icon_column,
                        format!("unknown Ame icon `{static_name}`"),
                    ));
                }
                Ok(Widget::Icon {
                    name,
                    size,
                    color,
                    spin_ms,
                })
            }
            "Image" => {
                self.expect_symbol('(')?;
                let source = self.take_string("base64 image data URI")?;
                let mut width = 0u32;
                let mut height = 0u32;
                let mut fit = None;
                let mut corner_radius = None;
                let mut saw_dimensions = false;
                while self.at_symbol(',') {
                    let next_is_number = matches!(
                        self.tokens.get(self.cursor + 1).map(|token| &token.kind),
                        Some(TokenKind::Int(_))
                    );
                    if next_is_number && !saw_dimensions {
                        self.expect_symbol(',')?;
                        width = self.take_u32("image width")?;
                        height = self.take_u32_after_comma("image height")?;
                        saw_dimensions = true;
                        continue;
                    }
                    self.expect_symbol(',')?;
                    let option = self.take_ident("Image option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "fit" => {
                            let value = self.take_ident("image fit")?;
                            fit = Some(match value.as_str() {
                                "cover" => crate::view::ImageFit::Cover,
                                "contain" => crate::view::ImageFit::Contain,
                                "fill" => crate::view::ImageFit::Fill,
                                _ => {
                                    return Err(self
                                        .error_here("Image fit must be cover, contain, or fill"));
                                }
                            });
                        }
                        "radius" | "corner_radius" => {
                            if corner_radius.is_some() {
                                return Err(
                                    self.error_here(format!("Image option `{option}` is repeated"))
                                );
                            }
                            let value = self.take_f64("image corner radius")? as f32;
                            if !value.is_finite() || !(0.0..=256.0).contains(&value) {
                                return Err(
                                    self.error_here("Image radius must be between 0 and 256")
                                );
                            }
                            corner_radius = Some(value);
                        }
                        "fill" => {
                            let _ = self.take_bool("Image fill")?;
                        }
                        "width" => width = self.take_u32("image width")?,
                        "height" => height = self.take_u32("image height")?,
                        _ => {
                            return Err(self.error_here(format!("unknown Image option `{option}`")));
                        }
                    }
                }
                self.expect_symbol(')')?;
                Ok(Widget::Image {
                    source,
                    width,
                    height,
                    fit,
                    corner_radius,
                })
            }
            "AssetImage" => {
                self.expect_symbol('(')?;
                let asset_id = self.parse_expression()?;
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
            "Bitmap" => {
                self.expect_symbol('(')?;
                let asset_id = self.parse_expression()?;
                self.expect_symbol(',')?;
                let revision = u64::from(self.take_u32("bitmap revision")?);
                let width = self.take_u32_after_comma("bitmap width")?;
                let height = self.take_u32_after_comma("bitmap height")?;
                let mut fit = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Bitmap option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "fit" if fit.is_none() => {
                            let value = self.take_ident("bitmap fit (cover, contain, fill)")?;
                            fit =
                                Some(match value.as_str() {
                                    "cover" => ImageFit::Cover,
                                    "contain" => ImageFit::Contain,
                                    "fill" | "stretch" => ImageFit::Fill,
                                    other => return Err(self.error_here(format!(
                                        "unknown Bitmap fit `{other}`; use cover, contain, or fill"
                                    ))),
                                });
                        }
                        "fit" => return Err(self.error_here("Bitmap option `fit` is repeated")),
                        other => {
                            return Err(self.error_here(format!("unknown Bitmap option `{other}`")));
                        }
                    }
                }
                self.expect_symbol(')')?;
                Ok(Widget::Bitmap {
                    asset_id,
                    revision,
                    width,
                    height,
                    fit,
                })
            }
            "Checkbox" => {
                self.expect_symbol('(')?;
                let label = self.take_string("checkbox label")?;
                self.expect_symbol(',')?;
                let binding = self.take_control_binding("Bool binding or row field")?;
                let mut mixed = None;
                let mut action = None;
                let mut disabled = None;
                let mut strikethrough = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Checkbox option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "mixed" if mixed.is_none() => mixed = Some(self.parse_expression()?),
                        "disabled" if disabled.is_none() => {
                            disabled = Some(self.parse_expression()?);
                        }
                        "strikethrough" if strikethrough.is_none() => {
                            strikethrough = Some(self.parse_expression()?);
                        }
                        "action" if action.is_none() => {
                            let name = self.take_ident("checkbox change action")?;
                            if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                            }
                            action = Some(name);
                        }
                        "mixed" | "disabled" | "strikethrough" | "action" => {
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
                    disabled,
                    strikethrough,
                })
            }
            "Switch" => {
                // Pill toggle: `Switch("Label", state.sync)` or with an action:
                // `Switch("Label", state.sync, action: changed)`.
                self.expect_symbol('(')?;
                let label = self.take_string("switch label")?;
                self.expect_symbol(',')?;
                let binding = self.take_control_binding("Bool binding or row field")?;
                let mut action = None;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let name = self.take_ident("switch change action")?;
                    if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                        return Err(self.error_here(
                            "action IDs with the `__ame_binding_update_` prefix are reserved",
                        ));
                    }
                    action = Some(name);
                }
                let action = match action {
                    Some(action) => action,
                    None => self.take_control_action(&binding, "switch change action")?,
                };
                self.expect_symbol(')')?;
                Ok(Widget::Switch {
                    label,
                    binding,
                    action,
                })
            }
            "RadioGroup" => {
                // REQ-476: exclusive selection driven by a String binding holding
                // the selected radio id. `Radio("id", "Label")` children are
                // lowered to primary/secondary buttons carrying the group action.
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String selection binding")?;
                let action = self.take_control_action(&binding, "radio group change action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut options: Vec<(String, String)> = Vec::new();
                while !self.at_symbol('}') {
                    self.expect_keyword("Radio")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("radio id")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("radio label")?;
                    self.expect_symbol(')')?;
                    if id.is_empty() {
                        return Err(self.error_here("Radio id must not be empty"));
                    }
                    if options.iter().any(|(existing, _)| existing == &id) {
                        return Err(self.error_here(format!("Radio id `{id}` is repeated")));
                    }
                    options.push((id, label));
                    if self.at_symbol(';') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                if options.is_empty() {
                    return Err(self.error_here("RadioGroup requires at least one Radio"));
                }
                if options.len() > 256 {
                    return Err(self.error_here("RadioGroup supports at most 256 radios"));
                }
                Ok(Widget::RadioGroup {
                    binding,
                    action,
                    options,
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
            _ => {
                if let Some(w) = self.parse_chip_avatar_widget(kind)? {
                    return Ok(Some(w));
                }
                return Ok(None);
            }
        };
        Ok(Some(widget?))
    }
}
