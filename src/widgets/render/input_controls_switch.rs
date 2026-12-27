use super::*;

pub(super) struct SwitchPaintArgs<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) node: &'a ViewNode,
    pub(super) bounds: &'a crate::layout::LayoutBox,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) label: &'a str,
    pub(super) checked: bool,
    pub(super) disabled: bool,
    pub(super) states: &'a mut ViewStateStore,
    pub(super) theme: &'a Theme,
}

impl WidgetRenderer {
    /// Paints a Switch control (pill toggle). Extracted to keep the parent
    /// dispatch file under the 800-line policy.
    pub(super) fn paint_switch_control(
        &mut self,
        args: SwitchPaintArgs<'_>,
    ) -> Result<bool, String> {
        let SwitchPaintArgs {
            scene,
            node,
            bounds,
            x,
            y,
            label,
            checked,
            disabled,
            states,
            theme,
        } = args;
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
        let now = self.animation_now();
        let entry = self
            .switch_thumb_motions
            .entry(node.identity.clone())
            .or_insert_with(|| {
                (
                    crate::widgets::control_motion::SwitchThumbMotion::new(checked),
                    now,
                )
            });
        entry.0.set_on(checked, self.reduced_motion);
        let mut remaining = now
            .saturating_duration_since(entry.1)
            .as_secs_f32()
            .min(1.0);
        entry.1 = now;
        let mut animating = !entry.0.is_settled();
        while remaining > 0.0 {
            let step = remaining.min(1.0 / 60.0);
            animating = entry.0.advance(step);
            remaining -= step;
            if !animating {
                break;
            }
        }
        let checked_t = entry.0.progress();
        if animating && !entry.0.is_settled() {
            self.active_time_animations.set(true);
        }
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
            if !disabled && hovered.get() { 1.0 } else { 0.0 },
            u32::try_from(hover_tokens.transition_ms).unwrap_or(u32::MAX),
        );
        let press_t = self.sample_control_transition(
            crate::widgets::animation_sampling::TweenMap::ControlPress,
            &node.identity,
            if !disabled && pressed.get() { 1.0 } else { 0.0 },
            u32::try_from(press_tokens.transition_ms).unwrap_or(u32::MAX),
        );
        let track_fill = if disabled {
            theme.disabled_button
        } else {
            let a = theme.accent.to_rgba8();
            let a_luma = 0.299 * f64::from(a.r) + 0.587 * f64::from(a.g) + 0.114 * f64::from(a.b);
            let on_idle = if a_luma > 180.0 {
                theme.focus_ring
            } else {
                theme.accent
            };
            let on_hover = if a_luma > 180.0 {
                theme.focus_ring
            } else {
                theme.accent_hover
            };
            let off_fill = super::color::lerp_color(
                super::color::lerp_color(
                    theme.secondary_button,
                    theme.secondary_button_hover,
                    hover_t,
                ),
                theme.secondary_button_pressed,
                press_t,
            );
            let on_fill = super::color::lerp_color(
                super::color::lerp_color(on_idle, on_hover, hover_t),
                theme.accent_pressed,
                press_t,
            );
            super::color::lerp_color(off_fill, on_fill, checked_t)
        };
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            track_fill,
            None,
            &track_rect,
        );
        if !disabled && checked_t < 0.99 {
            let ib = theme.input_border.to_rgba8();
            let border_alpha = ((f32::from(ib.a)) * (1.0 - checked_t))
                .round()
                .clamp(0.0, 255.0) as u8;
            if border_alpha > 0 {
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.4),
                    Affine::IDENTITY,
                    Color::from_rgba8(ib.r, ib.g, ib.b, border_alpha),
                    None,
                    &track_rect,
                );
            }
        }
        let knob_w = 16.0 + 3.5 * press_t;
        let off_x = x + 6.0;
        let on_x = x + 38.0 - 6.0 - knob_w;
        let knob_x = off_x + (on_x - off_x) * checked_t;
        let knob_y = track_y + 3.0;
        let knob_rect = RoundedRect::new(
            f64::from(knob_x),
            f64::from(knob_y),
            f64::from(knob_x + knob_w),
            f64::from(knob_y + 16.0),
            8.0,
        );
        if !disabled {
            let knob_shadow = RoundedRect::new(
                f64::from(knob_x),
                f64::from(knob_y + 1.0),
                f64::from(knob_x + knob_w),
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
