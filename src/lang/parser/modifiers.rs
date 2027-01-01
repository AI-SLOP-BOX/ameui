#[path = "modifiers_feel.rs"]
mod modifiers_feel;

#[path = "modifiers_effects.rs"]
mod modifiers_effects;

pub(super) fn supports_text_decoration(widget: &Widget) -> bool {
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

pub(super) fn supports_text_color(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::Text(_)
            | Widget::TextExpression(_)
            | Widget::TextSecondary(_)
            | Widget::TextExpressionSecondary(_)
            | Widget::TextSecondarySized(..)
            | Widget::TextExpressionSecondarySized(..)
            | Widget::TextAccent(_)
            | Widget::TextExpressionAccent(_)
            | Widget::TextAccentSized(..)
            | Widget::TextExpressionAccentSized(..)
            | Widget::TextSized { .. }
            | Widget::TextExpressionSized { .. }
            | Widget::TextWeight { .. }
            | Widget::TextContrast { .. }
            | Widget::LineHeight { .. }
            | Widget::Decorate { .. }
            | Widget::TextDecoration { .. }
            | Widget::Title(_)
            | Widget::Caption(_)
    )
}

pub(super) fn text_role_for_decoration(widget: &Widget) -> Option<crate::view::TextRole> {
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

use super::*;

impl Parser {
    pub(super) fn parse_widget(&mut self) -> Result<Widget, Diagnostic> {
        const MAX_PARSE_DEPTH: usize = 128;
        if self.recursion_depth >= MAX_PARSE_DEPTH {
            return Err(self.error_here("parser nesting exceeds the 128-level limit"));
        }
        self.recursion_depth += 1;
        let result = self.parse_widget_inner();
        self.recursion_depth -= 1;
        result
    }

    pub(super) fn parse_widget_inner(&mut self) -> Result<Widget, Diagnostic> {
        let mut widget = self.parse_widget_primary()?;
        while self.at_symbol('.') {
            let (line, column) = self.location();
            self.advance();
            let modifier = self.take_ident("modifier name")?;
            if modifier == "context_menu" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let items = self.parse_context_menu_items()?;
                self.expect_symbol('}')?;
                if items.is_empty() {
                    return Err(self.error_here("context_menu requires at least one Item"));
                }
                widget = Widget::ContextMenu {
                    items,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "dialog" {
                self.expect_symbol('(')?;
                let open = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("dialog dismissal action")?;
                self.expect_symbol(')')?;
                let content = self.parse_widget_block()?;
                widget = Widget::Dialog {
                    open,
                    action,
                    base: Box::new(widget),
                    content: Box::new(content),
                };
                continue;
            }
            if matches!(modifier.as_str(), "tooltip" | "hint" | "help") {
                self.expect_symbol('(')?;
                let text = self.take_string("tooltip text")?;
                let mut shortcut = None;
                let mut delay_ms = None;
                while self.at_symbol(',') {
                    self.advance();
                    let key = self.take_ident("tooltip option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "shortcut" => {
                            shortcut = Some(self.take_string("tooltip shortcut")?);
                        }
                        "delay" | "delay_ms" => {
                            delay_ms = Some(self.take_u32("tooltip delay in milliseconds")?);
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown tooltip option `{other}`; expected `shortcut` or `delay`"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if text.trim().is_empty() || text.chars().count() > 512 {
                    return Err(self.error_at(
                        line,
                        column,
                        "tooltip text must contain 1–512 characters",
                    ));
                }
                match &mut widget {
                    Widget::Button { tooltip, .. }
                        if tooltip.is_none() && shortcut.is_none() && delay_ms.is_none() =>
                    {
                        *tooltip = Some(text);
                    }
                    Widget::Button { tooltip, .. }
                        if tooltip.is_some() && shortcut.is_none() && delay_ms.is_none() =>
                    {
                        return Err(self.error_at(line, column, "button tooltip is repeated"));
                    }
                    other => {
                        *other = Widget::Tooltip {
                            text,
                            shortcut,
                            delay_ms,
                            child: Box::new(other.clone()),
                        };
                    }
                }
                continue;
            }
            if modifier == "transition" {
                widget = super::modifiers_transition::parse_transition(self, widget)?;
                continue;
            }
            if modifier == "animate" {
                self.expect_symbol('(')?;
                self.expect_keyword("duration_ms")?;
                self.expect_symbol(':')?;
                let duration_ms = self.take_u32("animation duration in milliseconds")?;
                if !(1..=10_000).contains(&duration_ms) {
                    return Err(self.error_here("animation duration must be 1–10,000 ms"));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("easing")?;
                self.expect_symbol(':')?;
                let (easing_line, easing_column) = self.location();
                let easing = match self.take_ident("animation easing")?.as_str() {
                    "linear" => Easing::Linear,
                    "ease_in" => Easing::EaseIn,
                    "ease_out" => Easing::EaseOut,
                    "ease_in_out" => Easing::EaseInOut,
                    "ease_in_out_cubic" => Easing::EaseInOutCubic,
                    "ease_out_cubic" => Easing::EaseOutCubic,
                    "ease_out_back" => Easing::EaseOutBack,
                    "spring" => {
                        // Damping is attached as `spring(damping)` and parsed below.
                        Easing::Spring {
                            damping_ratio_milli: 450,
                        }
                    }
                    "spring_physics" => {
                        // Parameters are attached as `spring_physics(stiffness, damping, mass_milli)`.
                        Easing::SpringPhysics {
                            stiffness: 180,
                            damping: 22,
                            mass_milli: 1000,
                        }
                    }
                    _ => {
                        return Err(self.error_at(
                            easing_line,
                            easing_column,
                            "easing must be linear, ease_in, ease_out, ease_in_out, ease_in_out_cubic, ease_out_cubic, ease_out_back, spring(damping), or spring_physics(stiffness, damping, mass_milli)",
                        ));
                    }
                };
                let easing = if self.at_symbol('(') {
                    self.expect_symbol('(')?;
                    match &easing {
                        // spring_physics(stiffness, damping, mass_milli)
                        Easing::SpringPhysics { .. } => {
                            let stiffness = self.take_u32("spring stiffness (1–100000)")?;
                            self.expect_symbol(',')?;
                            let damping = self.take_u32("spring damping (0–100000)")?;
                            self.expect_symbol(',')?;
                            let mass_milli =
                                self.take_u32("spring mass in milli-units (1–100000)")?;
                            self.expect_symbol(')')?;
                            if !(1..=100_000).contains(&stiffness)
                                || !(0..=100_000).contains(&damping)
                                || !(1..=100_000).contains(&mass_milli)
                            {
                                return Err(self.error_here(
                                    "spring_physics parameters must be in range: stiffness 1–100000, damping 0–100000, mass_milli 1–100000",
                                ));
                            }
                            Easing::SpringPhysics {
                                stiffness,
                                damping,
                                mass_milli,
                            }
                        }
                        // spring(damping) — legacy time-normalized curve.
                        _ => {
                            let damping = self.take_u32("spring damping ratio (100–1000)")?;
                            self.expect_symbol(')')?;
                            if !(100..=1000).contains(&damping) {
                                return Err(
                                    self.error_here("spring damping must be between 100 and 1000")
                                );
                            }
                            Easing::Spring {
                                damping_ratio_milli: damping,
                            }
                        }
                    }
                } else {
                    easing
                };
                // Optional custom easing curve: keyframes: [(at_ms, value), ...]
                let delay_ms = if self.at_symbol(',')
                    && matches!(&self.tokens.get(self.cursor + 1), Some(token)
                        if matches!(&token.kind, crate::lang::parser::TokenKind::Ident(name) if name == "delay_ms"))
                    && matches!(&self.tokens.get(self.cursor + 2), Some(token)
                        if matches!(&token.kind, crate::lang::parser::TokenKind::Symbol(':')))
                {
                    self.advance(); // ','
                    self.advance(); // 'delay_ms'
                    self.expect_symbol(':')?;
                    let delay = self.take_u32("animation delay in milliseconds")?;
                    if delay > 10_000 {
                        return Err(self.error_here("animation delay must be at most 10,000 ms"));
                    }
                    Some(delay)
                } else {
                    None
                };
                let keyframes = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("keyframes")?;
                    self.expect_symbol(':')?;
                    self.expect_symbol('[')?;
                    let mut keys = Vec::new();
                    if !self.at_symbol(']') {
                        loop {
                            self.expect_symbol('(')?;
                            let at_ms = self.take_u32("keyframe time in milliseconds")?;
                            if at_ms > duration_ms {
                                return Err(self.error_here(format!(
                                    "keyframe time {at_ms} exceeds the animation duration {duration_ms}"
                                )));
                            }
                            self.expect_symbol(',')?;
                            let value = self.parse_expression()?;
                            let value = match value {
                                Expr::Literal(crate::lang::Value::Int(value)) => value as f32,
                                Expr::Literal(crate::lang::Value::Float(value)) => value as f32,
                                Expr::Negate(inner) => match *inner {
                                    Expr::Literal(crate::lang::Value::Int(value)) => {
                                        -(value as f32)
                                    }
                                    Expr::Literal(crate::lang::Value::Float(value)) => {
                                        -(value as f32)
                                    }
                                    _ => {
                                        return Err(self.error_here(
                                            "keyframe value must be a numeric literal",
                                        ));
                                    }
                                },
                                _ => {
                                    return Err(
                                        self.error_here("keyframe value must be a numeric literal")
                                    );
                                }
                            };
                            let key_easing = if self.at_symbol(',') {
                                self.advance();
                                match self.take_ident("keyframe easing")?.as_str() {
                                    "linear" => Some(Easing::Linear),
                                    "ease_out" => Some(Easing::EaseOut),
                                    "ease_out_cubic" => Some(Easing::EaseOutCubic),
                                    "ease_out_back" => Some(Easing::EaseOutBack),
                                    other => {
                                        return Err(self.error_here(format!(
                                            "unknown keyframe easing `{other}`"
                                        )));
                                    }
                                }
                            } else {
                                None
                            };
                            self.expect_symbol(')')?;
                            keys.push(crate::view::Keyframe {
                                at_ms,
                                value,
                                easing: key_easing,
                            });
                            if self.at_symbol(',') {
                                self.advance();
                                // trailing comma allowed before `]`
                                if self.at_symbol(']') {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect_symbol(']')?;
                    keys
                } else {
                    Vec::new()
                };
                self.expect_symbol(')')?;
                match &mut widget {
                    Widget::SplitPane { animation, .. } if animation.is_none() => {
                        *animation = Some(
                            AnimationSpec::with_keyframes(duration_ms, easing, keyframes.clone())
                                .with_delay_ms(delay_ms.unwrap_or(0)),
                        );
                    }
                    Widget::SplitPane { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Opacity { animation, .. } if animation.is_none() => {
                        *animation = Some(
                            AnimationSpec::with_keyframes(duration_ms, easing, keyframes.clone())
                                .with_delay_ms(delay_ms.unwrap_or(0)),
                        );
                    }
                    Widget::Opacity { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Scale { animation, .. } if animation.is_none() => {
                        *animation = Some(
                            AnimationSpec::with_keyframes(duration_ms, easing, keyframes.clone())
                                .with_delay_ms(delay_ms.unwrap_or(0)),
                        );
                    }
                    Widget::Scale { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Frame { animation, .. } if animation.is_none() => {
                        *animation = Some(
                            AnimationSpec::with_keyframes(duration_ms, easing, keyframes.clone())
                                .with_delay_ms(delay_ms.unwrap_or(0)),
                        );
                    }
                    Widget::Frame { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    _ => {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.animate(...)` currently applies to SplitPane, opacity, scale, or frame",
                        ));
                    }
                }
                continue;
            }
            if modifier == "scale" {
                self.expect_symbol('(')?;
                let factor = self.parse_expression()?;
                self.expect_symbol(')')?;
                widget = Widget::Scale {
                    factor,
                    animation: None,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "haze" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                widget = Widget::Haze {
                    amplitude_rad: 0.055,
                    frequency_hz: 0.35,
                    child: Box::new(widget),
                };
                continue;
            }
            match self.parse_feel_modifier(widget, &modifier)? {
                std::ops::ControlFlow::Break(updated) => {
                    widget = updated;
                    continue;
                }
                std::ops::ControlFlow::Continue(unchanged) => {
                    widget = unchanged;
                }
            }
            match self.parse_effect_modifier(widget, &modifier)? {
                std::ops::ControlFlow::Break(updated) => {
                    widget = updated;
                    continue;
                }
                std::ops::ControlFlow::Continue(unchanged) => {
                    widget = unchanged;
                }
            }
            self.expect_symbol('(')?;
            widget = self.parse_modifier_tail(widget, &modifier, line, column)?;
        }
        Ok(widget)
    }
}
