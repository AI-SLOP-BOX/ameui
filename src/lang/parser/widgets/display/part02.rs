use super::*;

impl Parser {
    pub(crate) fn parse_display_widget(
        &mut self,
        kind: &str,
        _line: usize,
        _column: usize,
        __symbol_token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        let widget = match kind {
            "CurveEditor" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String curve points binding")?;
                let action = self.take_control_action(&binding, "curve edit action")?;
                self.expect_symbol(')')?;
                Ok(Widget::CurveEditor { binding, action })
            }
            "GradientPicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String gradient binding")?;
                let action = self.take_control_action(&binding, "gradient edit action")?;
                self.expect_symbol(')')?;
                Ok(Widget::GradientPicker { binding, action })
            }
            "FontPicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String font family binding")?;
                let action = self.take_control_action(&binding, "font choice action")?;
                self.expect_symbol(')')?;
                Ok(Widget::FontPicker { binding, action })
            }
            // REQ-483: `DiffView` is the documented spelling; `Diff` stays as
            // the original alias. Both lower to the same `Widget::Diff`.
            "DiffView" | "Diff" => {
                let take_source = |parser: &mut Parser,
                                   label: &str|
                 -> Result<DiffSource, crate::lang::Diagnostic> {
                    if matches!(parser.current().kind, TokenKind::String(_)) {
                        Ok(DiffSource::Template(parser.take_string(label)?))
                    } else {
                        Ok(DiffSource::Expression(parser.parse_expression()?))
                    }
                };
                self.expect_symbol('(')?;
                let old = take_source(self, "diff old text template")?;
                self.expect_symbol(',')?;
                let new = take_source(self, "diff new text template")?;
                let mut mode = None;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("mode")?;
                    self.expect_symbol(':')?;
                    let name = self.take_ident("diff mode")?;
                    mode = Some(match name.as_str() {
                        // `side_by_side` is the DSL spelling of `DiffMode::Split`.
                        "split" | "side_by_side" => crate::view::DiffMode::Split,
                        "unified" => crate::view::DiffMode::Unified,
                        other => {
                            return Err(self.error_here(format!(
                                "unknown diff mode `{other}`; expected unified or side_by_side"
                            )));
                        }
                    });
                }
                self.expect_symbol(')')?;
                Ok(Widget::Diff { old, new, mode })
            }
            "CommandPalette" => {
                self.expect_symbol('(')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("command selection action")?;
                let mut placeholder = None;
                let mut autofocus = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("CommandPalette option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "placeholder" if placeholder.is_none() => {
                            let value = self.take_string("command palette placeholder")?;
                            if value.chars().count() > 256 {
                                return Err(self.error_here(
                                    "command palette placeholders must contain at most 256 characters",
                                ));
                            }
                            placeholder = Some(value);
                        }
                        "autofocus" if autofocus.is_none() => {
                            autofocus = Some(self.parse_expression()?);
                        }
                        "placeholder" | "autofocus" => {
                            return Err(self.error_here(format!(
                                "CommandPalette option `{option}` is repeated"
                            )));
                        }
                        _ => {
                            return Err(self
                                .error_here(format!("unknown CommandPalette option `{option}`")));
                        }
                    }
                }
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut ids = HashSet::new();
                let commands = self.parse_command_palette_nodes(&mut ids)?;
                self.expect_symbol('}')?;
                if commands.is_empty() {
                    return Err(self.error_here("CommandPalette requires at least one Command"));
                }
                Ok(Widget::CommandPalette {
                    commands,
                    action,
                    placeholder,
                    autofocus,
                })
            }
            "Tabs" => {
                self.expect_symbol('(')?;
                let binding = self.take_ident("String selection binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("tab selection action")?;
                let mut keep_alive = false;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("keep_alive")?;
                    self.expect_symbol(':')?;
                    keep_alive = self.take_bool("keep_alive")?;
                }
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
                    keep_alive,
                    tabs,
                })
            }
            "SelectableText" => {
                self.expect_symbol('(')?;
                if !matches!(self.current().kind, TokenKind::String(_)) {
                    let expression = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    return Ok(Some(Widget::SelectableTextExpression(expression)));
                }
                let template = self.take_string("selectable text template")?;
                self.expect_symbol(')')?;
                Ok(Widget::SelectableText(template))
            }
            "Skeleton" => {
                // REQ-477: loading placeholder band. `Skeleton(width, height,
                // radius: r)`. Width/height are logical pixels; radius defaults
                // to 4 when omitted.
                self.expect_symbol('(')?;
                let width = self.take_u32("skeleton width")?;
                self.expect_symbol(',')?;
                let height = self.take_u32("skeleton height")?;
                let mut radius = 4_u32;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("radius")?;
                    self.expect_symbol(':')?;
                    radius = self.take_u32("skeleton corner radius")?;
                }
                self.expect_symbol(')')?;
                Ok(Widget::Skeleton {
                    width,
                    height,
                    radius,
                })
            }
            "Badge" => {
                self.expect_symbol('(')?;
                let template = self.take_string("badge template")?;
                let mut tone = crate::view::BadgeTone::Neutral;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("tone")?;
                    self.expect_symbol(':')?;
                    let tone_ident = self.take_ident("badge tone")?;
                    tone = match tone_ident.as_str() {
                        "neutral" => crate::view::BadgeTone::Neutral,
                        "primary" => crate::view::BadgeTone::Primary,
                        "destructive" => crate::view::BadgeTone::Destructive,
                        other => {
                            return Err(self.error_here(format!(
                                "unknown badge tone `{other}`; use neutral, primary, or destructive"
                            )));
                        }
                    };
                }
                self.expect_symbol(')')?;
                Ok(Widget::Badge { template, tone })
            }
            "Text" | "Title" | "Caption" => {
                self.expect_symbol('(')?;
                if kind == "Text" && !matches!(self.current().kind, TokenKind::String(_)) {
                    // A variable first argument may still carry a literal size,
                    // exactly like the template branch below. Without this the
                    // `,` terminated the call and `Text(msg, size: 13)` failed
                    // with `expected )` even though the lowering variant exists.
                    let expression = self.parse_expression()?;
                    if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("size")?;
                        self.expect_symbol(':')?;
                        let size = self.take_u32("text size")?;
                        self.expect_symbol(')')?;
                        return Ok(Some(Widget::TextExpressionSized { expression, size }));
                    }
                    self.expect_symbol(')')?;
                    return Ok(Some(Widget::TextExpression(expression)));
                }
                let template = self.take_string("text template")?;
                if kind == "Text" && self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("size")?;
                    self.expect_symbol(':')?;
                    let size = self.take_u32("text size")?;
                    self.expect_symbol(')')?;
                    return Ok(Some(Widget::TextSized { template, size }));
                }
                self.expect_symbol(')')?;
                Ok(match kind {
                    "Text" => Widget::Text(template),
                    "Title" => Widget::Title(template),
                    _ => Widget::Caption(template),
                })
            }
            "Markdown" => {
                self.expect_symbol('(')?;
                let template = self.take_string("Markdown text template")?;
                self.expect_symbol(')')?;
                Ok(Widget::Markdown(template))
            }
            "IconButton" => {
                self.expect_symbol('(')?;
                let (icon_line, icon_column) = self.location();
                let icon_expr = self.parse_expression()?;
                let mut tone = EnumExpr::Literal(ButtonTone::Secondary);
                let mut size = EnumExpr::Literal(ButtonSize::Regular);
                let mut disabled = None;
                let loading = None;
                let mut radius = None;
                let mut padding = None;
                let mut background = None;
                let mut border = None;
                let mut text_color = None;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("action name")?;
                    let options = self.parse_button_options(false)?;
                    tone = options.tone;
                    size = options.size;
                    disabled = options.disabled;
                    radius = options.radius;
                    padding = options.padding;
                    background = options.background;
                    border = options.border;
                    text_color = options.text_color;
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
                if let Expr::Literal(Value::String(ref icon_name)) = icon_expr
                    && !(icon_name.contains('{') && icon_name.contains('}'))
                    && !crate::icons::names().any(|known| known == icon_name)
                {
                    return Err(self.error_at(
                        icon_line,
                        icon_column,
                        format!("unknown Ame icon `{icon_name}`"),
                    ));
                }
                let label = match &icon_expr {
                    Expr::Literal(Value::String(name)) => name.clone(),
                    _ => String::new(),
                };
                Ok(Widget::Button {
                    label,
                    action,
                    tone,
                    size,
                    tooltip: None,
                    disabled,
                    loading,
                    icon_name: Some(icon_expr),
                    content: None,
                    radius,
                    padding,
                    background,
                    border,
                    text_color,
                })
            }
            "Pressable" => {
                self.expect_symbol('(')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("pressable action")?;
                let mut label = "Pressable".to_owned();
                // Optional `label:` is the accessible name. Other options
                // (tone, size, disabled, loading) fall through to the normal
                // button option parser so Pressable feels identical to Button.
                let option_boundary = self.cursor;
                if self.at_symbol(',') {
                    self.advance();
                    let is_label = self
                        .tokens
                        .get(self.cursor)
                        .is_some_and(|token| token.kind == TokenKind::Ident("label".to_owned()));
                    if is_label {
                        let _ = self.take_ident("pressable option")?;
                        self.expect_symbol(':')?;
                        label = self.take_string("pressable label")?;
                        if label.chars().count() == 0 || label.chars().count() > 128 {
                            return Err(self.error_here("Pressable label must be 1-128 characters"));
                        }
                    } else {
                        // Rewind: the option isn't `label`, leave the caret
                        // before the comma for the regular Button option pass.
                        self.cursor = option_boundary;
                    }
                }
                // Carry the inline Button style knobs (disabled, loading,
                // tone, size) through to the Button used under the hood;
                // never reuse Button's `icon` slot (icon over a caption reads badly).
                let options = self.parse_button_options(false)?;
                self.expect_symbol(')')?;
                let content = if self.at_symbol('{') {
                    self.advance();
                    let mut children = Vec::new();
                    while !self.at_symbol('}') {
                        if matches!(self.current().kind, TokenKind::Eof) {
                            return Err(self.error_here("unterminated Pressable content block"));
                        }
                        children.push(self.parse_widget()?);
                    }
                    self.expect_symbol('}')?;
                    if children.is_empty() {
                        return Err(self.error_here("Pressable content block must contain a view"));
                    }
                    if children.len() != 1 {
                        return Err(self.error_here("Pressable takes a single child view"));
                    }
                    Some(Box::new(children.into_iter().next().expect("one child")))
                } else {
                    None
                };
                Ok(Widget::Button {
                    label,
                    action,
                    tone: EnumExpr::Literal(ButtonTone::Ghost),
                    size: EnumExpr::Literal(ButtonSize::Regular),
                    tooltip: None,
                    disabled: options.disabled,
                    loading: options.loading,
                    icon_name: None,
                    content,
                    radius: options.radius,
                    padding: options.padding,
                    background: options.background,
                    border: options.border,
                    text_color: options.text_color,
                })
            }
            "Button" => {
                self.expect_symbol('(')?;
                let label = self.take_string("button label")?;
                let mut tone = EnumExpr::Literal(ButtonTone::Primary);
                let mut size = EnumExpr::Literal(ButtonSize::Regular);
                let mut disabled = None;
                let mut loading = None;
                let mut icon_name: Option<Expr> = None;
                let mut radius = None;
                let mut padding = None;
                let mut background = None;
                let mut border = None;
                let mut text_color = None;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("action name")?;
                    let options = self.parse_button_options(true)?;
                    tone = options.tone;
                    size = options.size;
                    disabled = options.disabled;
                    loading = options.loading;
                    icon_name = options.icon_name;
                    radius = options.radius;
                    padding = options.padding;
                    background = options.background;
                    border = options.border;
                    text_color = options.text_color;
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
                let content = if self.at_symbol('{') {
                    self.advance();
                    let mut children = Vec::new();
                    while !self.at_symbol('}') {
                        if matches!(self.current().kind, TokenKind::Eof) {
                            return Err(self.error_here("unterminated Button content block"));
                        }
                        children.push(self.parse_widget()?);
                    }
                    self.expect_symbol('}')?;
                    if children.is_empty() {
                        return Err(self.error_here("Button content block must contain a view"));
                    }
                    Some(Box::new(if children.len() == 1 {
                        children.remove(0)
                    } else {
                        // Multiple direct children use the same compact horizontal
                        // arrangement as a native icon-and-label button.
                        Widget::Stack {
                            axis: StackAxis::Horizontal,
                            spacing: 8,
                            align_items: Some(CrossAlignment::Center),
                            children,
                        }
                    }))
                } else {
                    None
                };
                Ok(Widget::Button {
                    label,
                    action,
                    tone,
                    size,
                    tooltip: None,
                    disabled,
                    loading,
                    icon_name,
                    content,
                    radius,
                    padding,
                    background,
                    border,
                    text_color,
                })
            }
            "FormField" => {
                self.expect_symbol('(')?;
                let label = self.take_string("form field label")?;
                let mut error_binding = None;
                let mut validate = Vec::new();
                while self.at_symbol(',') {
                    self.advance();
                    if self.at_symbol(')') {
                        break;
                    }
                    let option = self.take_ident("FormField option (`error` or `validate`)")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "error" => {
                            if error_binding.is_some() {
                                return Err(
                                    self.error_here("duplicate `error:` option on FormField")
                                );
                            }
                            error_binding =
                                Some(self.take_control_binding("String error binding")?);
                        }
                        "validate" => {
                            self.expect_symbol('[')?;
                            while !self.at_symbol(']') {
                                let rule_name = self.take_ident("validation rule")?;
                                let rule = match rule_name.as_str() {
                                    "required" => {
                                        if self.at_symbol('(') {
                                            self.advance();
                                            let rule = if self.at_symbol(')') {
                                                crate::form_validation::ValidationRule::required()
                                            } else {
                                                let msg = self
                                                    .take_string("required validation message")?;
                                                crate::form_validation::ValidationRule::required_with(msg)
                                            };
                                            self.expect_symbol(')')?;
                                            rule
                                        } else {
                                            crate::form_validation::ValidationRule::required()
                                        }
                                    }
                                    "min_length" => {
                                        self.expect_symbol('(')?;
                                        let min = self.take_u64("min_length value")? as usize;
                                        let rule = if self.at_symbol(',') {
                                            self.advance();
                                            let msg =
                                                self.take_string("min_length validation message")?;
                                            crate::form_validation::ValidationRule::min_length_with(
                                                min, msg,
                                            )
                                        } else {
                                            crate::form_validation::ValidationRule::min_length(min)
                                        };
                                        self.expect_symbol(')')?;
                                        rule
                                    }
                                    "max_length" => {
                                        self.expect_symbol('(')?;
                                        let max = self.take_u64("max_length value")? as usize;
                                        let rule = if self.at_symbol(',') {
                                            self.advance();
                                            let msg =
                                                self.take_string("max_length validation message")?;
                                            crate::form_validation::ValidationRule::max_length_with(
                                                max, msg,
                                            )
                                        } else {
                                            crate::form_validation::ValidationRule::max_length(max)
                                        };
                                        self.expect_symbol(')')?;
                                        rule
                                    }
                                    "range" => {
                                        self.expect_symbol('(')?;
                                        let min = self.take_f64("range min")?;
                                        self.expect_symbol(',')?;
                                        let max = self.take_f64("range max")?;
                                        let rule = if self.at_symbol(',') {
                                            self.advance();
                                            let msg =
                                                self.take_string("range validation message")?;
                                            crate::form_validation::ValidationRule::range_with(
                                                min, max, msg,
                                            )
                                        } else {
                                            crate::form_validation::ValidationRule::range(min, max)
                                        };
                                        self.expect_symbol(')')?;
                                        rule
                                    }
                                    "regex" => {
                                        self.expect_symbol('(')?;
                                        let pattern = self.take_string("regex pattern")?;
                                        let rule = if self.at_symbol(',') {
                                            self.advance();
                                            let msg =
                                                self.take_string("regex validation message")?;
                                            crate::form_validation::ValidationRule::regex_with(
                                                pattern, msg,
                                            )
                                        } else {
                                            crate::form_validation::ValidationRule::regex(pattern)
                                        };
                                        self.expect_symbol(')')?;
                                        rule
                                    }
                                    other => {
                                        return Err(self.error_here(format!(
                                            "unknown validation rule `{other}`; expected `required`, `min_length`, `max_length`, `range`, or `regex`"
                                        )));
                                    }
                                };
                                validate.push(rule);
                                if self.at_symbol(',') {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                            self.expect_symbol(']')?;
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown FormField option `{other}`; expected `error` or `validate`"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::FormField {
                    label,
                    error_binding,
                    validate,
                    child: Box::new(child),
                })
            }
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
                    secure: None,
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
            "TextArea" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("String binding or row field")?;
                self.expect_symbol(',')?;
                let placeholder = self.take_string("text area placeholder")?;
                self.expect_symbol(',')?;
                let height = self.take_u32("text area height")?;
                let mut action = None;
                let mut submit_action = None;
                let mut read_only = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("TextArea option")?;
                    self.expect_symbol(':')?;
                    if option == "read_only" {
                        if read_only.is_some() {
                            return Err(self.error_here("TextArea option `read_only` is repeated"));
                        }
                        read_only = Some(self.take_bool("TextArea read_only")?);
                        continue;
                    }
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
                    read_only,
                })
            }
            _ => {
                if let Some(w) = self.parse_display_widget_tail(kind, __symbol_token)? {
                    return Ok(Some(w));
                }
                return Ok(None);
            }
        };
        Ok(Some(widget?))
    }
}
