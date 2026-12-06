use super::*;
use vello::Scene;
use vello::kurbo::{Affine, RoundedRect};
use vello::peniko::{Color, Fill};

impl WidgetRenderer {
    pub(crate) fn draw_open_select_menu(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        viewport_height: f32,
    ) {
        let Some(identity) = self.open_select.as_ref() else {
            return;
        };
        let Some(select) = self
            .select_bounds
            .iter()
            .find(|select| &select.identity == identity)
            .cloned()
        else {
            self.open_select = None;
            return;
        };
        if select.disabled {
            self.open_select = None;
            return;
        }
        let row_height = 32.0_f32;
        let search_height = if select.searchable { 36.0 } else { 0.0 };
        let filtered =
            crate::widgets::select_filtered_indices(&select.options, &self.select_search_query);
        if self.select_menu_cursor >= filtered.len() {
            self.select_menu_cursor = filtered.len().saturating_sub(1);
        }
        let below_y = select.y + select.height + 4.0 + search_height;
        let available_below = (viewport_height - 8.0 - below_y).max(0.0);
        let available_above = (select.y - 32.0 - search_height).max(0.0);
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
            select.y - 4.0 - search_height - row_height * visible_count.max(1) as f32
        } else {
            below_y - search_height
        };
        if let Some(bounds) = self
            .select_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == select.identity)
        {
            bounds.menu_y = top;
            bounds.menu_start = start;
            bounds.visible_count = end.saturating_sub(start);
            bounds.menu_filtered = filtered.clone();
        }
        let bottom = top + search_height + row_height * visible_count.max(1) as f32;
        let menu = RoundedRect::new(
            f64::from(select.x),
            f64::from(top),
            f64::from(select.x + select.width),
            f64::from(bottom),
            8.0,
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &menu);
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.surface_border,
            None,
            &menu,
        );
        let font_size = theme.body_font_size;
        if select.searchable {
            let search_box = RoundedRect::new(
                f64::from(select.x + 6.0),
                f64::from(top + 5.0),
                f64::from(select.x + select.width - 6.0),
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
            let search_width = (select.width - 28.0).max(1.0);
            self.draw_text(
                scene,
                &search_text,
                select.x + 14.0,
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
                let underline_left = select.x + 14.0 + start_x.min(end_x).min(search_width);
                let underline_right = (select.x + 14.0 + start_x.max(end_x).min(search_width))
                    .max(underline_left + 1.0);
                let underline_top = search_top + search_text_height - 0.5;
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.accent,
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
            let search_cursor_rect = Some((
                (select.x + 14.0 + caret_local_x).min(select.x + 14.0 + search_width),
                search_top,
                1.0,
                search_text_height.max(font_size * 1.35),
            ));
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
                select.x + 12.0,
                top + search_height + (row_height - text_height) / 2.0,
                select.width - 24.0,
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
            let highlighted = row == self.select_menu_cursor;
            if highlighted || option.id == select.selected {
                let highlight = RoundedRect::new(
                    f64::from(select.x + 3.0),
                    f64::from(y + 2.0),
                    f64::from(select.x + select.width - 3.0),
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
            }
            let (_, text_height) = self.measure_text(&option.label, font_size);
            self.draw_text(
                scene,
                &option.label,
                select.x + 12.0,
                y + (row_height - text_height) / 2.0,
                select.width - 24.0,
                text_height + 2.0,
                font_size,
                theme.text,
                Wrap::None,
            );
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
            return;
        };
        let Some(bounds) = self
            .context_menu_bounds
            .iter()
            .find(|bounds| bounds.identity == open.identity)
            .cloned()
        else {
            self.open_context_menu = None;
            return;
        };
        let width = bounds
            .items
            .iter()
            .map(|item| self.measure_text(&item.label, theme.body_font_size).0 + 48.0)
            .fold(184.0_f32, f32::max)
            .min(360.0)
            .min(viewport_width.max(1.0));
        let visible_rows = bounds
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
                .min(bounds.items.len().saturating_sub(visible_rows));
        }

        let shadow = RoundedRect::new(
            f64::from(x + 2.0),
            f64::from(y + 3.0),
            f64::from(x + width + 2.0),
            f64::from(y + height + 3.0),
            9.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(0, 0, 0, 64),
            None,
            &shadow,
        );
        let panel = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &panel);
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.surface_border,
            None,
            &panel,
        );
        for (index, item) in bounds
            .items
            .iter()
            .enumerate()
            .skip(open.start_index)
            .take(visible_rows)
        {
            let row_y = y + 6.0 + (index - open.start_index) as f32 * 32.0;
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
            }
            self.draw_text(
                scene,
                &item.label,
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
    }
}
