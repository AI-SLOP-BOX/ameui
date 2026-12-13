#![allow(clippy::too_many_arguments)]

use super::super::*;

impl WidgetRenderer {
    pub(super) fn paint_picker_and_accordion(
        &mut self,
        scene: &mut Scene,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<bool, String> {
        match &node.kind {
            ViewKind::Accordion {
                header,
                expanded: initial_expanded,
                ..
            } => {
                let expanded = self
                    .accordion_expanded
                    .get(&node.identity)
                    .copied()
                    .unwrap_or(*initial_expanded);
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let header_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + 36.0),
                    theme.control_radius,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if hovered.get() {
                        theme.secondary_button_hover
                    } else {
                        theme.surface
                    },
                    None,
                    &header_rect,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &header_rect,
                );
                let chevron = if expanded { "⌄" } else { "›" };
                let (chevron_width, chevron_height) =
                    self.measure_text(chevron, theme.body_font_size);
                self.draw_text(
                    scene,
                    chevron,
                    x + 10.0,
                    y + (36.0 - chevron_height) * 0.5,
                    chevron_width + 2.0,
                    chevron_height + 2.0,
                    theme.body_font_size,
                    theme.secondary_text,
                    Wrap::None,
                );
                let (label_width, label_height) = self.measure_text(header, theme.body_font_size);
                self.draw_text(
                    scene,
                    header,
                    x + 34.0,
                    y + (36.0 - label_height) * 0.5,
                    label_width + 2.0,
                    label_height + 2.0,
                    theme.body_font_size,
                    theme.text,
                    Wrap::None,
                );
                if !self.preserve_interaction_metadata {
                    self.accordion_bounds.push(AccordionBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        x,
                        y,
                        width: bounds.size.width,
                        header_height: 36.0,
                        hovered,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                if expanded {
                    for child in &node.children {
                        self.paint_node(
                            scene,
                            layout,
                            child,
                            states,
                            theme,
                            assets,
                            state_context,
                            x,
                            y + 36.0,
                            canvas,
                        )?;
                    }
                }
                Ok(true)
            }
            ViewKind::ColorPicker {
                color,
                action_id: _,
            } => {
                let Some(rgb) = crate::view::hex_to_rgb(color) else {
                    return Err("color picker state must use #RRGGBB".to_owned());
                };
                let (hue, saturation, value_channel) = rgb_to_hsv(rgb);
                let area_x = x + 4.0;
                let area_y = y + 4.0;
                let area_width = (bounds.size.width - 8.0).max(1.0);
                let area_height = 148.0_f32.min(bounds.size.height - 24.0).max(1.0);
                let hue_y = area_y + area_height + 8.0;
                let hue_height = 12.0;
                let hue_width = (bounds.size.width - 8.0).max(1.0);

                // Saturation/value field: hue base, white overlay left-to-right,
                // black overlay top-to-bottom.
                let hue_color = hsv_to_rgb(hue, 1.0, 1.0);
                let base =
                    vello::peniko::Color::from_rgb8(hue_color[0], hue_color[1], hue_color[2]);
                let field = RoundedRect::new(
                    f64::from(area_x),
                    f64::from(area_y),
                    f64::from(area_x + area_width),
                    f64::from(area_y + area_height),
                    4.0,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, base, None, &field);
                let white = vello::peniko::Gradient::new_linear(
                    (f64::from(area_x), f64::from(area_y)),
                    (f64::from(area_x + area_width), f64::from(area_y)),
                )
                .with_stops([
                    (0.0, vello::peniko::Color::from_rgba8(255, 255, 255, 255)),
                    (1.0, vello::peniko::Color::from_rgba8(255, 255, 255, 0)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &white, None, &field);
                let black = vello::peniko::Gradient::new_linear(
                    (f64::from(area_x), f64::from(area_y)),
                    (f64::from(area_x), f64::from(area_y + area_height)),
                )
                .with_stops([
                    (0.0, vello::peniko::Color::from_rgba8(0, 0, 0, 0)),
                    (1.0, vello::peniko::Color::from_rgba8(0, 0, 0, 255)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &black, None, &field);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &field,
                );
                // SV cursor. Clamp the center by its radius so the white
                // handle never spills past the field's top/right edges for
                // highly saturated/bright colors (REQ-417).
                let cursor_radius = 5.0_f32;
                let (cursor_x, cursor_y) = crate::widgets::clamp_picker_cursor_position(
                    area_x + saturation * area_width,
                    area_y + (1.0 - value_channel) * area_height,
                    area_x,
                    area_y,
                    area_width,
                    area_height,
                    cursor_radius,
                );
                let cursor = vello::kurbo::Circle::new(
                    (f64::from(cursor_x), f64::from(cursor_y)),
                    f64::from(cursor_radius),
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(255, 255, 255, 235),
                    None,
                    &cursor,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(0, 0, 0, 160),
                    None,
                    &cursor,
                );
                // Hue rainbow bar.
                let hue_bar = RoundedRect::new(
                    f64::from(area_x),
                    f64::from(hue_y),
                    f64::from(area_x + hue_width),
                    f64::from(hue_y + hue_height),
                    4.0,
                );
                let rainbow = vello::peniko::Gradient::new_linear(
                    (f64::from(area_x), f64::from(hue_y)),
                    (f64::from(area_x + hue_width), f64::from(hue_y)),
                )
                .with_stops([
                    (0.0, vello::peniko::Color::from_rgb8(255, 0, 0)),
                    (1.0 / 6.0, vello::peniko::Color::from_rgb8(255, 255, 0)),
                    (2.0 / 6.0, vello::peniko::Color::from_rgb8(0, 255, 0)),
                    (3.0 / 6.0, vello::peniko::Color::from_rgb8(0, 255, 255)),
                    (4.0 / 6.0, vello::peniko::Color::from_rgb8(0, 0, 255)),
                    (5.0 / 6.0, vello::peniko::Color::from_rgb8(255, 0, 255)),
                    (1.0, vello::peniko::Color::from_rgb8(255, 0, 0)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &rainbow, None, &hue_bar);
                scene.stroke(
                    &vello::kurbo::Stroke::new(0.75),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &hue_bar,
                );
                let hue_x = area_x + (hue / 360.0) * hue_width;
                let hue_cursor = vello::kurbo::RoundedRect::new(
                    f64::from(hue_x - 2.5),
                    f64::from(hue_y - 2.0),
                    f64::from(hue_x + 2.5),
                    f64::from(hue_y + hue_height + 2.0),
                    2.0,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 }),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(255, 255, 255, 235),
                    None,
                    &hue_cursor,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(0, 0, 0, 160),
                    None,
                    &hue_cursor,
                );
                if !self.preserve_interaction_metadata {
                    self.color_picker_bounds.push(ColorPickerBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        color: color.clone(),
                        area_x,
                        area_y,
                        area_width,
                        area_height,
                        hue_x: area_x,
                        hue_y,
                        hue_width,
                        clips: self.active_clips.clone(),
                        paint_transform: self.paint_transform,
                    });
                }
                if self.focused_button.as_ref() == Some(&node.identity) {
                    let ring = RoundedRect::new(
                        f64::from(x - 3.0),
                        f64::from(y - 3.0),
                        f64::from(x + bounds.size.width + 3.0),
                        f64::from(y + bounds.size.height + 3.0),
                        theme.control_radius,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(2.0),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                if !self.preserve_interaction_metadata {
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
            _ => Ok(false),
        }
    }
}
