use super::*;

impl WidgetRenderer {
    pub fn open_context_menu_at(&mut self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() {
            self.close_context_menu();
            return false;
        }
        let target = self
            .context_menu_bounds
            .iter()
            .rev()
            .find(|bounds| contains_context_menu_target(bounds, x, y))
            .cloned();
        let Some(target) = target else {
            self.close_context_menu();
            return false;
        };
        self.open_select = None;
        let items = target.items;
        let selected = items
            .iter()
            .position(|item| !item.disabled && !item.separator)
            .unwrap_or(0);
        self.open_context_menu = Some(OpenContextMenu {
            identity: target.identity,
            target_id: target.id,
            height: items.len() as f32 * 32.0 + 12.0,
            items,
            parent_stack: Vec::new(),
            anchor_x: x as f32,
            anchor_y: y as f32,
            x: x as f32,
            y: y as f32,
            width: 220.0,
            selected,
            start_index: 0,
        });
        self.invalidate_paint_cache();
        true
    }

    /// Opens a dynamic context menu at `(x, y)` with caller-provided items (#115).
    pub fn open_dynamic_context_menu_at(
        &mut self,
        target_id: ViewId,
        x: f64,
        y: f64,
        items: Vec<crate::view::ContextMenuItem>,
    ) -> bool {
        if !x.is_finite() || !y.is_finite() || items.is_empty() {
            return false;
        }
        self.open_select = None;
        let selected = items
            .iter()
            .position(|item| !item.disabled && !item.separator)
            .unwrap_or(0);
        self.open_context_menu = Some(OpenContextMenu {
            identity: crate::view::NodePath {
                segments: Vec::new(),
            },
            target_id,
            height: items.len() as f32 * 32.0 + 12.0,
            items,
            parent_stack: Vec::new(),
            anchor_x: x as f32,
            anchor_y: y as f32,
            x: x as f32,
            y: y as f32,
            width: 220.0,
            selected,
            start_index: 0,
        });
        self.invalidate_paint_cache();
        true
    }

    /// Opens a `MenuBar` dropdown when a `Button` with empty `action_id` inside a
    /// `ContextMenu` wrapper is left-clicked (#114).
    pub fn open_menubar_context_menu_at(&mut self, x: f64, y: f64) -> bool {
        let on_empty_button = self.button_bounds.iter().rev().any(|b| {
            b.action_id.as_deref().is_none_or(str::is_empty) && !b.disabled && contains(b, x, y)
        });
        if on_empty_button {
            self.open_context_menu_at(x, y)
        } else {
            false
        }
    }

    pub fn context_menu_open(&self) -> bool {
        self.open_context_menu.is_some()
    }

    pub fn move_context_menu_selection(&mut self, direction: i32) -> bool {
        let Some(open) = &mut self.open_context_menu else {
            return false;
        };
        let count = open.items.len();
        for _ in 0..count {
            open.selected = if direction < 0 {
                open.selected
                    .checked_sub(1)
                    .unwrap_or(count.saturating_sub(1))
            } else {
                (open.selected + 1) % count.max(1)
            };
            if open
                .items
                .get(open.selected)
                .is_some_and(|item| !item.disabled && !item.separator)
            {
                open.start_index = open.selected.saturating_sub(11).min(open.start_index);
                if open.selected >= open.start_index + 12 {
                    open.start_index = open.selected + 1 - 12;
                }
                self.invalidate_paint_cache();
                return true;
            }
        }
        false
    }

    pub fn move_context_menu_edge(&mut self, first: bool) -> bool {
        let Some(open) = &mut self.open_context_menu else {
            return false;
        };
        let target = if first {
            open.items
                .iter()
                .position(|item| !item.disabled && !item.separator)
        } else {
            open.items
                .iter()
                .rposition(|item| !item.disabled && !item.separator)
        };
        let Some(idx) = target else {
            return false;
        };
        open.selected = idx;
        open.start_index = open.selected.saturating_sub(11).min(open.start_index);
        if open.selected >= open.start_index + 12 {
            open.start_index = open.selected + 1 - 12;
        }
        self.invalidate_paint_cache();
        true
    }

    pub fn jump_context_menu_by_prefix(&mut self, prefix: &str) -> bool {
        let needle = prefix.trim().to_lowercase();
        if needle.is_empty() {
            return false;
        }
        let Some(open) = &mut self.open_context_menu else {
            return false;
        };
        let count = open.items.len();
        for offset in 1..=count {
            let idx = (open.selected + offset) % count.max(1);
            if let Some(item) = open.items.get(idx)
                && !item.disabled
                && !item.separator
                && item.label.to_lowercase().starts_with(&needle)
            {
                open.selected = idx;
                open.start_index = open.selected.saturating_sub(11).min(open.start_index);
                if open.selected >= open.start_index + 12 {
                    open.start_index = open.selected + 1 - 12;
                }
                self.invalidate_paint_cache();
                return true;
            }
        }
        false
    }

    pub fn activate_context_menu_selection(&mut self) -> Option<(ViewId, String)> {
        let mut open = self.open_context_menu.take()?;
        if let Some(item) = open.items.get(open.selected).cloned()
            && !item.disabled
            && !item.separator
        {
            if !item.submenu.is_empty() {
                let parent_items = std::mem::replace(&mut open.items, item.submenu);
                open.parent_stack.push(ContextMenuFrame {
                    items: parent_items,
                    height: open.height,
                    selected: open.selected,
                    start_index: open.start_index,
                });
                open.height = (open.items.len().min(12) as f32 * 32.0) + 12.0;
                open.selected = open
                    .items
                    .iter()
                    .position(|i| !i.disabled && !i.separator)
                    .unwrap_or(0);
                open.start_index = 0;
                self.open_context_menu = Some(open);
                self.invalidate_paint_cache();
                return None;
            }
            self.invalidate_paint_cache();
            return Some((open.target_id, item.action_id));
        }
        self.invalidate_paint_cache();
        None
    }

    pub fn enter_context_menu_submenu(&mut self) -> bool {
        let Some(open) = &mut self.open_context_menu else {
            return false;
        };
        let Some(submenu) = open
            .items
            .get(open.selected)
            .filter(|item| !item.disabled && !item.separator && !item.submenu.is_empty())
            .map(|item| item.submenu.clone())
        else {
            return false;
        };
        let parent_items = std::mem::replace(&mut open.items, submenu);
        open.parent_stack.push(ContextMenuFrame {
            items: parent_items,
            height: open.height,
            selected: open.selected,
            start_index: open.start_index,
        });
        open.height = (open.items.len().min(12) as f32 * 32.0) + 12.0;
        open.selected = open
            .items
            .iter()
            .position(|i| !i.disabled && !i.separator)
            .unwrap_or(0);
        open.start_index = 0;
        self.invalidate_paint_cache();
        true
    }

    pub fn pop_context_menu_submenu(&mut self) -> bool {
        let Some(open) = &mut self.open_context_menu else {
            return false;
        };
        let Some(parent) = open.parent_stack.pop() else {
            return false;
        };
        open.items = parent.items;
        open.height = parent.height;
        open.selected = parent.selected;
        open.start_index = parent.start_index;
        self.invalidate_paint_cache();
        true
    }

    pub fn close_or_pop_context_menu(&mut self) -> bool {
        if self.pop_context_menu_submenu() {
            return true;
        }
        self.close_context_menu()
    }

    pub fn close_context_menu(&mut self) -> bool {
        let closed = self.open_context_menu.take().is_some();
        if closed {
            self.invalidate_paint_cache();
        }
        closed
    }

    /// Returns whether the open menu consumed the pointer, plus an optional
    /// selected action. Outside clicks dismiss the menu and are consumed.
    pub fn activate_context_menu_at(&mut self, x: f64, y: f64) -> (bool, Option<(ViewId, String)>) {
        let Some(open) = self.open_context_menu.clone() else {
            return (false, None);
        };
        let inside = x >= f64::from(open.x)
            && x < f64::from(open.x + open.width)
            && y >= f64::from(open.y)
            && y < f64::from(open.y + open.height);
        if !inside {
            self.close_context_menu();
            return (true, None);
        }
        if y < f64::from(open.y + 6.0) || y >= f64::from(open.y + open.height - 6.0) {
            return (true, None);
        }
        let index = open.start_index + ((y as f32 - open.y - 6.0) / 32.0).floor() as usize;
        if let Some(item) = open.items.get(index).cloned()
            && !item.disabled
            && !item.separator
        {
            if !item.submenu.is_empty() {
                if let Some(open_mut) = &mut self.open_context_menu {
                    let parent_items = std::mem::replace(&mut open_mut.items, item.submenu);
                    open_mut.parent_stack.push(ContextMenuFrame {
                        items: parent_items,
                        height: open_mut.height,
                        selected: index,
                        start_index: open_mut.start_index,
                    });
                    open_mut.height = (open_mut.items.len().min(12) as f32 * 32.0) + 12.0;
                    open_mut.selected = open_mut
                        .items
                        .iter()
                        .position(|i| !i.disabled && !i.separator)
                        .unwrap_or(0);
                    open_mut.start_index = 0;
                    self.invalidate_paint_cache();
                }
                return (true, None);
            }
            self.close_context_menu();
            (true, Some((open.target_id, item.action_id)))
        } else {
            (true, None)
        }
    }

    /// Opens/closes a select menu or returns the selected stable option ID.
    pub fn activate_select_at(&mut self, x: f64, y: f64) -> (bool, Option<(ViewId, String)>) {
        if let Some(open) = self.open_select.clone()
            && let Some(bounds) = self
                .select_bounds
                .iter()
                .find(|bounds| bounds.identity == open)
                .cloned()
        {
            let top = f64::from(bounds.menu_y);
            let scale = f64::from(bounds.menu_scale).max(0.25);
            let row_height = 32.0_f64 * scale;
            // The search box sits above the rows; clicking it keeps the menu
            // open so typing can continue.
            let search_height = if bounds.searchable {
                36.0_f64 * scale
            } else {
                0.0
            };
            let menu_left = f64::from(bounds.menu_x);
            let menu_right = f64::from(bounds.menu_x + bounds.menu_width);
            let in_search = bounds.searchable
                && x >= menu_left
                && x < menu_right
                && y >= top
                && y < top + search_height;
            let in_menu = x >= menu_left
                && x < menu_right
                && y >= top + search_height
                && y < top + search_height + row_height * bounds.visible_count as f64;
            if in_search {
                return (true, None);
            }
            if in_menu {
                let row = bounds.menu_start + ((y - top - search_height) / row_height) as usize;
                let option_index = bounds.menu_filtered.get(row).copied();
                if let Some(option) = option_index.and_then(|index| bounds.options.get(index))
                    && option.disabled
                {
                    return (true, None);
                }
                self.close_select_menu();
                self.focused_text_field = None;
                self.focused_slider = None;
                self.focused_button = Some(bounds.identity.clone());
                let value = option_index
                    .and_then(|index| bounds.options.get(index))
                    .map(|option| (bounds.id, option.id.clone()))
                    .filter(|(_, selected)| *selected != bounds.selected);
                return (true, value);
            }
        }
        let target = self.select_bounds.iter().rev().find(|bounds| {
            !bounds.disabled
                && {
                    let (local_x, local_y) =
                        super::hit_test::paint_local_point(bounds.paint_transform, x, y);
                    local_x >= f64::from(bounds.x)
                        && local_y >= f64::from(bounds.y)
                        && local_x < f64::from(bounds.x + bounds.width)
                        && local_y < f64::from(bounds.y + bounds.height)
                }
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        });
        if let Some(target) = target {
            let identity = target.identity.clone();
            let selected_index = target
                .options
                .iter()
                .position(|option| option.id == target.selected)
                .unwrap_or(0);
            if self.open_select.as_ref() == Some(&identity) {
                self.close_select_menu();
            } else {
                self.open_select_menu(identity, selected_index);
            }
            return (true, None);
        }
        if self.close_select_menu() {
            (true, None)
        } else {
            (false, None)
        }
    }

    fn open_select_menu(&mut self, identity: crate::view::NodePath, selected_index: usize) {
        self.select_menu_scroll = selected_index;
        self.select_menu_cursor = selected_index;
        self.select_search_query.clear();
        self.select_search_preedit.clear();
        self.open_select = Some(identity);
        self.invalidate_paint_cache();
    }

    pub fn focused_select_menu_open(&self) -> bool {
        self.focused_button.is_some() && self.open_select == self.focused_button
    }

    pub fn toggle_focused_select(&mut self) -> bool {
        let Some(identity) = self.focused_button.clone() else {
            return false;
        };
        let Some(bounds) = self
            .select_bounds
            .iter()
            .find(|bounds| bounds.identity == identity && !bounds.disabled)
        else {
            return false;
        };
        let identity = bounds.identity.clone();
        let selected_index = bounds
            .options
            .iter()
            .position(|option| option.id == bounds.selected)
            .unwrap_or(0);
        if self.open_select.as_ref() == Some(&identity) {
            self.close_select_menu();
        } else {
            self.open_select_menu(identity, selected_index);
        }
        true
    }

    pub fn move_focused_select(&mut self, direction: i32) -> Option<(ViewId, String)> {
        let identity = self.focused_button.as_ref()?;
        let bounds = self
            .select_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity && !bounds.disabled)?;
        // With the menu open the arrows only move the highlighted row within
        // the (possibly filtered) list; Enter commits it.
        if self.open_select.as_ref() == Some(identity) {
            let query = if bounds.searchable {
                self.select_search_query.clone()
            } else {
                String::new()
            };
            let filtered = crate::widgets::select_filtered_indices(&bounds.options, &query);
            if filtered.is_empty() {
                return None;
            }
            let len = filtered.len();
            let current = self.select_menu_cursor.min(len - 1);
            let mut next = current;
            let mut found = false;
            for _ in 0..len {
                next = if direction < 0 {
                    next.checked_sub(1).unwrap_or(len - 1)
                } else {
                    (next + 1) % len
                };
                if !bounds.options[filtered[next]].disabled {
                    found = true;
                    break;
                }
            }
            if !found {
                return None;
            }
            self.select_menu_cursor = next;
            self.invalidate_paint_cache();
            return None;
        }
        let len = bounds.options.len();
        if len == 0 {
            return None;
        }
        let current = bounds
            .options
            .iter()
            .position(|option| option.id == bounds.selected);
        // An empty or unknown selection (for example a placeholder Select or a
        // value whose option was removed) must still be keyboard-navigable:
        // Down starts at the first option, Up at the last.
        let mut next = match current {
            Some(index) => index,
            None if direction < 0 => len,
            None => len - 1,
        };
        let mut found = false;
        for _ in 0..len {
            next = if direction < 0 {
                (next + len - 1) % len
            } else {
                (next + 1) % len
            };
            if !bounds.options[next].disabled {
                found = true;
                break;
            }
        }
        if !found {
            return None;
        }
        let result = (bounds.id, bounds.options[next].id.clone());
        self.open_select = Some(bounds.identity.clone());
        self.select_menu_cursor = next;
        self.select_menu_scroll = next;
        Some(result)
    }

    pub fn close_select_menu(&mut self) -> bool {
        let closed = self.open_select.take().is_some();
        if closed {
            self.select_menu_scroll = 0;
            self.select_menu_cursor = 0;
            self.select_search_query.clear();
            self.select_search_preedit.clear();
            self.invalidate_paint_cache();
        }
        closed
    }
}

#[cfg(test)]
mod select_empty_selection_keyboard_tests {
    use super::*;
    use crate::view::{NodePath, SelectOption, ViewId};

    fn renderer_with_placeholder_select() -> WidgetRenderer {
        let identity = NodePath::default();
        let mut renderer = WidgetRenderer::new();
        renderer.focused_button = Some(identity.clone());
        renderer.select_bounds.push(SelectBounds {
            id: ViewId(5),
            identity,
            selected: String::new(),
            options: vec![
                SelectOption::new("a", "Alpha"),
                SelectOption::new("b", "Beta").disabled(true),
                SelectOption::new("c", "Gamma"),
            ],
            disabled: false,
            searchable: false,
            x: 0.0,
            y: 0.0,
            width: 180.0,
            height: 32.0,
            menu_x: 0.0,
            menu_y: 36.0,
            menu_width: 180.0,
            menu_scale: 1.0,
            menu_start: 0,
            visible_count: 3,
            menu_filtered: vec![0, 1, 2],
            paint_transform: vello::kurbo::Affine::IDENTITY,
            clips: Vec::new(),
            search_ime_cursor_rect: None,
        });
        renderer
    }

    #[test]
    fn arrow_keys_navigate_a_select_with_no_current_selection() {
        // Placeholder Select (`selected: ""`) has no matching option; arrows
        // must still open the popup and pick the first/last enabled option.
        let mut renderer = renderer_with_placeholder_select();
        assert_eq!(
            renderer.move_focused_select(1),
            Some((ViewId(5), "a".to_owned()))
        );
        assert!(renderer.open_select.is_some());

        let mut renderer = renderer_with_placeholder_select();
        assert_eq!(
            renderer.move_focused_select(-1),
            Some((ViewId(5), "c".to_owned()))
        );

        // An unknown selected id (option removed from the list) behaves the same.
        let mut renderer = renderer_with_placeholder_select();
        renderer.select_bounds[0].selected = "gone".to_owned();
        assert_eq!(
            renderer.move_focused_select(1),
            Some((ViewId(5), "a".to_owned()))
        );
    }
}
