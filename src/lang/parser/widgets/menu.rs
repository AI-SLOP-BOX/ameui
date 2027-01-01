//! MenuBar widget parsing (REQ-469).

use super::*;

impl Parser {
    pub(super) fn parse_menu_widget(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
        _symbol_token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        if kind == "MenuBar" {
            return Ok(Some(Widget::MenuBar {
                menus: self.parse_menu_bar_menus()?,
            }));
        }
        if kind == "PieMenu" {
            return Ok(Some(self.parse_pie_menu()?));
        }
        if kind == "MenuBarMenu" || kind == "MenuBarItem" {
            return Err(self.error_at(
                line,
                column,
                format!("`{kind}` is only valid inside a `MenuBar` block"),
            ));
        }
        Ok(None)
    }

    /// Parses `PieMenu(items: ["A", "B"], action: picked)` with optional
    /// `radius` and `cancel_threshold` in logical pixels.
    fn parse_pie_menu(&mut self) -> Result<Widget, Diagnostic> {
        self.expect_symbol('(')?;
        let mut items: Option<Vec<String>> = None;
        let mut action: Option<String> = None;
        let mut radius = 96.0_f64;
        let mut cancel_threshold = 12.0_f64;
        while !self.at_symbol(')') {
            let key = self.take_ident("PieMenu option")?;
            self.expect_symbol(':')?;
            match key.as_str() {
                "items" => {
                    self.expect_symbol('[')?;
                    let mut labels = Vec::new();
                    while !self.at_symbol(']') {
                        let label = self.take_string("pie menu item label")?;
                        if label.trim().is_empty() || label.chars().count() > 64 {
                            return Err(self.error_here(
                                "PieMenu item labels must contain 1-64 characters",
                            ));
                        }
                        labels.push(label);
                        if self.at_symbol(',') {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_symbol(']')?;
                    if labels.is_empty() || labels.len() > 16 {
                        return Err(self.error_here(
                            "PieMenu requires between 1 and 16 items",
                        ));
                    }
                    if items.replace(labels).is_some() {
                        return Err(self.error_here("duplicate PieMenu option `items`"));
                    }
                }
                "action" => {
                    let value = self.take_ident("pie menu action")?;
                    if action.replace(value).is_some() {
                        return Err(self.error_here("duplicate PieMenu option `action`"));
                    }
                }
                "radius" => {
                    radius = self.take_f64("pie menu radius")?;
                    if !radius.is_finite() || radius <= 0.0 || radius > 1024.0 {
                        return Err(self.error_here("PieMenu radius must be in (0, 1024]"));
                    }
                }
                "cancel_threshold" => {
                    cancel_threshold = self.take_f64("pie menu cancel threshold")?;
                    if !cancel_threshold.is_finite() || cancel_threshold < 0.0 {
                        return Err(self.error_here(
                            "PieMenu cancel_threshold must be finite and >= 0",
                        ));
                    }
                }
                other => {
                    return Err(self.error_here(format!(
                        "unknown PieMenu option `{other}` (expected items, action, radius, cancel_threshold)"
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
        let items = items.ok_or_else(|| self.error_here("PieMenu requires `items`"))?;
        let action = action.ok_or_else(|| self.error_here("PieMenu requires `action`"))?;
        if cancel_threshold > radius {
            return Err(self.error_here("PieMenu cancel_threshold must not exceed radius"));
        }
        Ok(Widget::PieMenu {
            items,
            action,
            radius,
            cancel_threshold,
        })
    }

    /// Reads `MenuBar { MenuBarMenu("File") { MenuBarItem("New", action: new) } }`.
    /// Nested menus/items are parsed here rather than through `parse_widget` so
    /// they cannot appear as stand-alone widgets in any other position.
    fn parse_menu_bar_menus(&mut self) -> Result<MenuBarSpec, Diagnostic> {
        if self.at_symbol('(') {
            return Err(self.error_here("MenuBar takes no arguments; use `MenuBar { ... }`"));
        }
        self.expect_symbol('{')?;
        let mut menus: MenuBarSpec = Vec::new();
        let mut actions = std::collections::HashSet::new();
        while !self.at_symbol('}') {
            let (menu_line, menu_column) = self.location();
            self.expect_keyword("MenuBarMenu")?;
            self.expect_symbol('(')?;
            let label = self.take_string("menu label")?;
            if label.trim().is_empty() || label.chars().count() > 256 {
                return Err(self.error_at(
                    menu_line,
                    menu_column,
                    "menu labels must contain 1–256 characters",
                ));
            }
            self.expect_symbol(')')?;
            self.expect_symbol('{')?;
            let mut items = Vec::new();
            while !self.at_symbol('}') {
                let (item_line, item_column) = self.location();
                self.expect_keyword("MenuBarItem")?;
                self.expect_symbol('(')?;
                let item_label = self.take_string("menu item label")?;
                if item_label.trim().is_empty() || item_label.chars().count() > 256 {
                    return Err(self.error_at(
                        item_line,
                        item_column,
                        "menu item labels must contain 1–256 characters",
                    ));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("menu item action")?;
                self.expect_symbol(')')?;
                if !actions.insert(action.clone()) {
                    return Err(self.error_at(
                        item_line,
                        item_column,
                        format!("duplicate menu item action `{action}`"),
                    ));
                }
                items.push((item_label, action));
                if items.len() > 64 {
                    return Err(self.error_at(
                        item_line,
                        item_column,
                        "menus support at most 64 items",
                    ));
                }
            }
            self.expect_symbol('}')?;
            if items.is_empty() {
                return Err(self.error_at(
                    menu_line,
                    menu_column,
                    "MenuBarMenu requires at least one MenuBarItem",
                ));
            }
            menus.push((label, items));
            if menus.len() > 16 {
                return Err(self.error_at(
                    menu_line,
                    menu_column,
                    "MenuBar supports at most 16 menus",
                ));
            }
        }
        self.expect_symbol('}')?;
        if menus.is_empty() {
            return Err(self.error_here("MenuBar requires at least one MenuBarMenu"));
        }
        Ok(menus)
    }
}
