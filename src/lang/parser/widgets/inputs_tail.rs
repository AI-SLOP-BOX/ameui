use super::*;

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
                        "action" | "invalid" | "submit_action" | "password" | "allow_reveal"
                        | "secure" | "debounce_ms" | "disabled" | "read_only" | "select_stem" => {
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
            "UnitPicker" => {
                self.expect_symbol('(')?;
                let value_binding = self.take_control_binding("Float value binding")?;
                self.expect_symbol(',')?;
                let unit_binding = self.take_control_binding("String unit binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("UnitPicker minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("UnitPicker maximum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("value_action")?;
                self.expect_symbol(':')?;
                let value_action = self.take_ident("UnitPicker value change action")?;
                self.expect_symbol(',')?;
                self.expect_keyword("unit_action")?;
                self.expect_symbol(':')?;
                let unit_action = self.take_ident("UnitPicker unit change action")?;
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "UnitPicker requires finite bounds representable as f32, with min < max",
                    ));
                }
                self.expect_symbol('{')?;
                let mut options = Vec::new();
                let mut ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (option_line, option_column) = self.location();
                    self.expect_keyword("Option")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("unit ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("unit label")?;
                    self.expect_symbol(')')?;
                    if id.trim().is_empty() || id.chars().count() > 64 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "unit IDs must contain 1–64 characters",
                        ));
                    }
                    if !ids.insert(id.clone()) {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate unit ID `{id}`"),
                        ));
                    }
                    options.push(SelectOption::new(id, label));
                    if options.len() > 64 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "UnitPicker supports at most 64 units",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if options.is_empty() {
                    return Err(self.error_here("UnitPicker requires at least one Option"));
                }
                self.drag_value_actions.insert(value_action.clone());
                Ok(Widget::UnitPicker {
                    value_binding,
                    unit_binding,
                    min,
                    max,
                    value_action,
                    unit_action,
                    options,
                })
            }
            "ColorSwatches" => {
                self.expect_symbol('(')?;
                self.expect_keyword("selected")?;
                self.expect_symbol(':')?;
                let binding = self.take_control_binding("String color binding")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut colors = Vec::new();
                let mut seen = HashSet::new();
                while !self.at_symbol('}') {
                    let (line, column) = self.location();
                    self.expect_keyword("Swatch")?;
                    self.expect_symbol('(')?;
                    let color = self.take_string("#RRGGBB swatch color")?;
                    self.expect_symbol(')')?;
                    if parse_theme_color(&color).is_none() {
                        return Err(self.error_at(line, column, "Swatch color must be #RRGGBB"));
                    }
                    if !seen.insert(color.to_ascii_uppercase()) {
                        return Err(self.error_at(line, column, "duplicate ColorSwatches color"));
                    }
                    colors.push(color);
                    if colors.len() > 32 {
                        return Err(self.error_at(
                            line,
                            column,
                            "ColorSwatches supports at most 32 colors",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if colors.is_empty() {
                    return Err(self.error_here("ColorSwatches requires at least one Swatch"));
                }
                Ok(Widget::ColorSwatches { binding, colors })
            }
            "ShortcutEditor" => {
                self.expect_symbol('(')?;
                self.expect_keyword("category")?;
                self.expect_symbol(':')?;
                let category_binding = self.take_control_binding("String category binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("search")?;
                self.expect_symbol(':')?;
                let search_binding = self.take_control_binding("String search binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("reset_action")?;
                self.expect_symbol(':')?;
                let reset_action = self.take_ident("reset action")?;
                self.expect_symbol(',')?;
                self.expect_keyword("import_action")?;
                self.expect_symbol(':')?;
                let import_action = self.take_ident("import action")?;
                self.expect_symbol(',')?;
                self.expect_keyword("export_action")?;
                self.expect_symbol(':')?;
                let export_action = self.take_ident("export action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut categories = Vec::new();
                let mut category_ids = HashSet::new();
                let mut binding_ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (line, column) = self.location();
                    self.expect_keyword("ShortcutCategory")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("shortcut category ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("shortcut category label")?;
                    self.expect_symbol(')')?;
                    if id.trim().is_empty() || id == "all" || id.chars().count() > 64 {
                        return Err(self.error_at(
                            line,
                            column,
                            "shortcut category IDs must contain 1–64 characters and cannot be `all`",
                        ));
                    }
                    if !category_ids.insert(id.clone()) {
                        return Err(self.error_at(line, column, "duplicate shortcut category ID"));
                    }
                    let mut groups = Vec::new();
                    self.expect_symbol('{')?;
                    while !self.at_symbol('}') {
                        let (group_line, group_column) = self.location();
                        self.expect_keyword("ShortcutGroup")?;
                        self.expect_symbol('(')?;
                        let title = self.take_string("shortcut group title")?;
                        self.expect_symbol(')')?;
                        let mut bindings = Vec::new();
                        self.expect_symbol('{')?;
                        while !self.at_symbol('}') {
                            let (binding_line, binding_column) = self.location();
                            self.expect_keyword("Keybinding")?;
                            self.expect_symbol('(')?;
                            let binding_id = self.take_string("keybinding ID")?;
                            self.expect_symbol(',')?;
                            let binding_label = self.take_string("keybinding label")?;
                            self.expect_symbol(',')?;
                            let binding = self.take_control_binding("String shortcut binding")?;
                            self.shortcut_bindings.insert(binding.clone());
                            self.expect_symbol(',')?;
                            self.expect_keyword("record_action")?;
                            self.expect_symbol(':')?;
                            let record_action = self.take_ident("key recording action")?;
                            self.expect_symbol(')')?;
                            if binding_id.trim().is_empty()
                                || binding_id.chars().count() > 128
                                || !binding_ids.insert(binding_id.clone())
                            {
                                return Err(self.error_at(
                                    binding_line,
                                    binding_column,
                                    "keybinding IDs must be unique and contain 1–128 characters",
                                ));
                            }
                            if binding_label.trim().is_empty()
                                || binding_label.chars().count() > 256
                            {
                                return Err(self.error_at(
                                    binding_line,
                                    binding_column,
                                    "keybinding labels must contain 1–256 characters",
                                ));
                            }
                            bindings.push(ShortcutEditorBinding {
                                id: binding_id,
                                label: binding_label,
                                binding,
                                record_action,
                            });
                        }
                        self.expect_symbol('}')?;
                        if title.trim().is_empty()
                            || title.chars().count() > 128
                            || bindings.is_empty()
                        {
                            return Err(self.error_at(
                                group_line,
                                group_column,
                                "shortcut groups need a 1–128 character title and at least one Keybinding",
                            ));
                        }
                        groups.push(ShortcutEditorGroup { title, bindings });
                    }
                    self.expect_symbol('}')?;
                    if label.trim().is_empty() || label.chars().count() > 128 || groups.is_empty() {
                        return Err(self.error_at(
                            line,
                            column,
                            "shortcut categories need a 1–128 character label and at least one group",
                        ));
                    }
                    categories.push(ShortcutEditorCategory { id, label, groups });
                    if categories.len() > 64 {
                        return Err(self.error_at(
                            line,
                            column,
                            "ShortcutEditor supports at most 64 categories",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if categories.is_empty() {
                    return Err(
                        self.error_here("ShortcutEditor requires at least one ShortcutCategory")
                    );
                }
                Ok(Widget::ShortcutEditor {
                    category_binding,
                    search_binding,
                    reset_action,
                    import_action,
                    export_action,
                    categories,
                })
            }
            "AdaptiveLabel" => {
                self.expect_symbol('(')?;
                let full_label = self.take_string("full adaptive label")?;
                self.expect_symbol(',')?;
                self.expect_keyword("compact")?;
                self.expect_symbol(':')?;
                let compact_label = self.take_string("compact adaptive label")?;
                let breakpoint = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("breakpoint")?;
                    self.expect_symbol(':')?;
                    self.take_u32("adaptive label breakpoint")?
                } else {
                    240
                };
                self.expect_symbol(')')?;
                if !(96..=2048).contains(&breakpoint) {
                    return Err(self.error_here(
                        "AdaptiveLabel breakpoint must be between 96 and 2048 logical pixels",
                    ));
                }
                if full_label.trim().is_empty()
                    || compact_label.trim().is_empty()
                    || full_label.chars().count() > 256
                    || compact_label.chars().count() > 256
                {
                    return Err(self.error_here(
                        "AdaptiveLabel full and compact labels must contain 1–256 characters",
                    ));
                }
                Ok(Widget::AdaptiveLabel {
                    full_label,
                    compact_label,
                    breakpoint,
                })
            }
            // DropdownButton is a semantic alias for Select: it communicates
            // command-style choices while reusing the same runtime behavior.
            "Select" | "DropdownButton" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String selection binding")?;
                let mut action = None;
                let mut searchable = false;
                let mut seen_searchable = false;
                let mut disabled = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Select option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "action" if action.is_none() => {
                            let name = self.take_ident("selection change action")?;
                            if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                            }
                            action = Some(name);
                        }
                        "searchable" if !seen_searchable => {
                            searchable = self.take_bool("Select searchable")?;
                            seen_searchable = true;
                        }
                        "disabled" if disabled.is_none() => {
                            disabled = Some(self.parse_expression()?);
                        }
                        "action" | "searchable" | "disabled" => {
                            return Err(
                                self.error_here(format!("Select option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(
                                self.error_here(format!("unknown Select option `{option}`"))
                            );
                        }
                    }
                }
                let action = match action {
                    Some(action) => action,
                    None if self.host_bindings.contains(&binding) => {
                        format!("{}{binding}", super::IMPLICIT_BINDING_ACTION_PREFIX)
                    }
                    None => {
                        return Err(self.error_here(format!(
                            "selection change action is required unless `{binding}` is a top-level `bind`; use `action: changed` for a row field or local state"
                        )));
                    }
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut options = Vec::new();
                let mut ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (option_line, option_column) = self.location();
                    self.expect_keyword("Option")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("option ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("option label")?;
                    self.expect_symbol(')')?;
                    if id.trim().is_empty() || id.chars().count() > 256 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "option IDs must contain 1–256 characters",
                        ));
                    }
                    if !ids.insert(id.clone()) {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate option ID `{id}`"),
                        ));
                    }
                    options.push(SelectOption::new(id, label));
                    if options.len() > 256 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "Select supports at most 256 options",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if options.is_empty() {
                    return Err(self.error_here("Select requires at least one Option"));
                }
                Ok(Widget::Select {
                    binding,
                    action,
                    options,
                    searchable,
                    disabled,
                })
            }
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
