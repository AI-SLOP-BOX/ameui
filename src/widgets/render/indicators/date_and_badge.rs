use super::super::*;

impl WidgetRenderer {
    pub(super) fn paint_date_and_badge(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        origin: [f32; 2],
        states: &mut ViewStateStore,
        theme: &Theme,
    ) -> Result<bool, String> {
        let [x, y] = origin;
        match &node.kind {
            ViewKind::DatePicker { date, action_id: _ } => {
                let Some((year, month, _day)) = crate::view::parse_iso_date(date) else {
                    return Err("date picker state must use a valid YYYY-MM-DD date".to_owned());
                };
                let displayed_state = states
                    .state_for(&node.identity, DisplayedMonth::new(year, month))
                    .map_err(|error| error.to_string())?;
                // Node-scoped navigation must not freeze the picker on an old
                // month when the bound date changes externally (for example a
                // "Today" action or a host reset). Follow the new bound month,
                // while keeping user navigation for an unchanged bound date.
                let bound_month = (year, month);
                let bound_changed = self
                    .date_picker_bound_months
                    .insert(node.identity.clone(), bound_month)
                    .is_some_and(|previous| previous != bound_month);
                if bound_changed {
                    displayed_state.update(|displayed| *displayed = DisplayedMonth::new(year, month));
                }
                let displayed = displayed_state.get();
                let origin_x = x + 4.0;
                let header_y = y + 4.0;
                let header_height = 26.0;
                let grid_y = header_y + header_height + 2.0;
                // REQ-470: the layout now caps the picker at its parent's
                // content width. Derive the seven-column pitch from the
                // measured bounds so the painted grid follows that cap
                // instead of spilling past it. At the intrinsic 232px width
                // this is exactly 32px, so normal-width rendering is
                // unchanged.
                let cell = ((bounds.size.width - 8.0) / 7.0).clamp(1.0, 32.0);

                // Header: ◀ / month label / ▶
                let nav_color = theme.secondary_text;
                let prev_arrow = vello::kurbo::RoundedRect::new(
                    f64::from(origin_x),
                    f64::from(header_y),
                    f64::from(origin_x + 24.0),
                    f64::from(header_y + header_height),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &prev_arrow,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(0.75),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &prev_arrow,
                );
                self.draw_text(
                    scene,
                    "◀",
                    origin_x + 7.0,
                    header_y + 5.0,
                    12.0,
                    header_height - 8.0,
                    theme.body_font_size * 0.85,
                    nav_color,
                    Wrap::None,
                );
                let next_arrow = vello::kurbo::RoundedRect::new(
                    f64::from(origin_x + 7.0 * cell - 24.0),
                    f64::from(header_y),
                    f64::from(origin_x + 7.0 * cell),
                    f64::from(header_y + header_height),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &next_arrow,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(0.75),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &next_arrow,
                );
                self.draw_text(
                    scene,
                    "▶",
                    origin_x + 7.0 * cell - 17.0,
                    header_y + 5.0,
                    12.0,
                    header_height - 8.0,
                    theme.body_font_size * 0.85,
                    nav_color,
                    Wrap::None,
                );
                let label = format!("{} {}", displayed.month_name(), displayed.year);
                let (label_width, label_height) =
                    self.measure_text(&label, theme.body_font_size * 0.9);
                self.draw_text(
                    scene,
                    &label,
                    origin_x + (7.0 * cell - label_width) * 0.5,
                    header_y + (header_height - label_height) * 0.5,
                    label_width + 2.0,
                    label_height + 2.0,
                    theme.body_font_size * 0.9,
                    theme.text,
                    Wrap::None,
                );

                // Weekday header: Mon..Sun.
                for (index, name) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
                    let (text_width, text_height) =
                        self.measure_text(name, theme.caption_font_size);
                    let cell_x = origin_x + index as f32 * cell;
                    self.draw_text(
                        scene,
                        name,
                        cell_x + (cell - text_width) * 0.5,
                        grid_y + (22.0 - text_height) * 0.5,
                        text_width + 2.0,
                        text_height + 2.0,
                        theme.caption_font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                }

                // Day grid: leading blanks + 1..=days.
                let first_weekday = displayed.first_weekday_index();
                let days = crate::view::days_in_month(displayed.year, displayed.month);
                for day in 1..=days {
                    let slot = first_weekday + day - 1;
                    let column = slot % 7;
                    let week = slot / 7;
                    let cell_x = origin_x + column as f32 * cell;
                    let cell_y = grid_y + 22.0 + week as f32 * 30.0;
                    let is_selected =
                        date == &crate::view::iso_date(displayed.year, displayed.month, day);
                    let (cell_width, cell_height) =
                        self.measure_text(&day.to_string(), theme.body_font_size * 0.85);
                    let background = if is_selected {
                        Some(theme.accent)
                    } else {
                        None
                    };
                    if let Some(background) = background {
                        let highlight = RoundedRect::new(
                            f64::from(cell_x + 2.0),
                            f64::from(cell_y),
                            f64::from(cell_x + cell - 2.0),
                            f64::from(cell_y + 28.0),
                            4.0,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            background,
                            None,
                            &highlight,
                        );
                    }
                    let color = if is_selected {
                        theme.accent_text
                    } else {
                        theme.text
                    };
                    self.draw_text(
                        scene,
                        &day.to_string(),
                        cell_x + (cell - cell_width) * 0.5,
                        cell_y + (28.0 - cell_height) * 0.5,
                        cell_width + 2.0,
                        cell_height + 2.0,
                        theme.body_font_size * 0.85,
                        color,
                        Wrap::None,
                    );
                }

                if !self.preserve_interaction_metadata {
                    self.date_picker_bounds.push(DatePickerBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        displayed: displayed_state.clone(),
                        origin_x,
                        header_y,
                        header_height,
                        grid_y,
                        cell,
                        first_weekday,
                        days,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                Ok(true)
            }
            ViewKind::Badge { text, tone } => {
                let font_size = self.theme.caption_font_size;
                // REQ-419: ellipsize to the badge's (parent-clamped) width.
                let fitted = self.fit_text_with_overflow(
                    text,
                    (bounds.size.width - 16.0).max(1.0),
                    font_size,
                    crate::view::TextOverflow::Ellipsis,
                );
                let text = fitted.as_str();
                let (text_width, text_height) = self.measure_text(text, font_size);
                let pill = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    f64::from(bounds.size.height * 0.5),
                );
                let (fill, text_color) = match tone {
                    BadgeTone::Neutral => (theme.secondary_button, theme.secondary_button_text),
                    BadgeTone::Primary => (theme.accent, theme.accent_text),
                    BadgeTone::Destructive => (theme.destructive_button, theme.destructive_text),
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &pill);
                let badge_border = match tone {
                    BadgeTone::Neutral => Some(theme.surface_border),
                    BadgeTone::Primary => Some(Color::from_rgba8(255, 255, 255, 36)),
                    BadgeTone::Destructive => {
                        let d = theme.destructive_text.to_rgba8();
                        Some(Color::from_rgba8(d.r, d.g, d.b, 72))
                    }
                };
                if let Some(border) = badge_border {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(0.75),
                        Affine::IDENTITY,
                        border,
                        None,
                        &pill,
                    );
                }
                self.draw_text(
                    scene,
                    text,
                    x + (bounds.size.width - text_width) * 0.5,
                    y + (bounds.size.height - text_height) * 0.5,
                    text_width + 2.0,
                    text_height + 2.0,
                    font_size,
                    text_color,
                    Wrap::None,
                );
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(test)]
mod date_picker_displayed_month_tests {
    use super::*;

    fn draw_picker(
        renderer: &mut WidgetRenderer,
        states: &mut ViewStateStore,
        date: &str,
    ) -> crate::view::ViewTree {
        let tree = crate::view::View::DatePicker(crate::view::DatePickerView::new(date))
            .build()
            .expect("date picker builds")
            .tree;
        renderer
            .draw(
                &mut vello::Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 320,
                    height: 320,
                },
                states,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("date picker draws");
        tree
    }

    #[test]
    fn displayed_month_follows_an_externally_changed_bound_date() {
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        let _ = draw_picker(&mut renderer, &mut states, "2026-01-15");
        let identity = renderer.date_picker_bounds[0].identity.clone();
        // User navigates to February without picking a day yet.
        renderer.shift_displayed_month(&identity, 1);
        assert_eq!(
            renderer.date_picker_bounds[0].displayed.get(),
            DisplayedMonth::new(2026, 2)
        );

        // The host then pushes a new bound date in March ("Today" button, reset,
        // restore, ...). The picker must show March instead of staying on Feb.
        let _ = draw_picker(&mut renderer, &mut states, "2026-03-10");
        assert_eq!(
            renderer.date_picker_bounds[0].displayed.get(),
            DisplayedMonth::new(2026, 3),
            "a changed bound date must re-sync the displayed month"
        );

        // Navigating away again while the bound date is stable still works.
        renderer.shift_displayed_month(&identity, -1);
        let _ = draw_picker(&mut renderer, &mut states, "2026-03-10");
        assert_eq!(
            renderer.date_picker_bounds[0].displayed.get(),
            DisplayedMonth::new(2026, 2),
            "user navigation must survive a repaint with the same bound date"
        );
    }
}
