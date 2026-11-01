use super::*;

impl Parser {
    fn parse_icon_stroke_width(&mut self) -> Result<f32, Diagnostic> {
        let at = self.location();
        let value = self.parse_expression()?;
        let width = match value {
            Expr::Literal(Value::Float(width)) => width as f32,
            Expr::Literal(Value::Int(width)) => width as f32,
            _ => {
                return Err(self.error_at(
                    at.0,
                    at.1,
                    "icon stroke_width must be a numeric literal",
                ));
            }
        };
        if !width.is_finite()
            || !(crate::icons::MIN_STROKE_WIDTH..=crate::icons::MAX_STROKE_WIDTH).contains(&width)
        {
            return Err(self.error_at(at.0, at.1, "icon stroke_width must be between 0.5 and 4.0"));
        }
        Ok(width)
    }

    pub(super) fn parse_control_widget(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
    ) -> Option<Result<Widget, Diagnostic>> {
        // `Badge()` is also a valid zero-argument component call. The built-in
        // badge requires a label, so leave the empty call for component parsing.
        if kind == "Badge"
            && self.at_symbol('(')
            && self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|token| token.kind == TokenKind::Symbol(')'))
        {
            return None;
        }
        match kind {
            "Spacer" => Some(Ok(Widget::Spacer)),
            "Divider" | "DividerVertical" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let thickness = self.take_u32("divider thickness")?;
                    self.expect_symbol(')')?;
                    if !(crate::view::DIVIDER_MIN_THICKNESS..=crate::view::DIVIDER_MAX_THICKNESS)
                        .contains(&thickness)
                    {
                        return Err(self.error_here(format!(
                            "divider thickness must be between {} and {} logical pixels",
                            crate::view::DIVIDER_MIN_THICKNESS,
                            crate::view::DIVIDER_MAX_THICKNESS
                        )));
                    }
                    Ok(Widget::Divider {
                        vertical: kind == "DividerVertical",
                        thickness,
                    })
                }
            })()),
            "ProgressBar" => Some((|| -> Result<Widget, Diagnostic> {
                {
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
            })()),
            "Spinner" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                self.expect_keyword("size")?;
                self.expect_symbol(':')?;
                let size = self.take_u32("spinner size")?;
                self.expect_symbol(')')?;
                if !(8..=128).contains(&size) {
                    return Err(self.error_here("spinner size must be between 8 and 128"));
                }
                Ok(Widget::Spinner(size))
            })()),
            "Rating" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("Int rating binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_u32("maximum rating")?;
                let mut action = None;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let name = self.take_ident("rating change action")?;
                    if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                        return Err(self.error_here(
                            "action IDs with the `__ame_binding_update_` prefix are reserved",
                        ));
                    }
                    action = Some(name);
                }
                self.expect_symbol(')')?;
                if !(1..=10).contains(&max) {
                    return Err(self.error_here("Rating max must be between 1 and 10"));
                }
                let action = match action {
                    Some(action) => action,
                    None if self.host_bindings.contains(&binding) => {
                        format!("{}{binding}", super::IMPLICIT_BINDING_ACTION_PREFIX)
                    }
                    None => return Err(self.error_here(format!("Rating change action is required unless `{binding}` is a top-level `bind`; use `action: changed` for a row field or local state"))),
                };
                Ok(Widget::Rating {
                    binding,
                    max: max as u8,
                    action,
                })
            })()),
            "Slider" => Some((|| -> Result<Widget, Diagnostic> {
                {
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
                    let mut action = None;
                    let mut step = None;
                    while self.at_symbol(',') {
                        self.advance();
                        let option = self.take_ident("Slider option")?;
                        self.expect_symbol(':')?;
                        match option.as_str() {
                            "action" if action.is_none() => {
                                let name = self.take_ident("slider change action")?;
                                if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                    return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                                }
                                action = Some(name);
                            }
                            "step" if step.is_none() => step = Some(self.take_f64("slider step")?),
                            "action" | "step" => {
                                return Err(self
                                    .error_here(format!("Slider option `{option}` is repeated")));
                            }
                            _ => {
                                return Err(
                                    self.error_here(format!("unknown Slider option `{option}`"))
                                );
                            }
                        }
                    }
                    let action = match action {
                        Some(action) => action,
                        None if self.host_bindings.contains(&binding) => format!("{}{binding}", super::IMPLICIT_BINDING_ACTION_PREFIX),
                        None => return Err(self.error_here(format!("slider change action is required unless `{binding}` is a top-level `bind`; use `action: changed` for a row field or local state"))),
                    };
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
                    if step.is_some_and(|step| {
                        !step.is_finite() || step <= 0.0 || step > f32::MAX as f64
                    }) {
                        return Err(self.error_here("Slider step must be finite, greater than zero, and representable as f32"));
                    }
                    Ok(Widget::Slider {
                        binding,
                        min,
                        max,
                        step,
                        action,
                    })
                }
            })()),
            "DragValue" => Some((|| -> Result<Widget, Diagnostic> {
                {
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
                    Ok(Widget::DragValue {
                        binding,
                        min,
                        max,
                        action,
                    })
                }
            })()),
            "Select" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let binding = self.take_control_binding("String selection binding")?;
                    let mut action = None;
                    let mut searchable = false;
                    let mut searchable_seen = false;
                    while self.at_symbol(',') {
                        self.advance();
                        let option = self.take_ident("Select option")?;
                        self.expect_symbol(':')?;
                        match option.as_str() {
                            "action" if action.is_none() => {
                                action = Some(self.take_ident("selection change action")?);
                            }
                            "action" => {
                                return Err(self.error_here("Select option `action` is repeated"));
                            }
                            "searchable" if !searchable_seen => {
                                searchable_seen = true;
                                searchable = self.take_bool("searchable flag")?;
                            }
                            "searchable" => {
                                return Err(
                                    self.error_here("Select option `searchable` is repeated")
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
                        None if self.host_bindings.contains(&binding) => format!(
                            "{}{binding}",
                            super::IMPLICIT_BINDING_ACTION_PREFIX
                        ),
                        None => return Err(self.error_here(format!(
                            "selection change action is required unless `{binding}` is a top-level `bind`; use `action: changed` for a row field or local state"
                        ))),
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
            })()),
            "RadioGroup" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String selection binding")?;
                let action = self.take_control_action(&binding, "radio selection action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut options = Vec::new();
                let mut ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (option_line, option_column) = self.location();
                    self.expect_keyword("RadioOption")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("radio option ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("radio option label")?;
                    self.expect_symbol(')')?;
                    if id.trim().is_empty() || id.chars().count() > 256 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "radio option IDs must contain 1–256 characters",
                        ));
                    }
                    if !ids.insert(id.clone()) {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate radio option ID `{id}`"),
                        ));
                    }
                    options.push(SelectOption::new(id, label));
                    if options.len() > 256 {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            "RadioGroup supports at most 256 options",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if options.is_empty() {
                    return Err(self.error_here("RadioGroup requires at least one RadioOption"));
                }
                Ok(Widget::RadioGroup {
                    binding,
                    action,
                    options,
                })
            })()),
            "Tabs" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let binding = self.take_control_binding("String selection binding")?;
                    // Top-level `bind` values can update themselves; keep the
                    // explicit action form for row/local state and host hooks.
                    let action = self.take_control_action(&binding, "tab selection action")?;
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut tabs = Vec::new();
                    let mut ids = HashSet::new();
                    while !self.at_symbol('}') {
                        let (tab_line, tab_column) = self.location();
                        self.expect_keyword("Tab")?;
                        self.expect_symbol('(')?;
                        let id = self.take_string("tab ID")?;
                        self.expect_symbol(',')?;
                        let label = self.take_string("tab label")?;
                        self.expect_symbol(')')?;
                        if id.is_empty()
                            || id.len() > 128
                            || !id
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                        {
                            return Err(self.error_at(
                                tab_line,
                                tab_column,
                                "tab IDs must be 1–128 ASCII letters, digits, `_`, or `-`",
                            ));
                        }
                        if !ids.insert(id.clone()) {
                            return Err(self.error_at(
                                tab_line,
                                tab_column,
                                format!("duplicate tab ID `{id}`"),
                            ));
                        }
                        tabs.push(TabItem {
                            id,
                            label,
                            content: self.parse_widget_block()?,
                        });
                    }
                    self.expect_symbol('}')?;
                    if tabs.is_empty() {
                        return Err(self.error_here("Tabs requires at least one Tab"));
                    }
                    Ok(Widget::Tabs {
                        binding,
                        action,
                        tabs,
                    })
                }
            })()),
            "DockSpace" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    self.expect_keyword("layout")?;
                    self.expect_symbol(':')?;
                    let layout_binding = self.take_ident("String layout state")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("dock layout change action")?;
                    let initial_layout = if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("initial")?;
                        self.expect_symbol(':')?;
                        Some(self.parse_dock_layout(0)?)
                    } else {
                        None
                    };
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut panels = Vec::new();
                    let mut ids = HashSet::new();
                    while !self.at_symbol('}') {
                        let (panel_line, panel_column) = self.location();
                        self.expect_keyword("DockPanel")?;
                        self.expect_symbol('(')?;
                        let id = self.take_string("dock panel ID")?;
                        self.expect_symbol(',')?;
                        let title = self.take_string("dock panel title")?;
                        self.expect_symbol(')')?;
                        if id.is_empty()
                            || id.len() > 128
                            || !id
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
                        {
                            return Err(self.error_at(
                                panel_line,
                                panel_column,
                                "dock panel IDs must be 1–128 ASCII letters, digits, `_`, or `-`",
                            ));
                        }
                        if title.trim().is_empty() || title.chars().count() > 128 {
                            return Err(self.error_at(
                                panel_line,
                                panel_column,
                                "dock panel titles must contain 1–128 characters",
                            ));
                        }
                        if !ids.insert(id.clone()) {
                            return Err(self.error_at(
                                panel_line,
                                panel_column,
                                format!("duplicate dock panel ID `{id}`"),
                            ));
                        }
                        panels.push(DockPanelDecl {
                            id,
                            title,
                            content: self.parse_widget_block()?,
                        });
                        if panels.len() > 128 {
                            return Err(self.error_at(
                                panel_line,
                                panel_column,
                                "DockSpace supports at most 128 declared panels",
                            ));
                        }
                    }
                    self.expect_symbol('}')?;
                    if panels.is_empty() {
                        return Err(self.error_here("DockSpace requires at least one DockPanel"));
                    }
                    Ok(Widget::DockSpace {
                        layout_binding,
                        action,
                        initial_layout,
                        panels,
                    })
                }
            })()),
            "SelectableText" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    if !matches!(self.current().kind, TokenKind::String(_)) {
                        let expression = self.parse_expression()?;
                        self.expect_symbol(')')?;
                        return Ok(Widget::SelectableTextExpression(expression));
                    }
                    let template = self.take_string("selectable text template")?;
                    self.expect_symbol(')')?;
                    Ok(Widget::SelectableText(template))
                }
            })()),
            "NavigationItem" => {
                Some((|| -> Result<Widget, Diagnostic> {
                    {
                        self.expect_symbol('(')?;
                        let label = self.take_string("navigation label")?;
                        if label.trim().is_empty() || label.chars().count() > 128 {
                            return Err(self.error_at(
                                line,
                                column,
                                "navigation labels must contain 1–128 characters",
                            ));
                        }
                        let mut width = None;
                        let mut compact_width = None;
                        let mut collapse_breakpoint = None;
                        let mut selected = None;
                        let mut group = None;
                        let mut key = None;
                        let mut action = None;
                        let mut gap = None;
                        let mut padding_x = None;
                        let mut padding_y = None;
                        let mut options = HashSet::new();
                        while self.at_symbol(',') {
                            self.advance();
                            let (option_line, option_column) = self.location();
                            let option = self.take_ident("NavigationItem option")?;
                            if !options.insert(option.clone()) {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    format!("duplicate NavigationItem option `{option}`"),
                                ));
                            }
                            self.expect_symbol(':')?;
                            match option.as_str() {
                                "width" => width = Some(self.parse_expression()?),
                                "gap" => gap = Some(self.take_u32("navigation icon gap")?),
                                "padding_x" => {
                                    padding_x =
                                        Some(self.take_u32("navigation horizontal padding")?)
                                }
                                "padding_y" => {
                                    padding_y = Some(self.take_u32("navigation vertical padding")?)
                                }
                                "compact_width" => {
                                    compact_width = Some(self.take_u32("compact navigation width")?)
                                }
                                "collapse_breakpoint" => {
                                    collapse_breakpoint =
                                        Some(self.take_u32("navigation collapse breakpoint")?)
                                }
                                "selected" => selected = Some(self.parse_expression()?),
                                "group" => {
                                    group = Some(self.take_string("navigation selection group")?)
                                }
                                "key" => key = Some(self.parse_expression()?),
                                "action" => {
                                    let name = self.take_ident("navigation action")?;
                                    if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                        return Err(self.error_at(option_line, option_column, "action IDs with the `__ame_binding_update_` prefix are reserved"));
                                    }
                                    action = Some(name);
                                }
                                _ => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        format!("unknown NavigationItem option `{option}`"),
                                    ));
                                }
                            }
                        }
                        self.expect_symbol(')')?;
                        let group = group.ok_or_else(|| {
                            self.error_here("NavigationItem requires `group: \"...\"`")
                        })?;
                        let key = key
                            .ok_or_else(|| self.error_here("NavigationItem requires `key: ...`"))?;
                        if group.trim().is_empty() || group.chars().count() > 128 {
                            return Err(self.error_at(
                                line,
                                column,
                                "navigation group must contain 1–128 characters",
                            ));
                        }
                        if compact_width.is_some() != collapse_breakpoint.is_some() {
                            return Err(self.error_at(line, column, "NavigationItem requires both `compact_width` and `collapse_breakpoint`"));
                        }
                        if gap.is_some_and(|value| value > 64)
                            || padding_x.is_some_and(|value| value > 128)
                            || padding_y.is_some_and(|value| value > 128)
                        {
                            return Err(self.error_at(line, column, "NavigationItem gap must be 0–64 and padding_x/padding_y must be 0–128 logical pixels"));
                        }
                        if compact_width.is_some_and(|value| !(40..=128).contains(&value))
                            || collapse_breakpoint
                                .is_some_and(|value| !(320..=4096).contains(&value))
                        {
                            return Err(self.error_at(line, column, "compact_width must be 40–128 and collapse_breakpoint must be 320–4096"));
                        }
                        let mut children = self.parse_widget_block_children()?;
                        if children.len() != 1 {
                            return Err(self.error_at(
                                line,
                                column,
                                "NavigationItem requires exactly one icon widget",
                            ));
                        }
                        Ok(Widget::NavigationItem {
                            label,
                            width: width.ok_or_else(|| {
                                self.error_here("NavigationItem requires `width: ...`")
                            })?,
                            compact_width,
                            collapse_breakpoint,
                            selected: selected.ok_or_else(|| {
                                self.error_here("NavigationItem requires `selected: ...`")
                            })?,
                            group,
                            key,
                            action: action.ok_or_else(|| {
                                self.error_here("NavigationItem requires `action: ...`")
                            })?,
                            gap,
                            padding_x,
                            padding_y,
                            icon: Box::new(children.remove(0)),
                        })
                    }
                })())
            }
            "Text" | "Title" | "Caption" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let mut size = None;
                let mut alignment = None;
                let mut child =
                    if kind == "Text" && !matches!(self.current().kind, TokenKind::String(_)) {
                        Widget::TextExpression(self.parse_expression()?)
                    } else {
                        let template = self.take_string("text template")?;
                        match kind {
                            "Text" => Widget::Text(template),
                            "Title" => Widget::Title(template),
                            _ => Widget::Caption(template),
                        }
                    };
                while self.at_symbol(',') {
                    self.advance();
                    let (line, column) = self.location();
                    let property = self.take_ident("text property")?;
                    self.expect_symbol(':')?;
                    match property.as_str() {
                        "size" if kind == "Text" && size.is_none() => {
                            size = Some(self.take_u32("text size")?);
                        }
                        "align" if alignment.is_none() => {
                            let (value_line, value_column) = self.location();
                            let value = self.take_ident("text alignment")?;
                            alignment = Some(match value.as_str() {
                                "left" => crate::view::TextAlignment::Left,
                                "center" => crate::view::TextAlignment::Center,
                                "right" => crate::view::TextAlignment::Right,
                                _ => {
                                    return Err(self.error_at(
                                        value_line,
                                        value_column,
                                        "text alignment must be `left`, `center`, or `right`"
                                            .to_owned(),
                                    ));
                                }
                            });
                        }
                        "size" | "align" => {
                            return Err(self.error_at(line, column, format!("text property `{property}` is repeated or not supported for {kind}")));
                        }
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown text property `{property}`"),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if let Some(size) = size {
                    let Widget::Text(template) = child else {
                        return Err(self.error_here("`size` requires a string Text value"));
                    };
                    child = Widget::TextSized { template, size };
                }
                if let Some(alignment) = alignment {
                    child = Widget::TextAlignment {
                        alignment,
                        child: Box::new(child),
                    };
                }
                Ok(child)
            })()),
            "Markdown" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let template = self.take_string("Markdown text template")?;
                    self.expect_symbol(')')?;
                    Ok(Widget::Markdown(template))
                }
            })()),
            "CodeText" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let template = self.take_string("CodeText text template")?;
                self.expect_symbol(')')?;
                Ok(Widget::CodeText(template))
            })()),
            "IconButton" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let (icon_line, icon_column) = self.location();
                    let icon_name = self.take_string("icon name")?;
                    if !crate::icons::names().any(|name| name == icon_name) {
                        return Err(self.error_at(
                            icon_line,
                            icon_column,
                            format!("unknown Ame icon `{icon_name}`"),
                        ));
                    }
                    let mut tone = ButtonTone::Secondary;
                    let mut size = ButtonSize::Regular;
                    let mut icon_stroke_width = None;
                    let mut icon_gap = None;
                    let mut padding_x = None;
                    let mut padding_y = None;
                    let mut bold = false;
                    let mut disabled = None;
                    let mut loading = None;
                    let action = if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("action")?;
                        self.expect_symbol(':')?;
                        let action = self.take_ident("action name")?;
                        let mut seen_options = HashSet::new();
                        while self.at_symbol(',') {
                            self.advance();
                            let (option_line, option_column) = self.location();
                            let option = self.take_ident("button option")?;
                            self.expect_symbol(':')?;
                            if !seen_options.insert(option.clone()) {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "button option is repeated".to_string(),
                                ));
                            }
                            if option == "disabled" {
                                disabled = Some(self.parse_expression()?);
                                continue;
                            }
                            if option == "loading" {
                                loading = Some(self.parse_expression()?);
                                continue;
                            }
                            if option == "icon_stroke_width" {
                                icon_stroke_width = Some(self.parse_icon_stroke_width()?);
                                continue;
                            }
                            if option == "icon_gap" {
                                icon_gap = Some(self.take_u32("button icon gap")?);
                                continue;
                            }
                            if option == "padding_x" {
                                padding_x = Some(self.take_u32("button horizontal padding")?);
                                continue;
                            }
                            if option == "padding_y" {
                                padding_y = Some(self.take_u32("button vertical padding")?);
                                continue;
                            }
                            if option == "font_weight" {
                                let (weight_line, weight_column) = self.location();
                                if self.take_ident("button font weight")? != "bold" {
                                    return Err(self.error_at(
                                        weight_line,
                                        weight_column,
                                        "button font_weight currently supports only `bold`",
                                    ));
                                }
                                bold = true;
                                continue;
                            }
                            let value = self.take_ident("button option value")?;
                            match (option.as_str(), value.as_str()) {
                                ("tone", "primary") => tone = ButtonTone::Primary,
                                ("tone", "secondary") => tone = ButtonTone::Secondary,
                                ("tone", "destructive") => tone = ButtonTone::Destructive,
                                ("tone", "ghost") => tone = ButtonTone::Ghost,
                                ("tone", "overlay") => tone = ButtonTone::Overlay,
                                ("size", "small") => size = ButtonSize::Small,
                                ("size", "regular") => size = ButtonSize::Regular,
                                ("size", "large") => size = ButtonSize::Large,
                                ("tone", _) => {
                                    return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "button tone must be `primary`, `secondary`, `destructive`, `ghost`, or `overlay`",
                                ));
                                }
                                ("size", _) => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        "button size must be `small`, `regular`, or `large`",
                                    ));
                                }
                                _ => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        "button options are `tone`, `size`, `font_weight`, `disabled`, `loading`, and `icon_stroke_width`",
                                    ));
                                }
                            }
                        }
                        self.expect_symbol(')')?;
                        action
                    } else {
                        self.expect_symbol(')')?;
                        let (action_line, action_column) = self.location();
                        self.expect_symbol('{')?;
                        let statements = self.parse_action_body_after_open()?;
                        let action = format!("__ame_inline_{}", self.next_inline_action);
                        self.next_inline_action += 1;
                        self.inline_actions.insert(action.clone(), statements);
                        self.inline_action_lines
                            .insert(action.clone(), (action_line, action_column));
                        action
                    };
                    Ok(Widget::Button {
                        label: icon_name.clone(),
                        icon_name: Some(icon_name),
                        icon_stroke_width,
                        icon_gap,
                        padding_x,
                        padding_y,
                        corner_radius: None,
                        border_width: None,
                        bold,
                        icon_placement: crate::view::ButtonIconPlacement::Leading,
                        action,
                        tone,
                        size,
                        tooltip: None,
                        disabled,
                        loading,
                    })
                }
            })()),
            "Button" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let label = self.take_string("button label")?;
                    let mut tone = ButtonTone::Primary;
                    let mut size = ButtonSize::Regular;
                    let mut icon_name = None;
                    let mut icon_stroke_width = None;
                    let mut icon_gap = None;
                    let mut padding_x = None;
                    let mut padding_y = None;
                    let mut corner_radius = None;
                    let mut border_width = None;
                    let mut bold = false;
                    let mut icon_placement = crate::view::ButtonIconPlacement::Leading;
                    let mut disabled = None;
                    let mut loading = None;
                    let action = if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("action")?;
                        self.expect_symbol(':')?;
                        let action = self.take_ident("action name")?;
                        let mut seen_options = HashSet::new();
                        while self.at_symbol(',') {
                            self.advance();
                            let (option_line, option_column) = self.location();
                            let option = self.take_ident("button option")?;
                            self.expect_symbol(':')?;
                            if !seen_options.insert(option.clone()) {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    format!("button option `{option}` is repeated"),
                                ));
                            }
                            if option == "disabled" {
                                disabled = Some(self.parse_expression()?);
                                continue;
                            }
                            if option == "loading" {
                                loading = Some(self.parse_expression()?);
                                continue;
                            }
                            if option == "icon" {
                                let (icon_line, icon_column) = self.location();
                                let name = self.take_string("icon name")?;
                                if !crate::icons::names().any(|known| known == name) {
                                    return Err(self.error_at(
                                        icon_line,
                                        icon_column,
                                        format!("unknown Ame icon `{name}`"),
                                    ));
                                }
                                icon_name = Some(name);
                                continue;
                            }
                            if option == "icon_placement" {
                                let (placement_line, placement_column) = self.location();
                                icon_placement =
                                    match self.take_ident("icon placement")?.as_str() {
                                        "leading" => crate::view::ButtonIconPlacement::Leading,
                                        "trailing" => crate::view::ButtonIconPlacement::Trailing,
                                        _ => return Err(self.error_at(
                                            placement_line,
                                            placement_column,
                                            "button icon placement must be `leading` or `trailing`",
                                        )),
                                    };
                                continue;
                            }
                            if option == "icon_stroke_width" {
                                icon_stroke_width = Some(self.parse_icon_stroke_width()?);
                                continue;
                            }
                            if option == "icon_gap" {
                                icon_gap = Some(self.take_u32("button icon gap")?);
                                continue;
                            }
                            if option == "padding_x" {
                                padding_x = Some(self.take_u32("button horizontal padding")?);
                                continue;
                            }
                            if option == "padding_y" {
                                padding_y = Some(self.take_u32("button vertical padding")?);
                                continue;
                            }
                            if option == "corner_radius" {
                                corner_radius = Some(self.take_u32("button corner radius")?);
                                continue;
                            }
                            if option == "border_width" {
                                border_width = Some(self.take_u32("button border width")?);
                                continue;
                            }
                            if option == "font_weight" {
                                let (weight_line, weight_column) = self.location();
                                if self.take_ident("button font weight")? != "bold" {
                                    return Err(self.error_at(
                                        weight_line,
                                        weight_column,
                                        "button font_weight currently supports only `bold`",
                                    ));
                                }
                                bold = true;
                                continue;
                            }
                            let value = self.take_ident("button option value")?;
                            match (option.as_str(), value.as_str()) {
                                ("tone", "primary") => tone = ButtonTone::Primary,
                                ("tone", "secondary") => tone = ButtonTone::Secondary,
                                ("tone", "destructive") => tone = ButtonTone::Destructive,
                                ("tone", "ghost") => tone = ButtonTone::Ghost,
                                ("tone", "overlay") => tone = ButtonTone::Overlay,
                                ("size", "small") => size = ButtonSize::Small,
                                ("size", "regular") => size = ButtonSize::Regular,
                                ("size", "large") => size = ButtonSize::Large,
                                ("tone", _) => {
                                    return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "button tone must be `primary`, `secondary`, `destructive`, `ghost`, or `overlay`",
                                ));
                                }
                                ("size", _) => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        "button size must be `small`, `regular`, or `large`",
                                    ));
                                }
                                _ => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        "button options are `tone`, `size`, `font_weight`, `disabled`, `icon`, `icon_placement`, `icon_stroke_width`, and `loading`",
                                    ));
                                }
                            }
                        }
                        self.expect_symbol(')')?;
                        action
                    } else {
                        self.expect_symbol(')')?;
                        let (action_line, action_column) = self.location();
                        self.expect_symbol('{')?;
                        let statements = self.parse_action_body_after_open()?;
                        let action = format!("__ame_inline_{}", self.next_inline_action);
                        self.next_inline_action += 1;
                        self.inline_actions.insert(action.clone(), statements);
                        self.inline_action_lines
                            .insert(action.clone(), (action_line, action_column));
                        action
                    };
                    if icon_stroke_width.is_some() && icon_name.is_none() {
                        return Err(self.error_here("icon_stroke_width requires an `icon` option"));
                    }
                    if icon_gap.is_some() && icon_name.is_none() {
                        return Err(self.error_here("icon_gap requires an `icon` option"));
                    }
                    if icon_gap.is_some_and(|value| value > 64)
                        || padding_x.is_some_and(|value| value > 128)
                        || padding_y.is_some_and(|value| value > 128)
                        || corner_radius.is_some_and(|value| value > 128)
                        || border_width.is_some_and(|value| value > 8)
                    {
                        return Err(self.error_here("button icon_gap must be 0–64, padding_x/padding_y and corner_radius must be 0–128, and border_width must be 0–8 logical pixels"));
                    }
                    Ok(Widget::Button {
                        label,
                        icon_name,
                        icon_stroke_width,
                        icon_gap,
                        padding_x,
                        padding_y,
                        corner_radius,
                        border_width,
                        bold,
                        icon_placement,
                        action,
                        tone,
                        size,
                        tooltip: None,
                        disabled,
                        loading,
                    })
                }
            })()),
            "TextField" | "SearchInput" | "UnderlineInput" => {
                Some((|| -> Result<Widget, Diagnostic> {
                    {
                        self.expect_symbol('(')?;
                        let binding = self.take_control_binding("String binding or row field")?;
                        self.expect_symbol(',')?;
                        let placeholder = self.take_string("text field placeholder")?;
                        let mut action = None;
                        let mut submit_action = None;
                        let mut invalid = None;
                        let mut prefix = None;
                        let mut suffix = None;
                        let mut password = false;
                        let mut password_seen = false;
                        let mut allow_reveal = false;
                        let mut allow_reveal_seen = false;
                        let mut clearable = kind == "SearchInput";
                        let mut clearable_seen = false;
                        let underline = kind == "UnderlineInput";
                        while self.at_symbol(',') {
                            self.advance();
                            let option = self.take_ident("TextField option")?;
                            self.expect_symbol(':')?;
                            match option.as_str() {
                                "action" if action.is_none() => {
                                    let name = self.take_ident("text change action")?;
                                    if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                        return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                                    }
                                    action = Some(name);
                                }
                                "invalid" if invalid.is_none() => {
                                    invalid = Some(self.parse_expression()?)
                                }
                                "submit_action" if submit_action.is_none() => {
                                    submit_action = Some(self.take_ident("text submit action")?);
                                }
                                "prefix" if prefix.is_none() => {
                                    prefix = Some(self.take_string("text field prefix")?);
                                }
                                "suffix" if suffix.is_none() => {
                                    suffix = Some(self.take_string("text field suffix")?);
                                }
                                "clearable" if !clearable_seen => {
                                    clearable_seen = true;
                                    clearable = self.take_bool("clearable flag")?;
                                }
                                "password" if !password_seen => {
                                    password_seen = true;
                                    password = self.take_bool("password flag")?;
                                }
                                "password" => {
                                    return Err(
                                        self.error_here("TextField option `password` is repeated")
                                    );
                                }
                                "allow_reveal" if !allow_reveal_seen => {
                                    allow_reveal_seen = true;
                                    allow_reveal = self.take_bool("password reveal flag")?;
                                }
                                "allow_reveal" => {
                                    return Err(self.error_here(
                                        "TextField option `allow_reveal` is repeated",
                                    ));
                                }
                                "prefix" | "suffix" => {
                                    return Err(self.error_here(format!(
                                        "TextField option `{option}` is repeated"
                                    )));
                                }
                                "clearable" => {
                                    return Err(
                                        self.error_here("TextField option `clearable` is repeated")
                                    );
                                }
                                "action" | "invalid" | "submit_action" => {
                                    return Err(self.error_here(format!(
                                        "TextField option `{option}` is repeated"
                                    )));
                                }
                                _ => {
                                    return Err(self.error_here(format!(
                                        "unknown TextField option `{option}`"
                                    )));
                                }
                            }
                        }
                        if allow_reveal && !password {
                            return Err(self.error_here(
                                "TextField option `allow_reveal` requires `password: true`",
                            ));
                        }
                        let action = match action {
                            Some(action) => action,
                            None => self.take_control_action(&binding, "text change action")?,
                        };
                        // SearchInput is syntax sugar for the common composed
                        // TextField preset; explicit prefix/clearable options still override it.
                        let prefix = prefix.or_else(|| (kind == "SearchInput").then(|| "⌕".into()));
                        self.expect_symbol(')')?;
                        Ok(Widget::TextField {
                            binding,
                            placeholder,
                            prefix,
                            suffix,
                            clearable,
                            action,
                            submit_action,
                            invalid,
                            password,
                            allow_reveal,
                            underline,
                        })
                    }
                })())
            }
            "TextArea" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let binding = self.take_control_binding("String binding or row field")?;
                    self.expect_symbol(',')?;
                    let placeholder = self.take_string("text area placeholder")?;
                    self.expect_symbol(',')?;
                    let height = self.take_u32("text area height")?;
                    let mut action = None;
                    let mut submit_action = None;
                    while self.at_symbol(',') {
                        self.advance();
                        let option = self.take_ident("TextArea option")?;
                        self.expect_symbol(':')?;
                        let slot = match option.as_str() {
                            "action" => &mut action,
                            "submit_action" => &mut submit_action,
                            _ => {
                                return Err(
                                    self.error_here(format!("unknown TextArea option `{option}`"))
                                );
                            }
                        };
                        if slot.is_some() {
                            return Err(
                                self.error_here(format!("TextArea option `{option}` is repeated"))
                            );
                        }
                        *slot = Some(self.take_ident("TextArea action")?);
                    }
                    let action = match action {
                        Some(action) => action,
                        None => self.take_control_action(&binding, "text change action")?,
                    };
                    self.expect_symbol(')')?;
                    Ok(Widget::TextArea {
                        binding,
                        placeholder,
                        height,
                        action,
                        submit_action,
                    })
                }
            })()),
            "Svg" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let source = self.take_string("SVG source")?;
                    self.expect_symbol(',')?;
                    let width = self.take_u32("SVG width")?;
                    let height = self.take_u32_after_comma("SVG height")?;
                    self.expect_symbol(')')?;
                    Ok(Widget::Svg {
                        source,
                        width,
                        height,
                    })
                }
            })()),
            "Icon" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let name = self.take_string("icon name")?;
                    self.expect_symbol(',')?;
                    let size = self.take_u32("icon size")?;
                    let stroke_width = if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("stroke_width")?;
                        self.expect_symbol(':')?;
                        Some(self.parse_icon_stroke_width()?)
                    } else {
                        None
                    };
                    self.expect_symbol(')')?;
                    if !(8..=256).contains(&size) {
                        return Err(self.error_here("icon size must be between 8 and 256"));
                    }
                    if crate::icons::svg(&name, size).is_none() {
                        return Err(self.error_here(format!("unknown Ame icon `{name}`")));
                    }
                    Ok(Widget::Icon {
                        name,
                        size,
                        stroke_width,
                    })
                }
            })()),
            "Image" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let source = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let width = self.take_u32("image width")?;
                    let height = self.take_u32_after_comma("image height")?;
                    self.expect_symbol(')')?;
                    Ok(Widget::Image {
                        source,
                        width,
                        height,
                    })
                }
            })()),
            "AssetImage" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let asset_id = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let revision = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let width = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let height = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    Ok(Widget::AssetImage {
                        asset_id,
                        revision,
                        width,
                        height,
                    })
                }
            })()),
            "Switch" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("Bool binding or row field")?;
                let mut action = None;
                let mut disabled = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Switch option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "action" if action.is_none() => {
                            let name = self.take_ident("switch change action")?;
                            if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                            }
                            action = Some(name);
                        }
                        "disabled" if disabled.is_none() => {
                            disabled = Some(self.parse_expression()?)
                        }
                        "action" | "disabled" => {
                            return Err(
                                self.error_here(format!("Switch option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(
                                self.error_here(format!("unknown Switch option `{option}`"))
                            );
                        }
                    }
                }
                let action = match action {
                    Some(action) => action,
                    None => self.take_control_action(&binding, "switch change action")?,
                };
                self.expect_symbol(')')?;
                Ok(Widget::Switch {
                    binding,
                    action,
                    disabled,
                })
            })()),
            "Badge" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let label = self.take_string("badge label")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Badge {
                    label,
                    child: Box::new(child),
                })
            })()),
            "Chip" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let label = self.take_string("chip label")?;
                self.expect_symbol(')')?;
                Ok(Widget::Chip { label })
            })()),
            "Stepper" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let value = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_i64("stepper minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_i64("stepper maximum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("step")?;
                self.expect_symbol(':')?;
                let step = self.take_i64("stepper increment")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("stepper change action")?;
                self.expect_symbol(')')?;
                Ok(Widget::Stepper {
                    value,
                    min,
                    max,
                    step,
                    action,
                })
            })()),
            "Breadcrumb" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("breadcrumb navigation action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut items = Vec::new();
                while !self.at_symbol('}') {
                    let item_kind = self.take_ident("BreadcrumbItem")?;
                    if item_kind != "BreadcrumbItem" {
                        return Err(self.error_here(
                            "Breadcrumb children must be BreadcrumbItem(label, target)",
                        ));
                    }
                    self.expect_symbol('(')?;
                    let label = self.take_string("breadcrumb label")?;
                    self.expect_symbol(',')?;
                    let target = self.take_string("breadcrumb target")?;
                    self.expect_symbol(')')?;
                    items.push((label, target));
                    if items.len() > 64 {
                        return Err(self.error_here("Breadcrumb supports at most 64 items"));
                    }
                }
                self.expect_symbol('}')?;
                Ok(Widget::Breadcrumb { items, action })
            })()),
            "Pagination" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                self.expect_keyword("current")?;
                self.expect_symbol(':')?;
                let current_page = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("pages")?;
                self.expect_symbol(':')?;
                let page_count = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("pagination change action")?;
                self.expect_symbol(')')?;
                Ok(Widget::Pagination {
                    current_page,
                    page_count,
                    action,
                })
            })()),
            "CollapsibleSection" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let title = self.take_string("collapsible section title")?;
                self.expect_symbol(',')?;
                self.expect_keyword("expanded")?;
                self.expect_symbol(':')?;
                let expanded = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("collapsible section action")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::CollapsibleSection {
                    title,
                    expanded,
                    action,
                    child: Box::new(child),
                })
            })()),
            "Checkbox" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let label = self.take_string("checkbox label")?;
                    self.expect_symbol(',')?;
                    let binding = self.take_control_binding("Bool binding or row field")?;
                    let mut mixed = None;
                    let mut action = None;
                    while self.at_symbol(',') {
                        self.advance();
                        let option = self.take_ident("Checkbox option")?;
                        self.expect_symbol(':')?;
                        match option.as_str() {
                            "mixed" if mixed.is_none() => mixed = Some(self.parse_expression()?),
                            "action" if action.is_none() => {
                                let name = self.take_ident("checkbox change action")?;
                                if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                    return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                                }
                                action = Some(name);
                            }
                            "mixed" | "action" => {
                                return Err(self.error_here(format!(
                                    "Checkbox option `{option}` is repeated"
                                )));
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
                    })
                }
            })()),
            _ => None,
        }
    }
}
