//! inputs widget parser.

use super::*;

impl Parser {
    pub(super) fn parse_input_widget(
        &mut self,
        kind: &str,
        _line: usize,
        _column: usize,
        __symbol_token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        let widget = match kind {
            "Spacer" => Ok(Widget::Spacer),
            "Divider" => {
                let mut thickness = 1_u32;
                if self.at_symbol('(') {
                    self.advance();
                    while !self.at_symbol(')') {
                        let line = self.location().0;
                        let column = self.location().1;
                        match self.take_ident("divider option")?.as_str() {
                            "thickness" => {
                                self.expect_symbol(':')?;
                                let value = self.take_u32("divider thickness")?;
                                if value == 0 || value > 16 {
                                    return Err(self.error_at(
                                        line,
                                        column,
                                        "divider thickness must be 1-16 logical pixels",
                                    ));
                                }
                                thickness = value;
                            }
                            other => {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    format!("unknown Divider option `{other}`"),
                                ));
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    self.expect_symbol(')')?;
                }
                Ok(Widget::Divider { thickness })
            }
            "ProgressBar" => {
                self.expect_symbol('(')?;
                let value = if matches!(&self.tokens[self.cursor].kind, TokenKind::Int(_)) {
                    let value = self.take_u32("progress percentage")?;
                    if value > 100 {
                        return Err(
                            self.error_here("progress percentage must be between 0 and 100")
                        );
                    }
                    ProgressBarValue::Literal(value as u8)
                } else {
                    ProgressBarValue::Binding(
                        self.take_ident("Int binding or progress percentage")?,
                    )
                };
                self.expect_symbol(')')?;
                Ok(Widget::ProgressBar(value))
            }
            "DatePicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("date picker binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("date change action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                Ok(Widget::DatePicker { binding, action })
            }
            "Accordion" => {
                self.expect_symbol('(')?;
                let header = self.take_string("accordion header")?;
                let mut expanded = None;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("expanded")?;
                    self.expect_symbol(':')?;
                    expanded = Some(self.parse_expression()?);
                }
                self.expect_symbol(')')?;
                let body = self.parse_widget_block()?;
                Ok(Widget::Accordion {
                    header,
                    expanded,
                    body: Box::new(body),
                })
            }
            "Pagination" => {
                self.expect_symbol('(')?;
                let page = self.take_control_binding("pagination page binding")?;
                self.expect_symbol(',')?;
                let total_pages = self.take_control_binding("pagination total binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("pagination change action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                Ok(Widget::Pagination {
                    page,
                    total_pages,
                    action,
                })
            }
            "Stepper" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("stepper binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("step")?;
                self.expect_symbol(':')?;
                let step = self.take_f64("stepper step")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("stepper minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("stepper maximum")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("stepper change action")?)
                } else {
                    self.expect_symbol(')')?;
                    None
                };
                if action.is_some() {
                    self.expect_symbol(')')?;
                }
                Ok(Widget::Stepper {
                    binding,
                    step,
                    min,
                    max,
                    action,
                })
            }
            "Timeline" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("timeline playhead binding")?;
                let mut duration: Option<f64> = None;
                let mut height: Option<u32> = None;
                let mut ruler_height: Option<u32> = None;
                let mut header_indent: Option<u32> = None;
                let mut bpm: Option<f64> = None;
                let mut time_signature: Option<(u32, u32)> = None;
                let mut beats_domain: Option<(u32, u32)> = None;
                let mut zoom: Option<f64> = None;
                let mut offset: Option<String> = None;
                let mut markers: Option<String> = None;
                let mut loop_start: Option<String> = None;
                let mut loop_end: Option<String> = None;
                let mut selection_start: Option<String> = None;
                let mut selection_end: Option<String> = None;
                let mut action: Option<String> = None;
                let mut seen: HashSet<&'static str> = HashSet::new();
                while self.at_symbol(',') {
                    self.advance();
                    let (line, column) = self.location();
                    let option = self.take_ident("timeline option")?;
                    self.expect_symbol(':')?;
                    let slot: &'static str = match option.as_str() {
                        "duration" => "duration",
                        "height" => "height",
                        "ruler_height" => "ruler_height",
                        "header_indent" => "header_indent",
                        "bpm" => "bpm",
                        "time_signature" => "time_signature",
                        "beats_domain" => "beats_domain",
                        "zoom" => "zoom",
                        "offset" => "offset",
                        "markers" => "markers",
                        "loop_start" => "loop_start",
                        "loop_end" => "loop_end",
                        "selection_start" => "selection_start",
                        "selection_end" => "selection_end",
                        "action" => "action",
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!(
                                    "unknown timeline option `{other}`; expected duration, height, ruler_height, header_indent, bpm, time_signature, beats_domain, zoom, offset, markers, loop_start, loop_end, selection_start, selection_end, or action"
                                ),
                            ));
                        }
                    };
                    if !seen.insert(slot) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("timeline option `{option}` is repeated"),
                        ));
                    }
                    match slot {
                        "duration" => duration = Some(self.take_f64("timeline duration")?),
                        "height" => height = Some(self.take_u32("timeline height")?),
                        "ruler_height" => {
                            ruler_height = Some(self.take_u32("timeline ruler height")?)
                        }
                        "header_indent" => {
                            header_indent = Some(self.take_u32("timeline header indent")?)
                        }
                        "bpm" => bpm = Some(self.take_f64("timeline bpm")?),
                        "time_signature" | "beats_domain" => {
                            let (num, denom) = if self.at_symbol('[') || self.at_symbol('(') {
                                let close = if self.at_symbol('[') { ']' } else { ')' };
                                self.advance();
                                let num = self.take_u32("time signature numerator")?;
                                self.expect_symbol(',')?;
                                let denom = self.take_u32("time signature denominator")?;
                                self.expect_symbol(close)?;
                                (num, denom)
                            } else {
                                let s = self.take_string("time signature (e.g. \"4/4\")")?;
                                let mut parts = s.split('/');
                                let num: u32 = parts
                                    .next()
                                    .and_then(|p| p.trim().parse().ok())
                                    .unwrap_or(4);
                                let denom: u32 = parts
                                    .next()
                                    .and_then(|p| p.trim().parse().ok())
                                    .unwrap_or(4);
                                (num, denom)
                            };
                            if slot == "time_signature" {
                                time_signature = Some((num, denom));
                            } else {
                                beats_domain = Some((num, denom));
                            }
                        }
                        "zoom" => zoom = Some(self.take_f64("timeline zoom")?),
                        "offset" => {
                            offset = Some(self.take_control_binding("timeline offset binding")?)
                        }
                        "markers" => {
                            markers = Some(self.take_control_binding("timeline markers binding")?)
                        }
                        "loop_start" => {
                            loop_start =
                                Some(self.take_control_binding("timeline loop start binding")?)
                        }
                        "loop_end" => {
                            loop_end = Some(self.take_control_binding("timeline loop end binding")?)
                        }
                        "selection_start" => {
                            selection_start =
                                Some(self.take_control_binding("timeline selection start binding")?)
                        }
                        "selection_end" => {
                            selection_end =
                                Some(self.take_control_binding("timeline selection end binding")?)
                        }
                        _ => action = Some(self.take_ident("timeline scrub action")?),
                    }
                }
                self.expect_symbol(')')?;
                let Some(duration) = duration else {
                    return Err(self.error_here("timeline requires `duration:`"));
                };
                if beats_domain.is_some() && (bpm.is_some() || time_signature.is_some()) {
                    return Err(self.error_here(
                        "timeline `beats_domain` is mutually exclusive with `bpm`/`time_signature`",
                    ));
                }
                Ok(Widget::Timeline {
                    binding,
                    duration,
                    height,
                    ruler_height,
                    header_indent,
                    bpm,
                    time_signature,
                    beats_domain,
                    zoom,
                    offset,
                    markers,
                    loop_start,
                    loop_end,
                    selection_start,
                    selection_end,
                    action,
                })
            }
            "ColorPicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("color picker binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("color change action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                Ok(Widget::ColorPicker { binding, action })
            }
            "Slider" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("Float binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("slider minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("slider maximum")?;
                let action = self.take_control_action(&binding, "slider change action")?;
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "Slider requires finite bounds representable as f32, with min < max",
                    ));
                }
                Ok(Widget::Slider {
                    binding,
                    min,
                    max,
                    action,
                })
            }
            "ValueSlider" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("Float binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("ValueSlider minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("ValueSlider maximum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("unit")?;
                self.expect_symbol(':')?;
                let unit = self.take_string("ValueSlider unit")?;
                self.expect_symbol(',')?;
                self.expect_keyword("precision")?;
                self.expect_symbol(':')?;
                let precision = self.take_u32("ValueSlider decimal precision")?;
                let action = self.take_control_action(&binding, "ValueSlider change action")?;
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "ValueSlider requires finite bounds representable as f32, with min < max",
                    ));
                }
                if precision > 3 {
                    return Err(self.error_here("ValueSlider precision must be between 0 and 3"));
                }
                if unit.chars().count() > 16 {
                    return Err(self.error_here("ValueSlider unit must be at most 16 characters"));
                }
                Ok(Widget::ValueSlider {
                    binding,
                    min,
                    max,
                    unit,
                    precision: precision as u8,
                    action,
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
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("DragValue option (step or unit)")?;
                    match option.as_str() {
                        "step" => {
                            self.expect_symbol(':')?;
                            step = Some(self.take_f64("drag value step")?);
                        }
                        "unit" => {
                            self.expect_symbol(':')?;
                            unit = Some(self.take_string("drag value unit")?);
                        }
                        _ => {
                            return Err(
                                self.error_here("DragValue option must be `step` or `unit`")
                            );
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
                })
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
                // A top-level bind already has an implicit change action. Let
                // it pass through when the first optional argument is the
                // search flag instead of mistaking that flag for `action:`.
                let action = if self.at_symbol(',')
                    && matches!(
                        self.tokens.get(self.cursor + 1).map(|token| &token.kind),
                        Some(TokenKind::Ident(name)) if name == "searchable"
                    )
                    && self.host_bindings.contains(&binding)
                {
                    format!("{}{binding}", super::IMPLICIT_BINDING_ACTION_PREFIX)
                } else {
                    self.take_control_action(&binding, "selection change action")?
                };
                let searchable = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("searchable")?;
                    self.expect_symbol(':')?;
                    self.take_bool("Select searchable")?
                } else {
                    false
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
                })
            }
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
