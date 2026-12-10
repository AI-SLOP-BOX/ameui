#![allow(clippy::too_many_arguments)]

use super::super::*;

impl WidgetRenderer {
    pub(super) fn paint_stepper_and_pagination(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        theme: &Theme,
    ) -> Result<bool, String> {
        match &node.kind {
            ViewKind::Stepper {
                value,
                step,
                min,
                max,
                disabled,
                ..
            } => {
                let button_size = 28.0;
                let value_x = x + button_size + 6.0;
                let value_width = (bounds.size.width - 2.0 * button_size - 12.0).max(8.0);
                let row = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    theme.input_radius,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.input_background,
                    None,
                    &row,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.input_border,
                    None,
                    &row,
                );
                let minus = vello::kurbo::RoundedRect::new(
                    f64::from(x + 2.0),
                    f64::from(y + 2.0),
                    f64::from(x + button_size - 2.0),
                    f64::from(y + bounds.size.height - 2.0),
                    theme.control_radius,
                );
                let plus = vello::kurbo::RoundedRect::new(
                    f64::from(value_x + value_width + 6.0 + 2.0),
                    f64::from(y + 2.0),
                    f64::from(value_x + value_width + 6.0 + button_size - 2.0),
                    f64::from(y + bounds.size.height - 2.0),
                    theme.control_radius,
                );
                let (button_fill, glyph_color) = if *disabled {
                    (theme.disabled_button, theme.disabled_text)
                } else {
                    (theme.secondary_button, theme.secondary_button_text)
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, button_fill, None, &minus);
                scene.fill(Fill::NonZero, Affine::IDENTITY, button_fill, None, &plus);
                if !*disabled {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(0.75),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &minus,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(0.75),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &plus,
                    );
                }
                let (minus_width, minus_height) = self.measure_text("−", theme.body_font_size);
                self.draw_text(
                    scene,
                    "−",
                    x + (button_size - minus_width) * 0.5,
                    y + (bounds.size.height - minus_height) * 0.5,
                    minus_width + 2.0,
                    minus_height + 2.0,
                    theme.body_font_size,
                    glyph_color,
                    Wrap::None,
                );
                let (plus_width, plus_height) = self.measure_text("+", theme.body_font_size);
                let plus_center = value_x + value_width + 6.0 + button_size * 0.5;
                self.draw_text(
                    scene,
                    "+",
                    plus_center - plus_width * 0.5,
                    y + (bounds.size.height - plus_height) * 0.5,
                    plus_width + 2.0,
                    plus_height + 2.0,
                    theme.body_font_size,
                    glyph_color,
                    Wrap::None,
                );
                let formatted = if value.fract() == 0.0 {
                    format!("{}", *value as i64)
                } else {
                    format!("{value:.2}")
                };
                // REQ-486: when the row is clamped to a narrow panel the
                // value segment shrinks; ellipsize the number to that segment
                // so it never paints over the −/+ glyphs.
                let fitted = self.fit_text_with_overflow(
                    &formatted,
                    value_width,
                    theme.body_font_size * 0.9,
                    crate::view::TextOverflow::Ellipsis,
                );
                let (text_width, text_height) =
                    self.measure_text(&fitted, theme.body_font_size * 0.9);
                self.draw_text(
                    scene,
                    &fitted,
                    value_x + (value_width - text_width) * 0.5,
                    y + (bounds.size.height - text_height) * 0.5,
                    text_width + 2.0,
                    text_height + 2.0,
                    theme.body_font_size * 0.9,
                    theme.text,
                    Wrap::None,
                );
                if !self.preserve_interaction_metadata {
                    self.stepper_bounds.push(StepperBounds {
                        id: node.id,
                        value: *value,
                        step: *step,
                        min: *min,
                        max: *max,
                        disabled: *disabled,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                if !*disabled && self.focused_button.as_ref() == Some(&node.identity) {
                    let ring = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + bounds.size.width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        theme.control_radius,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                if !*disabled && !self.preserve_interaction_metadata {
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                        is_pagination: false,
                        is_timeline: false,
                    });
                }
                Ok(true)
            }
            ViewKind::Pagination {
                page, total_pages, ..
            } => {
                let button_width = 32.0;
                let focused = self.focused_pagination.as_ref() == Some(&node.identity);
                if focused {
                    let ring = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + bounds.size.width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        theme.control_radius,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                let row = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    theme.control_radius,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &row);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &row,
                );
                let draw_nav = |renderer: &mut Self, scene: &mut Scene, glyph: &str, cx: f32| {
                    let (glyph_width, glyph_height) =
                        renderer.measure_text(glyph, theme.body_font_size);
                    renderer.draw_text(
                        scene,
                        glyph,
                        cx - glyph_width * 0.5,
                        y + (bounds.size.height - glyph_height) * 0.5,
                        glyph_width + 2.0,
                        glyph_height + 2.0,
                        theme.body_font_size,
                        theme.secondary_button_text,
                        Wrap::None,
                    );
                };
                draw_nav(self, scene, "◀", x + button_width * 0.5);
                draw_nav(self, scene, "▶", x + bounds.size.width - button_width * 0.5);
                let label = format!("{} / {}", page, total_pages);
                let (label_width, label_height) =
                    self.measure_text(&label, theme.body_font_size * 0.9);
                self.draw_text(
                    scene,
                    &label,
                    x + (bounds.size.width - label_width) * 0.5,
                    y + (bounds.size.height - label_height) * 0.5,
                    label_width + 2.0,
                    label_height + 2.0,
                    theme.body_font_size * 0.9,
                    theme.text,
                    Wrap::None,
                );
                if !self.preserve_interaction_metadata {
                    self.pagination_bounds.push(PaginationBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        page: *page,
                        total_pages: *total_pages,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                        is_pagination: true,
                        is_timeline: false,
                    });
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
