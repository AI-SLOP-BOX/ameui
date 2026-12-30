use super::modifiers::{supports_text_color, supports_text_decoration, text_role_for_decoration};
use super::*;

impl Parser {
    /// Tail of `parse_widget_inner`: the large modifier dispatch table.
    /// Split out to keep the parser under the 800-line file budget.
    pub(super) fn parse_modifier_tail(
        &mut self,
        widget: Widget,
        modifier: &str,
        line: usize,
        column: usize,
    ) -> Result<Widget, Diagnostic> {
        if matches!(
            modifier,
            "accent"
                | "aspect_ratio"
                | "bold"
                | "cancel"
                | "cancel_action"
                | "contrast"
                | "decorate"
                | "critical"
                | "enter"
                | "exit"
                | "exit_delay_ms"
                | "focus_scope"
                | "font_size"
                | "group"
                | "handles"
                | "high"
                | "line_height"
                | "low"
                | "material"
                | "material_dynamic"
                | "medium"
                | "normal"
                | "notification"
                | "offset"
                | "on_failure"
                | "on_hover"
                | "on_success"
                | "pointer_lighting"
                | "preserve_aspect"
                | "priority"
                | "regular"
                | "retry"
                | "retry_action"
                | "secondary"
                | "semibold"
                | "shared_element"
                | "canvas_cursor"
                | "pointer_lock"
                | "snap"
                | "snap_grid"
                | "toast"
                | "transformable"
                | "trap"
                | "weight"
        ) {
            return self.parse_modifier_tail2(widget, modifier, line, column);
        }
        let (pending_color, mut widget) = if matches!(
            modifier,
            "italic" | "underline" | "letter_spacing" | "font_family"
        ) {
            match widget {
                Widget::TextColor { color, child } => (Some(color), *child),
                other => (None, other),
            }
        } else {
            (None, widget)
        };

        match modifier {
            "italic" | "underline" => {
                self.expect_symbol(')')?;
                let style = if modifier == "italic" {
                    crate::view::TextSpanStyle::Emphasis
                } else {
                    crate::view::TextSpanStyle::Underline
                };
                if let Widget::TextDecoration { style: current, .. } = &mut widget {
                    // Keep italics and underlining independently composable so modifier order
                    // does not discard one of the requested text treatments.
                    *current = Some(match (*current, style) {
                        (None, style) => style,
                        (
                            Some(crate::view::TextSpanStyle::Emphasis),
                            crate::view::TextSpanStyle::Underline,
                        )
                        | (
                            Some(crate::view::TextSpanStyle::Underline),
                            crate::view::TextSpanStyle::Emphasis,
                        ) => crate::view::TextSpanStyle::EmphasisUnderline,
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                "italic or underline is already specified",
                            ));
                        }
                    });
                } else if supports_text_decoration(&widget) {
                    widget = Widget::TextDecoration {
                        style: Some(style),
                        letter_spacing: None,
                        font_family: None,
                        role: text_role_for_decoration(&widget),
                        child: Box::new(widget),
                    };
                } else {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("`.{modifier}()` can only modify plain Text"),
                    ));
                }
            }
            "letter_spacing" => {
                let spacing = self.take_i32("letter spacing")?;
                self.expect_symbol(')')?;
                if !(-10..=100).contains(&spacing) {
                    return Err(self.error_at(
                        line,
                        column,
                        "letter spacing must be between -10 and 100 logical pixels",
                    ));
                }
                if let Widget::TextDecoration { letter_spacing, .. } = &mut widget {
                    if letter_spacing.is_some() {
                        return Err(self.error_at(
                            line,
                            column,
                            "letter spacing is already specified",
                        ));
                    }
                    *letter_spacing = Some(spacing as i16);
                } else if supports_text_decoration(&widget) {
                    widget = Widget::TextDecoration {
                        style: None,
                        letter_spacing: Some(spacing as i16),
                        font_family: None,
                        role: text_role_for_decoration(&widget),
                        child: Box::new(widget),
                    };
                } else {
                    return Err(self.error_at(
                        line,
                        column,
                        "`.letter_spacing()` can only modify plain Text",
                    ));
                }
            }
            "font_family" => {
                let family = self.take_string("font family")?;
                self.expect_symbol(')')?;
                if family.trim().is_empty()
                    || family.len() > 128
                    || family.chars().any(char::is_control)
                {
                    return Err(self.error_at(
                        line,
                        column,
                        "font family must be a non-empty name of at most 128 bytes",
                    ));
                }
                if let Widget::TextDecoration { font_family, .. } = &mut widget {
                    if font_family.is_some() {
                        return Err(self.error_at(
                            line,
                            column,
                            "font family is already specified",
                        ));
                    }
                    *font_family = Some(family);
                } else if supports_text_decoration(&widget) {
                    widget = Widget::TextDecoration {
                        style: None,
                        letter_spacing: None,
                        font_family: Some(family),
                        role: text_role_for_decoration(&widget),
                        child: Box::new(widget),
                    };
                } else {
                    return Err(self.error_at(
                        line,
                        column,
                        "`.font_family()` can only modify plain Text",
                    ));
                }
            }
            "color" => {
                let raw = self.take_string("text color")?;
                self.expect_symbol(')')?;
                let hex = raw.strip_prefix('#').unwrap_or("");
                if !matches!(hex.len(), 6 | 8)
                    || !hex.is_ascii()
                    || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("text color `{raw}` must be #RRGGBB or #RRGGBBAA"),
                    ));
                }
                if !supports_text_color(&widget) {
                    return Err(self.error_at(line, column, "`.color(...)` can only modify Text"));
                }
                if matches!(widget, Widget::TextColor { .. }) {
                    return Err(self.error_at(line, column, "text color is already specified"));
                }
                widget = Widget::TextColor {
                    color: raw,
                    child: Box::new(widget),
                };
            }
            "card" => {
                self.expect_symbol(')')?;
                widget = Widget::Card(vec![widget]);
            }
            "safe_area" => {
                let mut sides: [Option<bool>; 4] = [None; 4];
                let mut named_args = false;
                while !self.at_symbol(')') {
                    named_args = true;
                    let (side_line, side_column) = self.location();
                    let side = self.take_ident("safe_area side")?;
                    let enabled = if self.at_symbol(':') {
                        self.advance();
                        self.take_bool("safe_area side flag")?
                    } else {
                        true
                    };
                    let slot = match side.as_str() {
                        "top" => &mut sides[0],
                        "right" => &mut sides[1],
                        "bottom" => &mut sides[2],
                        "left" => &mut sides[3],
                        _ => {
                            return Err(self.error_at(
                                side_line,
                                side_column,
                                "safe_area accepts `top`, `right`, `bottom`, and `left`",
                            ));
                        }
                    };
                    if slot.replace(enabled).is_some() {
                        return Err(self.error_at(
                            side_line,
                            side_column,
                            format!("duplicate safe_area side `{side}`"),
                        ));
                    }
                    if !self.at_symbol(')') {
                        self.expect_symbol(',')?;
                    }
                }
                let default = !named_args;
                let [top, right, bottom, left] = sides.map(|value| value.unwrap_or(default));
                self.expect_symbol(')')?;
                widget = Widget::SafeArea {
                    top,
                    right,
                    bottom,
                    left,
                    child: Box::new(widget),
                };
            }
            "padding" => {
                let (horizontal, vertical) = self.parse_padding_values()?;
                self.expect_symbol(')')?;
                widget = Widget::PaddingXY {
                    horizontal,
                    vertical,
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
                let mut width = None;
                let mut height = None;
                while !self.at_symbol(')') {
                    let (field_line, field_column) = self.location();
                    let field = self.take_ident("frame dimension (width or height)")?;
                    self.expect_symbol(':')?;
                    let dimension = self.take_u32("frame dimension")?;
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
                widget = Widget::Frame {
                    width,
                    height,
                    animation: None,
                    child: Box::new(widget),
                };
            }
            "relative_width" => {
                let mut width = None;
                let mut min_width = None;
                let mut max_width = None;
                while !self.at_symbol(')') {
                    let (field_line, field_column) = self.location();
                    let field = self.take_ident("relative width dimension or width bound")?;
                    self.expect_symbol(':')?;
                    match field.as_str() {
                        "width" => {
                            if width.replace(self.parse_expression()?).is_some() {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "duplicate relative width dimension `width`",
                                ));
                            }
                        }
                        "min_width" | "max_width" => {
                            let value = self.take_u32("relative width bound")?;
                            let slot = if field == "min_width" {
                                &mut min_width
                            } else {
                                &mut max_width
                            };
                            if slot.replace(value).is_some() {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    format!("duplicate relative width `{field}`"),
                                ));
                            }
                        }
                        _ => {
                            return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "relative_width currently accepts `width`, `min_width`, and `max_width`",
                                ));
                        }
                    }
                    if !self.at_symbol(')') {
                        self.expect_symbol(',')?;
                    }
                }
                let Some(width) = width else {
                    return Err(self.error_at(line, column, "relative_width requires `width`"));
                };
                if min_width.is_some_and(|value| value == 0 || value > 32_768)
                    || max_width.is_some_and(|value| value == 0 || value > 32_768)
                    || matches!((min_width, max_width), (Some(min), Some(max)) if min > max)
                {
                    return Err(self.error_at(
                            line,
                            column,
                            "relative_width bounds must be 1..=32768 and min_width must not exceed max_width",
                        ));
                }
                self.expect_symbol(')')?;
                widget = Widget::RelativeWidth {
                    width,
                    min_width,
                    max_width,
                    child: Box::new(widget),
                };
            }
            "relative_frame" => {
                let mut height = None;
                let mut min_height = None;
                let mut max_height = None;
                // REQ-408: width dimensions/bounds are accepted alongside the
                // existing height ones and lower to a nested RelativeWidth.
                let mut width = None;
                let mut min_width = None;
                let mut max_width = None;
                while !self.at_symbol(')') {
                    let (field_line, field_column) = self.location();
                    let field = self.take_ident("relative frame dimension or bound")?;
                    self.expect_symbol(':')?;
                    match field.as_str() {
                        "height" => {
                            if height.replace(self.parse_expression()?).is_some() {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "duplicate relative frame dimension `height`",
                                ));
                            }
                        }
                        "width" => {
                            if width.replace(self.parse_expression()?).is_some() {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "duplicate relative frame dimension `width`",
                                ));
                            }
                        }
                        "min_height" | "max_height" | "min_width" | "max_width" => {
                            let value = self.take_u32("relative frame bound")?;
                            let slot = match field.as_str() {
                                "min_height" => &mut min_height,
                                "max_height" => &mut max_height,
                                "min_width" => &mut min_width,
                                _ => &mut max_width,
                            };
                            if slot.replace(value).is_some() {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    format!("duplicate relative frame `{field}`"),
                                ));
                            }
                        }
                        _ => {
                            return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "relative_frame accepts `width`, `height`, `min_width`, `max_width`, `min_height`, and `max_height`",
                                ));
                        }
                    }
                    if !self.at_symbol(')') {
                        self.expect_symbol(',')?;
                    }
                }
                let Some(height) = height else {
                    return Err(self.error_at(line, column, "relative_frame requires `height`"));
                };
                let bounds_ok = |min: Option<u32>, max: Option<u32>| {
                    !min.is_some_and(|value| value == 0 || value > 32_768)
                        && !max.is_some_and(|value| value == 0 || value > 32_768)
                        && !matches!((min, max), (Some(min), Some(max)) if min > max)
                };
                if !bounds_ok(min_height, max_height) {
                    return Err(self.error_at(
                            line,
                            column,
                            "relative_frame height bounds must be 1..=32768 and min_height must not exceed max_height",
                        ));
                }
                if !bounds_ok(min_width, max_width) {
                    return Err(self.error_at(
                            line,
                            column,
                            "relative_frame width bounds must be 1..=32768 and min_width must not exceed max_width",
                        ));
                }
                self.expect_symbol(')')?;
                let frame = Widget::RelativeFrame {
                    height,
                    min_height,
                    max_height,
                    child: Box::new(widget),
                };
                widget = if let Some(width) = width {
                    Widget::RelativeWidth {
                        width,
                        min_width,
                        max_width,
                        child: Box::new(frame),
                    }
                } else {
                    frame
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
            "grid_area" => {
                let area = self.take_string("grid area name")?;
                self.expect_symbol(')')?;
                if area.trim().is_empty() {
                    return Err(self.error_here("grid_area name cannot be empty"));
                }
                widget = Widget::Misc(Box::new(WidgetMisc::GridArea {
                    area,
                    child: Box::new(widget),
                }));
            }
            "a11y_label" => {
                let name = self.take_string("accessibility label")?;
                self.expect_symbol(')')?;
                widget = Widget::Misc(Box::new(WidgetMisc::AccessibilityLabel {
                    name,
                    child: Box::new(widget),
                }));
            }
            "cursor" => {
                let name = self.take_string("cursor name")?;
                self.expect_symbol(')')?;
                if name.is_empty()
                    || name.chars().count() > 64
                    || !name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    return Err(self.error_here(format!(
                        "cursor name `{name}` must be 1-64 chars of [a-zA-Z0-9_-]"
                    )));
                }
                widget = Widget::Cursor {
                    name,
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
            "grow" => {
                let weight = self.take_u32("grow weight")?;
                self.expect_symbol(')')?;
                widget = Widget::Grow {
                    weight,
                    child: Box::new(widget),
                };
            }
            "fill_available" => {
                let mut min_width = None;
                let mut max_width = None;
                let mut min_height = None;
                let mut max_height = None;
                let mut priority = None;
                while !self.at_symbol(')') {
                    let (field_line, field_column) = self.location();
                    let field = self.take_ident("fill_available option")?;
                    self.expect_symbol(':')?;
                    match field.as_str() {
                        "min_width" | "max_width" | "min_height" | "max_height" => {
                            let value = self.take_u32("fill_available bound")?;
                            let slot = match field.as_str() {
                                "min_width" => &mut min_width,
                                "max_width" => &mut max_width,
                                "min_height" => &mut min_height,
                                _ => &mut max_height,
                            };
                            if slot.replace(value).is_some() {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    format!("duplicate fill_available `{field}`"),
                                ));
                            }
                        }
                        "priority" => {
                            let value = self.take_u32("fill_available priority")?;
                            if priority.replace(value).is_some() {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "duplicate fill_available priority",
                                ));
                            }
                        }
                        _ => {
                            return Err(self.error_at(
                                field_line,
                                field_column,
                                "fill_available accepts `min_width`, `max_width`, `min_height`, `max_height`, and `priority`",
                            ));
                        }
                    }
                    if !self.at_symbol(')') {
                        self.expect_symbol(',')?;
                    }
                }
                self.expect_symbol(')')?;
                let bounds_ok = |min: Option<u32>, max: Option<u32>| {
                    !min.is_some_and(|value| value == 0 || value > 32_768)
                        && !max.is_some_and(|value| value == 0 || value > 32_768)
                        && !matches!((min, max), (Some(min), Some(max)) if min > max)
                };
                if !bounds_ok(min_width, max_width) || !bounds_ok(min_height, max_height) {
                    return Err(self.error_at(
                        line,
                        column,
                        "fill_available bounds must be 1..=32768 and ordered",
                    ));
                }
                if priority.is_some_and(|value| !(1..=64).contains(&value)) {
                    return Err(self.error_at(
                        line,
                        column,
                        "fill_available priority must be between 1 and 64",
                    ));
                }
                widget = Widget::FillAvailable {
                    min_width,
                    max_width,
                    min_height,
                    max_height,
                    priority: priority.unwrap_or(1),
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
            // REQ-484: unknown modifiers must be a diagnostic, never a panic.
            // tail2 handles its own dispatched set and reports unknown names;
            // anything reaching this fallback is genuinely unsupported.
            other => {
                return Err(self.error_at(line, column, format!("unknown modifier `.{other}`")));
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
