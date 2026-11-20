//! layout widget parser.

use super::*;

fn valid_panel_id(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

impl Parser {
    pub(super) fn parse_layout_widget(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
        __symbol_token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        if let Some(widget) = self.parse_layout_widget_tail(kind, line, column, __symbol_token)? {
            return Ok(Some(widget));
        }

        let widget = match kind {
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
            "DockSpace" => {
                self.expect_symbol('(')?;
                self.expect_keyword("layout")?;
                self.expect_symbol(':')?;
                let binding = self.take_ident("dock space layout binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("dock space action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                if children.is_empty() {
                    return Err(self.error_here("DockSpace must contain at least one DockPanel"));
                }
                Ok(Widget::DockSpace {
                    binding,
                    action,
                    children,
                })
            }
            "DockPanel" => {
                self.expect_symbol('(')?;
                let id = self.take_ident("dock panel id")?;
                if !valid_panel_id(&id) {
                    return Err(self.error_here("DockPanel id must be 1-64 chars of [A-Za-z0-9_-]"));
                }
                self.expect_symbol(',')?;
                let title = self.take_string("dock panel title")?;
                if title.is_empty() || title.chars().count() > 128 {
                    return Err(self.error_here("DockPanel title must be 1-128 characters"));
                }
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::DockPanel {
                    id,
                    title,
                    child: Box::new(child),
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
            "Ledger" => {
                self.expect_symbol('(')?;
                let title = self.take_string("Ledger title")?;
                if title.is_empty() {
                    return Err(self.error_here("Ledger title cannot be empty"));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("kind")?;
                self.expect_symbol(':')?;
                let kind_ident = self.take_ident("Ledger kind")?;
                let kind = match kind_ident.as_str() {
                    "backup" => crate::view::LedgerKind::Backup,
                    "saved_search" => crate::view::LedgerKind::SavedSearch,
                    other => {
                        return Err(self.error_here(format!(
                            "unknown Ledger kind `{other}`; use `backup` or `saved_search`"
                        )));
                    }
                };
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::Ledger {
                    kind,
                    title,
                    children,
                })
            }
            "SettingsSection" => {
                self.expect_symbol('(')?;
                let title = self.take_string("settings section title")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::SettingsSection { title, children })
            }
            "NavigationItem" => {
                self.expect_symbol('(')?;
                let label = self.take_string("navigation item label")?;
                if label.chars().count() == 0 || label.chars().count() > 128 {
                    return Err(self.error_here("NavigationItem label must be 1-128 characters"));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("width")?;
                self.expect_symbol(':')?;
                let width = self.take_u32("navigation item width")?;
                if width == 0 {
                    return Err(self.error_here(
                        "NavigationItem width must be a positive logical-pixel width",
                    ));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("selected")?;
                self.expect_symbol(':')?;
                let selected = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("group")?;
                self.expect_symbol(':')?;
                let group = self.take_string("navigation item group")?;
                if group.chars().count() == 0 || group.chars().count() > 128 {
                    return Err(self.error_here("NavigationItem group must be 1-128 characters"));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("key")?;
                self.expect_symbol(':')?;
                let key = self.take_string("navigation item key")?;
                if key.chars().count() == 0 || key.chars().count() > 1024 {
                    return Err(self.error_here("NavigationItem key must be 1-1024 characters"));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("navigation item action")?;
                let compact = if matches!(self.current().kind, TokenKind::Symbol(',')) {
                    self.advance();
                    self.expect_keyword("compact")?;
                    self.expect_symbol(':')?;
                    Some(Box::new(self.parse_expression()?))
                } else {
                    None
                };
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                if children.len() != 1 {
                    return Err(self.error_here(
                        "NavigationItem takes a single icon child; wrap siblings in a ZStack explicitly",
                    ));
                }
                let child = children.into_iter().next().expect("one child");
                Ok(Widget::NavigationItem {
                    label,
                    width,
                    selected_expr: selected,
                    group,
                    key,
                    action,
                    compact_expr: compact.map(|b| *b),
                    child: Box::new(child),
                })
            }
            "Breadcrumb" => {
                self.expect_symbol('(')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("breadcrumb navigation action")?;
                if action.is_empty() {
                    return Err(
                        self.error_here("Breadcrumb action must be a non-empty action name")
                    );
                }
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut items: Vec<crate::lang::widget::BreadcrumbEntry> = Vec::new();
                while !self.at_symbol('}') {
                    let (item_line, item_column) = self.location();
                    self.expect_keyword("Item")?;
                    self.expect_symbol('(')?;
                    let label = self.take_string("breadcrumb item label")?;
                    if label.chars().count() == 0 || label.chars().count() > 128 {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            "Breadcrumb item label must be 1-128 characters",
                        ));
                    }
                    let mut target = None;
                    if self.at_symbol(',') {
                        self.advance();
                        self.expect_keyword("target")?;
                        self.expect_symbol(':')?;
                        let value = self.take_string("breadcrumb item target")?;
                        if value.trim().is_empty() {
                            return Err(self.error_at(
                                item_line,
                                item_column,
                                "Breadcrumb item target cannot be empty",
                            ));
                        }
                        target = Some(value);
                    }
                    self.expect_symbol(')')?;
                    items.push(crate::lang::widget::BreadcrumbEntry { label, target });
                    if items.len() > 32 {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            "Breadcrumbs support at most 32 items",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if items.is_empty() {
                    return Err(self.error_here("Breadcrumb requires at least one Item"));
                }
                for entry in &items[..items.len() - 1] {
                    if entry.target.is_none() {
                        return Err(self.error_here(
                            "every Breadcrumb item except the last must declare `target:`",
                        ));
                    }
                }
                Ok(Widget::Breadcrumb { action, items })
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
                // Static panels must not opt the entire surface into hover/glow behavior;
                // `.ame` `Surface` is the documented non-interactive container marker (REQ-376).
                let is_surface = kind == "Surface";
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
                if is_surface {
                    // Static surface default: explicit hover cues are skipped entirely
                    // (the shell layer skips the whole hover/focus halo when both are 0).
                    let hover_strength = hover_strength.or(Some(0.0));
                    let hover_elevation = hover_elevation.or(Some(0.0));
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
                } else if padding.is_some()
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
            "HitArea" => {
                self.expect_symbol('(')?;
                let name = self.take_string("HitArea accessible name")?;
                if name.is_empty() {
                    return Err(self.error_here("HitArea accessible name cannot be empty"));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action_id = self.take_ident("HitArea action name")?;
                if action_id.is_empty() {
                    return Err(self.error_here("HitArea action must be a non-empty action name"));
                }
                let mut role = crate::view::AccessibilityRole::Button;
                while self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("role")?;
                    self.expect_symbol(':')?;
                    let role_ident = self.take_ident("HitArea role")?;
                    role = match role_ident.as_str() {
                        "group" => crate::view::AccessibilityRole::Group,
                        "heading" => crate::view::AccessibilityRole::Heading,
                        "button" => crate::view::AccessibilityRole::Button,
                        "checkbox" => crate::view::AccessibilityRole::Checkbox,
                        "textfield" => crate::view::AccessibilityRole::TextField,
                        "textarea" => crate::view::AccessibilityRole::TextArea,
                        "slider" => crate::view::AccessibilityRole::Slider,
                        "select" => crate::view::AccessibilityRole::Select,
                        "image" => crate::view::AccessibilityRole::Image,
                        "status" => crate::view::AccessibilityRole::Status,
                        other => {
                            return Err(self.error_here(format!(
                                "unknown HitArea role `{other}`; use group, heading, button, checkbox, textfield, textarea, slider, select, image, or status"
                            )));
                        }
                    };
                }
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::AccessibleHitArea {
                    role,
                    name,
                    action_id,
                    child: Box::new(child),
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
            "AnimatedVisibility" => {
                let child = self.parse_widget_block()?;
                Ok(Widget::AnimatedVisibility {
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
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
