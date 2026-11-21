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
        if kind == "MenuBarMenu" || kind == "MenuBarItem" {
            return Err(self.error_at(
                line,
                column,
                format!("`{kind}` is only valid inside a `MenuBar` block"),
            ));
        }
        Ok(None)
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
