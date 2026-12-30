use super::*;
use crate::lang::WidgetMisc;

fn parse_hex_color(text: &str) -> Option<[u8; 4]> {
    let digits = text.strip_prefix('#')?;
    if !digits.is_ascii() || digits.len() != 6 {
        return None;
    }
    Some([
        u8::from_str_radix(&digits[0..2], 16).ok()?,
        u8::from_str_radix(&digits[2..4], 16).ok()?,
        u8::from_str_radix(&digits[4..6], 16).ok()?,
        255,
    ])
}

impl Parser {
    /// Second half of the modifier dispatch table (800-line file budget).
    pub(super) fn parse_modifier_tail2(
        &mut self,
        widget: Widget,
        modifier: &str,
        line: usize,
        column: usize,
    ) -> Result<Widget, Diagnostic> {
        let (pending_color, mut widget) = if matches!(
            modifier,
            "font_size"
                | "weight"
                | "bold"
                | "semibold"
                | "medium"
                | "regular"
                | "normal"
                | "contrast"
                | "secondary"
                | "accent"
                | "line_height"
                | "decorate"
        ) {
            match widget {
                Widget::TextColor { color, child } => (Some(color), *child),
                other => (None, other),
            }
        } else {
            (None, widget)
        };
        match modifier {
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
            "weight" | "bold" | "semibold" | "medium" | "regular" | "normal" => {
                let weight = if modifier == "weight" {
                    match self.take_ident("font weight")?.as_str() {
                        "regular" => TextWeight::Regular,
                        "medium" => TextWeight::Medium,
                        "semibold" => TextWeight::Semibold,
                        "bold" => TextWeight::Bold,
                        other => return Err(self.error_at(line, column, format!("unknown text weight `{other}`; expected regular, medium, semibold, or bold"))),
                    }
                } else {
                    match modifier {
                        "bold" => TextWeight::Bold,
                        "semibold" => TextWeight::Semibold,
                        "medium" => TextWeight::Medium,
                        _ => TextWeight::Regular,
                    }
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
                    return Err(self.error_at(line, column, "`.weight(...)` can only modify Text"));
                }
                // Keep weight as an explicit AST wrapper so the lowering
                // path preserves the original text role and interpolation.
                widget = Widget::TextWeight {
                    weight,
                    child: Box::new(widget),
                };
            }
            "line_height" => {
                let height = self.take_u32("line height in logical pixels")?;
                self.expect_symbol(')')?;
                if height == 0 || height > 512 {
                    return Err(self.error_here(format!(
                        "line_height must be between 1 and 512, got `{height}`"
                    )));
                }
                // Wrap: lowering applies the override to text views
                // transparently.
                widget = Widget::LineHeight {
                    height,
                    child: Box::new(widget),
                };
            }
            "decorate" => {
                let mut spec = crate::view::TextDecoration {
                    gradient: None,
                    stroke: None,
                    shadow: None,
                    radial: false,
                };
                let color = |parser: &mut Self| -> Result<[u8; 4], Diagnostic> {
                    let raw = parser.take_string("hex colour")?;
                    parse_hex_color(&raw).ok_or_else(|| {
                        parser.error_here(format!("invalid colour `{raw}`, expected #RRGGBB"))
                    })
                };
                loop {
                    if self.at_symbol(')') {
                        self.expect_symbol(')')?;
                        break;
                    }
                    let field = self.take_ident("decoration field")?;
                    self.expect_symbol(':')?;
                    match field.as_str() {
                        "gradient" => {
                            let from = color(self)?;
                            self.expect_symbol(',')?;
                            let to = color(self)?;
                            spec.gradient = Some((from, to));
                        }
                        "stroke" => {
                            let value = color(self)?;
                            self.expect_symbol(',')?;
                            let width = self.take_f64("stroke width")? as f32;
                            spec.stroke = Some((value, width));
                        }
                        "shadow" => {
                            let value = color(self)?;
                            self.expect_symbol(',')?;
                            let dx = self.take_f64("shadow dx")? as f32;
                            self.expect_symbol(',')?;
                            let dy = self.take_f64("shadow dy")? as f32;
                            spec.shadow = Some((value, [dx, dy]));
                        }
                        "radial" => spec.radial = self.take_bool("radial flag")?,
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown decoration field `{other}`"),
                            ));
                        }
                    }
                    if self.at_symbol(',') {
                        self.expect_symbol(',')?;
                        continue;
                    }
                    self.expect_symbol(')')?;
                    break;
                }
                widget = Widget::Decorate {
                    spec,
                    child: Box::new(widget),
                };
            }
            "contrast" => {
                let contrast = match self.take_ident("text contrast")?.as_str() {
                    "high" => TextContrast::High,
                    "medium" => TextContrast::Medium,
                    "low" => TextContrast::Low,
                    other => {
                        return Err(self.error_at(
                            line,
                            column,
                            format!(
                                "unknown text contrast `{other}`; expected high, medium, or low"
                            ),
                        ));
                    }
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
                    Widget::Text(text) | Widget::TextSecondary(text) => Widget::TextSecondary(text),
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
            "canvas_cursor" => {
                let name = self.take_string("canvas cursor name")?;
                self.expect_symbol(')')?;
                widget = Widget::CanvasCursor {
                    name,
                    child: Box::new(widget),
                };
            }
            "pointer_lock" => {
                let enabled = self.take_bool("pointer lock flag")?;
                self.expect_symbol(')')?;
                widget = Widget::CanvasPointerLock {
                    enabled,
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
            "material_dynamic" => {
                // `.material_dynamic(Name, intensity: expr, drift: expr)`
                // resolves the named expressions at lowering time. Both
                // options are optional but at least one must be supplied.
                let mat_name = self.take_ident("material name")?;
                let mut intensity = None;
                let mut drift = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("material_dynamic option")?;
                    self.expect_symbol(':')?;
                    let expression = self.parse_expression()?;
                    match option.as_str() {
                        "intensity" if intensity.is_none() => intensity = Some(expression),
                        "drift" if drift.is_none() => drift = Some(expression),
                        "intensity" | "drift" => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("`{option}` is repeated in material_dynamic"),
                            ));
                        }
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!(
                                    "unknown material_dynamic option `{other}`; expected `intensity` or `drift`"
                                ),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if intensity.is_none() && drift.is_none() {
                    return Err(self.error_at(
                        line,
                        column,
                        "material_dynamic requires at least one of `intensity` or `drift`",
                    ));
                }
                widget = Widget::Misc(Box::new(WidgetMisc::DynamicMaterial {
                    material: mat_name,
                    intensity,
                    drift,
                    child: Box::new(widget),
                }));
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
                                "hover options are `enter`, `exit`, `exit_delay_ms`, and `group`"
                                    .to_owned(),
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
                    let prop = self
                        .take_ident("transformable option (handles, preserve_aspect, snap_grid)")?;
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
                            return Err(
                                self.error_here(format!("unknown transformable option `{other}`"))
                            );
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
                let mut priority = None;
                let mut retry_action = None;
                let mut cancel_action = None;
                while !self.at_symbol(')') {
                    let prop = self.take_ident(
                        "notification option (on_success, on_failure, priority, retry, cancel)",
                    )?;
                    self.expect_symbol(':')?;
                    match prop.as_str() {
                        "on_success" => {
                            on_success = Some(self.take_string("success toast message")?)
                        }
                        "on_failure" => {
                            on_failure = Some(self.take_string("failure alert message")?)
                        }
                        "retry" | "retry_action" => {
                            let (value_line, value_column) = self.location();
                            let ident = self.take_ident("retry action name")?;
                            if ident.is_empty() {
                                return Err(self.error_at(
                                    value_line,
                                    value_column,
                                    "retry action must be a non-empty action name",
                                ));
                            }
                            retry_action = Some(ident);
                        }
                        "cancel" | "cancel_action" => {
                            let (value_line, value_column) = self.location();
                            let ident = self.take_ident("cancel action name")?;
                            if ident.is_empty() {
                                return Err(self.error_at(
                                    value_line,
                                    value_column,
                                    "cancel action must be a non-empty action name",
                                ));
                            }
                            cancel_action = Some(ident);
                        }
                        "priority" => {
                            let (value_line, value_column) = self.location();
                            let ident =
                                self.take_ident("toast priority (low, normal, high, critical)")?;
                            priority = Some(match ident.as_str() {
                                "low" => crate::notification::ToastPriority::Low,
                                "normal" => crate::notification::ToastPriority::Normal,
                                "high" => crate::notification::ToastPriority::High,
                                "critical" => crate::notification::ToastPriority::Critical,
                                other => {
                                    return Err(self.error_at(
                                            value_line,
                                            value_column,
                                            format!(
                                                "unknown toast priority `{other}` (expected low, normal, high, critical)"
                                            ),
                                        ));
                                }
                            });
                        }
                        other => {
                            return Err(
                                self.error_here(format!("unknown notification option `{other}`"))
                            );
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
                    priority,
                    retry_action,
                    cancel_action,
                    child: Box::new(widget),
                };
            }
            _ => {
                return Err(self.error_at(line, column, format!("unknown modifier `.{modifier}`")));
            }
        }
        if let Some(color) = pending_color {
            widget = Widget::TextColor {
                color,
                child: Box::new(widget),
            };
        }
        Ok(widget)
    }
}
