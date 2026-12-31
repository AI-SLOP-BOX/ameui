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
                let (lx, ly) =
                    crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                lx >= f64::from(bounds.x)
                    && ly >= f64::from(bounds.y)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()?;
        let (_, ly) = crate::widgets::hit_test::paint_local_point(target.paint_transform, x, y);
        let row = ((ly - f64::from(target.y)) / f64::from(crate::widgets::FONT_PICKER_ROW_HEIGHT))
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
        let cleared_preedit = !self.select_search_preedit.is_empty();
        self.select_search_preedit.clear();
        if filtered.is_empty() {
            if cleared_preedit {
                self.invalidate_paint_cache();
            }
            return false;
        }
        self.select_search_query.push_str(&filtered);
        self.select_menu_cursor = self.first_enabled_select_cursor();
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
        .next_back() else {
            return false;
        };
        self.select_search_query.truncate(last_idx);
        self.select_menu_cursor = self.first_enabled_select_cursor();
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
        let (text, _clipped) = crate::cap_policy::clamp_paste_text(text);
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
        // `menu_x`, `menu_y`, and `search_ime_cursor_rect` are already computed
        // in screen space by `draw_open_select_menu` after applying `paint_transform`.
        if let Some(rect) = bounds.search_ime_cursor_rect {
            return Some(rect);
        }
        Some((bounds.menu_x + 14.0, bounds.menu_y + 5.0, 1.0, 26.0))
    }

    fn first_enabled_select_cursor(&self) -> usize {
        let Some(identity) = self.open_select.as_ref() else {
            return 0;
        };
        let Some(bounds) = self
            .select_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
        else {
            return 0;
        };
        let filtered = if bounds.searchable {
            crate::widgets::select_filtered_indices(&bounds.options, &self.select_search_query)
        } else {
            bounds.menu_filtered.clone()
        };
        filtered
            .iter()
            .position(|&idx| bounds.options.get(idx).is_some_and(|opt| !opt.disabled))
            .unwrap_or(0)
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
        if option.disabled {
            return None;
        }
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

    /// Commits a specific option of a select identified by its view id, for
    /// screen-reader Click actions on the synthetic option nodes. Closes the
    /// popup even when the chosen option is already selected.
    pub fn commit_select_option(
        &mut self,
        id: ViewId,
        option_index: usize,
    ) -> Option<(ViewId, String)> {
        let bounds = self
            .select_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .cloned()?;
        let option = bounds.options.get(option_index)?;
        if option.disabled {
            return None;
        }
        self.close_select_menu();
        self.focused_text_field = None;
        self.focused_slider = None;
        self.focused_button = Some(bounds.identity.clone());
        self.invalidate_paint_cache();
        (option.id != bounds.selected).then(|| (bounds.id, option.id.clone()))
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
        let scale = f64::from(bounds.menu_scale).max(0.25);
        let search_height = if bounds.searchable {
            36.0_f64 * scale
        } else {
            0.0
        };
        let top = f64::from(bounds.menu_y);
        x >= f64::from(bounds.menu_x)
            && x < f64::from(bounds.menu_x + bounds.menu_width)
            && y >= top
            && y < top + search_height + (32.0 * scale) * bounds.visible_count as f64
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
        let option_count = if bounds.searchable {
            crate::widgets::select_filtered_indices(&bounds.options, &self.select_search_query)
                .len()
        } else {
            bounds.options.len()
        };
        let max_start = option_count.saturating_sub(bounds.visible_count);
        let previous = self.select_menu_scroll;
        self.select_menu_scroll = if delta_y > 0.0 {
            previous.saturating_sub(3)
        } else {
            previous.saturating_add(3).min(max_start)
        };
        let changed = previous != self.select_menu_scroll;
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }

    /// Reports whether the open select popup at `(x, y)` has more options than
    /// fit in its visible rows and can accept vertical touch scrolling.
    pub fn select_menu_can_scroll_at(&self, x: f64, y: f64) -> bool {
        if !self.select_menu_contains(x, y) {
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
        let option_count = if bounds.searchable {
            crate::widgets::select_filtered_indices(&bounds.options, &self.select_search_query)
                .len()
        } else {
            bounds.options.len()
        };
        option_count > bounds.visible_count
    }

    /// Scrolls the open select popup by actual vertical pointer displacement in
    /// logical pixels, clamped to the (possibly filtered) option count.
    pub fn scroll_select_menu_by_pixels_at(&mut self, x: f64, y: f64, delta_y: f64) -> bool {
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
        let scale = f64::from(bounds.menu_scale).max(0.25);
        let row_height = 32.0_f64 * scale;
        let rows_delta = (delta_y.abs() / row_height).round() as usize;
        if rows_delta == 0 {
            return false;
        }
        let option_count = if bounds.searchable {
            crate::widgets::select_filtered_indices(&bounds.options, &self.select_search_query)
                .len()
        } else {
            bounds.options.len()
        };
        let max_start = option_count.saturating_sub(bounds.visible_count);
        let previous = self.select_menu_scroll;
        self.select_menu_scroll = if delta_y > 0.0 {
            previous.saturating_sub(rows_delta)
        } else {
            previous.saturating_add(rows_delta).min(max_start)
        };
        let changed = previous != self.select_menu_scroll;
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }
}

#[cfg(test)]
mod menu_regression_tests {
    use super::*;
    use crate::view::{NodePath, SelectOption, ViewId};

    #[test]
    fn searchable_select_menu_contains_and_scroll_clamp_honor_search_header_and_filter() {
        let mut renderer = WidgetRenderer::new();
        let identity = NodePath::default();
        renderer.select_bounds.push(SelectBounds {
            id: ViewId(1),
            identity: identity.clone(),
            x: 10.0,
            y: 10.0,
            width: 200.0,
            height: 32.0,
            menu_x: 60.0,
            menu_y: 64.0,
            menu_width: 200.0,
            menu_scale: 1.0,
            visible_count: 3,
            selected: "a".to_owned(),
            options: vec![
                SelectOption::new("a", "Alpha"),
                SelectOption::new("b", "Beta"),
                SelectOption::new("c", "Gamma"),
                SelectOption::new("d", "Delta"),
            ],
            searchable: true,
            disabled: false,
            menu_filtered: Vec::new(),
            menu_start: 0,
            search_ime_cursor_rect: None,
            paint_transform: vello::kurbo::Affine::translate((50.0, 20.0)),
            clips: Vec::new(),
        });
        renderer.open_select = Some(identity.clone());
        // Translated: menu top is 44+20=64, search=36, 3 rows=96 -> bottom=196
        assert!(renderer.select_menu_contains(70.0, 180.0));
        assert!(!renderer.select_menu_contains(70.0, 200.0));
        // select_ime_cursor_geometry must NOT double-apply paint_transform.
        assert_eq!(
            renderer.select_ime_cursor_geometry(),
            Some((74.0, 69.0, 1.0, 26.0))
        );
        // Search query "al" matches only "Alpha" (1 option < visible_count 3) -> max_start = 0
        renderer.select_search_query = "al".to_owned();
        assert!(!renderer.scroll_select_menu_at(70.0, 100.0, -10.0));
        assert_eq!(renderer.select_menu_scroll, 0);

        renderer.focused_button = Some(identity);
        renderer.select_search_preedit = "pre".to_owned();
        renderer.select_menu_cursor = 2;
        assert!(renderer.toggle_focused_select());
        assert!(renderer.open_select.is_none());
        assert!(renderer.select_search_query.is_empty());
        assert!(renderer.select_search_preedit.is_empty());
        assert_eq!(renderer.select_menu_cursor, 0);
    }

    #[test]
    fn disabled_select_options_are_skipped_and_cannot_be_committed() {
        let mut renderer = WidgetRenderer::new();
        let identity = NodePath::default();
        renderer.focused_button = Some(identity.clone());
        renderer.open_select = Some(identity.clone());
        renderer.select_menu_cursor = 0;
        renderer.select_bounds.push(SelectBounds {
            id: ViewId(1234),
            identity: identity.clone(),
            x: 10.0,
            y: 10.0,
            width: 180.0,
            height: 36.0,
            selected: "a".to_owned(),
            options: vec![
                SelectOption::new("a", "Alpha"),
                SelectOption::new("b", "Beta").disabled(true),
                SelectOption::new("c", "Gamma"),
            ],
            disabled: false,
            searchable: false,
            menu_x: 10.0,
            menu_y: 50.0,
            menu_width: 180.0,
            menu_start: 0,
            visible_count: 3,
            menu_scale: 1.0,
            menu_filtered: vec![0, 1, 2],
            paint_transform: vello::kurbo::Affine::IDENTITY,
            clips: Vec::new(),
            search_ime_cursor_rect: None,
        });

        // Arrow down from Alpha (0) skips disabled Beta (1) -> lands on Gamma (2).
        let _ = renderer.move_focused_select(1);
        assert_eq!(renderer.select_menu_cursor, 2);

        // Clicking disabled Beta (row 1) consumes click without selecting or closing.
        let (handled, changed) = renderer.activate_select_at(40.0, 50.0 + 32.0 + 16.0);
        assert!(handled);
        assert!(changed.is_none());
        assert!(renderer.open_select.is_some());

        // Attempting to commit a disabled option directly returns None and keeps menu open.
        renderer.select_menu_cursor = 1;
        assert!(renderer.commit_open_select().is_none());
        assert!(renderer.open_select.is_some());

        // Committing enabled Gamma works.
        renderer.select_menu_cursor = 2;
        assert_eq!(
            renderer.commit_open_select(),
            Some((ViewId(1234), "c".to_owned()))
        );
    }

    #[test]
    fn select_menu_scroll_by_pixels_tracks_displacement_and_clamps() {
        let mut renderer = WidgetRenderer::new();
        let identity = NodePath::default();
        let options: Vec<SelectOption> = (0..32)
            .map(|i| SelectOption::new(format!("opt_{i}"), format!("Option {i}")))
            .collect();
        renderer.select_bounds.push(SelectBounds {
            id: ViewId(99),
            identity: identity.clone(),
            x: 10.0,
            y: 10.0,
            width: 200.0,
            height: 36.0,
            menu_x: 10.0,
            menu_y: 50.0,
            menu_width: 200.0,
            menu_scale: 1.0,
            visible_count: 6,
            selected: "opt_0".to_owned(),
            options,
            searchable: true,
            disabled: false,
            menu_filtered: Vec::new(),
            menu_start: 0,
            search_ime_cursor_rect: None,
            paint_transform: vello::kurbo::Affine::IDENTITY,
            clips: Vec::new(),
        });
        renderer.open_select = Some(identity);

        assert!(renderer.select_menu_can_scroll_at(40.0, 120.0));
        assert!(!renderer.select_menu_can_scroll_at(400.0, 120.0));
        assert_eq!(renderer.touch_scroll_axes_at(40.0, 120.0), (false, true));
        assert!(renderer.touch_scroll_at_with_axes(40.0, 120.0, 0.0, -160.0));
        assert_eq!(renderer.select_menu_scroll, 5);
        renderer.select_menu_scroll = 0;

        // 160px upward drag at 32px/row scrolls forward by 5 rows.
        assert!(renderer.scroll_select_menu_by_pixels_at(40.0, 120.0, -160.0));
        assert_eq!(renderer.select_menu_scroll, 5);

        // Huge drag clamps to 32 - 6 = 26.
        assert!(renderer.scroll_select_menu_by_pixels_at(40.0, 120.0, -2000.0));
        assert_eq!(renderer.select_menu_scroll, 26);

        // Dragging down returns toward 0 and clamps.
        assert!(renderer.scroll_select_menu_by_pixels_at(40.0, 120.0, 2000.0));
        assert_eq!(renderer.select_menu_scroll, 0);

        // Sub-half-row jitter does not scroll.
        assert!(!renderer.scroll_select_menu_by_pixels_at(40.0, 120.0, -10.0));

        // Narrow search filter disables scrolling when <= visible_count.
        renderer.select_search_query = "Option 12".to_owned();
        assert!(!renderer.select_menu_can_scroll_at(40.0, 120.0));
        assert!(!renderer.scroll_select_menu_by_pixels_at(40.0, 120.0, -96.0));
    }

    #[test]
    fn typeahead_skips_disabled_and_open_menu_respects_dynamic_disable() {
        let mut renderer = WidgetRenderer::new();
        let identity = NodePath::default();
        renderer.select_bounds.push(SelectBounds {
            id: ViewId(7),
            identity: identity.clone(),
            x: 10.0,
            y: 10.0,
            width: 200.0,
            height: 36.0,
            menu_x: 10.0,
            menu_y: 50.0,
            menu_width: 200.0,
            menu_scale: 1.0,
            visible_count: 6,
            selected: "a".to_owned(),
            options: vec![
                SelectOption::new("a", "Apple"),
                SelectOption::new("b", "Berry Sold Out").disabled(true),
                SelectOption::new("c", "Berry Fresh"),
            ],
            searchable: true,
            disabled: false,
            menu_filtered: Vec::new(),
            menu_start: 0,
            search_ime_cursor_rect: None,
            paint_transform: vello::kurbo::Affine::IDENTITY,
            clips: Vec::new(),
        });
        renderer.open_select = Some(identity);

        // Typing "Berry" skips the disabled match at index 0 and lands on "Berry Fresh".
        assert!(renderer.select_search_append("Berry"));
        assert_eq!(renderer.select_menu_cursor, 1);

        // Dynamically disabling the highlighted option while popup is open blocks commit.
        renderer.select_bounds[0].options[2].disabled = true;
        assert_eq!(renderer.commit_open_select(), None);
    }
}
