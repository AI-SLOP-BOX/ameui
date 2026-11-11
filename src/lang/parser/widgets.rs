//! Primary widget parser for the Ame language.

use super::*;

impl Parser {
    pub(super) fn parse_widget_primary(&mut self) -> Result<Widget, Diagnostic> {
        let (line, column) = self.location();
        let symbol_token = self.current().clone();
        let kind = self.take_ident("widget")?;
        match kind.as_str() {
            "Canvas" => {
                self.expect_symbol('(')?;
                let canvas_id = self.take_string("canvas slot ID")?;
                self.expect_symbol(')')?;
                if canvas_id.trim().is_empty() || canvas_id.chars().count() > 128 {
                    return Err(self.error_at(
                        line,
                        column,
                        "canvas ID must contain 1–128 characters",
                    ));
                }
                Ok(Widget::Canvas(canvas_id))
            }
            "VStack" | "HStack" => {
                self.expect_symbol('(')?;
                self.expect_keyword("spacing")?;
                self.expect_symbol(':')?;
                let spacing = self.take_u32("stack spacing")?;
                let align_items = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("align_items")?;
                    self.expect_symbol(':')?;
                    Some(
                        match self.take_ident("stack cross-axis alignment")?.as_str() {
                            "start" | "top" | "leading" => CrossAlignment::Start,
                            "center" => CrossAlignment::Center,
                            "end" | "bottom" | "trailing" => CrossAlignment::End,
                            "stretch" => CrossAlignment::Stretch,
                            "baseline" => CrossAlignment::Baseline,
                            other => {
                                return Err(
                                    self.error_here(format!("unknown stack alignment `{other}`"))
                                );
                            }
                        },
                    )
                } else {
                    None
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut children = Vec::new();
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                }
                self.expect_symbol('}')?;
                Ok(Widget::Stack {
                    axis: if kind == "VStack" {
                        StackAxis::Vertical
                    } else {
                        StackAxis::Horizontal
                    },
                    spacing,
                    align_items,
                    children,
                })
            }
            "Wrap" => {
                self.expect_symbol('(')?;
                self.expect_keyword("item_spacing")?;
                self.expect_symbol(':')?;
                let item_spacing = self.take_u32("Wrap item spacing")?;
                self.expect_symbol(',')?;
                self.expect_keyword("line_spacing")?;
                self.expect_symbol(':')?;
                let line_spacing = self.take_u32("Wrap line spacing")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::Wrap {
                    item_spacing,
                    line_spacing,
                    children,
                })
            }
            "ZStack" => {
                let children = self.parse_widget_block_children()?;
                if children.is_empty() {
                    return Err(self.error_here("ZStack requires at least one child widget"));
                }
                Ok(Widget::ZStack(children))
            }
            "Positioned" => {
                self.expect_symbol('(')?;
                let (mut top, mut right, mut bottom, mut left) = (None, None, None, None);
                while !self.at_symbol(')') {
                    let (edge_line, edge_column) = self.location();
                    let edge = self.take_ident("position edge (top, right, bottom, or left)")?;
                    self.expect_symbol(':')?;
                    let offset = self.take_u32("position offset")?;
                    if offset > 32768 {
                        return Err(self.error_at(
                            edge_line,
                            edge_column,
                            "position offset must be at most 32768",
                        ));
                    }
                    let target = match edge.as_str() {
                        "top" => &mut top,
                        "right" => &mut right,
                        "bottom" => &mut bottom,
                        "left" => &mut left,
                        _ => {
                            return Err(self.error_at(
                                edge_line,
                                edge_column,
                                "unknown position edge; expected top, right, bottom, or left",
                            ));
                        }
                    };
                    if target.replace(offset).is_some() {
                        return Err(self.error_at(
                            edge_line,
                            edge_column,
                            format!("position edge `{edge}` is repeated"),
                        ));
                    }
                    if self.at_symbol(',') {
                        self.expect_symbol(',')?;
                    } else if !self.at_symbol(')') {
                        return Err(self.error_here("expected `,` or `)` after position offset"));
                    }
                }
                self.expect_symbol(')')?;
                if top.is_none() && right.is_none() && bottom.is_none() && left.is_none() {
                    return Err(self.error_here("Positioned requires at least one edge offset"));
                }
                let mut children = self.parse_widget_block_children()?;
                if children.len() != 1 {
                    return Err(self.error_here("Positioned requires exactly one child widget"));
                }
                Ok(Widget::Positioned {
                    top,
                    right,
                    bottom,
                    left,
                    child: Box::new(
                        children
                            .pop()
                            .ok_or_else(|| self.error_here("missing Positioned child"))?,
                    ),
                })
            }
            "SplitPane" => {
                self.expect_symbol('(')?;
                let axis_name = self.take_ident("split axis (Horizontal or Vertical)")?;
                let axis = match axis_name.as_str() {
                    "Horizontal" => StackAxis::Horizontal,
                    "Vertical" => StackAxis::Vertical,
                    _ => return Err(self.error_here("split axis must be Horizontal or Vertical")),
                };
                self.expect_symbol(',')?;
                let binding = self.take_ident("Float ratio binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("split ratio change action")?;
                self.expect_symbol(')')?;
                let mut children = self.parse_widget_block_children()?;
                if children.len() != 2 {
                    return Err(self.error_here("SplitPane requires exactly two child widgets"));
                }
                let second = children
                    .pop()
                    .ok_or_else(|| self.error_here("missing second SplitPane child"))?;
                let first = children
                    .pop()
                    .ok_or_else(|| self.error_here("missing first SplitPane child"))?;
                Ok(Widget::SplitPane {
                    axis,
                    binding,
                    action,
                    animation: None,
                    first: Box::new(first),
                    second: Box::new(second),
                })
            }
            "MultiSplit" => {
                self.expect_symbol('(')?;
                let axis = match self
                    .take_ident("multi-split axis (Horizontal or Vertical)")?
                    .as_str()
                {
                    "Horizontal" => StackAxis::Horizontal,
                    "Vertical" => StackAxis::Vertical,
                    _ => {
                        return Err(
                            self.error_here("multi-split axis must be Horizontal or Vertical")
                        );
                    }
                };
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("multi-split divider action")?;
                self.expect_symbol(',')?;
                self.expect_keyword("ratios")?;
                self.expect_symbol(':')?;
                self.expect_symbol('[')?;
                let mut ratio_bindings = Vec::new();
                let mut seen_ratios = HashSet::new();
                while !self.at_symbol(']') {
                    let binding = self.take_control_binding("Float divider ratio binding")?;
                    if !seen_ratios.insert(binding.clone()) {
                        return Err(self.error_here(format!(
                            "MultiSplit divider ratio binding `{binding}` is repeated"
                        )));
                    }
                    ratio_bindings.push(binding);
                    if self.at_symbol(']') {
                        break;
                    }
                    self.expect_symbol(',')?;
                }
                self.expect_symbol(']')?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                if children.len() < 2 {
                    return Err(self.error_here("MultiSplit requires at least two panes"));
                }
                if children.len() != ratio_bindings.len() + 1 {
                    return Err(self.error_here(format!(
                        "MultiSplit requires one fewer divider ratio than panes (got {} panes and {} ratios)",
                        children.len(),
                        ratio_bindings.len()
                    )));
                }
                Ok(Widget::MultiSplit {
                    axis,
                    action,
                    ratio_bindings,
                    children,
                })
            }
            "AttachedButton" => {
                self.expect_symbol('(')?;
                let label = self.take_string("attached button label")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("attached button action")?;
                self.expect_symbol(')')?;
                let mut children = self.parse_widget_block_children()?;
                if children.len() != 1 {
                    return Err(self.error_here(
                        "AttachedButton requires exactly one input or content widget",
                    ));
                }
                Ok(Widget::AttachedButton {
                    label,
                    action,
                    child: Box::new(
                        children
                            .pop()
                            .ok_or_else(|| self.error_here("missing AttachedButton child"))?,
                    ),
                })
            }
            "SettingsSection" => {
                self.expect_symbol('(')?;
                let title = self.take_string("settings section title")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::SettingsSection { title, children })
            }
            "SettingsCard" => {
                self.expect_symbol('(')?;
                let title = self.take_string("settings card title")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::SettingsCard { title, children })
            }
            "SettingsRow" => {
                self.expect_symbol('(')?;
                let label = self.take_string("settings row label")?;
                let mut label_width = 180;
                if !self.at_symbol(')') {
                    self.expect_symbol(',')?;
                    let (property_line, property_column) = self.location();
                    let property = self.take_ident("SettingsRow property (`label_width`)")?;
                    if property != "label_width" {
                        return Err(self.error_at(
                            property_line,
                            property_column,
                            format!("unknown SettingsRow property `{property}`"),
                        ));
                    }
                    self.expect_symbol(':')?;
                    label_width = self.take_u32("SettingsRow label width")?;
                    if !(48..=640).contains(&label_width) {
                        return Err(self.error_at(
                            property_line,
                            property_column,
                            "SettingsRow label_width must be between 48 and 640",
                        ));
                    }
                    if !self.at_symbol(')') {
                        return Err(self.error_here(
                            "SettingsRow accepts only one optional `label_width` property",
                        ));
                    }
                }
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::SettingsRow {
                    label,
                    label_width,
                    children,
                })
            }
            "Grid" => {
                self.expect_symbol('(')?;
                self.expect_keyword("columns")?;
                self.expect_symbol(':')?;
                let columns = self.take_u32("grid column count")?;
                self.expect_symbol(',')?;
                self.expect_keyword("spacing")?;
                self.expect_symbol(':')?;
                let spacing = self.take_u32("grid spacing")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut children = Vec::new();
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                }
                self.expect_symbol('}')?;
                Ok(Widget::Grid {
                    columns,
                    spacing,
                    children,
                })
            }
            "AdaptiveGrid" => {
                self.expect_symbol('(')?;
                self.expect_keyword("min_item_width")?;
                self.expect_symbol(':')?;
                let min_item_width = self.take_u32("minimum adaptive-grid item width")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max_columns")?;
                self.expect_symbol(':')?;
                let max_columns = self.take_u32("maximum adaptive-grid column count")?;
                self.expect_symbol(',')?;
                self.expect_keyword("spacing")?;
                self.expect_symbol(':')?;
                let spacing = self.take_u32("adaptive-grid spacing")?;
                let max_item_width = if self.at_symbol(',') {
                    self.expect_symbol(',')?;
                    self.expect_keyword("max_item_width")?;
                    self.expect_symbol(':')?;
                    Some(self.take_u32("maximum adaptive-grid item width")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let children = self.parse_widget_block_children_after_open()?;
                Ok(Widget::AdaptiveGrid {
                    min_item_width,
                    max_item_width,
                    max_columns,
                    spacing: Expr::Literal(Value::Int(spacing as i64)),
                    children,
                })
            }
            "GridSpan" => {
                self.expect_symbol('(')?;
                let mut column = None;
                let mut row = None;
                let mut columns = None;
                let mut rows = None;
                loop {
                    let property = self.take_ident("GridSpan property")?;
                    self.expect_symbol(':')?;
                    let value = self.take_u32("GridSpan value")?;
                    let slot = match property.as_str() {
                        "column" => &mut column,
                        "row" => &mut row,
                        "columns" => &mut columns,
                        "rows" => &mut rows,
                        _ => {
                            return Err(
                                self.error_here(format!("unknown GridSpan property `{property}`"))
                            );
                        }
                    };
                    if slot.replace(value).is_some() {
                        return Err(
                            self.error_here(format!("GridSpan property `{property}` is repeated"))
                        );
                    }
                    if !self.at_symbol(',') {
                        break;
                    }
                    self.expect_symbol(',')?;
                }
                self.expect_symbol(')')?;
                let columns =
                    columns.ok_or_else(|| self.error_here("GridSpan requires `columns`"))?;
                let rows = rows.ok_or_else(|| self.error_here("GridSpan requires `rows`"))?;
                let child = self.parse_widget_block()?;
                Ok(Widget::GridSpan {
                    column,
                    row,
                    columns,
                    rows,
                    child: Box::new(child),
                })
            }
            "Center" => Ok(Widget::Center(self.parse_widget_block_children()?)),
            "Card" | "Surface" => {
                let (
                    padding,
                    spacing,
                    hover_color,
                    hover_border_color,
                    hover_duration_ms,
                    hover_easing,
                    hover_elevation,
                    hover_strength,
                    hover_scale,
                    background_color,
                    border_color,
                    radius,
                    border,
                ) = if self.at_symbol('(') {
                    self.expect_symbol('(')?;
                    let mut padding = None;
                    let mut spacing = None;
                    let mut hover_color = None;
                    let mut hover_border_color = None;
                    let mut hover_duration_ms = None;
                    let mut hover_easing = None;
                    let mut hover_elevation = None;
                    let mut hover_strength = None;
                    let mut hover_scale = None;
                    let mut background_color = None;
                    let mut border_color = None;
                    let mut radius = None;
                    let mut border = None;
                    while !self.at_symbol(')') {
                        let property = self.take_ident("Card property")?;
                        self.expect_symbol(':')?;
                        match property.as_str() {
                            "padding" | "spacing" => {
                                let value = self.take_u32("Card dimension")?;
                                if value > 256 {
                                    return Err(self.error_here(
                                        "Card padding and spacing must be between 0 and 256",
                                    ));
                                }
                                let slot = if property == "padding" {
                                    &mut padding
                                } else {
                                    &mut spacing
                                };
                                if slot.replace(value).is_some() {
                                    return Err(self.error_here(format!(
                                        "Card property `{property}` is repeated"
                                    )));
                                }
                            }
                            "hover_color" => {
                                let value = self.take_string("#RRGGBB hover color")?;
                                if parse_theme_color(&value).is_none() {
                                    return Err(self
                                        .error_here("Card hover_color must be a #RRGGBB string"));
                                }
                                if hover_color.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `hover_color` is repeated")
                                    );
                                }
                            }
                            "hover_border_color" => {
                                let value = self.take_string("#RRGGBB hover border color")?;
                                if parse_theme_color(&value).is_none() {
                                    return Err(self.error_here(
                                        "Card hover_border_color must be a #RRGGBB string",
                                    ));
                                }
                                if hover_border_color.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `hover_border_color` is repeated",
                                    ));
                                }
                            }
                            "hover_duration_ms" => {
                                let value = self.take_u32("Card hover duration")?;
                                if !(1..=10_000).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_duration_ms must be between 1 and 10000",
                                    ));
                                }
                                if hover_duration_ms.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `hover_duration_ms` is repeated",
                                    ));
                                }
                            }
                            "hover_easing" => {
                                let (line, column) = self.location();
                                let easing = match self.take_ident("Card hover easing")?.as_str() {
                                    "linear" => Easing::Linear,
                                    "ease_in" => Easing::EaseIn,
                                    "ease_out" => Easing::EaseOut,
                                    "ease_in_out" => Easing::EaseInOut,
                                    "ease_in_out_cubic" => Easing::EaseInOutCubic,
                                    "ease_out_cubic" => Easing::EaseOutCubic,
                                    "ease_out_back" => Easing::EaseOutBack,
                                    _ => {
                                        return Err(self.error_at(
                                            line,
                                            column,
                                            "hover_easing must be linear, ease_in, ease_out, ease_in_out, ease_in_out_cubic, ease_out_cubic, or ease_out_back",
                                        ));
                                    }
                                };
                                if hover_easing.replace(easing).is_some() {
                                    return Err(
                                        self.error_here("Card property `hover_easing` is repeated")
                                    );
                                }
                            }
                            "hover_elevation" => {
                                let value = self.take_f64("Card hover elevation")? as f32;
                                if !value.is_finite() || !(0.0..=64.0).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_elevation must be between 0 and 64",
                                    ));
                                }
                                if hover_elevation.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `hover_elevation` is repeated",
                                    ));
                                }
                            }
                            "background" | "border_color" => {
                                let value = self.take_string("#RRGGBB surface color")?;
                                if parse_theme_color(&value).is_none() {
                                    return Err(self.error_here(format!(
                                        "Card {property} must be a #RRGGBB string"
                                    )));
                                }
                                let slot = if property == "background" {
                                    &mut background_color
                                } else {
                                    &mut border_color
                                };
                                if slot.replace(value).is_some() {
                                    return Err(self.error_here(format!(
                                        "Card property `{property}` is repeated"
                                    )));
                                }
                            }
                            "radius" => {
                                let value = self.take_f64("surface radius")? as f32;
                                if !value.is_finite() || !(0.0..=256.0).contains(&value) {
                                    return Err(
                                        self.error_here("Card radius must be between 0 and 256")
                                    );
                                }
                                if radius.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `radius` is repeated")
                                    );
                                }
                            }
                            "border" => {
                                let value = self.take_bool("surface border flag")?;
                                if border.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `border` is repeated")
                                    );
                                }
                            }
                            "hover_strength" => {
                                let value = self.take_f64("Card hover strength")? as f32;
                                if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_strength must be between 0.0 and 1.0",
                                    ));
                                }
                                if hover_strength.replace(value).is_some() {
                                    return Err(self
                                        .error_here("Card property `hover_strength` is repeated"));
                                }
                            }
                            "hover_scale" => {
                                let value = self.take_f64("Card hover scale")? as f32;
                                if !value.is_finite() || !(0.8..=1.2).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_scale must be between 0.8 and 1.2",
                                    ));
                                }
                                if hover_scale.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `hover_scale` is repeated")
                                    );
                                }
                            }
                            _ => {
                                return Err(
                                    self.error_here(format!("unknown Card property `{property}`"))
                                );
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    self.expect_symbol(')')?;
                    (
                        padding,
                        spacing,
                        hover_color,
                        hover_border_color,
                        hover_duration_ms,
                        hover_easing,
                        hover_elevation,
                        hover_strength,
                        hover_scale,
                        background_color,
                        border_color,
                        radius,
                        border,
                    )
                } else {
                    (
                        None, None, None, None, None, None, None, None, None, None, None, None,
                        None,
                    )
                };
                let children = self.parse_widget_block_children()?;
                if padding.is_some()
                    || spacing.is_some()
                    || hover_color.is_some()
                    || hover_border_color.is_some()
                    || hover_duration_ms.is_some()
                    || hover_easing.is_some()
                    || hover_elevation.is_some()
                    || hover_strength.is_some()
                    || hover_scale.is_some()
                    || background_color.is_some()
                    || border_color.is_some()
                    || radius.is_some()
                    || border.is_some()
                {
                    Ok(Widget::CardStyled {
                        children,
                        padding,
                        spacing,
                        hover_color,
                        hover_border_color,
                        hover_duration_ms,
                        hover_easing,
                        hover_elevation,
                        hover_strength,
                        hover_scale,
                        background_color,
                        border_color,
                        radius,
                        border,
                    })
                } else {
                    Ok(Widget::Card(children))
                }
            }
            "Overlay" => {
                let dismiss_action = if self.at_symbol('(') {
                    self.expect_symbol('(')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("overlay dismissal action")?;
                    self.expect_symbol(')')?;
                    Some(action)
                } else {
                    None
                };
                Ok(Widget::Overlay {
                    children: self.parse_widget_block_children()?,
                    dismiss_action,
                })
            }
            "Padding" => {
                self.expect_symbol('(')?;
                let (horizontal, vertical) = self.parse_padding_values()?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::PaddingXY {
                    horizontal,
                    vertical,
                    child: Box::new(child),
                })
            }
            "Indent" => {
                self.expect_symbol('(')?;
                let depth = self.parse_expression()?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Indent {
                    depth,
                    child: Box::new(child),
                })
            }
            "MaxWidth" => {
                self.expect_symbol('(')?;
                let width = self.take_u32("maximum width")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::MaxWidth {
                    width,
                    child: Box::new(child),
                })
            }
            "MinWidth" => {
                self.expect_symbol('(')?;
                let width = self.take_u32("minimum width")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::MinWidth {
                    width,
                    child: Box::new(child),
                })
            }
            "Grow" => {
                self.expect_symbol('(')?;
                let weight = self.take_u32("grow weight")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Grow {
                    weight,
                    child: Box::new(child),
                })
            }
            "Align" => {
                self.expect_symbol('(')?;
                let alignment = match self.take_ident("cross-axis alignment")?.as_str() {
                    "start" | "top" | "leading" => CrossAlignment::Start,
                    "center" => CrossAlignment::Center,
                    "end" | "bottom" | "trailing" => CrossAlignment::End,
                    "stretch" => CrossAlignment::Stretch,
                    other => {
                        return Err(self.error_here(format!(
                            "unknown alignment `{other}`; expected start, center, end, or stretch"
                        )));
                    }
                };
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Align {
                    alignment,
                    child: Box::new(child),
                })
            }
            "ScrollView" => {
                self.expect_symbol('(')?;
                let height = self.take_u32("scroll view height")?;
                let mut follow_binding = None;
                let mut scroll_binding = None;
                while self.at_symbol(',') {
                    self.advance();
                    let (option_line, option_column) = self.location();
                    let option = self.take_ident("ScrollView option")?;
                    self.expect_symbol(':')?;
                    let binding = self.take_ident("ScrollView binding")?;
                    let target = match option.as_str() {
                        "follow_bottom" => &mut follow_binding,
                        "scroll_to" => &mut scroll_binding,
                        _ => {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("unknown ScrollView option `{option}`"),
                            ));
                        }
                    };
                    if target.replace(binding).is_some() {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate ScrollView option `{option}`"),
                        ));
                    }
                }
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut children = Vec::new();
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                }
                self.expect_symbol('}')?;
                Ok(Widget::ScrollView {
                    height,
                    follow_binding,
                    scroll_binding,
                    children,
                })
            }
            "HorizontalScrollView" => {
                self.expect_symbol('(')?;
                let width = self.take_u32("horizontal scroll view width")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::HorizontalScrollView { width, children })
            }
            "slot" if self.component_slot_allowed => Ok(Widget::Slot),
            "slot" => Err(self.error_at(
                line,
                column,
                "`slot` is only valid in a component declaration",
            )),
            "Spacer" => Ok(Widget::Spacer),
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
            "SelectableText" => {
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
            "Text" | "Title" | "Caption" => {
                self.expect_symbol('(')?;
                if kind == "Text" && !matches!(self.current().kind, TokenKind::String(_)) {
                    let expression = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    return Ok(Widget::TextExpression(expression));
                }
                let template = self.take_string("text template")?;
                if kind == "Text" && self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("size")?;
                    self.expect_symbol(':')?;
                    let size = self.take_u32("text size")?;
                    self.expect_symbol(')')?;
                    return Ok(Widget::TextSized { template, size });
                }
                self.expect_symbol(')')?;
                Ok(match kind.as_str() {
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
                                    "button options are `tone`, `size`, and `disabled`",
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
                        let value = self.take_ident("button option value")?;
                        match (option.as_str(), value.as_str()) {
                            ("tone", "primary") => tone = ButtonTone::Primary,
                            ("tone", "secondary") => tone = ButtonTone::Secondary,
                            ("tone", "destructive") => tone = ButtonTone::Destructive,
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
                                    "button options are `tone`, `size`, `disabled`, and `loading`",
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
                        "action" | "invalid" | "submit_action" | "password" | "allow_reveal" => {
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
            "If" => {
                self.expect_symbol('(')?;
                let condition = self.parse_expression()?;
                self.expect_symbol(')')?;
                let then_widget = self.parse_widget_block()?;
                let else_widget = if matches!(&self.current().kind, TokenKind::Ident(word) if word == "else")
                {
                    self.advance();
                    Some(Box::new(self.parse_widget_block()?))
                } else {
                    None
                };
                Ok(Widget::If {
                    condition,
                    then_widget: Box::new(then_widget),
                    else_widget,
                })
            }
            "Responsive" | "Adaptive" => {
                self.expect_symbol('(')?;
                let mut breakpoint = 640;
                while !self.at_symbol(')') {
                    let key = self.take_ident("breakpoint option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "breakpoint" | "width" => {
                            breakpoint = self.take_u32("breakpoint width")?;
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown Responsive option `{other}`; expected `breakpoint`"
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
                self.expect_symbol('{')?;
                let mut narrow = None;
                let mut wide = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("Responsive branch (narrow or wide)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "narrow" => {
                            if narrow.is_some() {
                                return Err(
                                    self.error_here("duplicate `narrow:` branch in Responsive")
                                );
                            }
                            narrow = Some(widget);
                        }
                        "wide" => {
                            if wide.is_some() {
                                return Err(
                                    self.error_here("duplicate `wide:` branch in Responsive")
                                );
                            }
                            wide = Some(widget);
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown Responsive branch `{other}`; expected `narrow` or `wide`"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let narrow = narrow
                    .ok_or_else(|| self.error_here("Responsive requires `narrow: <Widget>`"))?;
                let wide =
                    wide.ok_or_else(|| self.error_here("Responsive requires `wide: <Widget>`"))?;
                Ok(Widget::Responsive {
                    breakpoint,
                    narrow: Box::new(narrow),
                    wide: Box::new(wide),
                })
            }
            "Async" | "AsyncBoundary" => {
                self.expect_symbol('(')?;
                let binding = self.take_ident("async binding identifier")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut loading = None;
                let mut error = None;
                let mut cancelled = None;
                let mut timeout = None;
                let mut content = None;
                while !self.at_symbol('}') {
                    let branch = self
                        .take_ident("async branch (loading, error, cancelled, timeout, content)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "loading" => {
                            if loading.is_some() {
                                return Err(self.error_here("duplicate `loading:` branch in Async"));
                            }
                            loading = Some(widget);
                        }
                        "error" => {
                            if error.is_some() {
                                return Err(self.error_here("duplicate `error:` branch in Async"));
                            }
                            error = Some(widget);
                        }
                        "cancelled" => {
                            if cancelled.is_some() {
                                return Err(
                                    self.error_here("duplicate `cancelled:` branch in Async")
                                );
                            }
                            cancelled = Some(widget);
                        }
                        "timeout" => {
                            if timeout.is_some() {
                                return Err(self.error_here("duplicate `timeout:` branch in Async"));
                            }
                            timeout = Some(widget);
                        }
                        "content" | "ready" => {
                            if content.is_some() {
                                return Err(self.error_here("duplicate `content:` branch in Async"));
                            }
                            content = Some(widget);
                        }
                        other => {
                            return Err(self.error_here(format!("unknown Async branch `{other}`; expected `loading`, `error`, `cancelled`, `timeout`, or `content`")));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let loading =
                    loading.ok_or_else(|| self.error_here("Async requires `loading: <Widget>`"))?;
                let content =
                    content.ok_or_else(|| self.error_here("Async requires `content: <Widget>`"))?;
                Ok(Widget::AsyncBoundary {
                    binding,
                    loading: Box::new(loading),
                    error: error.map(Box::new),
                    cancelled: cancelled.map(Box::new),
                    timeout: timeout.map(Box::new),
                    content: Box::new(content),
                })
            }
            "EditableText" => {
                self.expect_symbol('(')?;
                let binding = self.take_ident("editable text binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("commit action")?;
                let mut cancel_action = None;
                let mut non_empty = true;
                while self.at_symbol(',') {
                    self.advance();
                    let key = self.take_ident("editable text option (cancel_action, non_empty)")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "cancel" | "cancel_action" => {
                            cancel_action = Some(self.take_ident("cancel action")?);
                        }
                        "non_empty" => {
                            non_empty = self.take_bool("non_empty boolean")?;
                        }
                        other => {
                            return Err(
                                self.error_here(format!("unknown EditableText option `{other}`"))
                            );
                        }
                    }
                }
                self.expect_symbol(')')?;
                Ok(Widget::EditableText {
                    binding,
                    action,
                    cancel_action,
                    non_empty,
                })
            }
            "SyncScroll" => {
                self.expect_symbol('(')?;
                self.expect_symbol('[')?;
                let mut views = Vec::new();
                while !self.at_symbol(']') {
                    views.push(self.take_ident("synced view identifier")?);
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(']')?;
                let mut proportional = true;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("mode")?;
                    self.expect_symbol(':')?;
                    let mode = self.take_ident("scroll sync mode")?;
                    proportional = mode == "proportional";
                }
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::SyncScroll {
                    views,
                    proportional,
                    child: Box::new(child),
                })
            }
            "Modal" => {
                self.expect_symbol('(')?;
                self.expect_keyword("is_open")?;
                self.expect_symbol(':')?;
                let id = self.take_ident("modal Bool binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("on_close")?;
                self.expect_symbol(':')?;
                let dismiss_action = self.take_ident("modal close action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut base = None;
                let mut overlay = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("Modal branch (base, content)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "base" => base = Some(widget),
                        "content" | "overlay" => overlay = Some(widget),
                        other => {
                            return Err(self.error_here(format!(
                                "unknown Modal branch `{other}`; expected `base` or `content`"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let base =
                    base.ok_or_else(|| self.error_here("Modal requires `base: <Widget>`"))?;
                let overlay =
                    overlay.ok_or_else(|| self.error_here("Modal requires `content: <Widget>`"))?;
                // Keep modal rendering, focus restoration, and dismissal on the
                // established ManagedOverlay path; this syntax only packages
                // its common always-modal settings and explicit close action.
                Ok(Widget::ManagedOverlay {
                    id,
                    modal: true,
                    escape_dismiss: true,
                    focus_return: true,
                    dismiss_action: Some(dismiss_action),
                    base: Box::new(base),
                    overlay: Box::new(overlay),
                })
            }
            "ManagedOverlay" => {
                self.expect_symbol('(')?;
                let id = self.take_ident("overlay id")?;
                let mut modal = true;
                let mut escape_dismiss = true;
                let mut focus_return = true;
                let mut dismiss_action = None;
                while self.at_symbol(',') {
                    self.advance();
                    let key = self.take_ident(
                        "overlay option (modal, escape_dismiss, focus_return, dismiss_action)",
                    )?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "modal" | "modality" => modal = self.take_bool("modal boolean")?,
                        "escape" | "escape_dismiss" => {
                            escape_dismiss = self.take_bool("escape_dismiss boolean")?
                        }
                        "focus_return" => focus_return = self.take_bool("focus_return boolean")?,
                        "dismiss" | "dismiss_action" => {
                            dismiss_action = Some(self.take_ident("overlay dismiss action")?)
                        }
                        other => {
                            return Err(
                                self.error_here(format!("unknown ManagedOverlay option `{other}`"))
                            );
                        }
                    }
                }
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut base = None;
                let mut overlay = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("ManagedOverlay branch (base, overlay)")?;
                    self.expect_symbol(':')?;
                    let w = self.parse_widget()?;
                    match branch.as_str() {
                        "base" => base = Some(w),
                        "overlay" => overlay = Some(w),
                        other => {
                            return Err(
                                self.error_here(format!("unknown ManagedOverlay branch `{other}`"))
                            );
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let base = base
                    .ok_or_else(|| self.error_here("ManagedOverlay requires `base: <Widget>`"))?;
                let overlay = overlay.ok_or_else(|| {
                    self.error_here("ManagedOverlay requires `overlay: <Widget>`")
                })?;
                Ok(Widget::ManagedOverlay {
                    id,
                    modal,
                    escape_dismiss,
                    focus_return,
                    dismiss_action,
                    base: Box::new(base),
                    overlay: Box::new(overlay),
                })
            }
            "CompositeInput" => {
                self.expect_symbol('(')?;
                let label = if self.at_symbol(')') {
                    String::new()
                } else {
                    self.take_string("composite input label")?
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut children = Vec::new();
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                Ok(Widget::CompositeInput { label, children })
            }
            "EmptyState" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection identifier")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut on_empty = None;
                let mut content = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("EmptyState branch (empty, content)")?;
                    self.expect_symbol(':')?;
                    let w = self.parse_widget()?;
                    match branch.as_str() {
                        "empty" | "on_empty" | "onboarding" => on_empty = Some(w),
                        "content" | "items" => content = Some(w),
                        other => {
                            return Err(
                                self.error_here(format!("unknown EmptyState branch `{other}`"))
                            );
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let on_empty = on_empty
                    .ok_or_else(|| self.error_here("EmptyState requires `empty: <Widget>`"))?;
                let content = content
                    .ok_or_else(|| self.error_here("EmptyState requires `content: <Widget>`"))?;
                Ok(Widget::EmptyState {
                    collection,
                    on_empty: Box::new(on_empty),
                    content: Box::new(content),
                })
            }
            "ForEach" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection binding")?;
                self.expect_symbol(',')?;
                let item_name = self.take_ident("item name")?;
                self.expect_symbol(',')?;
                self.expect_keyword("key")?;
                self.expect_symbol(':')?;
                let key_field = self.take_ident("stable key field")?;
                let previous_visible_types = self.visible_types.clone();
                if self.visible_types.contains_key(&item_name) {
                    return Err(self.error_here(format!(
                        "ForEach item name `{item_name}` shadows an existing state or row"
                    )));
                }
                let record_name = self.collection_records.get(&collection).ok_or_else(|| {
                    self.error_here(format!(
                        "ForEach source `{collection}` must be a declared List<Record> state or binding"
                    ))
                })?;
                let row_fields = self.record_fields.get(record_name).ok_or_else(|| {
                    self.error_here(format!("unknown record type `{record_name}`"))
                })?;
                self.visible_types
                    .insert(item_name.clone(), AmeType::ListRecord);
                for (field, ty) in row_fields {
                    self.visible_types
                        .insert(format!("{item_name}.{field}"), *ty);
                    insert_record_path_types(
                        &format!("{item_name}.{field}"),
                        *ty,
                        &self.record_fields,
                        &mut self.visible_types,
                    );
                }
                let (mut filter, mut sort_by, mut sort_descending) = (None, None, false);
                let (mut height, mut row_height, mut overscan) = (None, None, None);
                let mut adaptive_grid: Option<AdaptiveGridOptions> = None;
                while self.at_symbol(',') {
                    self.advance();
                    let (option_line, option_column) = self.location();
                    let option = self.take_ident("ForEach option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "where" if filter.is_none() => filter = Some(self.parse_expression()?),
                        "sort_by" if sort_by.is_none() => {
                            sort_by = Some(self.take_path("sort field")?);
                        }
                        "sort_order" => {
                            sort_descending = match self.take_ident("sort order")?.as_str() {
                                "ascending" => false,
                                "descending" => true,
                                other => {
                                    return Err(self.error_at(
                                        option_line,
                                        option_column,
                                        format!("sort_order must be `ascending` or `descending`, got `{other}`"),
                                    ));
                                }
                            };
                        }
                        "min_item_width" | "max_columns" | "max_item_width" | "spacing" => {
                            if height.is_none() {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "grid options require `height`, `row_height`, and `overscan` first",
                                ));
                            }
                            match option.as_str() {
                                "min_item_width" => {
                                    let min_item_width =
                                        self.take_u32("minimum grid item width")?;
                                    adaptive_grid
                                        .get_or_insert(AdaptiveGridOptions {
                                            min_item_width,
                                            max_item_width: None,
                                            max_columns: 8,
                                            spacing: Expr::Literal(Value::Int(12)),
                                        })
                                        .min_item_width = min_item_width;
                                }
                                "max_columns" => {
                                    let max_columns = self.take_u32("maximum grid columns")?;
                                    adaptive_grid
                                        .get_or_insert(AdaptiveGridOptions {
                                            min_item_width: 160,
                                            max_item_width: None,
                                            max_columns,
                                            spacing: Expr::Literal(Value::Int(12)),
                                        })
                                        .max_columns = max_columns;
                                }
                                "max_item_width" => {
                                    let max_item_width =
                                        self.take_u32("maximum grid item width")?;
                                    adaptive_grid
                                        .get_or_insert(AdaptiveGridOptions {
                                            min_item_width: 160,
                                            max_item_width: None,
                                            max_columns: 8,
                                            spacing: Expr::Literal(Value::Int(12)),
                                        })
                                        .max_item_width = Some(max_item_width);
                                }
                                "spacing" => {
                                    let spacing = self.parse_expression()?;
                                    adaptive_grid
                                        .get_or_insert(AdaptiveGridOptions {
                                            min_item_width: 160,
                                            max_item_width: None,
                                            max_columns: 8,
                                            spacing: Expr::Literal(Value::Int(12)),
                                        })
                                        .spacing = spacing;
                                }
                                _ => {}
                            }
                        }
                        "height" | "row_height" | "overscan" => {
                            let target = match option.as_str() {
                                "height" => &mut height,
                                "row_height" => &mut row_height,
                                _ => &mut overscan,
                            };
                            if target.is_some() {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    format!("duplicate ForEach option `{option}`"),
                                ));
                            }
                            *target = Some(self.take_u32("ForEach window value")?);
                        }
                        "where" | "sort_by" => {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("duplicate ForEach option `{option}`"),
                            ));
                        }
                        _ => {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("unknown ForEach option `{option}`"),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let window_option_count = [height, row_height, overscan]
                    .into_iter()
                    .filter(Option::is_some)
                    .count();
                if window_option_count != 0 && window_option_count != 3 {
                    return Err(self.error_here(
                        "windowed ForEach requires `height`, `row_height`, and `overscan`",
                    ));
                }
                if let (Some(height), Some(row_height), Some(overscan)) =
                    (height, row_height, overscan)
                    && (height == 0
                        || height > 16_384
                        || row_height == 0
                        || row_height > 4096
                        || overscan > 64)
                {
                    return Err(self.error_here(
                        "ForEach height must be 1–16384, row_height 1–4096, and overscan at most 64",
                    ));
                }
                let source_id = format!("ame_foreach_{}", self.next_tree_source);
                self.next_tree_source += 1;
                let body = self.parse_widget_block()?;
                self.visible_types = previous_visible_types;
                Ok(Widget::ForEach {
                    collection,
                    item_name,
                    key_field,
                    filter,
                    sort_by,
                    sort_descending,
                    height,
                    row_height,
                    overscan,
                    adaptive_grid,
                    source_id,
                    body: Box::new(body),
                })
            }
            "Tree" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("tree row collection")?;
                let mut fields = HashMap::new();
                let mut actions = HashMap::new();
                let mut option_names = HashSet::new();
                let mut height = 360;
                let mut row_height = 28;
                let mut overscan = 3;
                while self.at_symbol(',') {
                    self.advance();
                    let (option_line, option_column) = self.location();
                    let option = self.take_ident("Tree field or action option")?;
                    if !option_names.insert(option.clone()) {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate Tree option `{option}`"),
                        ));
                    }
                    self.expect_symbol(':')?;
                    if option == "height" || option == "row_height" || option == "overscan" {
                        let value = self.take_u32("Tree layout value")?;
                        let target = match option.as_str() {
                            "height" => &mut height,
                            "row_height" => &mut row_height,
                            _ => &mut overscan,
                        };
                        *target = value;
                        continue;
                    }
                    let is_action = matches!(option.as_str(), "select_action" | "toggle_action");
                    let is_field = matches!(
                        option.as_str(),
                        "key" | "depth" | "label" | "has_children" | "expanded" | "selected"
                    );
                    if !is_action && !is_field {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("unknown Tree option `{option}`"),
                        ));
                    }
                    let value = self.take_ident("Tree field or action name")?;
                    let target = if is_action { &mut actions } else { &mut fields };
                    if target.insert(option.clone(), value).is_some() {
                        return Err(self.error_at(
                            option_line,
                            option_column,
                            format!("duplicate Tree option `{option}`"),
                        ));
                    }
                }
                self.expect_symbol(')')?;
                if height == 0 || row_height == 0 || overscan > 64 {
                    return Err(self.error_here(
                        "Tree height and row_height must be positive; overscan must be 0–64",
                    ));
                }
                let source_id = format!("ame_tree_{}", self.next_tree_source);
                self.next_tree_source += 1;
                let required = |map: &HashMap<String, String>, key: &str| {
                    map.get(key)
                        .cloned()
                        .ok_or_else(|| self.error_here(format!("Tree requires `{key}: ...`")))
                };
                Ok(Widget::Tree {
                    collection,
                    height,
                    row_height,
                    overscan,
                    source_id,
                    key_field: required(&fields, "key")?,
                    depth_field: required(&fields, "depth")?,
                    label_field: required(&fields, "label")?,
                    has_children_field: required(&fields, "has_children")?,
                    expanded_field: required(&fields, "expanded")?,
                    selected_field: required(&fields, "selected")?,
                    select_action: required(&actions, "select_action")?,
                    toggle_action: required(&actions, "toggle_action")?,
                })
            }
            "Table" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("table row collection")?;
                let mut key_field = None;
                let mut height = 480;
                let mut row_height = 34;
                let mut overscan = 4;
                let mut horizontal_scroll = None;
                let mut frozen_columns = 0usize;
                let mut sort_action = None;
                let mut sort_field = None;
                let mut sort_descending = None;
                let mut filter = None;
                let mut selected_field = None;
                let mut select_action = None;
                let mut options = HashSet::new();
                while self.at_symbol(',') {
                    self.advance();
                    let (line, column) = self.location();
                    let option = self.take_ident("Table option")?;
                    if !options.insert(option.clone()) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate Table option `{option}`"),
                        ));
                    }
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "key" => key_field = Some(self.take_ident("stable row key field")?),
                        "height" => height = self.take_u32("Table height")?,
                        "row_height" => row_height = self.take_u32("Table row height")?,
                        "overscan" => overscan = self.take_u32("Table overscan")?,
                        "horizontal_scroll" => {
                            horizontal_scroll =
                                Some(self.take_u32("Table horizontal viewport width")?)
                        }
                        "frozen_columns" => {
                            frozen_columns = self.take_u32("Table frozen column count")? as usize
                        }
                        "sort_action" => sort_action = Some(self.take_ident("Table sort action")?),
                        "sort_field" => {
                            sort_field = Some(self.take_ident("Table sort field binding")?)
                        }
                        "sort_descending" => {
                            sort_descending = Some(self.take_ident("Table sort direction binding")?)
                        }
                        "filter" => filter = Some(self.take_ident("Table filter text binding")?),
                        "selected" => {
                            selected_field = Some(self.take_ident("Table selected field")?)
                        }
                        "select_action" => {
                            select_action = Some(self.take_ident("Table selection action")?)
                        }
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown Table option `{option}`"),
                            ));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if height <= row_height || row_height == 0 || overscan > 64 {
                    return Err(self.error_here("Table height must exceed row_height; row_height must be positive and overscan 0–64"));
                }
                if horizontal_scroll.is_some_and(|width| width == 0 || width > 32768) {
                    return Err(
                        self.error_here("Table horizontal_scroll must be between 1 and 32768")
                    );
                }
                self.expect_symbol('{')?;
                let mut columns = Vec::new();
                let mut column_fields = HashSet::new();
                while !self.at_symbol('}') {
                    let (line, column) = self.location();
                    self.expect_keyword("Column")?;
                    self.expect_symbol('(')?;
                    let field = self.take_ident("Table record field")?;
                    self.expect_symbol(',')?;
                    let label = self.take_string("Table column heading")?;
                    let mut width = None;
                    if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("width")?;
                        self.expect_symbol(':')?;
                        width = Some(self.take_u32("Table column width")?);
                    }
                    self.expect_symbol(')')?;
                    if width == Some(0) || width.is_some_and(|width| width > 32768) {
                        return Err(self.error_at(
                            line,
                            column,
                            "Table column width must be between 1 and 32768",
                        ));
                    }
                    if !column_fields.insert(field.clone()) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("duplicate Table column field `{field}`"),
                        ));
                    }
                    if label.trim().is_empty() || label.chars().count() > 128 {
                        return Err(self.error_at(
                            line,
                            column,
                            "Table headings must contain 1–128 characters",
                        ));
                    }
                    columns.push(TableColumn {
                        field,
                        label,
                        width,
                    });
                    // Keep the DSL limit aligned with the public Rust table
                    // builder, while bounding per-row layout and hit-test work.
                    if columns.len() > 64 {
                        return Err(self.error_at(
                            line,
                            column,
                            "Table supports at most 64 columns",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if columns.is_empty() {
                    return Err(self.error_here("Table requires at least one Column"));
                }
                if frozen_columns > 0
                    && (horizontal_scroll.is_none() || frozen_columns >= columns.len())
                {
                    return Err(self.error_here(
                        "Table frozen_columns requires horizontal_scroll and must leave at least one scrollable column",
                    ));
                }
                let source_id = format!("ame_table_{}", self.next_tree_source);
                self.next_tree_source += 1;
                Ok(Widget::Table {
                    collection,
                    key_field: key_field
                        .ok_or_else(|| self.error_here("Table requires `key: field`"))?,
                    height,
                    row_height,
                    overscan,
                    horizontal_scroll,
                    source_id,
                    sort_action,
                    sort_field,
                    sort_descending,
                    filter,
                    selected_field,
                    select_action,
                    columns,
                    frozen_columns,
                })
            }
            "DragSource" => {
                self.expect_symbol('(')?;
                let payload = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("drag start action")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::DragSource {
                    payload,
                    action,
                    child: Box::new(child),
                })
            }
            "DropTarget" => {
                self.expect_symbol('(')?;
                let mut action = None;
                let mut accepts = Vec::new();
                let mut preview = None;

                while !self.at_symbol(')') {
                    let key = self.take_ident("drop target option (action, accepts, preview)")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "action" => {
                            action = Some(self.take_ident("drop action")?);
                        }
                        "accepts" => {
                            if self.at_symbol('[') {
                                self.advance();
                                while !self.at_symbol(']') {
                                    accepts.push(self.take_ident("accepted type")?);
                                    if self.at_symbol(',') {
                                        self.advance();
                                    } else {
                                        break;
                                    }
                                }
                                self.expect_symbol(']')?;
                            } else {
                                accepts.push(self.take_ident("accepted type")?);
                            }
                        }
                        "preview" => {
                            preview = Some(
                                self.take_ident("preview style (e.g. insertion_marker, ghost)")?,
                            );
                        }
                        other => {
                            return Err(self.error_here(
                                format!("unknown drop target option `{other}`; expected `action`, `accepts`, or `preview`"),
                            ));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                let action = action
                    .ok_or_else(|| self.error_here("DropTarget requires `action: <name>`"))?;
                let child = self.parse_widget_block()?;
                Ok(Widget::DropTarget {
                    action,
                    accepts,
                    preview,
                    child: Box::new(child),
                })
            }
            "VirtualList" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection binding")?;
                self.expect_symbol(',')?;
                let item_name = self.take_ident("item name")?;
                self.expect_symbol(',')?;
                self.expect_keyword("key")?;
                self.expect_symbol(':')?;
                let key_field = self.take_ident("stable key field")?;
                self.expect_symbol(',')?;
                self.expect_keyword("height")?;
                self.expect_symbol(':')?;
                let height = self.take_u32("virtual list height")?;
                self.expect_symbol(',')?;
                self.expect_keyword("row_height")?;
                self.expect_symbol(':')?;
                let row_height = self.take_u32("virtual row height")?;
                self.expect_symbol(',')?;
                self.expect_keyword("overscan")?;
                self.expect_symbol(':')?;
                let overscan = self.take_u32("virtual list overscan")?;
                let mut adaptive_grid = None;
                let mut variable_height: Option<Expr> = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident(
                        "virtual list option (min_item_width, max_columns, max_item_width, spacing, variable_height)",
                    )?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "variable_height" => {
                            variable_height = Some(self.parse_expression()?);
                            continue;
                        }
                        "min_item_width" => {
                            let min_item_width = self.take_u32("minimum item width")?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width,
                                    max_item_width: None,
                                    max_columns: 8,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .min_item_width = min_item_width;
                        }
                        "max_columns" => {
                            let max_columns = self.take_u32("maximum grid columns")?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width: 160,
                                    max_item_width: None,
                                    max_columns,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .max_columns = max_columns;
                        }
                        "max_item_width" => {
                            let max_item_width = self.take_u32("maximum item width")?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width: 160,
                                    max_item_width: None,
                                    max_columns: 8,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .max_item_width = Some(max_item_width);
                        }
                        "spacing" => {
                            let spacing = self.parse_expression()?;
                            adaptive_grid
                                .get_or_insert(AdaptiveGridOptions {
                                    min_item_width: 160,
                                    max_item_width: None,
                                    max_columns: 8,
                                    spacing: Expr::Literal(Value::Int(12)),
                                })
                                .spacing = spacing;
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown virtual list option `{other}`; expected min_item_width, max_columns, max_item_width, spacing, or variable_height"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                let body = self.parse_widget_block()?;
                Ok(Widget::VirtualList {
                    collection,
                    item_name,
                    key_field,
                    height,
                    row_height,
                    overscan,
                    adaptive_grid,
                    variable_height,
                    body: Box::new(body),
                })
            }
            _ if self.at_symbol('(') => {
                self.advance();
                let mut arguments = Vec::new();
                if !self.at_symbol(')') {
                    let starts_named_argument = matches!(self.current().kind, TokenKind::Ident(_))
                        && self
                            .tokens
                            .get(self.cursor + 1)
                            .is_some_and(|token| token.kind == TokenKind::Symbol(':'));
                    if !starts_named_argument {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("unknown widget or component `{kind}`"),
                        ));
                    }
                    loop {
                        let arg_name = self.take_ident("component argument name")?;
                        self.expect_symbol(':')?;
                        let expression = self.parse_expression()?;
                        arguments.push((arg_name, expression));
                        if !self.at_symbol(',') {
                            break;
                        }
                        self.advance();
                    }
                }
                self.expect_symbol(')')?;
                let children = if self.at_symbol('{') {
                    Some(Box::new(self.parse_widget_block()?))
                } else {
                    None
                };
                self.record_symbol(&kind, super::SymbolKind::Component, &symbol_token, false);
                Ok(Widget::ComponentCall {
                    name: kind,
                    arguments,
                    children,
                })
            }
            _ => Err(self.error_at(line, column, format!("unknown widget `{kind}`"))),
        }
    }

    pub(super) fn parse_widget_block(&mut self) -> Result<Widget, Diagnostic> {
        self.expect_symbol('{')?;
        let children = self.parse_widget_block_children_after_open()?;
        Ok(Widget::Stack {
            axis: StackAxis::Vertical,
            spacing: 0,
            align_items: None,
            children,
        })
    }

    pub(super) fn parse_widget_block_children(&mut self) -> Result<Vec<Widget>, Diagnostic> {
        self.expect_symbol('{')?;
        self.parse_widget_block_children_after_open()
    }

    pub(super) fn parse_widget_block_children_after_open(&mut self) -> Result<Vec<Widget>, Diagnostic> {
        let mut children = Vec::new();
        while !self.at_symbol('}') {
            children.push(self.parse_widget()?);
            if self.at_symbol(';') {
                if self.edition == super::AmeEdition::Legacy {
                    return Err(self.error_here(
                        "`;` is not a widget separator in the legacy edition; use edition 2026",
                    ));
                }
                // Edition 2026 treats a semicolon after a widget as an optional
                // separator, matching declaration and action blocks.
                self.advance();
            }
        }
        self.expect_symbol('}')?;
        Ok(children)
    }

}
