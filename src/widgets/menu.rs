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
            // The search box sits above the rows; clicking it keeps the menu
            // open so typing can continue.
            let search_height = if bounds.searchable { 36.0_f64 } else { 0.0 };
            let (local_x, local_y) =
                super::hit_test::paint_local_point(bounds.paint_transform, x, y);
            let in_search = bounds.searchable
                && local_x >= f64::from(bounds.x)
                && local_x < f64::from(bounds.x + bounds.width)
                && local_y >= top
                && local_y < top + search_height;
            let in_menu = local_x >= f64::from(bounds.x)
                && local_x < f64::from(bounds.x + bounds.width)
                && local_y >= top + search_height
                && local_y < top + search_height + row_height * bounds.visible_count as f64;
            if in_search {
                return (true, None);
            }
            if in_menu {
                let row =
                    bounds.menu_start + ((local_y - top - search_height) / row_height) as usize;
                let option_index = bounds.menu_filtered.get(row).copied();
                self.open_select = None;
                self.select_menu_scroll = 0;
                self.select_menu_cursor = 0;
                self.select_search_query.clear();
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
            self.open_select = if self.open_select.as_ref() == Some(&identity) {
                self.select_menu_scroll = 0;
                self.select_menu_cursor = 0;
                self.select_search_query.clear();
                None
            } else {
                self.select_menu_scroll = selected_index;
                self.select_menu_cursor = selected_index;
                self.select_search_query.clear();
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
            let current = self.select_menu_cursor.min(filtered.len() - 1);
            self.select_menu_cursor = if direction < 0 {
                current.checked_sub(1).unwrap_or(filtered.len() - 1)
            } else {
                (current + 1) % filtered.len()
            };
            self.invalidate_paint_cache();
            return None;
        }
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
        }
        closed
    }

    fn curve_target_at(&self, x: f64, y: f64) -> Option<CurveEditorBounds> {
        self.curve_editor_bounds
            .iter()
            .rev()
            .find(|bounds| {
                x >= f64::from(bounds.x)
                    && y >= f64::from(bounds.y)
                    && x < f64::from(bounds.x + bounds.width)
                    && y < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
    }

    fn curve_plot(&self, bounds: &CurveEditorBounds) -> (f64, f64, f64, f64) {
        let (x, y, w, h) = crate::widgets::interaction_helpers::curve_plot_rect(
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
        );
        (f64::from(x), f64::from(y), f64::from(w), f64::from(h))
    }

    /// Applies the named easing preset bound to the curve editor the pointer
    /// landed on. Returns the node id and the preset's canonical JSON points
    /// so the caller can emit the same `CurveChange` notification.
    pub fn click_curve_preset(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let hit = self
            .curve_preset_bounds
            .iter()
            .rev()
            .find(|bounds| {
                x >= f64::from(bounds.x)
                    && x < f64::from(bounds.x + bounds.width)
                    && y >= f64::from(bounds.y)
                    && y < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })?
            .clone();
        let points = crate::view::easing_preset_points(hit.preset);
        let json = crate::view::format_curve_json(&points);
        if let Some(editor) = self
            .curve_editor_bounds
            .iter_mut()
            .find(|editor| editor.identity == hit.identity)
        {
            editor.points = points;
        }
        self.invalidate_paint_cache();
        Some((hit.id, json))
    }

    /// Starts a curve point drag when the pointer grabs a control point.
    pub fn begin_curve_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(target) = self.curve_target_at(x, y) else {
            return false;
        };
        let (plot_x, plot_y, plot_w, plot_h) = self.curve_plot(&target);
        let hit = target.points.iter().position(|point| {
            let px = plot_x + plot_w * f64::from(point.x);
            let py = plot_y + plot_h * (1.0 - f64::from(point.y));
            (x - px).hypot(y - py) <= 10.0
        });
        if let Some(point_index) = hit {
            self.active_curve_drag = Some((target.identity.clone(), point_index));
            self.invalidate_paint_cache();
            return true;
        }
        false
    }

    /// Continues a curve point drag, returning the updated JSON string.
    pub fn update_curve_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let (identity, point_index) = self.active_curve_drag.as_ref()?;
        let bounds = self
            .curve_editor_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .cloned()?;
        let (plot_x, plot_y, plot_w, plot_h) = self.curve_plot(&bounds);
        let mut points = bounds.points.clone();
        let (current_x, is_first, is_last, min_x, max_x) = {
            let current = points.get(*point_index)?;
            (
                current.x,
                *point_index == 0,
                *point_index == points.len() - 1,
                points
                    .get(point_index.wrapping_sub(1))
                    .map_or(0.0, |point| point.x + 0.005),
                points
                    .get(*point_index + 1)
                    .map_or(1.0, |point| point.x - 0.005),
            )
        };
        let mut next_x = (((x - plot_x) / plot_w).clamp(0.0, 1.0)) as f32;
        let next_y = (1.0 - (((y - plot_y) / plot_h).clamp(0.0, 1.0))) as f32;
        // Endpoints pin to the domain edges; inner points stay between
        // their neighbors so the curve stays monotone in x.
        if is_first || is_last {
            next_x = current_x;
        } else {
            next_x = next_x.clamp(min_x, max_x);
        }
        let point = points.get_mut(*point_index)?;
        point.x = next_x;
        point.y = next_y;
        if let Some(target) = self
            .curve_editor_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity)
        {
            target.points = points.clone();
        }
        self.invalidate_paint_cache();
        let json = crate::view::format_curve_json(&points);
        Some((bounds.id, json))
    }

    /// Ends the curve point drag.
    pub fn end_curve_drag(&mut self) -> bool {
        self.active_curve_drag.take().is_some()
    }

    /// Inserts a control point at empty canvas positions with the
    /// spline-interpolated y, returning the updated JSON string.
    pub fn click_curve_canvas(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let target = self.curve_target_at(x, y)?;
        let (plot_x, plot_y, plot_w, plot_h) = self.curve_plot(&target);
        let hit = target.points.iter().any(|point| {
            let px = plot_x + plot_w * f64::from(point.x);
            let py = plot_y + plot_h * (1.0 - f64::from(point.y));
            (x - px).hypot(y - py) <= 10.0
        });
        if hit {
            return None;
        }
        let x_fraction = (((x - plot_x) / plot_w).clamp(0.0, 1.0)) as f32;
        // Endpoints pin the domain; only insert strictly inside.
        if x_fraction <= 0.005 || x_fraction >= 0.995 {
            return None;
        }
        // The clicked y wins; the spline smooths the result on paint.
        let mut points = target.points.clone();
        let insert_at = points
            .iter()
            .position(|point| point.x > x_fraction)
            .unwrap_or(points.len());
        let y_fraction = (1.0 - ((y - plot_y) / plot_h).clamp(0.0, 1.0)) as f32;
        points.insert(
            insert_at,
            crate::view::CurvePoint::new(x_fraction, y_fraction),
        );
        if let Some(bounds) = self
            .curve_editor_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == target.identity)
        {
            bounds.points = points.clone();
        }
        self.invalidate_paint_cache();
        let json = crate::view::format_curve_json(&points);
        Some((target.id, json))
    }

    /// Starts a gradient stop drag when the pointer grabs a handle.
    pub fn begin_gradient_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(target) = self.gradient_target_at(x, y) else {
            return false;
        };
        let track_x = f64::from(target.x + 12.0);
        let track_w = f64::from((target.width - 24.0).max(1.0));
        let track_y = f64::from(target.y + (target.height - 24.0) / 2.0);
        let in_band = y >= track_y - 8.0 && y <= track_y + 24.0 + 8.0;
        if !in_band {
            return false;
        }
        let hit = target.stops.iter().position(|stop| {
            let handle_x = track_x + track_w * f64::from(stop.position / 100.0);
            (x - handle_x).abs() <= 8.0
        });
        if let Some(stop_index) = hit {
            self.active_gradient_drag = Some((target.identity.clone(), stop_index));
            self.invalidate_paint_cache();
            return true;
        }
        false
    }

    fn gradient_target_at(&self, x: f64, y: f64) -> Option<GradientPickerBounds> {
        self.gradient_picker_bounds
            .iter()
            .rev()
            .find(|bounds| {
                x >= f64::from(bounds.x)
                    && y >= f64::from(bounds.y)
                    && x < f64::from(bounds.x + bounds.width)
                    && y < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
    }

    /// Continues a gradient stop drag, returning the updated CSS string.
    pub fn update_gradient_drag(&mut self, x: f64) -> Option<(ViewId, String)> {
        let (identity, stop_index) = self.active_gradient_drag.as_ref()?;
        let bounds = self
            .gradient_picker_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .cloned()?;
        let track_x = f64::from(bounds.x + 12.0);
        let track_w = f64::from((bounds.width - 24.0).max(1.0));
        let position = (((x - track_x) / track_w) * 100.0).clamp(0.0, 100.0) as f32;
        let mut stops = bounds.stops.clone();
        let stop = stops.get_mut(*stop_index)?;
        stop.position = position;
        // Keep the stop list sorted, swapping past neighbors as needed.
        stops.sort_by(|a, b| {
            a.position
                .partial_cmp(&b.position)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let new_index = stops
            .iter()
            .position(|stop| (stop.position - position).abs() < 1e-4)
            .unwrap_or(*stop_index);
        if let Some(target) = self
            .gradient_picker_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity)
        {
            target.stops = stops.clone();
            self.active_gradient_drag = Some((identity.clone(), new_index));
        }
        self.invalidate_paint_cache();
        let css = crate::view::format_gradient_css(bounds.angle, &stops);
        Some((bounds.id, css))
    }

    /// Ends the gradient stop drag.
    pub fn end_gradient_drag(&mut self) -> bool {
        self.active_gradient_drag.take().is_some()
    }

    /// Inserts a stop at empty track positions with the interpolated color,
    /// returning the updated CSS string. Clicks on existing handles belong
    /// to drags and are rejected.
    pub fn click_gradient_track(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let target = self.gradient_target_at(x, y)?;
        let track_x = f64::from(target.x + 12.0);
        let track_w = f64::from((target.width - 24.0).max(1.0));
        let track_y = f64::from(target.y + (target.height - 24.0) / 2.0);
        if y < track_y || y > track_y + 24.0 {
            return None;
        }
        let hit = target.stops.iter().any(|stop| {
            let handle_x = track_x + track_w * f64::from(stop.position / 100.0);
            (x - handle_x).abs() <= 8.0
        });
        if hit {
            return None;
        }
        let position = (((x - track_x) / track_w) * 100.0).clamp(0.0, 100.0) as f32;
        let mut stops = target.stops.clone();
        let color = {
            let t = f64::from(position) / 100.0;
            let color = crate::widgets::gradient_color_at(&stops, t);
            let rgba = color.to_rgba8();
            crate::view::rgb_to_hex([rgba.r, rgba.g, rgba.b])
        };
        stops.push(crate::view::GradientStop::new(position, color));
        stops.sort_by(|a, b| {
            a.position
                .partial_cmp(&b.position)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(bounds) = self
            .gradient_picker_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == target.identity)
        {
            bounds.stops = stops.clone();
        }
        self.invalidate_paint_cache();
        let css = crate::view::format_gradient_css(target.angle, &stops);
        Some((target.id, css))
    }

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
        if !self.searchable_select_open() || text.is_empty() {
            return false;
        }
        self.select_search_preedit.clear();
        self.select_search_query.push_str(text);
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
        if self.select_search_query.pop().is_none() {
            return false;
        }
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

    /// Geometry of the searchable select's query-input row in window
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
        Some((
            bounds.x + 14.0,
            bounds.menu_y + 5.0,
            (bounds.width - 28.0).max(1.0),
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

/// Outcome of a pointer-down inside (or outside) command palette bounds.
#[derive(Debug, Clone, PartialEq)]
pub enum PalettePointerOutcome {
    /// No palette owned the pointer; normal button logic continues.
    None,
    /// A previously focused palette lost focus; the pointer is consumed.
    Blurred,
    /// The click focused a palette's query row.
    Focused(ViewId),
    /// The click activated a command row: the palette's `ViewId` and the
    /// command's stable `id`.
    Activated(ViewId, String),
}

impl WidgetRenderer {
    fn palette_state(
        &self,
        states: &mut ViewStateStore,
        identity: &crate::view::NodePath,
    ) -> Option<crate::state::State<crate::view::CommandPaletteState>> {
        states
            .state_for(identity, crate::view::CommandPaletteState::default())
            .ok()
    }

    /// Reports whether a palette's query row currently owns keyboard input.
    pub fn palette_focused(&self) -> bool {
        self.active_palette.is_some()
    }

    /// Releases palette keyboard focus, for example when a click lands
    /// elsewhere. Returns whether focus changed.
    pub fn blur_palette(&mut self) -> bool {
        let had = self.active_palette.take().is_some();
        self.palette_preedit.clear();
        if had {
            self.invalidate_paint_cache();
        }
        had
    }

    /// Focuses or activates a palette under the pointer. Clicking the query
    /// row focuses the palette; clicking a filtered command row activates it.
    pub fn palette_pointer_down(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        y: f64,
    ) -> PalettePointerOutcome {
        let target = self.palette_bounds.iter().rev().find(|bounds| {
            x >= f64::from(bounds.x)
                && y >= f64::from(bounds.y)
                && x < f64::from(bounds.x + bounds.width)
                && y < f64::from(bounds.y + bounds.height)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        });
        let Some(target) = target.cloned() else {
            return if self.blur_palette() {
                PalettePointerOutcome::Blurred
            } else {
                PalettePointerOutcome::None
            };
        };
        let Some(state) = self.palette_state(states, &target.identity) else {
            return PalettePointerOutcome::None;
        };
        let current = state.get();
        let filtered = palette_filter(&target.commands, &current.query, &current.recent);
        let row = ((y - f64::from(target.y + PALETTE_QUERY_ROW_HEIGHT))
            / f64::from(PALETTE_ROW_HEIGHT)) as usize;
        if y >= f64::from(target.y + PALETTE_QUERY_ROW_HEIGHT)
            && let Some(&command_index) = filtered.get(row)
            && let Some(command) = target.commands.get(command_index)
        {
            self.active_palette = Some(target.identity.clone());
            self.palette_preedit.clear();
            self.record_palette_use(states, &target.identity, &command.id);
            self.invalidate_paint_cache();
            return PalettePointerOutcome::Activated(target.id, command.id.clone());
        }
        if self.active_palette.as_ref() != Some(&target.identity) {
            self.active_palette = Some(target.identity.clone());
            self.palette_preedit.clear();
            self.invalidate_paint_cache();
        }
        PalettePointerOutcome::Focused(target.id)
    }

    /// Appends typed text to the focused palette's query.
    pub fn palette_append_text(&mut self, states: &mut ViewStateStore, text: &str) -> bool {
        self.palette_append_query(states, text, true)
    }

    fn palette_append_query(
        &mut self,
        states: &mut ViewStateStore,
        text: &str,
        commit_preedit: bool,
    ) -> bool {
        let Some(identity) = self.active_palette.clone() else {
            return false;
        };
        if text.is_empty() {
            return false;
        }
        let Some(state) = self.palette_state(states, &identity) else {
            return false;
        };
        let mut next = state.get();
        next.query.push_str(text);
        if commit_preedit {
            self.palette_preedit.clear();
        }
        next.selected = 0;
        let changed = next != state.get();
        if changed {
            state.set(next);
            self.invalidate_paint_cache();
        }
        changed
    }

    /// Deletes the last query character (a full IME preedit first).
    pub fn palette_backspace(&mut self, states: &mut ViewStateStore) -> bool {
        let Some(identity) = self.active_palette.clone() else {
            return false;
        };
        let Some(state) = self.palette_state(states, &identity) else {
            return false;
        };
        let mut next = state.get();
        if !self.palette_preedit.is_empty() {
            self.palette_preedit.clear();
            self.invalidate_paint_cache();
            return true;
        }
        if next.query.pop().is_none() {
            return false;
        }
        next.selected = 0;
        state.set(next);
        self.invalidate_paint_cache();
        true
    }

    /// Updates the IME preedit text shown inside the query row.
    pub fn palette_update_preedit(&mut self, text: &str) -> bool {
        if self.active_palette.is_none() {
            return false;
        }
        if self.palette_preedit == text {
            return false;
        }
        self.palette_preedit = text.to_owned();
        self.invalidate_paint_cache();
        true
    }

    /// Commits or clears the IME preedit. Empty commits clear it.
    pub fn palette_clear_preedit(&mut self) -> bool {
        if self.palette_preedit.is_empty() {
            return false;
        }
        self.palette_preedit.clear();
        self.invalidate_paint_cache();
        true
    }

    /// Moves the highlighted filtered row by one step in `direction`.
    pub fn palette_move_selection(&mut self, states: &mut ViewStateStore, direction: i32) -> bool {
        let Some(identity) = self.active_palette.clone() else {
            return false;
        };
        let Some(bounds) = self
            .palette_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)
            .cloned()
        else {
            return false;
        };
        let Some(state) = self.palette_state(states, &identity) else {
            return false;
        };
        let current = state.get();
        let filtered = palette_filter(&bounds.commands, &current.query, &current.recent);
        if filtered.is_empty() {
            return false;
        }
        let count = filtered.len();
        let current = state.get().selected.min(count - 1);
        let next = if direction < 0 {
            current.checked_sub(1).unwrap_or(count - 1)
        } else {
            (current + 1) % count
        };
        if next == current {
            return false;
        }
        let mut next_state = state.get();
        next_state.selected = next;
        state.set(next_state);
        self.invalidate_paint_cache();
        true
    }

    /// Commits the highlighted command (Enter). Returns the palette's
    /// `ViewId` and the command's stable `id`.
    pub fn commit_palette(&mut self, states: &mut ViewStateStore) -> Option<(ViewId, String)> {
        let identity = self.active_palette.clone()?;
        let bounds = self
            .palette_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)
            .cloned()?;
        let state = self.palette_state(states, &identity)?;
        let current = state.get();
        let filtered = palette_filter(&bounds.commands, &current.query, &current.recent);
        let selected = current.selected;
        let command_index = *filtered.get(selected)?;
        let command = bounds.commands.get(command_index)?;
        self.record_palette_use(states, &identity, &command.id);
        Some((bounds.id, command.id.clone()))
    }

    /// Records a command activation in the palette's recently-used history
    /// (most recent first, bounded), so empty queries surface it first.
    fn record_palette_use(
        &mut self,
        states: &mut ViewStateStore,
        identity: &crate::view::NodePath,
        command_id: &str,
    ) {
        let Some(state) = self.palette_state(states, identity) else {
            return;
        };
        let mut next = state.get();
        next.recent.retain(|id| id != command_id);
        next.recent.insert(0, command_id.to_owned());
        next.recent.truncate(PALETTE_RECENT_LIMIT);
        if next != state.get() {
            state.set(next);
            self.invalidate_paint_cache();
        }
    }

    /// Clears the focused palette's query (Escape). Returns whether the
    /// query changed.
    pub fn clear_palette_query(&mut self, states: &mut ViewStateStore) -> bool {
        let Some(identity) = self.active_palette.clone() else {
            return false;
        };
        let Some(state) = self.palette_state(states, &identity) else {
            return false;
        };
        let mut next = state.get();
        if next.query.is_empty() && self.palette_preedit.is_empty() {
            return false;
        }
        self.palette_preedit.clear();
        next.query.clear();
        next.selected = 0;
        state.set(next);
        self.invalidate_paint_cache();
        true
    }

    /// Returns the focused palette's `ViewId` and current query text.
    pub fn focused_palette_query(
        &mut self,
        states: &mut ViewStateStore,
    ) -> Option<(ViewId, String)> {
        let identity = self.active_palette.clone()?;
        let bounds = self
            .palette_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)?;
        let id = bounds.id;
        let state = self.palette_state(states, &identity)?;
        Some((id, state.get().query))
    }

    /// Returns the query row rect for IME candidate-window anchoring.
    pub fn palette_ime_cursor_geometry(&self) -> Option<(f32, f32, f32, f32)> {
        let identity = self.active_palette.as_ref()?;
        let bounds = self
            .palette_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)?;
        Some((
            bounds.x + 8.0,
            bounds.y + 4.0,
            bounds.width - 16.0,
            PALETTE_QUERY_ROW_HEIGHT - 8.0,
        ))
    }
}
