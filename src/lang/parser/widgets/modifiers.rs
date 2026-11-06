use super::*;

impl Parser {
    pub(in super::super) fn parse_widget(&mut self) -> Result<Widget, Diagnostic> {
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
                let items = self.parse_context_menu_entries(0)?;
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
            if modifier == "bold" || modifier == "font_weight" {
                self.expect_symbol('(')?;
                if modifier == "font_weight" {
                    let (weight_line, weight_column) = self.location();
                    let weight = self.take_ident("font weight")?;
                    if weight != "bold" {
                        return Err(self.error_at(
                            weight_line,
                            weight_column,
                            "font_weight currently supports only `bold`",
                        ));
                    }
                }
                self.expect_symbol(')')?;
                widget = match widget {
                    Widget::Text(template) | Widget::TextBold(template) => {
                        Widget::TextBold(template)
                    }
                    Widget::TextExpression(expression) | Widget::TextBoldExpression(expression) => {
                        Widget::TextBoldExpression(expression)
                    }
                    _ => {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.bold()` and `.font_weight(bold)` can only modify Text",
                        ));
                    }
                };
                continue;
            }            if modifier == "tooltip" {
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
                if shortcut.as_ref().is_some_and(|shortcut| {
                    shortcut.trim().is_empty() || shortcut.chars().count() > 128
                }) {
                    return Err(self.error_at(
                        line,
                        column,
                        "tooltip shortcut must contain 1–128 characters",
                    ));
                }
                if delay_ms.is_some_and(|delay| delay > 10_000) {
                    return Err(self.error_at(
                        line,
                        column,
                        "tooltip delay must be between 0 and 10000 milliseconds",
                    ));
                }
                let button_tooltip = match &widget {
                    Widget::Button { tooltip, .. } => Some(tooltip.is_some()),
                    _ => None,
                };
                if button_tooltip == Some(true) {
                    return Err(self.error_at(line, column, "button tooltip is repeated"));
                }
                if button_tooltip == Some(false) && shortcut.is_none() && delay_ms.is_none() {
                    if let Widget::Button { tooltip, .. } = &mut widget {
                        *tooltip = Some(text);
                    }
                } else {
                    let child = widget.clone();
                    widget = Widget::Tooltip {
                        text,
                        shortcut,
                        delay_ms,
                        child: Box::new(child),
                    };
                }
                continue;
            }
            if modifier == "cursor" {
                self.expect_symbol('(')?;
                let (shape_line, shape_column) = self.location();
                let shape = self.take_ident("cursor shape")?;
                let cursor = if shape == "custom" {
                    self.expect_symbol('(')?;
                    let id = u64::from(self.take_u32("custom cursor ID")?);
                    self.expect_symbol(')')?;
                    crate::view::CursorShape::Custom(id)
                } else {
                    match shape.as_str() {
                        "default" => crate::view::CursorShape::Default,
                        "pointer" => crate::view::CursorShape::Pointer,
                        "text" => crate::view::CursorShape::Text,
                        "crosshair" => crate::view::CursorShape::Crosshair,
                        "grab" => crate::view::CursorShape::Grab,
                        "grabbing" => crate::view::CursorShape::Grabbing,
                        "move" => crate::view::CursorShape::Move,
                        "not_allowed" => crate::view::CursorShape::NotAllowed,
                        "no_drop" => crate::view::CursorShape::NoDrop,
                        "zoom_in" => crate::view::CursorShape::ZoomIn,
                        "zoom_out" => crate::view::CursorShape::ZoomOut,
                        "column_resize" => crate::view::CursorShape::ColumnResize,
                        "row_resize" => crate::view::CursorShape::RowResize,
                        "east_west_resize" => crate::view::CursorShape::EastWestResize,
                        "north_south_resize" => crate::view::CursorShape::NorthSouthResize,
                        _ => {
                            return Err(self.error_at(
                                shape_line,
                                shape_column,
                                "unknown cursor shape",
                            ));
                        }
                    }
                };
                self.expect_symbol(')')?;
                widget = Widget::CursorRegion {
                    cursor,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "animate" {
                self.expect_symbol('(')?;
                let (option_line, option_column) = self.location();
                let option = self.take_ident("animation option")?;
                let spec = if option == "preset" {
                    self.expect_symbol(':')?;
                    let (preset_line, preset_column) = self.location();
                    let preset = match self.take_ident("animation preset")?.as_str() {
                        "feedback" => MotionPreset::Feedback,
                        "selection" => MotionPreset::Selection,
                        "hover" => MotionPreset::Hover,
                        "emphasis" => MotionPreset::Emphasis,
                        "transition" => MotionPreset::Transition,
                        "panel" => MotionPreset::Panel,
                        "content" => MotionPreset::Content,
                        _ => {
                            return Err(self.error_at(
                                preset_line,
                                preset_column,
                                "animation preset must be feedback, selection, hover, emphasis, transition, panel, or content",
                            ));
                        }
                    };
                    AnimationSpec::preset(preset)
                } else if option == "duration_ms" {
                    self.expect_symbol(':')?;
                    let duration_ms = self.take_u32("animation duration in milliseconds")?;
                    if !(1..=10_000).contains(&duration_ms) {
                        return Err(self.error_here("animation duration must be 1–10,000 ms"));
                    }
                    self.expect_symbol(',')?;
                    self.expect_keyword("easing")?;
                    self.expect_symbol(':')?;
                    let easing = self.take_easing("animation easing")?;
                    AnimationSpec::new(duration_ms, easing)
                } else {
                    return Err(self.error_at(
                        option_line,
                        option_column,
                        "expected `preset` or `duration_ms`",
                    ));
                };
                self.expect_symbol(')')?;
                match &mut widget {
                    Widget::Scale { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::Scale { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::SplitPane { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::SplitPane { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Opacity { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::Opacity { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Scale { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::Scale { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::AnimatedVisibility { .. } => {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.animated_visibility(...)` already declares its animation",
                        ));
                    }
                    Widget::Positioned { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::Positioned { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Offset { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::Offset { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::PaddingXY { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::PaddingXY { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Padding { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::Padding { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::PaddingEdges { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::PaddingEdges { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Frame { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::Frame { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::DynamicFrame { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::DynamicFrame { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::RelativeFrame { animation, .. } if animation.is_none() => {
                        *animation = Some(spec);
                    }
                    Widget::RelativeFrame { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    _ => {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.animate(...)` applies to SplitPane, opacity, scale, Positioned, Frame, and padding",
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
            self.expect_symbol('(')?;
            match modifier.as_str() {
                "accessible" => {
                    let mut role = None;
                    let mut name = None;
                    let mut description = None;
                    while !self.at_symbol(')') {
                        let (field_line, field_column) = self.location();
                        let field =
                            self.take_ident("accessibility property (role, name, or description)")?;
                        self.expect_symbol(':')?;
                        match field.as_str() {
                            "role" => {
                                let role_name = self.take_ident("accessibility role")?;
                                let value = match role_name.as_str() {
                                    "group" => AccessibilityRole::Group,
                                    "heading" => AccessibilityRole::Heading,
                                    "button" => AccessibilityRole::Button,
                                    "table" => AccessibilityRole::Table,
                                    "row_group" => AccessibilityRole::RowGroup,
                                    "row" => AccessibilityRole::Row,
                                    "column_header" => AccessibilityRole::ColumnHeader,
                                    "cell" => AccessibilityRole::Cell,
                                    "tree" => AccessibilityRole::Tree,
                                    "tree_item" => AccessibilityRole::TreeItem,
                                    "checkbox" => AccessibilityRole::Checkbox,
                                    "text_field" => AccessibilityRole::TextField,
                                    "text_area" => AccessibilityRole::TextArea,
                                    "slider" => AccessibilityRole::Slider,
                                    "select" => AccessibilityRole::Select,
                                    "image" => AccessibilityRole::Image,
                                    "status" => AccessibilityRole::Status,
                                    _ => {
                                        return Err(self.error_at(
                                            field_line,
                                            field_column,
                                            format!("unknown accessibility role `{role_name}`"),
                                        ));
                                    }
                                };
                                if role.replace(value).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate accessibility role",
                                    ));
                                }
                            }
                            "name" => {
                                if name.replace(self.take_string("accessible name")?).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate accessibility name",
                                    ));
                                }
                            }
                            "description" => {
                                if description
                                    .replace(self.take_string("accessibility description")?)
                                    .is_some()
                                {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate accessibility description",
                                    ));
                                }
                            }
                            _ => {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "`.accessible(...)` accepts `role`, `name`, and `description`",
                                ));
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    self.expect_symbol(')')?;
                    let role =
                        role.ok_or_else(|| self.error_here("`.accessible(...)` requires `role`"))?;
                    let name =
                        name.ok_or_else(|| self.error_here("`.accessible(...)` requires `name`"))?;
                    widget = Widget::Accessible {
                        role,
                        name,
                        description,
                        child: Box::new(widget),
                    };
                }
                "on_hover" | "on_focus" => {
                    let is_focus = modifier == "on_focus";
                    let mut enter_action = None;
                    let mut exit_action = None;
                    let mut exit_delay_ms = 0;
                    let mut hover_group = None;
                    while !self.at_symbol(')') {
                        let field =
                            self.take_ident("`enter`, `exit`, `exit_delay_ms`, or `group`")?;
                        self.expect_symbol(':')?;
                        if field == "group" {
                            if is_focus {
                                return Err(self
                                    .error_here("`.on_focus(...)` does not accept a hover group"));
                            }
                            let group = self.take_ident("hover group ID")?;
                            if hover_group.replace(group).is_some() {
                                return Err(
                                    self.error_here("duplicate `group` in `.on_hover(...)`")
                                );
                            }
                            if !self.at_symbol(')') {
                                self.expect_symbol(',')?;
                            }
                            continue;
                        }
                        if field == "exit_delay_ms" {
                            if is_focus {
                                return Err(self.error_here(
                                    "`.on_focus(...)` does not accept `exit_delay_ms`",
                                ));
                            }
                            exit_delay_ms = self.take_u32("hover exit delay (0–5000 ms)")?;
                            if exit_delay_ms > 5_000 {
                                return Err(self
                                    .error_here("hover exit delay must be between 0 and 5000 ms"));
                            }
                            if !self.at_symbol(')') {
                                self.expect_symbol(',')?;
                            }
                            continue;
                        }
                        let action = self.take_ident("interaction action name")?;
                        let slot = match field.as_str() {
                            "enter" => &mut enter_action,
                            "exit" => &mut exit_action,
                            _ => {
                                return Err(self.error_here(format!(
                                    "`.{modifier}(...)` accepts only `enter` and `exit` actions"
                                )));
                            }
                        };
                        if slot.replace(action).is_some() {
                            return Err(self.error_here(format!(
                                "duplicate `{field}` action in `.{modifier}(...)`"
                            )));
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    self.expect_symbol(')')?;
                    if enter_action.is_none() && exit_action.is_none() {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("`.{modifier}(...)` requires an `enter` or `exit` action"),
                        ));
                    }
                    widget = if is_focus {
                        Widget::FocusAction {
                            enter_action,
                            exit_action,
                            child: Box::new(widget),
                        }
                    } else {
                        Widget::HoverAction {
                            enter_action,
                            exit_action,
                            exit_delay_ms,
                            hover_group,
                            child: Box::new(widget),
                        }
                    };
                }
                "card" => {
                    self.expect_symbol(')')?;
                    widget = Widget::Card(vec![widget]);
                }
                "padding" => {
                    let first = self.current().clone();
                    let named_padding = matches!(first.kind, TokenKind::Ident(_))
                        && self
                            .tokens
                            .get(self.cursor + 1)
                            .is_some_and(|token| token.kind == TokenKind::Symbol(':'));
                    let (horizontal, vertical) = if named_padding {
                        self.expect_keyword("horizontal")?;
                        self.expect_symbol(':')?;
                        let horizontal = self.parse_expression()?;
                        self.expect_symbol(',')?;
                        self.expect_keyword("vertical")?;
                        self.expect_symbol(':')?;
                        (horizontal, self.parse_expression()?)
                    } else {
                        let amount = self.parse_expression()?;
                        (amount.clone(), amount)
                    };
                    self.expect_symbol(')')?;
                    widget = Widget::PaddingXY {
                        horizontal,
                        vertical,
                        animation: None,
                        child: Box::new(widget),
                    };
                }
                "padding_edges" => {
                    let zero = Expr::Literal(Value::Int(0));
                    let mut edges = [zero.clone(), zero.clone(), zero.clone(), zero];
                    let mut seen = [false; 4];
                    while !self.at_symbol(')') {
                        let edge = self.take_ident("padding edge")?;
                        self.expect_symbol(':')?;
                        let index = match edge.as_str() {
                            "top" => 0,
                            "right" => 1,
                            "bottom" => 2,
                            "left" => 3,
                            _ => {
                                return Err(self.error_here("expected top, right, bottom, or left"));
                            }
                        };
                        if seen[index] {
                            return Err(
                                self.error_here(format!("padding edge `{edge}` is repeated"))
                            );
                        }
                        edges[index] = self.parse_expression()?;
                        seen[index] = true;
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    if !seen.into_iter().any(|was_set| was_set) {
                        return Err(self.error_here("padding_edges requires at least one edge"));
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::PaddingEdges {
                        top: edges[0].clone(),
                        right: edges[1].clone(),
                        bottom: edges[2].clone(),
                        left: edges[3].clone(),
                        animation: None,
                        child: Box::new(widget),
                    };
                }
                "max_width" => {
                    let width = self.take_u32("maximum width")?;
                    self.expect_symbol(')')?;
                    widget = Widget::MaxWidth {
                        width,
                        child: Box::new(widget),
                    };
                }
                "frame" => {
                    let mut width = None::<Expr>;
                    let mut height = None::<Expr>;
                    while !self.at_symbol(')') {
                        let (field_line, field_column) = self.location();
                        let field = self.take_ident("frame dimension (width or height)")?;
                        self.expect_symbol(':')?;
                        let dimension = self.parse_expression()?;
                        let slot = match field.as_str() {
                            "width" => &mut width,
                            "height" => &mut height,
                            _ => {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "frame only accepts `width` and `height`",
                                ));
                            }
                        };
                        if slot.replace(dimension).is_some() {
                            return Err(self.error_at(
                                field_line,
                                field_column,
                                format!("duplicate frame dimension `{field}`"),
                            ));
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    if width.is_none() && height.is_none() {
                        return Err(self.error_at(line, column, "frame requires width or height"));
                    }
                    self.expect_symbol(')')?;
                    let static_dimension = |expression: &Expr| match expression {
                        Expr::Literal(Value::Int(value))
                            if (0..=i64::from(u32::MAX)).contains(value) =>
                        {
                            Some(*value as u32)
                        }
                        _ => None,
                    };
                    let dynamic = width
                        .as_ref()
                        .is_some_and(|expr| static_dimension(expr).is_none())
                        || height
                            .as_ref()
                            .is_some_and(|expr| static_dimension(expr).is_none());
                    if dynamic {
                        widget = Widget::DynamicFrame {
                            width,
                            height,
                            animation: None,
                            child: Box::new(widget),
                        };
                    } else {
                        widget = Widget::Frame {
                            width: width.as_ref().and_then(static_dimension),
                            height: height.as_ref().and_then(static_dimension),
                            animation: None,
                            child: Box::new(widget),
                        };
                    }
                }
                "relative_frame" => {
                    let mut width = None::<Expr>;
                    let mut height = None::<Expr>;
                    let mut min_width = None::<Expr>;
                    let mut max_width = None::<Expr>;
                    let mut min_height = None::<Expr>;
                    let mut max_height = None::<Expr>;
                    while !self.at_symbol(')') {
                        let (field_line, field_column) = self.location();
                        let field =
                            self.take_ident("relative frame dimension (width or height)")?;
                        self.expect_symbol(':')?;
                        match field.as_str() {
                            "width" | "height" => {
                                let dimension = self.parse_expression()?;
                                let slot = if field == "width" {
                                    &mut width
                                } else {
                                    &mut height
                                };
                                if slot.replace(dimension).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        format!("duplicate relative frame dimension `{field}`"),
                                    ));
                                }
                            }
                            "min_width" => {
                                if min_width.replace(self.parse_expression()?).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate relative frame `min_width`",
                                    ));
                                }
                            }
                            "max_width" => {
                                if max_width.replace(self.parse_expression()?).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate relative frame `max_width`",
                                    ));
                                }
                            }
                            "min_height" => {
                                if min_height.replace(self.parse_expression()?).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate relative frame `min_height`",
                                    ));
                                }
                            }
                            "max_height" => {
                                if max_height.replace(self.parse_expression()?).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate relative frame `max_height`",
                                    ));
                                }
                            }
                            _ => {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "relative_frame accepts width/height and their min/max bounds",
                                ));
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    if width.is_none() && height.is_none() {
                        return Err(self.error_at(
                            line,
                            column,
                            "relative_frame requires width or height",
                        ));
                    }
                    if min_width.is_some() != max_width.is_some()
                        || (min_width.is_some() && width.is_none())
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            "relative_frame width bounds require `width`, `min_width`, and `max_width`",
                        ));
                    }
                    if min_height.is_some() != max_height.is_some()
                        || (min_height.is_some() && height.is_none())
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            "relative_frame height bounds require `height`, `min_height`, and `max_height`",
                        ));
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::RelativeFrame {
                        width,
                        height,
                        min_width,
                        max_width,
                        min_height,
                        max_height,
                        animation: None,
                        child: Box::new(widget),
                    };
                }
                "aspect_ratio" => {
                    let named_ratio = matches!(self.current().kind, TokenKind::Ident(ref name) if name == "ratio")
                        && self
                            .tokens
                            .get(self.cursor + 1)
                            .is_some_and(|token| token.kind == TokenKind::Symbol(':'));
                    if named_ratio {
                        self.advance();
                        self.expect_symbol(':')?;
                    }
                    let ratio = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    widget = Widget::AspectRatio {
                        ratio,
                        child: Box::new(widget),
                    };
                }
                "opacity" => {
                    let binding = self.take_ident("opacity Float binding")?;
                    self.expect_symbol(')')?;
                    widget = Widget::Opacity {
                        binding,
                        animation: None,
                        child: Box::new(widget),
                    };
                }
                "ignore_pointer" => {
                    let binding = self.take_ident("IgnorePointer Bool binding")?;
                    self.expect_symbol(')')?;
                    widget = Widget::IgnorePointer {
                        binding,
                        child: Box::new(widget),
                    };
                }
                "animated_visibility" => {
                    self.expect_keyword("visible")?;
                    self.expect_symbol(':')?;
                    let binding = self.take_ident("visibility Bool binding")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("duration_ms")?;
                    self.expect_symbol(':')?;
                    let duration_ms = self.take_u32("visibility duration in milliseconds")?;
                    if !(1..=10_000).contains(&duration_ms) {
                        return Err(self.error_here("visibility duration must be 1–10,000 ms"));
                    }
                    self.expect_symbol(',')?;
                    self.expect_keyword("easing")?;
                    self.expect_symbol(':')?;
                    let easing = self.take_easing("visibility easing")?;
                    let (mut slide_x, mut slide_y) = (None, None);
                    while self.at_symbol(',') {
                        self.advance();
                        let (option_line, option_column) = self.location();
                        let option = self.take_ident("visibility option")?;
                        self.expect_symbol(':')?;
                        let target = match option.as_str() {
                            "slide_x" => &mut slide_x,
                            "slide_y" => &mut slide_y,
                            _ => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "visibility options must be `slide_x` or `slide_y`",
                                ));
                            }
                        };
                        if target.replace(self.parse_expression()?).is_some() {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("visibility option `{option}` is repeated"),
                            ));
                        }
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::AnimatedVisibility {
                        binding,
                        animation: AnimationSpec::new(duration_ms, easing),
                        slide_x,
                        slide_y,
                        child: Box::new(widget),
                    };
                }
                "min_width" => {
                    let width = self.take_u32("minimum width")?;
                    self.expect_symbol(')')?;
                    widget = Widget::MinWidth {
                        width,
                        child: Box::new(widget),
                    };
                }
                "tab_order" => {
                    let order = self.take_u32("Tab order")?;
                    self.expect_symbol(')')?;
                    widget = Widget::TabOrder {
                        order,
                        child: Box::new(widget),
                    };
                }
                "focus_policy" => {
                    let policy = match self.take_ident("focus policy")?.as_str() {
                        "strong" => crate::view::FocusPolicy::Strong,
                        "tab_only" => crate::view::FocusPolicy::TabOnly,
                        "click_only" => crate::view::FocusPolicy::ClickOnly,
                        "none" => crate::view::FocusPolicy::None,
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown focus policy `{other}`"),
                            ));
                        }
                    };
                    self.expect_symbol(')')?;
                    widget = Widget::FocusPolicy {
                        policy,
                        child: Box::new(widget),
                    };
                }
                "grow" => {
                    let weight = self.take_u32("grow weight")?;
                    self.expect_symbol(')')?;
                    widget = Widget::Grow {
                        weight,
                        child: Box::new(widget),
                    };
                }
                "align" => {
                    let alignment = match self.take_ident("alignment")?.as_str() {
                        "start" => CrossAlignment::Start,
                        "center" => CrossAlignment::Center,
                        "end" => CrossAlignment::End,
                        "stretch" => CrossAlignment::Stretch,
                        "baseline" => CrossAlignment::Baseline,
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown alignment `{other}`"),
                            ));
                        }
                    };
                    self.expect_symbol(')')?;
                    widget = Widget::Align {
                        alignment,
                        child: Box::new(widget),
                    };
                }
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
                "secondary" => {
                    self.expect_symbol(')')?;
                    widget = match widget {
                        Widget::Text(text) | Widget::TextSecondary(text) => {
                            Widget::TextSecondary(text)
                        }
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
                "material" => {
                    let mat_name = self.take_ident("material name")?;
                    self.expect_symbol(')')?;
                    widget = Widget::Material {
                        material: mat_name,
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
                        let prop = self.take_ident(
                            "transformable option (handles, preserve_aspect, snap_grid)",
                        )?;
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
                                return Err(self.error_here(format!(
                                    "unknown transformable option `{other}`"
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
                    widget = Widget::Transformable {
                        handles,
                        preserve_aspect,
                        snap_grid,
                        child: Box::new(widget),
                    };
                }
                "toast" | "notification" => {
                    let mut status_binding = None;
                    let mut on_success = None;
                    let mut on_failure = None;
                    let mut duration_ms = 4_000;
                    while !self.at_symbol(')') {
                        let prop = self.take_ident(
                            "notification option (status, on_success, on_failure, duration_ms)",
                        )?;
                        self.expect_symbol(':')?;
                        match prop.as_str() {
                            "status" => status_binding = Some(self.take_ident("status binding")?),
                            "on_success" => {
                                on_success = Some(self.take_string("success toast message")?)
                            }
                            "on_failure" => {
                                on_failure = Some(self.take_string("failure alert message")?)
                            }
                            "duration_ms" => {
                                duration_ms = self.take_u32("toast duration in milliseconds")?
                            }
                            other => {
                                return Err(self
                                    .error_here(format!("unknown notification option `{other}`")));
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_symbol(')')?;
                    let Some(status_binding) = status_binding else {
                        return Err(
                            self.error_here("`.toast(...)` requires `status: <String binding>`")
                        );
                    };
                    widget = Widget::NotificationToast {
                        status_binding,
                        on_success,
                        on_failure,
                        duration_ms,
                        child: Box::new(widget),
                    };
                }
                _ => {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("unknown modifier `.{modifier}`"),
                    ));
                }
            }
        }
        Ok(widget)
    }

    fn parse_context_menu_entries(
        &mut self,
        depth: usize,
    ) -> Result<Vec<ContextMenuEntry>, Diagnostic> {
        if depth > 8 {
            return Err(self.error_here("context menu nesting exceeds the 8-level limit"));
        }
        self.expect_symbol('{')?;
        let mut items = Vec::new();
        let mut actions = std::collections::HashSet::new();
        while !self.at_symbol('}') {
            let (line, column) = self.location();
            let kind = self.take_ident("context menu entry (Item, Separator, or Submenu)")?;
            let item = match kind.as_str() {
                "Item" => {
                    self.expect_symbol('(')?;
                    let label = self.take_string("context menu item label")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("context menu action")?;
                    self.expect_symbol(')')?;
                    if label.trim().is_empty() || label.chars().count() > 256 {
                        return Err(self.error_at(
                            line,
                            column,
                            "context menu labels must contain 1–256 characters",
                        ));
                    }
                    if !actions.insert(action.clone()) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate context menu action `{action}`"),
                        ));
                    }
                    ContextMenuEntry::Item { label, action }
                }
                "Separator" => ContextMenuEntry::Separator,
                "Submenu" => {
                    self.expect_symbol('(')?;
                    let label = self.take_string("submenu label")?;
                    self.expect_symbol(')')?;
                    if label.trim().is_empty() || label.chars().count() > 256 {
                        return Err(self.error_at(
                            line,
                            column,
                            "submenu labels must contain 1–256 characters",
                        ));
                    }
                    let children = self.parse_context_menu_entries(depth + 1)?;
                    ContextMenuEntry::Submenu {
                        label,
                        items: children,
                    }
                }
                _ => {
                    return Err(self.error_at(
                        line,
                        column,
                        "expected Item, Separator, or Submenu",
                    ));
                }
            };
            items.push(item);
            if items.len() > 64 {
                return Err(self.error_at(
                    line,
                    column,
                    "context menus support at most 64 entries per level",
                ));
            }
        }
        self.expect_symbol('}')?;
        if items.is_empty() {
            return Err(self.error_here("context menu requires at least one entry"));
        }
        Ok(items)
    }
}
