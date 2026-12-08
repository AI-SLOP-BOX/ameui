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
            identity: crate::view::NodePath { segments: Vec::new() },
            target_id,
            height: items.len() as f32 * 32.0 + 12.0,
            items,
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
            b.action_id.as_deref().is_none_or(str::is_empty)
                && !b.disabled
                && x >= f64::from(b.x)
                && x < f64::from(b.x + b.width)
                && y >= f64::from(b.y)
                && y < f64::from(b.y + b.height)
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
            open.items.iter().position(|item| !item.disabled && !item.separator)
        } else {
            open.items.iter().rposition(|item| !item.disabled && !item.separator)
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
                open.items = item.submenu;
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
                    open_mut.items = item.submenu;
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
            let search_height = if bounds.searchable { 36.0_f64 * scale } else { 0.0 };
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
                let row =
                    bounds.menu_start + ((y - top - search_height) / row_height) as usize;
                let option_index = bounds.menu_filtered.get(row).copied();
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
            self.select_search_preedit.clear();
            self.invalidate_paint_cache();
        }
        closed
    }

    pub(crate) fn curve_target_at(&self, x: f64, y: f64) -> Option<CurveEditorBounds> {
        self.curve_editor_bounds
            .iter()
            .rev()
            .find(|bounds| {
                let (lx, ly) = crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                lx >= f64::from(bounds.x)
                    && ly >= f64::from(bounds.y)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
    }

    pub(crate) fn curve_plot(&self, bounds: &CurveEditorBounds) -> (f64, f64, f64, f64) {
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
                let (lx, ly) = crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                lx >= f64::from(bounds.x)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly >= f64::from(bounds.y)
                    && ly < f64::from(bounds.y + bounds.height)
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
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(target.paint_transform, x, y);
        let (plot_x, plot_y, plot_w, plot_h) = self.curve_plot(&target);
        let hit = target.points.iter().position(|point| {
            let px = plot_x + plot_w * f64::from(point.x);
            let py = plot_y + plot_h * (1.0 - f64::from(point.y));
            (lx - px).hypot(ly - py) <= 10.0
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
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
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
        if !plot_w.is_finite() || !plot_h.is_finite() || plot_w <= 0.0 || plot_h <= 0.0 {
            return None;
        }
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
        let mut next_x = (((lx - plot_x) / plot_w).clamp(0.0, 1.0)) as f32;
        let next_y = (1.0 - (((ly - plot_y) / plot_h).clamp(0.0, 1.0))) as f32;
        if !next_x.is_finite() || !next_y.is_finite() {
            return None;
        }
        // Endpoints pin to the domain edges; inner points stay between
        // their neighbors so the curve stays monotone in x.
        if is_first || is_last {
            next_x = current_x;
        } else if min_x <= max_x {
            next_x = next_x.clamp(min_x, max_x);
        } else {
            next_x = current_x;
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
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(target.paint_transform, x, y);
        let (plot_x, plot_y, plot_w, plot_h) = self.curve_plot(&target);
        let hit = target.points.iter().any(|point| {
            let px = plot_x + plot_w * f64::from(point.x);
            let py = plot_y + plot_h * (1.0 - f64::from(point.y));
            (lx - px).hypot(ly - py) <= 10.0
        });
        if hit {
            return None;
        }
        if !plot_w.is_finite() || !plot_h.is_finite() || plot_w <= 0.0 || plot_h <= 0.0 {
            return None;
        }
        let x_fraction = (((lx - plot_x) / plot_w).clamp(0.0, 1.0)) as f32;
        if !x_fraction.is_finite() {
            return None;
        }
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
        let y_fraction = (1.0 - ((ly - plot_y) / plot_h).clamp(0.0, 1.0)) as f32;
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
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(target.paint_transform, x, y);
        let track_x = f64::from(target.x + 12.0);
        let track_w = f64::from((target.width - 24.0).max(1.0));
        let track_y = f64::from(target.y + (target.height - 24.0) / 2.0);
        let in_band = ly >= track_y - 8.0 && ly <= track_y + 24.0 + 8.0;
        if !in_band {
            return false;
        }
        let hit = target.stops.iter().position(|stop| {
            let handle_x = track_x + track_w * f64::from(stop.position / 100.0);
            (lx - handle_x).abs() <= 8.0
        });
        if let Some(stop_index) = hit {
            self.active_gradient_drag = Some((target.identity.clone(), stop_index));
            self.invalidate_paint_cache();
            return true;
        }
        false
    }

    pub(crate) fn gradient_target_at(&self, x: f64, y: f64) -> Option<GradientPickerBounds> {
        self.gradient_picker_bounds
            .iter()
            .rev()
            .find(|bounds| {
                let (lx, ly) = crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                lx >= f64::from(bounds.x)
                    && ly >= f64::from(bounds.y)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
    }

    /// Continues a gradient stop drag, returning the updated CSS string.
    pub fn update_gradient_drag(&mut self, x: f64) -> Option<(ViewId, String)> {
        if !x.is_finite() {
            return None;
        }
        let (identity, stop_index) = self.active_gradient_drag.as_ref()?;
        let bounds = self
            .gradient_picker_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .cloned()?;
        let (lx, _) = crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, 0.0);
        let track_x = f64::from(bounds.x + 12.0);
        let track_w = f64::from((bounds.width - 24.0).max(1.0));
        let position = (((lx - track_x) / track_w) * 100.0).clamp(0.0, 100.0) as f32;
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
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(target.paint_transform, x, y);
        let track_x = f64::from(target.x + 12.0);
        let track_w = f64::from((target.width - 24.0).max(1.0));
        let track_y = f64::from(target.y + (target.height - 24.0) / 2.0);
        if ly < track_y || ly > track_y + 24.0 {
            return None;
        }
        let hit = target.stops.iter().any(|stop| {
            let handle_x = track_x + track_w * f64::from(stop.position / 100.0);
            (lx - handle_x).abs() <= 8.0
        });
        if hit {
            return None;
        }
        let position = (((lx - track_x) / track_w) * 100.0).clamp(0.0, 100.0) as f32;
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
}

#[cfg(test)]
mod curve_drag_tests {
    use crate::view::{CurvePoint, NodePath, ViewId};
    use crate::widgets::WidgetRenderer;
    use super::CurveEditorBounds;

    #[test]
    fn update_curve_drag_does_not_panic_when_neighbors_are_closer_than_margin() {
        let mut renderer = WidgetRenderer::new();
        let identity = NodePath::default();
        renderer.curve_editor_bounds.push(CurveEditorBounds {
            id: ViewId(1),
            identity: identity.clone(),
            points: vec![
                CurvePoint::new(0.0, 0.0),
                CurvePoint::new(0.500, 0.3),
                CurvePoint::new(0.502, 0.5),
                CurvePoint::new(0.504, 0.7),
                CurvePoint::new(1.0, 1.0),
            ],
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        renderer.active_curve_drag = Some((identity, 2));
        let updated = renderer.update_curve_drag(120.0, 80.0);
        assert!(updated.is_some());
        assert!(renderer.update_curve_drag(f64::NAN, 80.0).is_none());
    }
}
