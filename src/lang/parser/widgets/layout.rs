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
            "DockWorkspace" => Ok(Widget::DockWorkspace(Box::new(
                self.parse_dock_workspace()?,
            ))),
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
                Ok(Widget::Misc(Box::new(WidgetMisc::SettingsSection {
                    title,
                    children,
                })))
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
                let mut items: Vec<crate::lang::BreadcrumbEntry> = Vec::new();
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
                    items.push(crate::lang::BreadcrumbEntry { label, target });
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
                Ok(Widget::Misc(Box::new(WidgetMisc::Breadcrumb {
                    action,
                    items,
                })))
            }
            "SettingsCard" => {
                self.expect_symbol('(')?;
                let title = self.take_string("settings card title")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Ok(Widget::Misc(Box::new(WidgetMisc::SettingsCard {
                    title,
                    children,
                })))
            }
            "AlignGroup" => {
                // REQ-450: `AlignGroup("settings_labels") { ... }`. The name is
                // optional so the shorthand `AlignGroup { ... }` also works.
                let mut name = String::new();
                if self.at_symbol('(') {
                    self.advance();
                    name = self.take_string("align group name")?;
                    self.expect_symbol(')')?;
                    if name.trim().is_empty() || name.chars().count() > 64 {
                        return Err(self.error_at(
                            line,
                            column,
                            "AlignGroup name must contain 1–64 characters",
                        ));
                    }
                }
                let children = self.parse_widget_block_children()?;
                if children.is_empty() {
                    return Err(self.error_at(
                        line,
                        column,
                        "AlignGroup requires at least one child",
                    ));
                }
                let _ = name; // REQ-450: name is a declaration-time hint only
                Ok(Widget::AlignGroup(children))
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
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}

impl Parser {
    // `DockWorkspace([layout: binding, action: name]) { <dock node> }` (REQ-545).
    // Dock nodes are parsed here, not in `parse_widget`, so they only appear inside a workspace.
    fn parse_dock_workspace(
        &mut self,
    ) -> Result<crate::lang::widget::DockWorkspaceDecl, Diagnostic> {
        let mut layout_binding = None;
        let mut action = "dock_changed".to_owned();
        if self.at_symbol('(') {
            self.advance();
            while !self.at_symbol(')') {
                let key = self.take_ident("DockWorkspace argument")?;
                self.expect_symbol(':')?;
                match key.as_str() {
                    "layout" => layout_binding = Some(self.take_ident("String layout binding")?),
                    "action" => action = self.take_ident("dock change action")?,
                    other => {
                        return Err(self.error_here(format!(
                            "unknown DockWorkspace argument `{other}`; expected layout or action"
                        )));
                    }
                }
                self.dock_arg_separator("DockWorkspace")?;
            }
            self.expect_symbol(')')?;
        }
        self.expect_symbol('{')?;
        let root = self.parse_dock_node()?;
        self.expect_symbol('}')?;
        Ok(crate::lang::widget::DockWorkspaceDecl {
            layout_binding,
            action,
            root,
        })
    }

    fn parse_dock_node(&mut self) -> Result<crate::lang::widget::DockNodeDecl, Diagnostic> {
        let kind = self.take_ident("DockSplit, DockTabs, or DockPane")?;
        self.parse_dock_node_after_kind(&kind)
    }

    fn parse_dock_node_after_kind(
        &mut self,
        kind: &str,
    ) -> Result<crate::lang::widget::DockNodeDecl, Diagnostic> {
        use crate::lang::widget::{DockNodeDecl, DockPaneDecl};
        match kind {
            "DockPane" => {
                self.expect_symbol('(')?;
                let id = self.take_dock_id("dock pane id")?;
                self.expect_symbol(',')?;
                let title = self.take_string("dock pane title")?;
                if title.is_empty() || title.chars().count() > 128 {
                    return Err(self.error_here("dock pane title must be 1-128 characters"));
                }
                self.expect_symbol(')')?;
                let content = self.parse_widget_block()?;
                Ok(DockNodeDecl::Pane(DockPaneDecl { id, title, content }))
            }
            "DockTabs" => {
                let mut id = None;
                let mut active = None;
                self.expect_symbol('(')?;
                while !self.at_symbol(')') {
                    let key = self.take_ident("DockTabs argument")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "id" => id = Some(self.take_dock_id("dock tab group id")?),
                        "active" => active = Some(self.parse_expression()?),
                        other => {
                            return Err(self.error_here(format!(
                                "unknown DockTabs argument `{other}`; expected id or active"
                            )));
                        }
                    }
                    self.dock_arg_separator("DockTabs")?;
                }
                self.expect_symbol(')')?;
                let id = id.ok_or_else(|| self.error_here("DockTabs requires `id`"))?;
                let active = active.ok_or_else(|| self.error_here("DockTabs requires `active`"))?;
                self.expect_symbol('{')?;
                let mut panes = Vec::new();
                while !self.at_symbol('}') {
                    let child = self.take_ident("DockPane")?;
                    if child != "DockPane" {
                        return Err(self.error_here("DockTabs only accepts DockPane children"));
                    }
                    let DockNodeDecl::Pane(pane) = self.parse_dock_node_after_kind(&child)? else {
                        return Err(self.error_here("expected DockPane"));
                    };
                    panes.push(pane);
                }
                self.expect_symbol('}')?;
                if panes.is_empty() {
                    return Err(self.error_here("DockTabs requires at least one DockPane"));
                }
                Ok(DockNodeDecl::Tabs { id, active, panes })
            }
            "DockSplit" => {
                let mut id = None;
                let mut axis = None;
                let mut ratio = None;
                self.expect_symbol('(')?;
                while !self.at_symbol(')') {
                    let key = self.take_ident("DockSplit argument")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "id" => id = Some(self.take_dock_id("dock split id")?),
                        "axis" => {
                            let name = self.take_ident("dock split axis")?;
                            axis = Some(match name.as_str() {
                                "Horizontal" | "horizontal" => StackAxis::Horizontal,
                                "Vertical" | "vertical" => StackAxis::Vertical,
                                _ => {
                                    return Err(self.error_here(
                                        "dock split axis must be horizontal or vertical",
                                    ));
                                }
                            });
                        }
                        "ratio" => ratio = Some(self.parse_expression()?),
                        other => {
                            return Err(self.error_here(format!(
                                "unknown DockSplit argument `{other}`; expected id, axis, or ratio"
                            )));
                        }
                    }
                    self.dock_arg_separator("DockSplit")?;
                }
                self.expect_symbol(')')?;
                let id = id.ok_or_else(|| self.error_here("DockSplit requires `id`"))?;
                let axis = axis.ok_or_else(|| self.error_here("DockSplit requires `axis`"))?;
                let ratio = ratio.ok_or_else(|| self.error_here("DockSplit requires `ratio`"))?;
                self.expect_symbol('{')?;
                let first = Box::new(self.parse_dock_node()?);
                let second = Box::new(self.parse_dock_node()?);
                self.expect_symbol('}')?;
                Ok(DockNodeDecl::Split {
                    id,
                    axis,
                    ratio,
                    first,
                    second,
                })
            }
            other => Err(self.error_here(format!(
                "expected DockSplit, DockTabs, or DockPane; got `{other}`"
            ))),
        }
    }

    fn take_dock_id(&mut self, label: &str) -> Result<String, Diagnostic> {
        let (line, column) = self.location();
        let id = match self.current().kind.clone() {
            TokenKind::String(value) | TokenKind::Ident(value) => {
                self.advance();
                value
            }
            _ => return Err(self.error_here(format!("expected {label}"))),
        };
        if !valid_panel_id(&id) {
            return Err(self.error_at(
                line,
                column,
                format!("{label} must be 1-64 chars of [A-Za-z0-9_-]"),
            ));
        }
        Ok(id)
    }

    fn dock_arg_separator(&mut self, widget: &str) -> Result<(), Diagnostic> {
        if self.at_symbol(',') {
            self.advance();
        } else if !self.at_symbol(')') {
            return Err(self.error_here(format!("expected `,` or `)` after {widget} argument")));
        }
        Ok(())
    }
}
