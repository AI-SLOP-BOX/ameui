//! layout widget parser.

use super::*;

pub(super) fn valid_panel_id(name: &str) -> bool {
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
        if let Some(widget) = self.parse_dock_widget(kind)? {
            return Ok(Some(widget));
        }
        if let Some(widget) = self.parse_nav_or_settings_widget(kind, line, column)? {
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
            "NativeSurface" => {
                self.expect_symbol('(')?;
                let surface_id = self.take_string("native surface slot ID")?;
                self.expect_symbol(')')?;
                if surface_id.trim().is_empty() || surface_id.chars().count() > 128 {
                    return Err(self.error_at(
                        line,
                        column,
                        "native surface ID must contain 1–128 characters",
                    ));
                }
                Ok(Widget::NativeSurface(surface_id))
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
            "AutoHide" => {
                let children = self.parse_widget_block_children()?;
                if children.len() != 1 {
                    return Err(self.error_here("AutoHide requires exactly one child widget"));
                }
                let Some(child) = children.into_iter().next() else {
                    return Err(self.error_here("AutoHide requires exactly one child widget"));
                };
                Ok(Widget::AutoHide {
                    child: Box::new(child),
                })
            }
            "DeckSwitcher" => {
                self.expect_symbol('(')?;
                let mut config = crate::deck_switcher::DeckConfig::default();
                let mut header = false;
                let mut dots = false;
                let mut dismiss_action = None;
                let mut change_action = None;
                while !self.at_symbol(')') {
                    let key = self.take_ident("DeckSwitcher option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "card_width" => {
                            config.card_width = self.take_u32("DeckSwitcher card_width")? as f32
                        }
                        "card_height" => {
                            config.card_height = self.take_u32("DeckSwitcher card_height")? as f32
                        }
                        "spacing" => {
                            config.stack_offset = self.take_u32("DeckSwitcher spacing")? as f32
                        }
                        "scale_step" => {
                            config.side_scale_step =
                                self.take_f64("DeckSwitcher scale_step")? as f32
                        }
                        "dim" => config.side_dim = self.take_f64("DeckSwitcher dim")? as f32,
                        "axis_lock" => {
                            config.axis_lock_threshold =
                                self.take_f64("DeckSwitcher axis_lock")? as f32
                        }
                        "dismiss_distance" => {
                            config.dismiss_distance =
                                self.take_f64("DeckSwitcher dismiss_distance")? as f32
                        }
                        "dismiss_velocity" => {
                            config.dismiss_velocity =
                                self.take_f64("DeckSwitcher dismiss_velocity")? as f32
                        }
                        "header" => header = self.take_bool("DeckSwitcher header")?,
                        "dots" | "page_dots" => dots = self.take_bool("DeckSwitcher dots")?,
                        "dismiss_action" => {
                            dismiss_action = Some(self.take_ident("DeckSwitcher dismiss_action")?)
                        }
                        "change_action" => {
                            change_action = Some(self.take_ident("DeckSwitcher change_action")?)
                        }
                        other => {
                            return Err(
                                self.error_here(format!("unknown DeckSwitcher option `{other}`"))
                            );
                        }
                    }
                    if self.at_symbol(',') {
                        self.expect_symbol(',')?;
                    } else if !self.at_symbol(')') {
                        return Err(
                            self.error_here("expected `,` or `)` after DeckSwitcher option")
                        );
                    }
                }
                self.expect_symbol(')')?;
                if !(1.0..=4096.0).contains(&config.card_width)
                    || !(1.0..=4096.0).contains(&config.card_height)
                {
                    return Err(
                        self.error_here("DeckSwitcher card size must be between 1 and 4096")
                    );
                }
                if !config.side_scale_step.is_finite()
                    || !(0.0..=1.0).contains(&config.side_scale_step)
                    || !config.side_dim.is_finite()
                    || !(0.0..=1.0).contains(&config.side_dim)
                    || !config.axis_lock_threshold.is_finite()
                    || config.axis_lock_threshold < 0.0
                {
                    return Err(self.error_here(
                        "DeckSwitcher scale_step, dim, and axis_lock must be finite in range",
                    ));
                }
                let children = self.parse_widget_block_children()?;
                if children.is_empty() {
                    return Err(self.error_here("DeckSwitcher requires at least one card"));
                }
                Ok(Widget::DeckSwitcher {
                    config,
                    header,
                    dots,
                    dismiss_action,
                    change_action,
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
            "NamedGrid" => {
                self.expect_symbol('(')?;
                let mut rows: Option<Vec<(String, f64)>> = None;
                let mut columns: Option<Vec<(String, f64)>> = None;
                let mut areas: Option<Vec<crate::lang::widget_misc::NamedGridAreaSpec>> = None;
                let mut spacing: Option<u32> = None;
                while !self.at_symbol(')') {
                    let property = self.take_ident("NamedGrid option")?;
                    self.expect_symbol(':')?;
                    match property.as_str() {
                        "rows" => {
                            if rows.is_some() {
                                return Err(self.error_here("duplicate `rows` in NamedGrid"));
                            }
                            self.expect_symbol('[')?;
                            let mut parsed = Vec::new();
                            while !self.at_symbol(']') {
                                self.expect_symbol('(')?;
                                let name = self.take_string("row track name")?;
                                self.expect_symbol(',')?;
                                let weight = self.take_f64("row track weight")?;
                                self.expect_symbol(')')?;
                                parsed.push((name, weight));
                                if self.at_symbol(',') {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                            self.expect_symbol(']')?;
                            rows = Some(parsed);
                        }
                        "columns" => {
                            if columns.is_some() {
                                return Err(self.error_here("duplicate `columns` in NamedGrid"));
                            }
                            self.expect_symbol('[')?;
                            let mut parsed = Vec::new();
                            while !self.at_symbol(']') {
                                self.expect_symbol('(')?;
                                let name = self.take_string("column track name")?;
                                self.expect_symbol(',')?;
                                let weight = self.take_f64("column track weight")?;
                                self.expect_symbol(')')?;
                                parsed.push((name, weight));
                                if self.at_symbol(',') {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                            self.expect_symbol(']')?;
                            columns = Some(parsed);
                        }
                        "areas" => {
                            if areas.is_some() {
                                return Err(self.error_here("duplicate `areas` in NamedGrid"));
                            }
                            self.expect_symbol('[')?;
                            let mut parsed = Vec::new();
                            while !self.at_symbol(']') {
                                self.expect_symbol('(')?;
                                let name = self.take_string("grid area name")?;
                                self.expect_symbol(',')?;
                                let row_start = self.take_string("area start row track")?;
                                self.expect_symbol(',')?;
                                let row_end = self.take_string("area end row track")?;
                                self.expect_symbol(',')?;
                                let col_start = self.take_string("area start column track")?;
                                self.expect_symbol(',')?;
                                let col_end = self.take_string("area end column track")?;
                                self.expect_symbol(')')?;
                                parsed.push(crate::lang::widget_misc::NamedGridAreaSpec {
                                    name,
                                    row_start,
                                    row_end,
                                    col_start,
                                    col_end,
                                });
                                if self.at_symbol(',') {
                                    self.advance();
                                } else {
                                    break;
                                }
                            }
                            self.expect_symbol(']')?;
                            areas = Some(parsed);
                        }
                        "spacing" => {
                            if spacing.is_some() {
                                return Err(self.error_here("duplicate `spacing` in NamedGrid"));
                            }
                            spacing = Some(self.take_u32("NamedGrid spacing")?);
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown NamedGrid option `{other}`; expected `rows`, `columns`, `areas`, or `spacing`"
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
                let rows = rows.ok_or_else(|| self.error_here("NamedGrid requires `rows`"))?;
                let columns =
                    columns.ok_or_else(|| self.error_here("NamedGrid requires `columns`"))?;
                let areas = areas.ok_or_else(|| self.error_here("NamedGrid requires `areas`"))?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::Misc(Box::new(crate::lang::WidgetMisc::NamedGrid {
                    rows,
                    columns,
                    areas,
                    spacing: spacing.unwrap_or(0),
                    children,
                })))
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
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
