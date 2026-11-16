//! display widget parser.

use super::*;

pub(super) struct ButtonOptions {
    pub tone: ButtonTone,
    pub size: ButtonSize,
    pub disabled: Option<Expr>,
    pub loading: Option<Expr>,
    pub icon_name: Option<String>,
}

impl Parser {
    /// Shared `tone`/`size`/`disabled`/`loading` option parsing for both
    /// `Button` and `IconButton`, so the two cannot drift apart again.
    /// Plain `Button` additionally accepts `icon: "name"`.
    pub(super) fn parse_button_options(
        &mut self,
        allow_icon: bool,
    ) -> Result<ButtonOptions, Diagnostic> {
        let mut tone = ButtonTone::Primary;
        let mut size = ButtonSize::Regular;
        let mut disabled = None;
        let mut loading = None;
        let mut icon_name = None;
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
                if !allow_icon {
                    return Err(self.error_at(
                        option_line,
                        option_column,
                        "`icon` is only valid on `Button`",
                    ));
                }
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
                        "button options are `tone`, `size`, `disabled`, `loading`, and `icon`",
                    ));
                }
            }
        }
        Ok(ButtonOptions {
            tone,
            size,
            disabled,
            loading,
            icon_name,
        })
    }

    pub(super) fn parse_display_widget(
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
            "Diff" => {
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
                        "split" => crate::view::DiffMode::Split,
                        "unified" => crate::view::DiffMode::Unified,
                        other => {
                            return Err(self.error_here(format!(
                                "unknown diff mode `{other}`; expected split or unified"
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
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("placeholder")?;
                    self.expect_symbol(':')?;
                    let value = self.take_string("command palette placeholder")?;
                    if value.chars().count() > 256 {
                        return Err(self.error_here(
                            "command palette placeholders must contain at most 256 characters",
                        ));
                    }
                    placeholder = Some(value);
                }
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut commands = Vec::new();
                let mut ids = HashSet::new();
                while !self.at_symbol('}') {
                    let (command_line, command_column) = self.location();
                    self.expect_keyword("Command")?;
                    self.expect_symbol('(')?;
                    let id = self.take_string("command ID")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("command label")?;
                    let mut hint = None;
                    if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("hint")?;
                        self.expect_symbol(':')?;
                        hint = Some(self.take_string("command hint")?);
                    }
                    self.expect_symbol(')')?;
                    if id.trim().is_empty() || id.chars().count() > 256 {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            "command IDs must contain 1–256 characters",
                        ));
                    }
                    if label.trim().is_empty() || label.chars().count() > 1024 {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            "command labels must contain 1–1024 characters",
                        ));
                    }
                    if hint
                        .as_ref()
                        .is_some_and(|hint| hint.trim().is_empty() || hint.chars().count() > 256)
                    {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            "command hints must contain 1–256 characters",
                        ));
                    }
                    if !ids.insert(id.clone()) {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            format!("duplicate command ID `{id}`"),
                        ));
                    }
                    commands.push(crate::view::CommandEntry { id, label, hint });
                    if commands.len() > 1024 {
                        return Err(self.error_at(
                            command_line,
                            command_column,
                            "CommandPalette supports at most 1024 commands",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if commands.is_empty() {
                    return Err(self.error_here("CommandPalette requires at least one Command"));
                }
                Ok(Widget::CommandPalette {
                    commands,
                    action,
                    placeholder,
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
                    let expression = self.parse_expression()?;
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
                let icon_name = self.take_string("icon name")?;
                let mut tone = ButtonTone::Secondary;
                let mut size = ButtonSize::Regular;
                let mut disabled = None;
                let loading = None;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("action name")?;
                    let options = self.parse_button_options(false)?;
                    tone = options.tone;
                    size = options.size;
                    disabled = options.disabled;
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
                if !crate::icons::names().any(|known| known == icon_name) {
                    return Err(self.error_here(format!("unknown Ame icon `{icon_name}`")));
                }
                Ok(Widget::Button {
                    label: icon_name.clone(),
                    action,
                    tone,
                    size,
                    tooltip: None,
                    disabled,
                    loading,
                    icon_name: Some(icon_name),
                    content: None,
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
                    tone: ButtonTone::Ghost,
                    size: ButtonSize::Regular,
                    tooltip: None,
                    disabled: options.disabled,
                    loading: options.loading,
                    icon_name: None,
                    content,
                })
            }
            "Button" => {
                self.expect_symbol('(')?;
                let label = self.take_string("button label")?;
                let mut tone = ButtonTone::Primary;
                let mut size = ButtonSize::Regular;
                let mut disabled = None;
                let mut loading = None;
                let mut icon_name: Option<String> = None;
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
                })
            }
            "FormField" => {
                self.expect_symbol('(')?;
                let label = self.take_string("form field label")?;
                let error_binding = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("error")?;
                    self.expect_symbol(':')?;
                    Some(self.take_control_binding("String error binding")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::FormField {
                    label,
                    error_binding,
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
                        "action" | "invalid" | "submit_action" | "password" | "allow_reveal"
                        | "debounce_ms" => {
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
                    debounce_ms,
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
            "Svg" => {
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
            "Icon" => {
                self.expect_symbol('(')?;
                let name = self.take_string("icon name")?;
                self.expect_symbol(',')?;
                let size = self.take_u32("icon size")?;
                let color = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("color")?;
                    self.expect_symbol(':')?;
                    let (color_line, color_column) = self.location();
                    let color = self.take_string("#RRGGBB icon color")?;
                    if color.len() != 7
                        || !color.starts_with('#')
                        || !color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
                    {
                        return Err(self.error_at(
                            color_line,
                            color_column,
                            "icon color must use #RRGGBB",
                        ));
                    }
                    Some(color)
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
                Ok(Widget::Icon { name, size, color })
            }
            "Image" => {
                self.expect_symbol('(')?;
                let source = self.take_string("base64 image data URI")?;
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
            "AssetImage" => {
                self.expect_symbol('(')?;
                let asset_id = self.take_string("asset ID")?;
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
            "Checkbox" => {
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
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
