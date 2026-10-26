use super::*;

impl WidgetRenderer {
    pub fn open_context_menu_at(&mut self, x: f64, y: f64) -> bool {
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
        self.open_context_menu = Some(OpenContextMenu {
            identity: target.identity,
            anchor_x: x as f32,
            anchor_y: y as f32,
            x: x as f32,
            y: y as f32,
            width: 220.0,
            height: target.items.len() as f32 * 32.0 + 12.0,
            selected: target
                .items
                .iter()
                .position(|item| !item.disabled)
                .unwrap_or(0),
            start_index: 0,
        });
        self.invalidate_paint_cache();
        true
    }

    pub fn context_menu_open(&self) -> bool {
        self.open_context_menu.is_some()
    }

    pub fn move_context_menu_selection(&mut self, direction: i32) -> bool {
        let Some(open) = &mut self.open_context_menu else {
            return false;
        };
        let Some(bounds) = self
            .context_menu_bounds
            .iter()
            .find(|bounds| bounds.identity == open.identity)
        else {
            return false;
        };
        let count = bounds.items.len();
        for _ in 0..count {
            open.selected = if direction < 0 {
                open.selected
                    .checked_sub(1)
                    .unwrap_or(count.saturating_sub(1))
            } else {
                (open.selected + 1) % count.max(1)
            };
            if bounds
                .items
                .get(open.selected)
                .is_some_and(|item| !item.disabled)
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

    pub fn activate_context_menu_selection(&mut self) -> Option<(ViewId, String)> {
        let open = self.open_context_menu.take()?;
        let action = self
            .context_menu_bounds
            .iter()
            .find(|bounds| bounds.identity == open.identity)
            .and_then(|bounds| {
                bounds
                    .items
                    .get(open.selected)
                    .map(|item| (bounds.id, item))
            })
            .filter(|(_, item)| !item.disabled)
            .map(|(id, item)| (id, item.action_id.clone()));
        self.invalidate_paint_cache();
        action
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
        let action = self
            .context_menu_bounds
            .iter()
            .find(|bounds| bounds.identity == open.identity)
            .and_then(|bounds| bounds.items.get(index).map(|item| (bounds.id, item)))
            .filter(|(_, item)| !item.disabled)
            .map(|(id, item)| (id, item.action_id.clone()));
        if let Some(action) = action {
            self.close_context_menu();
            (true, Some(action))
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
            let row_height = 32.0_f64;
            let in_menu = x >= f64::from(bounds.x)
                && x < f64::from(bounds.x + bounds.width)
                && y >= top
                && y < top + row_height * bounds.visible_count as f64;
            if in_menu {
                let index = bounds.menu_start + ((y - top) / row_height) as usize;
                self.open_select = None;
                self.select_menu_scroll = 0;
                self.focused_text_field = None;
                self.focused_slider = None;
                self.focused_button = Some(bounds.identity.clone());
                let value = bounds
                    .options
                    .get(index)
                    .map(|option| (bounds.id, option.id.clone()))
                    .filter(|(_, selected)| *selected != bounds.selected);
                return (true, value);
            }
        }
        let target = self.select_bounds.iter().rev().find(|bounds| {
            !bounds.disabled
                && x >= f64::from(bounds.x)
                && y >= f64::from(bounds.y)
                && x < f64::from(bounds.x + bounds.width)
                && y < f64::from(bounds.y + bounds.height)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        });
        if let Some(target) = target {
            let identity = target.identity.clone();
            let selected_index = target
                .options
                .iter()
                .position(|option| option.id == target.selected)
                .unwrap_or(0);
            self.open_select = if self.open_select.as_ref() == Some(&identity) {
                self.select_menu_scroll = 0;
                None
            } else {
                self.select_menu_scroll = selected_index;
                Some(identity)
            };
            return (true, None);
        }
        if self.open_select.take().is_some() {
            (true, None)
        } else {
            (false, None)
        }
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
        self.open_select = if self.open_select.as_ref() == Some(&identity) {
            self.select_menu_scroll = 0;
            None
        } else {
            self.select_menu_scroll = selected_index;
            Some(identity)
        };
        true
    }

    pub fn move_focused_select(&mut self, direction: i32) -> Option<(ViewId, String)> {
        let identity = self.focused_button.as_ref()?;
        let bounds = self
            .select_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity && !bounds.disabled)?;
        let current = bounds
            .options
            .iter()
            .position(|option| option.id == bounds.selected)?;
        let len = bounds.options.len();
        let next = if direction < 0 {
            (current + len - 1) % len
        } else {
            (current + 1) % len
        };
        let result = (bounds.id, bounds.options[next].id.clone());
        self.open_select = Some(bounds.identity.clone());
        self.select_menu_scroll = next;
        Some(result)
    }

    pub fn close_select_menu(&mut self) -> bool {
        let closed = self.open_select.take().is_some();
        if closed {
            self.select_menu_scroll = 0;
        }
        closed
    }

    pub fn select_menu_contains(&self, x: f64, y: f64) -> bool {
        let Some(identity) = self.open_select.as_ref() else {
            return false;
        };
        let Some(bounds) = self
            .select_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
        else {
            return false;
        };
        let top = f64::from(bounds.menu_y);
        x >= f64::from(bounds.x)
            && x < f64::from(bounds.x + bounds.width)
            && y >= top
            && y < top + 32.0 * bounds.visible_count as f64
    }

    pub fn scroll_select_menu_at(&mut self, x: f64, y: f64, delta_y: f64) -> bool {
        if !self.select_menu_contains(x, y) || !delta_y.is_finite() || delta_y == 0.0 {
            return false;
        }
        let Some(identity) = self.open_select.as_ref() else {
            return false;
        };
        let Some(bounds) = self
            .select_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
        else {
            return false;
        };
        let max_start = bounds.options.len().saturating_sub(bounds.visible_count);
        let previous = self.select_menu_scroll;
        self.select_menu_scroll = if delta_y > 0.0 {
            previous.saturating_sub(3)
        } else {
            previous.saturating_add(3).min(max_start)
        };
        previous != self.select_menu_scroll
    }
}
