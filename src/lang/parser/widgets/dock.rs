//! Dock layout widget parsers (`DockSpace`, `DockPanel`, `DockWorkspace`).

use super::*;

impl Parser {
    pub(super) fn parse_dock_widget(&mut self, kind: &str) -> Result<Option<Widget>, Diagnostic> {
        let widget = match kind {
            "DockSpace" => {
                self.expect_symbol('(')?;
                let first = self.take_ident("dock space layout binding")?;
                let binding = if first == "layout" && self.at_symbol(':') {
                    self.advance();
                    self.take_ident("dock space layout binding")?
                } else {
                    first
                };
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
                Widget::DockSpace {
                    binding,
                    action,
                    children,
                }
            }
            "DockPanel" => {
                self.expect_symbol('(')?;
                let id = self.take_ident("dock panel id")?;
                if !layout::valid_panel_id(&id) {
                    return Err(self.error_here("DockPanel id must be 1-64 chars of [A-Za-z0-9_-]"));
                }
                self.expect_symbol(',')?;
                let title = self.take_string("dock panel title")?;
                if title.is_empty() || title.chars().count() > 128 {
                    return Err(self.error_here("DockPanel title must be 1-128 characters"));
                }
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Widget::DockPanel {
                    id,
                    title,
                    child: Box::new(child),
                }
            }
            "DockWorkspace" => Widget::DockWorkspace(Box::new(self.parse_dock_workspace()?)),
            _ => return Ok(None),
        };
        Ok(Some(widget))
    }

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
                Ok(DockNodeDecl::Pane(Box::new(DockPaneDecl {
                    id,
                    title,
                    content,
                })))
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
                    panes.push(*pane);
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
        if !layout::valid_panel_id(&id) {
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
