use super::*;

#[path = "inputs_pickers.rs"]
mod inputs_pickers;

impl Parser {
    /// Tail of the widget dispatch table (800-line file budget).
    pub(super) fn parse_inputs_tail(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
        token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        let _ = (line, column, token);
        let widget = match kind {
            "TextField" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String binding or row field")?;
                self.expect_symbol(',')?;
                let placeholder = self.take_string("text field placeholder")?;
                let mut action = None;
                let mut submit_action = None;
                let mut invalid = None;
                let mut password = None;
                let mut allow_reveal = None;
                let mut secure = None;
                let mut debounce_ms = None;
                let mut disabled = None;
                let mut read_only = None;
                let mut select_stem = None;
                let mut leading_icon = None;
                let mut auto_focus = None;
                let mut select_all_on_focus = None;
                let mut borderless = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("TextField option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "disabled" if disabled.is_none() => {
                            disabled = Some(self.parse_expression()?);
                        }
                        "read_only" if read_only.is_none() => {
                            read_only = Some(self.take_bool("TextField read_only")?);
                        }
                        "select_stem" if select_stem.is_none() => {
                            select_stem = Some(self.take_bool("TextField select_stem")?);
                        }
                        "auto_focus" | "autofocus" if auto_focus.is_none() => {
                            auto_focus = Some(self.take_bool("TextField auto_focus")?);
                        }
                        "select_all_on_focus" if select_all_on_focus.is_none() => {
                            select_all_on_focus =
                                Some(self.take_bool("TextField select_all_on_focus")?);
                        }
                        "leading_icon" | "icon" if leading_icon.is_none() => {
                            let icon_name = match self.tokens.get(self.cursor).map(|t| &t.kind) {
                                Some(TokenKind::String(_)) => {
                                    self.take_string("TextField leading icon")?
                                }
                                _ => self.take_ident("TextField leading icon")?,
                            };
                            if !crate::icons::names().any(|known| known == icon_name) {
                                return Err(self.error_here(format!(
                                    "unknown Ame icon `{icon_name}` for TextField {option}"
                                )));
                            }
                            leading_icon = Some(icon_name);
                        }
                        "border" if borderless.is_none() => {
                            let border = self.take_bool("TextField border")?;
                            borderless = Some(!border);
                        }
                        "borderless" if borderless.is_none() => {
                            borderless = Some(self.take_bool("TextField borderless")?);
                        }
                        "action" if action.is_none() => {
                            let name = self.take_ident("text change action")?;
                            if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                            }
                            action = Some(name);
                        }
                        "invalid" if invalid.is_none() => invalid = Some(self.parse_expression()?),
                        "password" if password.is_none() => {
                            password = Some(self.parse_expression()?)
                        }
                        "allow_reveal" if allow_reveal.is_none() => {
                            allow_reveal = Some(self.parse_expression()?)
                        }
                        "secure" if secure.is_none() => {
                            secure = Some(self.take_bool("TextField secure")?)
                        }
                        "submit_action" if submit_action.is_none() => {
                            submit_action = Some(self.take_ident("text submit action")?);
                        }
                        "debounce_ms" if debounce_ms.is_none() => {
                            let ms = self.take_u32("debounce ms (0-5000)")?;
                            if ms > 5000 {
                                return Err(self.error_here(format!(
                                    "debounce_ms must be at most 5000, got `{ms}`"
                                )));
                            }
                            debounce_ms = Some(ms);
                        }
                        "action"
                        | "invalid"
                        | "submit_action"
                        | "password"
                        | "allow_reveal"
                        | "secure"
                        | "debounce_ms"
                        | "disabled"
                        | "read_only"
                        | "select_stem"
                        | "leading_icon"
                        | "icon"
                        | "auto_focus"
                        | "autofocus"
                        | "select_all_on_focus"
                        | "border"
                        | "borderless" => {
                            return Err(
                                self.error_here(format!("TextField option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(
                                self.error_here(format!("unknown TextField option `{option}`"))
                            );
                        }
                    }
                }
                let action = match action {
                    Some(action) => action,
                    None => self.take_control_action(&binding, "text change action")?,
                };
                self.expect_symbol(')')?;
                Ok(Widget::TextField {
                    binding,
                    placeholder,
                    action,
                    submit_action,
                    invalid,
                    password,
                    allow_reveal,
                    secure,
                    debounce_ms,
                    disabled,
                    read_only,
                    select_stem,
                    leading_icon,
                    auto_focus,
                    select_all_on_focus,
                    borderless,
                })
            }
            "DragValue" => {
                self.expect_symbol('(')?;
                let binding = self.take_path("Float binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("drag value minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("drag value maximum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("drag value change action")?;
                let mut step = None;
                let mut unit = None;
                let mut compact = None;
                let mut fine_step = None;
                let mut default_value = None;
                let mut precision = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("DragValue option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "step" if step.is_none() => {
                            step = Some(self.take_f64("drag value step")?);
                        }
                        "unit" if unit.is_none() => {
                            unit = Some(self.take_string("drag value unit")?);
                        }
                        // REQ-542: compact-only options are expressions; the
                        // lowering layer validates their types and ranges.
                        "compact" if compact.is_none() => {
                            compact = Some(self.parse_expression()?);
                        }
                        "fine_step" if fine_step.is_none() => {
                            fine_step = Some(self.parse_expression()?);
                        }
                        "default" if default_value.is_none() => {
                            default_value = Some(self.parse_expression()?);
                        }
                        "precision" if precision.is_none() => {
                            precision = Some(self.parse_expression()?);
                        }
                        "step" | "unit" | "compact" | "fine_step" | "default" | "precision" => {
                            return Err(
                                self.error_here(format!("DragValue option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(self.error_here(format!(
                                "unknown DragValue option `{option}` (expected step, unit, compact, fine_step, default or precision)"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "DragValue requires finite bounds representable as f32, with min < max",
                    ));
                }
                self.drag_value_actions.insert(action.clone());
                if step.is_some_and(|value| !value.is_finite() || value <= 0.0 || value > max - min)
                {
                    return Err(self.error_here(
                        "DragValue step must be finite, positive, and no larger than max - min",
                    ));
                }
                Ok(Widget::DragValue {
                    binding,
                    min,
                    max,
                    action,
                    step,
                    unit,
                    compact,
                    fine_step,
                    default: default_value,
                    precision,
                })
            }
            // REQ-578: rotary knob. Syntax mirrors DragValue so a knob can be
            // declared with the same binding/action conventions:
            //   Knob(binding, min: 0.0, max: 100.0, action: changed,
            //        step: 1.0, default: 25.0, name: "Volume")
            "Knob" => {
                self.expect_symbol('(')?;
                let binding = self.take_path("Float binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("knob minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("knob maximum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("knob change action")?;
                let mut step = None;
                let mut default_value = None;
                let mut name = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Knob option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "step" if step.is_none() => {
                            step = Some(self.take_f64("knob step")?);
                        }
                        "default" if default_value.is_none() => {
                            default_value = Some(self.take_f64("knob default")?);
                        }
                        "name" if name.is_none() => {
                            name = Some(self.take_string("knob name")?);
                        }
                        "step" | "default" | "name" => {
                            return Err(
                                self.error_here(format!("Knob option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(self.error_here(format!(
                                "unknown Knob option `{option}` (expected step, default or name)"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if !min.is_finite()
                    || !max.is_finite()
                    || min >= max
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "Knob requires finite bounds representable as f32, with min < max",
                    ));
                }
                if step.is_some_and(|value| !value.is_finite() || value < 0.0 || value > max - min)
                {
                    return Err(self.error_here(
                        "Knob step must be finite, non-negative, and no larger than max - min",
                    ));
                }
                if default_value
                    .is_some_and(|value| !value.is_finite() || value < min || value > max)
                {
                    return Err(
                        self.error_here("Knob default must be finite and within [min, max]")
                    );
                }
                if name
                    .as_ref()
                    .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 128)
                {
                    return Err(self.error_here("Knob name must contain 1-128 characters"));
                }
                self.drag_value_actions.insert(action.clone());
                Ok(Widget::Knob {
                    binding,
                    min,
                    max,
                    action,
                    step,
                    default: default_value,
                    name,
                })
            }
            "NodeGraph" => {
                self.expect_symbol('(')?;
                let nodes = self.take_path("node list binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("on_move")?;
                self.expect_symbol(':')?;
                let on_move = self.take_ident("node move action")?;
                self.expect_symbol(',')?;
                self.expect_keyword("on_connect")?;
                self.expect_symbol(':')?;
                let on_connect = self.take_ident("wire connect action")?;
                self.expect_symbol(')')?;
                self.drag_value_actions.insert(on_move.clone());
                self.drag_value_actions.insert(on_connect.clone());
                Ok(Widget::NodeGraph {
                    nodes,
                    on_move,
                    on_connect,
                })
            }
            "Vec2Pad" | "ColorWheel" => {
                let is_wheel = kind == "ColorWheel";
                self.expect_symbol('(')?;
                let x_binding = self.take_path("Float x binding")?;
                self.expect_symbol(',')?;
                let y_binding = self.take_path("Float y binding")?;
                self.expect_symbol(',')?;
                let (min, max, label) = if is_wheel {
                    self.expect_keyword("label")?;
                    self.expect_symbol(':')?;
                    let label = self.take_string("color wheel label")?;
                    (0.0, 1.0, label)
                } else {
                    self.expect_keyword("min")?;
                    self.expect_symbol(':')?;
                    let min = self.take_f64("minimum")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("max")?;
                    self.expect_symbol(':')?;
                    let max = self.take_f64("maximum")?;
                    (min, max, String::new())
                };
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("2D widget change action")?;
                self.expect_symbol(')')?;
                if !min.is_finite() || !max.is_finite() || min >= max {
                    return Err(self.error_here("2D widget requires finite min < max"));
                }
                self.drag_value_actions.insert(action.clone());
                if is_wheel {
                    Ok(Widget::ColorWheel {
                        x_binding,
                        y_binding,
                        label,
                        action,
                        min,
                        max,
                    })
                } else {
                    Ok(Widget::Vec2Pad {
                        x_binding,
                        y_binding,
                        min,
                        max,
                        action,
                    })
                }
            }
            _ => return self.parse_inputs_pickers(kind),
        };
        Ok(Some(widget?))
    }
}
