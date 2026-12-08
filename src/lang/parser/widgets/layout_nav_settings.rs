//! Navigation, breadcrumb, settings, and align-group widget parsers.

use super::*;

impl Parser {
    pub(super) fn parse_nav_or_settings_widget(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
    ) -> Result<Option<Widget>, Diagnostic> {
        let widget = match kind {
            "SettingsSection" => {
                self.expect_symbol('(')?;
                let title = self.take_string("settings section title")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Widget::Misc(Box::new(WidgetMisc::SettingsSection { title, children }))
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
                Widget::NavigationItem {
                    label,
                    width,
                    selected_expr: selected,
                    group,
                    key,
                    action,
                    compact_expr: compact.map(|b| *b),
                    child: Box::new(child),
                }
            }
            "Breadcrumb" => {
                self.expect_symbol('(')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("breadcrumb navigation action")?;
                if action.is_empty() {
                    return Err(
                        self.error_here("Breadcrumb action must be a non-empty action name"),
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
                Widget::Misc(Box::new(WidgetMisc::Breadcrumb { action, items }))
            }
            "SettingsCard" => {
                self.expect_symbol('(')?;
                let title = self.take_string("settings card title")?;
                self.expect_symbol(')')?;
                let children = self.parse_widget_block_children()?;
                Widget::Misc(Box::new(WidgetMisc::SettingsCard { title, children }))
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
                Widget::AlignGroup(children)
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
                Widget::SettingsRow {
                    label,
                    label_width,
                    children,
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(widget))
    }
}
