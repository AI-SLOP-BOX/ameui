use super::*;

impl WidgetRenderer {
    /// Returns the font picker row under the pointer with its family name.
    /// Unchanged selections report `None` so the host binding stays put.
    pub fn click_font_picker(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let target = self
            .font_picker_bounds
            .iter()
            .rev()
            .find(|bounds| {
                x >= f64::from(bounds.x)
                    && y >= f64::from(bounds.y)
                    && x < f64::from(bounds.x + bounds.width)
                    && y < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()?;
        let row = ((y - f64::from(target.y)) / f64::from(crate::widgets::FONT_PICKER_ROW_HEIGHT))
            as usize;
        let family = target.families.get(row)?.clone();
        if family == target.selected {
            return None;
        }
        self.invalidate_paint_cache();
        Some((target.id, family))
    }

    /// Reports whether a select menu is currently open (with or without a
    /// search box).
    pub fn select_menu_open(&self) -> bool {
        self.open_select.is_some()
    }

    /// Reports whether the open select menu shows its search box.
    pub fn searchable_select_open(&self) -> bool {
        self.open_select
            .as_ref()
            .and_then(|identity| {
                self.select_bounds
                    .iter()
                    .find(|bounds| bounds.identity == *identity)
            })
            .is_some_and(|bounds| bounds.searchable)
    }

    /// Appends typed text to the open searchable select's query.
    pub fn select_search_append(&mut self, text: &str) -> bool {
        if !self.searchable_select_open() {
            return false;
        }
        let (clamped, _) = crate::cap_policy::clamp_paste_text(text);
        let filtered: String = clamped.chars().filter(|c| !c.is_control()).collect();
        if filtered.is_empty() {
            return false;
        }
        self.select_search_preedit.clear();
        self.select_search_query.push_str(&filtered);
        self.select_menu_cursor = 0;
        self.select_menu_scroll = 0;
        self.invalidate_paint_cache();
        true
    }

    /// Deletes the last query character in the open searchable select.
    pub fn select_search_backspace(&mut self) -> bool {
        if !self.searchable_select_open() {
            return false;
        }
        if !self.select_search_preedit.is_empty() {
            return self.select_search_clear_preedit();
        }
        let Some((last_idx, _)) = unicode_segmentation::UnicodeSegmentation::grapheme_indices(
            self.select_search_query.as_str(),
            true,
        )
        .next_back()
        else {
            return false;
        };
        self.select_search_query.truncate(last_idx);
        self.select_menu_cursor = 0;
        self.select_menu_scroll = 0;
        self.invalidate_paint_cache();
        true
    }

    /// Updates the IME preedit for the open searchable select's query row.
    /// Returns whether the stored preedit changed (renders inline next to
    /// the typed query, mirroring CommandPalette).
    pub fn select_search_update_preedit(&mut self, text: &str) -> bool {
        if !self.searchable_select_open() {
            return false;
        }
        if self.select_search_preedit == text {
            return false;
        }
        self.select_search_preedit = text.to_owned();
        self.invalidate_paint_cache();
        true
    }

    /// Drops the inline IME preedit (composition cancelled or committed).
    pub fn select_search_clear_preedit(&mut self) -> bool {
        if self.select_search_preedit.is_empty() {
            return false;
        }
        self.select_search_preedit.clear();
        self.invalidate_paint_cache();
        true
    }

    /// Caret geometry of the searchable select's query-input row in window
    /// coordinates, used as the IME candidate-window anchor.
    pub fn select_ime_cursor_geometry(&self) -> Option<(f32, f32, f32, f32)> {
        if !self.searchable_select_open() {
            return None;
        }
        let identity = self.open_select.as_ref()?;
        let bounds = self
            .select_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)?;
        if let Some(rect) = bounds.search_ime_cursor_rect {
            return Some(rect);
        }
        Some((
            bounds.x + 14.0,
            bounds.menu_y + 5.0,
            1.0,
            26.0,
        ))
    }

    /// Commits the highlighted row of an open select menu (Enter). Works
    /// with and without the search box; filtered menus commit within the
    /// query results.
    pub fn commit_open_select(&mut self) -> Option<(ViewId, String)> {
        let identity = self.open_select.clone()?;
        let bounds = self
            .select_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)
            .cloned()?;
        let filtered = if bounds.searchable {
            crate::widgets::select_filtered_indices(&bounds.options, &self.select_search_query)
        } else {
            bounds.menu_filtered.clone()
        };
        let option_index = filtered.get(self.select_menu_cursor).copied()?;
        let option = bounds.options.get(option_index)?;
        self.open_select = None;
        self.select_menu_scroll = 0;
        self.select_menu_cursor = 0;
        self.select_search_query.clear();
        self.select_search_preedit.clear();
        self.invalidate_paint_cache();
        Some((bounds.id, option.id.clone()))
            .filter(|(_, selected)| *selected != bounds.selected)
            .map(|(id, _)| (id, option.id.clone()))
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
