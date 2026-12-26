use super::super::*;
use crate::layout::LayoutBox;

pub(super) struct CheckboxPaintArgs<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) node: &'a ViewNode,
    pub(super) bounds: &'a LayoutBox,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) label: &'a str,
    pub(super) checked: bool,
    pub(super) indeterminate: bool,
    pub(super) disabled: bool,
    pub(super) strikethrough: bool,
    pub(super) states: &'a mut ViewStateStore,
    pub(super) theme: &'a Theme,
}

impl WidgetRenderer {
    pub(super) fn paint_checkbox_control(
        &mut self,
        args: CheckboxPaintArgs<'_>,
    ) -> Result<bool, String> {
        let CheckboxPaintArgs {
            scene,
            node,
            bounds,
            x,
            y,
            label,
            checked,
            indeterminate,
            disabled,
            strikethrough,
            states,
            theme,
        } = args;
        let checked = &checked;
        let indeterminate = &indeterminate;
        let disabled = &disabled;
        let strikethrough = &strikethrough;
        let hovered = states
            .state_for(&node.identity, false)
            .map_err(|error| error.to_string())?;
        let pressed = states
            .state_for(&button_pressed_path(&node.identity), false)
            .map_err(|error| error.to_string())?;
        let focused = !disabled && self.focused_button.as_ref() == Some(&node.identity);
        if focused {
            let ring = RoundedRect::new(
                f64::from(x - 3.0),
                f64::from(y - 3.0),
                f64::from(x + bounds.size.width + 3.0),
                f64::from(y + bounds.size.height + 3.0),
                theme.control_radius,
            );
            let fc = theme.focus_ring.to_rgba8();
            scene.stroke(
                &vello::kurbo::Stroke::new(3.0),
                Affine::IDENTITY,
                Color::from_rgba8(fc.r, fc.g, fc.b, 72),
                None,
                &ring,
            );
        }
        let box_y = y + (bounds.size.height - 20.0) / 2.0;
        let box_rect = RoundedRect::new(
            f64::from(x),
            f64::from(box_y),
            f64::from(x + 20.0),
            f64::from(box_y + 20.0),
            5.0,
        );
        let check_t = self.sample_control_transition(
            crate::widgets::animation_sampling::TweenMap::ControlValue,
            &node.identity,
            if *checked || *indeterminate { 1.0 } else { 0.0 },
            120,
        );
        let hover_tokens = crate::widgets::interaction_polish::interactive_state_tokens(
            crate::widgets::interaction_polish::InteractiveSurfaceKind::Toggle,
            crate::widgets::interaction_polish::InteractiveStateKind::Hovered,
            crate::widgets::interaction_polish::InteractiveThemeMode::Dark,
        );
        let press_tokens = crate::widgets::interaction_polish::interactive_state_tokens(
            crate::widgets::interaction_polish::InteractiveSurfaceKind::Toggle,
            crate::widgets::interaction_polish::InteractiveStateKind::Pressed,
            crate::widgets::interaction_polish::InteractiveThemeMode::Dark,
        );
        let hover_t = self.sample_control_transition(
            crate::widgets::animation_sampling::TweenMap::ControlHover,
            &node.identity,
            if !*disabled && hovered.get() {
                1.0
            } else {
                0.0
            },
            u32::try_from(hover_tokens.transition_ms).unwrap_or(u32::MAX),
        );
        let press_t = self.sample_control_transition(
            crate::widgets::animation_sampling::TweenMap::ControlPress,
            &node.identity,
            if !*disabled && pressed.get() {
                1.0
            } else {
                0.0
            },
            u32::try_from(press_tokens.transition_ms).unwrap_or(u32::MAX),
        );
        let box_scale = f64::from(1.0 - 0.08 * press_t);
        let box_transform = if (box_scale - 1.0).abs() < 1e-5 {
            Affine::IDENTITY
        } else {
            let cx = f64::from(x + 10.0);
            let cy = f64::from(box_y + 10.0);
            Affine::translate((cx, cy)) * Affine::scale(box_scale) * Affine::translate((-cx, -cy))
        };
        let fill = if *disabled {
            theme.disabled_button
        } else {
            let unchecked_fill = super::super::color::lerp_color(
                super::super::color::lerp_color(
                    theme.input_background,
                    theme.secondary_button_hover,
                    hover_t,
                ),
                theme.secondary_button_pressed,
                press_t,
            );
            let checked_fill = super::super::color::lerp_color(
                super::super::color::lerp_color(theme.accent, theme.accent_hover, hover_t),
                theme.accent_pressed,
                press_t,
            );
            super::super::color::lerp_color(unchecked_fill, checked_fill, check_t)
        };
        scene.fill(Fill::NonZero, box_transform, fill, None, &box_rect);
        if !checked && !indeterminate && check_t <= 0.02 {
            scene.stroke(
                &vello::kurbo::Stroke::new(1.4),
                box_transform,
                if *disabled {
                    theme.disabled_text
                } else {
                    theme.input_border
                },
                None,
                &box_rect,
            );
        } else {
            let bg_rgba = theme.background.to_rgba8();
            let bg_luma = 0.299 * f64::from(bg_rgba.r)
                + 0.587 * f64::from(bg_rgba.g)
                + 0.114 * f64::from(bg_rgba.b);
            let checked_border = if *disabled {
                theme.surface_border
            } else if bg_luma > 128.0 {
                theme.input_border
            } else {
                Color::from_rgba8(255, 255, 255, 92)
            };
            let unchecked_border = if *disabled {
                theme.disabled_text
            } else {
                theme.input_border
            };
            let active_border =
                super::super::color::lerp_color(unchecked_border, checked_border, check_t);
            scene.stroke(
                &vello::kurbo::Stroke::new(if check_t < 0.5 { 1.4 } else { 1.0 }),
                box_transform,
                active_border,
                None,
                &box_rect,
            );
            let mark_base = if *disabled {
                theme.disabled_text
            } else {
                theme.accent_text
            };
            let mc = mark_base.to_rgba8();
            let mark_alpha = ((f32::from(mc.a)) * check_t).round().clamp(0.0, 255.0) as u8;
            let mark_color = Color::from_rgba8(mc.r, mc.g, mc.b, mark_alpha);
            if mark_alpha > 0 {
                if *indeterminate {
                    let mixed = vello::kurbo::BezPath::from_vec(vec![
                        vello::kurbo::PathEl::MoveTo((x + 4.5, box_y + 10.0).into()),
                        vello::kurbo::PathEl::LineTo((x + 15.5, box_y + 10.0).into()),
                    ]);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 })
                            .with_caps(vello::kurbo::Cap::Round)
                            .with_join(vello::kurbo::Join::Round),
                        box_transform,
                        mark_color,
                        None,
                        &mixed,
                    );
                } else {
                    let check = vello::kurbo::BezPath::from_vec(vec![
                        vello::kurbo::PathEl::MoveTo((x + 4.5, box_y + 10.5).into()),
                        vello::kurbo::PathEl::LineTo((x + 8.5, box_y + 14.0).into()),
                        vello::kurbo::PathEl::LineTo((x + 16.0, box_y + 6.0).into()),
                    ]);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(if self.high_contrast { 3.5 } else { 2.0 })
                            .with_caps(vello::kurbo::Cap::Round)
                            .with_join(vello::kurbo::Join::Round),
                        box_transform,
                        mark_color,
                        None,
                        &check,
                    );
                }
            }
        }
        if !self.preserve_interaction_metadata {
            self.button_bounds.push(ButtonBounds {
                id: node.id,
                identity: node.identity.clone(),
                hovered,
                pressed,
                disabled: *disabled,
                tooltip: None,
                selection_group: None,
                selection_key: None,
                action_id: None,
                action_value: None,
                tone: ButtonTone::Primary,
                selected: false,
                x,
                y,
                width: bounds.size.width,
                height: bounds.size.height,
                clips: self.active_clips.clone(),
                paint_transform: self.paint_transform,
            });
        }
        if !disabled && !self.preserve_interaction_metadata {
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
        let font_size = theme.body_font_size;
        // Keep the label inside the checkbox bounds.
        let label_width = (bounds.size.width - 30.0).max(1.0);
        let fitted = self.fit_text_with_overflow(
            label,
            label_width,
            font_size,
            crate::view::TextOverflow::Ellipsis,
        );
        let (text_width, text_height) = self.measure_text(&fitted, font_size);
        let label_color = if *disabled {
            theme.disabled_text
        } else if *checked && *strikethrough {
            theme.secondary_text
        } else {
            theme.text
        };
        self.draw_text(
            scene,
            &fitted,
            x + 30.0,
            y + (bounds.size.height - text_height) / 2.0,
            text_width + 2.0,
            text_height + 2.0,
            font_size,
            label_color,
            Wrap::None,
        );
        if *checked && *strikethrough && !*disabled && text_width > 0.0 {
            let painted_width = self
                .measure_painted_line_width(&fitted, font_size)
                .min(text_width);
            let strike_y = f64::from(y + bounds.size.height * 0.5);
            let strike = vello::kurbo::Line::new(
                (f64::from(x + 30.0), strike_y),
                (f64::from(x + 30.0 + painted_width), strike_y),
            );
            let sc = theme.secondary_text.to_rgba8();
            scene.stroke(
                &vello::kurbo::Stroke::new(1.1),
                Affine::IDENTITY,
                Color::from_rgba8(sc.r, sc.g, sc.b, 180),
                None,
                &strike,
            );
        }
        Ok(true)
    }
}
