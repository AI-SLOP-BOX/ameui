use super::*;

impl WidgetRenderer {
    /// Paints a Switch control (pill toggle). Extracted to keep the parent
    /// dispatch file under the 800-line policy.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_switch_control(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        label: &str,
        checked: bool,
        disabled: bool,
        states: &mut ViewStateStore,
        theme: &Theme,
    ) -> Result<bool, String> {
        // Pill toggle: track with the knob sliding to the checked side.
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
        let track_y = y + (bounds.size.height - 22.0) / 2.0;
        let track_rect = RoundedRect::new(
            f64::from(x),
            f64::from(track_y),
            f64::from(x + 38.0),
            f64::from(track_y + 22.0),
            11.0,
        );
        let track_fill = if disabled {
            theme.disabled_button
        } else if pressed.get() {
            if checked {
                theme.accent_pressed
            } else {
                theme.secondary_button_pressed
            }
        } else if checked {
            let a = theme.accent.to_rgba8();
            let a_luma = 0.299 * f64::from(a.r) + 0.587 * f64::from(a.g) + 0.114 * f64::from(a.b);
            if a_luma > 180.0 {
                theme.focus_ring
            } else if hovered.get() {
                theme.accent_hover
            } else {
                theme.accent
            }
        } else if hovered.get() {
            theme.secondary_button_hover
        } else {
            theme.secondary_button
        };
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            track_fill,
            None,
            &track_rect,
        );
        if !checked && !disabled {
            scene.stroke(
                &vello::kurbo::Stroke::new(1.4),
                Affine::IDENTITY,
                theme.input_border,
                None,
                &track_rect,
            );
        }
        let knob_x = if checked {
            x + 38.0 - 6.0 - 16.0
        } else {
            x + 6.0
        };
        let knob_y = track_y + 3.0;
        let knob_rect = RoundedRect::new(
            f64::from(knob_x),
            f64::from(knob_y),
            f64::from(knob_x + 16.0),
            f64::from(knob_y + 16.0),
            8.0,
        );
        if !disabled {
            let knob_shadow = RoundedRect::new(
                f64::from(knob_x),
                f64::from(knob_y + 1.0),
                f64::from(knob_x + 16.0),
                f64::from(knob_y + 17.0),
                8.0,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::from_rgba8(0, 0, 0, 48),
                None,
                &knob_shadow,
            );
        }
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            if disabled {
                theme.disabled_text
            } else {
                Color::from_rgb8(255, 255, 255)
            },
            None,
            &knob_rect,
        );
        if !disabled {
            scene.stroke(
                &vello::kurbo::Stroke::new(0.75),
                Affine::IDENTITY,
                Color::from_rgba8(0, 0, 0, 28),
                None,
                &knob_rect,
            );
        }
        if !self.preserve_interaction_metadata {
            self.button_bounds.push(ButtonBounds {
                id: node.id,
                identity: node.identity.clone(),
                hovered,
                pressed,
                disabled,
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
        // REQ-485: the layout node is capped to the parent's width;
        // ellipsize the label into the space left by the 50px track
        // instead of painting past the switch's clamped bounds.
        let label_width = (bounds.size.width - 50.0).max(1.0);
        let fitted = self.fit_text_with_overflow(
            label,
            label_width,
            font_size,
            crate::view::TextOverflow::Ellipsis,
        );
        let (text_width, text_height) = self.measure_text(&fitted, font_size);
        self.draw_text(
            scene,
            &fitted,
            x + 50.0,
            y + (bounds.size.height - text_height) / 2.0,
            text_width + 2.0,
            text_height + 2.0,
            font_size,
            if disabled {
                theme.disabled_text
            } else {
                theme.text
            },
            Wrap::None,
        );

        Ok(true)
    }
}
