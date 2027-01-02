use super::*;
use vello::Scene;
use vello::kurbo::{Affine, RoundedRect};
use vello::peniko::Fill;

impl WidgetRenderer {
    pub(crate) fn draw_open_select_menu(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        viewport_width: f32,
        viewport_height: f32,
    ) {
        let Some(identity) = self.open_select.as_ref() else {
            self.select_popover_opened_at = None;
            return;
        };
        let Some(select) = self
            .select_bounds
            .iter()
            .find(|select| &select.identity == identity)
            .cloned()
        else {
            self.close_select_menu();
            return;
        };
        if select.disabled {
            self.close_select_menu();
            return;
        }
        let p0 = select.paint_transform
            * vello::kurbo::Point::new(f64::from(select.x), f64::from(select.y));
        let p1 = select.paint_transform
            * vello::kurbo::Point::new(
                f64::from(select.x + select.width),
                f64::from(select.y + select.height),
            );
        let trig_x = p0.x.min(p1.x) as f32;
        let trig_y = p0.y.min(p1.y) as f32;
        let trig_w = (p0.x - p1.x).abs().max(1.0) as f32;
        let trig_h = (p0.y - p1.y).abs().max(1.0) as f32;
        let menu_scale = (trig_h / select.height.max(1.0)).max(0.25);
        let menu_width = trig_w.min((viewport_width - 16.0).max(1.0));
        let menu_x = trig_x.clamp(8.0, (viewport_width - menu_width - 8.0).max(8.0));
        let row_height = 32.0_f32 * menu_scale;
        let search_height = if select.searchable {
            36.0 * menu_scale
        } else {
            0.0
        };
        let gap = 4.0 * menu_scale;
        let filtered =
            crate::widgets::select_filtered_indices(&select.options, &self.select_search_query);
        if self.select_menu_cursor >= filtered.len() {
            self.select_menu_cursor = filtered.len().saturating_sub(1);
        }
        let below_y = trig_y + trig_h + gap + search_height;
        let available_below = (viewport_height - 8.0 - below_y).max(0.0);
        let available_above = (trig_y - row_height - search_height).max(0.0);
        let rows_below = (available_below / row_height).floor() as usize;
        let rows_above = (available_above / row_height).floor() as usize;
        let show_above = rows_above > rows_below;
        let visible_count = filtered
            .len()
            .min(10)
            .min(rows_below.max(rows_above).max(1));
        let max_start = filtered.len().saturating_sub(visible_count);
        // Keep the keyboard-highlighted row visible within the window.
        if self.select_menu_cursor < self.select_menu_scroll {
            self.select_menu_scroll = self.select_menu_cursor;
        } else if self.select_menu_cursor >= self.select_menu_scroll + visible_count {
            self.select_menu_scroll = self.select_menu_cursor + 1 - visible_count;
        }
        self.select_menu_scroll = self.select_menu_scroll.min(max_start);
        let start = self.select_menu_scroll;
        let end = (start + visible_count).min(filtered.len());
        let top = if show_above {
            trig_y - gap - search_height - row_height * visible_count.max(1) as f32
        } else {
            below_y - search_height
        };
        if let Some(bounds) = self
            .select_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == select.identity)
        {
            bounds.menu_x = menu_x;
            bounds.menu_y = top;
            bounds.menu_width = menu_width;
            bounds.menu_scale = menu_scale;
            bounds.menu_start = start;
            bounds.visible_count = end.saturating_sub(start);
            bounds.menu_filtered = filtered.clone();
        }
        let bottom = top + search_height + row_height * visible_count.max(1) as f32;
        let _menu = RoundedRect::new(
            f64::from(menu_x),
            f64::from(top),
            f64::from(menu_x + menu_width),
            f64::from(bottom),
            8.0,
        );
        let menu_shadow = crate::view::SoftShadowSpec::new([0.0, 4.0], 12.0, 36, 24.0, 18);
        shadow_paint::paint_soft_shadow(
            scene,
            &menu_shadow,
            menu_x,
            top,
            menu_width,
            bottom - top,
            8.0,
        );
        let now = self.animation_now();
        let opened_at = match &self.select_popover_opened_at {
            Some((id, ts)) if id == &select.identity => *ts,
            _ => {
                self.select_popover_opened_at = Some((select.identity.clone(), now));
                now
            }
        };
        let elapsed_ms = now.saturating_duration_since(opened_at).as_millis() as u64;
        let duration_ms = if self.reduced_motion { 0 } else { 150 };
        let popover_p =
            crate::widgets::popover_motion::popover_phase(elapsed_ms, duration_ms, true);
        let morph = crate::widgets::popover_motion::interpolate_rect(
            [trig_x, trig_y, trig_w, trig_h],
            [menu_x, top, menu_width, bottom - top],
            popover_p,
        );
        let morph_menu = RoundedRect::new(
            f64::from(morph[0]),
            f64::from(morph[1]),
            f64::from(morph[0] + morph[2]),
            f64::from(morph[1] + morph[3]),
            8.0,
        );
        let needs_popover_layer = !self.reduced_motion && popover_p < 1.0;
        if needs_popover_layer {
            self.active_time_animations.set(true);
            scene.push_layer(
                vello::peniko::Fill::NonZero,
                vello::peniko::Mix::Normal,
                popover_p,
                Affine::IDENTITY,
                &morph_menu,
            );
        }
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            theme.surface,
            None,
            &morph_menu,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.surface_border,
            None,
            &morph_menu,
        );
        let font_size = theme.body_font_size * menu_scale;
        if select.searchable {
            let search_box = RoundedRect::new(
                f64::from(menu_x + 6.0),
                f64::from(top + 5.0),
                f64::from(menu_x + menu_width - 6.0),
                f64::from(top + search_height - 5.0),
                5.0,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.input_background,
                None,
                &search_box,
            );
            let empty_query =
                self.select_search_query.is_empty() && self.select_search_preedit.is_empty();
            let search_text = if empty_query {
                "Search…".to_owned()
            } else {
                format!("{}{}", self.select_search_query, self.select_search_preedit)
            };
            let (_, search_text_height) = self.measure_text(&search_text, font_size);
            let search_top = top + 11.0 + (search_height - 22.0 - search_text_height) / 2.0;
            let search_width = (menu_width - 28.0).max(1.0);
            self.draw_text(
                scene,
                &search_text,
                menu_x + 14.0,
                search_top,
                search_width,
                search_text_height + 2.0,
                font_size,
                if empty_query {
                    theme.secondary_text
                } else {
                    theme.text
                },
                Wrap::None,
            );
            if !self.select_search_preedit.is_empty() {
                let committed_query = self.select_search_query.clone();
                let start_x = if committed_query.is_empty() {
                    0.0
                } else {
                    self.single_line_caret_x(
                        &search_text,
                        font_size,
                        search_width,
                        committed_query.len(),
                        Affinity::Before,
                    )
                    .unwrap_or_else(|| self.measure_text(&committed_query, font_size).0)
                };
                let end_x = self
                    .single_line_caret_x(
                        &search_text,
                        font_size,
                        search_width,
                        search_text.len(),
                        Affinity::Before,
                    )
                    .unwrap_or_else(|| self.measure_text(&search_text, font_size).0);
                let underline_left = menu_x + 14.0 + start_x.min(end_x).min(search_width);
                let underline_right = (menu_x + 14.0 + start_x.max(end_x).min(search_width))
                    .max(underline_left + 1.0);
                let underline_top = search_top + search_text_height - 2.0;
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.ime_underline,
                    None,
                    &Rect::new(
                        f64::from(underline_left),
                        f64::from(underline_top),
                        f64::from(underline_right),
                        f64::from(underline_top + 2.0),
                    ),
                );
            }
            let caret_local_x = if empty_query {
                0.0
            } else {
                self.single_line_caret_x(
                    &search_text,
                    font_size,
                    search_width,
                    search_text.len(),
                    Affinity::Before,
                )
                .unwrap_or_else(|| self.measure_text(&search_text, font_size).0)
            };
            let caret_x = (menu_x + 14.0 + caret_local_x).min(menu_x + 14.0 + search_width);
            let caret_h = search_text_height.max(font_size * 1.35);
            if self.caret_visible || !self.select_search_preedit.is_empty() {
                let caret_color = if self.select_search_preedit.is_empty() {
                    theme.text
                } else {
                    theme.ime_underline
                };
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    caret_color,
                    None,
                    &Rect::new(
                        f64::from(caret_x),
                        f64::from(search_top),
                        f64::from(caret_x + 1.5),
                        f64::from(search_top + caret_h),
                    ),
                );
            }
            let ime_anchor_local_x = if self.select_search_preedit.is_empty() {
                caret_local_x
            } else if self.select_search_query.is_empty() {
                0.0
            } else {
                let committed_query = self.select_search_query.clone();
                self.single_line_caret_x(
                    &search_text,
                    font_size,
                    search_width,
                    committed_query.len(),
                    Affinity::Before,
                )
                .unwrap_or_else(|| self.measure_text(&committed_query, font_size).0)
            };
            let ime_anchor_x =
                (menu_x + 14.0 + ime_anchor_local_x).min(menu_x + 14.0 + search_width);
            let search_cursor_rect = Some((ime_anchor_x, search_top, 1.0, caret_h));
            if let Some(bounds) = self
                .select_bounds
                .iter_mut()
                .find(|bounds| bounds.identity == select.identity)
            {
                bounds.search_ime_cursor_rect = search_cursor_rect;
            }
        }
        if filtered.is_empty() {
            let (_, text_height) = self.measure_text("No results", font_size);
            self.draw_text(
                scene,
                "No results",
                menu_x + 12.0,
                top + search_height + (row_height - text_height) / 2.0,
                menu_width - 24.0,
                text_height + 2.0,
                font_size,
                theme.secondary_text,
                Wrap::None,
            );
        }
        let rows_top = top + search_height;
        for (row, option_index) in filtered.iter().enumerate().take(end).skip(start) {
            let option = &select.options[*option_index];
            let y = rows_top + row_height * (row - start) as f32;
            let highlighted = !option.disabled && row == self.select_menu_cursor;
            if highlighted || option.id == select.selected {
                let highlight = RoundedRect::new(
                    f64::from(menu_x + 3.0),
                    f64::from(y + 2.0),
                    f64::from(menu_x + menu_width - 3.0),
                    f64::from(y + row_height - 2.0),
                    5.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if highlighted {
                        theme.secondary_button_hover
                    } else {
                        theme.secondary_button
                    },
                    None,
                    &highlight,
                );
                if highlighted {
                    let pill = RoundedRect::new(
                        f64::from(menu_x + 4.0),
                        f64::from(y + 6.0),
                        f64::from(menu_x + 6.5),
                        f64::from(y + row_height - 6.0),
                        1.25,
                    );
                    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &pill);
                }
            }
            let (_, text_height) = self.measure_text(&option.label, font_size);
            self.draw_text(
                scene,
                &option.label,
                menu_x + 14.0,
                y + (row_height - text_height) / 2.0,
                (menu_width - 36.0).max(1.0),
                text_height + 2.0,
                font_size,
                if option.disabled {
                    theme.secondary_text
                } else {
                    theme.text
                },
                Wrap::None,
            );
            if option.id == select.selected {
                let (cw, ch) = self.measure_text("✓", font_size);
                self.draw_text(
                    scene,
                    "✓",
                    (menu_x + menu_width - cw - 10.0).max(menu_x + 4.0),
                    y + (row_height - ch) / 2.0,
                    cw + 2.0,
                    ch + 2.0,
                    font_size,
                    theme.accent,
                    Wrap::None,
                );
            }
        }
        if needs_popover_layer {
            scene.pop_layer();
        }
    }

    pub(crate) fn draw_open_context_menu(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        viewport_width: f32,
        viewport_height: f32,
    ) {
        let Some(open) = self.open_context_menu.clone() else {
            self.context_popover_opened_at = None;
            return;
        };
        let width = open
            .items
            .iter()
            .map(|item| self.measure_text(&item.label, theme.body_font_size).0 + 56.0)
            .fold(184.0_f32, f32::max)
            .min(360.0)
            .min(viewport_width.max(1.0));
        let visible_rows = open
            .items
            .len()
            .min(12)
            .min((((viewport_height - 20.0).max(32.0) / 32.0).floor()) as usize);
        let height = visible_rows as f32 * 32.0 + 12.0;
        let max_x = (viewport_width - width - 4.0).max(4.0);
        let max_y = (viewport_height - height - 4.0).max(4.0);
        let x = if open.anchor_x.is_finite() {
            open.anchor_x.clamp(4.0, max_x)
        } else {
            4.0
        };
        let y = if open.anchor_y.is_finite() {
            open.anchor_y.clamp(4.0, max_y)
        } else {
            4.0
        };
        if let Some(open) = &mut self.open_context_menu {
            open.x = x;
            open.y = y;
            open.width = width;
            open.height = height;
            open.start_index = open
                .start_index
                .max(open.selected.saturating_add(1).saturating_sub(visible_rows));
            open.start_index = open
                .start_index
                .min(open.items.len().saturating_sub(visible_rows));
        }

        let now = self.animation_now();
        let opened_at = match &self.context_popover_opened_at {
            Some((id, ts)) if id == &open.identity => *ts,
            _ => {
                self.context_popover_opened_at = Some((open.identity.clone(), now));
                now
            }
        };
        let elapsed_ms = now.saturating_duration_since(opened_at).as_millis() as u64;
        let duration_ms = if self.reduced_motion { 0 } else { 140 };
        let popover_p =
            crate::widgets::popover_motion::popover_phase(elapsed_ms, duration_ms, true);
        let morph = crate::widgets::popover_motion::interpolate_rect(
            [open.anchor_x, open.anchor_y, 0.0, 0.0],
            [x, y, width, height],
            popover_p,
        );
        let ctx_shadow = crate::view::SoftShadowSpec::new([0.0, 4.0], 14.0, 42, 26.0, 20);
        shadow_paint::paint_soft_shadow(
            scene,
            &ctx_shadow,
            morph[0],
            morph[1],
            morph[2],
            morph[3],
            8.0,
        );
        let panel = RoundedRect::new(
            f64::from(morph[0]),
            f64::from(morph[1]),
            f64::from(morph[0] + morph[2]),
            f64::from(morph[1] + morph[3]),
            8.0,
        );
        let needs_popover_layer = !self.reduced_motion && popover_p < 1.0;
        if needs_popover_layer {
            self.active_time_animations.set(true);
            scene.push_layer(
                vello::peniko::Fill::NonZero,
                vello::peniko::Mix::Normal,
                popover_p,
                Affine::IDENTITY,
                &panel,
            );
        }
        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &panel);
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.surface_border,
            None,
            &panel,
        );
        for (index, item) in open
            .items
            .iter()
            .enumerate()
            .skip(open.start_index)
            .take(visible_rows)
        {
            let row_y = y + 6.0 + (index - open.start_index) as f32 * 32.0;
            if item.separator {
                let sep = RoundedRect::new(
                    f64::from(x + 10.0),
                    f64::from(row_y + 15.5),
                    f64::from(x + width - 10.0),
                    f64::from(row_y + 16.5),
                    0.5,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &sep,
                );
                continue;
            }
            if index == open.selected && !item.disabled {
                let highlight = RoundedRect::new(
                    f64::from(x + 5.0),
                    f64::from(row_y),
                    f64::from(x + width - 5.0),
                    f64::from(row_y + 30.0),
                    5.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button_hover,
                    None,
                    &highlight,
                );
                let pill = RoundedRect::new(
                    f64::from(x + 6.0),
                    f64::from(row_y + 5.0),
                    f64::from(x + 8.5),
                    f64::from(row_y + 25.0),
                    1.25,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &pill);
            }
            let label_text = if item.checked {
                format!("✓ {}", item.label)
            } else if !item.submenu.is_empty() {
                format!("{}  ›", item.label)
            } else {
                item.label.clone()
            };
            self.draw_text(
                scene,
                &label_text,
                x + 14.0,
                row_y + 4.0,
                width - 28.0,
                22.0,
                theme.body_font_size,
                if item.disabled {
                    theme.disabled_text
                } else {
                    theme.text
                },
                Wrap::None,
            );
        }
        if needs_popover_layer {
            scene.pop_layer();
        }
    }
}
