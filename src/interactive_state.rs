//! Unified interactive state polish tokens for hover, press, focus, and disabled states.
//!
//! Provides consistent contrast steps, subtle elevation shifts, and transition durations
//! across built-in buttons, rows, inputs, toggles, and sliders in both dark and light modes.

/// Built-in control surface categories sharing unified state polish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlKind {
    Button,
    Row,
    Input,
    Toggle,
    Slider,
}

/// Interactive visual state for a control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InteractiveState {
    Rest,
    Hover,
    Press,
    Focus,
    Disabled,
}

/// Polarity of the active theme surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfacePolarity {
    Dark,
    Light,
}

/// Resolved visual adjustments for a single control state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StateVisual {
    /// Relative surface luminance delta applied over the resting fill.
    /// Positive lightens the surface; negative darkens it.
    pub surface_contrast_step: f32,
    /// Relative border/stroke contrast delta.
    pub border_contrast_step: f32,
    /// Foreground content opacity multiplier in `0.0..=1.0`.
    pub content_opacity: f32,
    /// Subtle vertical elevation shift in logical pixels (dp).
    pub elevation_dp: f32,
    /// Focus ring width in logical pixels (dp), `0.0` when unfocused.
    pub focus_ring_dp: f32,
    /// Transition duration in milliseconds when entering this state.
    pub transition_ms: u16,
}

/// Unified state polish table for a theme polarity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InteractiveStateStyle {
    pub polarity: SurfacePolarity,
    pub hover_duration_ms: u16,
    pub press_duration_ms: u16,
    pub focus_duration_ms: u16,
    pub disabled_duration_ms: u16,
    pub disabled_opacity: f32,
    pub focus_ring_dp: f32,
}

impl InteractiveStateStyle {
    /// Default polished tokens for dark surfaces.
    pub const fn dark() -> Self {
        Self {
            polarity: SurfacePolarity::Dark,
            hover_duration_ms: 120,
            press_duration_ms: 70,
            focus_duration_ms: 140,
            disabled_duration_ms: 160,
            disabled_opacity: 0.42,
            focus_ring_dp: 2.0,
        }
    }

    /// Default polished tokens for light surfaces.
    pub const fn light() -> Self {
        Self {
            polarity: SurfacePolarity::Light,
            hover_duration_ms: 120,
            press_duration_ms: 70,
            focus_duration_ms: 140,
            disabled_duration_ms: 160,
            disabled_opacity: 0.38,
            focus_ring_dp: 2.0,
        }
    }

    /// Select the default style for the given polarity.
    pub const fn for_polarity(polarity: SurfacePolarity) -> Self {
        match polarity {
            SurfacePolarity::Dark => Self::dark(),
            SurfacePolarity::Light => Self::light(),
        }
    }

    /// Resolve the visual adjustment for a control in a given interactive state.
    pub const fn resolve(&self, control: ControlKind, state: InteractiveState) -> StateVisual {
        let sign = match self.polarity {
            SurfacePolarity::Dark => 1.0,
            SurfacePolarity::Light => -1.0,
        };
        let (hover_step, press_step, hover_elev, press_elev) = match control {
            ControlKind::Button => (0.06, -0.04, 1.0, 0.0),
            ControlKind::Row => (0.04, 0.07, 0.0, 0.0),
            ControlKind::Input => (0.03, 0.03, 0.0, 0.0),
            ControlKind::Toggle => (0.05, 0.08, 0.5, 0.0),
            ControlKind::Slider => (0.06, 0.10, 1.5, 0.5),
        };

        match state {
            InteractiveState::Rest => StateVisual {
                surface_contrast_step: 0.0,
                border_contrast_step: 0.0,
                content_opacity: 1.0,
                elevation_dp: 0.0,
                focus_ring_dp: 0.0,
                transition_ms: self.hover_duration_ms,
            },
            InteractiveState::Hover => StateVisual {
                surface_contrast_step: sign * hover_step,
                border_contrast_step: sign * 0.08,
                content_opacity: 1.0,
                elevation_dp: hover_elev,
                focus_ring_dp: 0.0,
                transition_ms: self.hover_duration_ms,
            },
            InteractiveState::Press => StateVisual {
                surface_contrast_step: sign * press_step,
                border_contrast_step: sign * 0.12,
                content_opacity: 0.96,
                elevation_dp: press_elev,
                focus_ring_dp: 0.0,
                transition_ms: self.press_duration_ms,
            },
            InteractiveState::Focus => StateVisual {
                surface_contrast_step: sign * (hover_step * 0.5),
                border_contrast_step: sign * 0.18,
                content_opacity: 1.0,
                elevation_dp: hover_elev * 0.5,
                focus_ring_dp: self.focus_ring_dp,
                transition_ms: self.focus_duration_ms,
            },
            InteractiveState::Disabled => StateVisual {
                surface_contrast_step: 0.0,
                border_contrast_step: 0.0,
                content_opacity: self.disabled_opacity,
                elevation_dp: 0.0,
                focus_ring_dp: 0.0,
                transition_ms: self.disabled_duration_ms,
            },
        }
    }

    /// Return the effective transition duration, collapsing to `0` when reduced motion is active.
    pub const fn effective_transition_ms(
        &self,
        state: InteractiveState,
        reduced_motion: bool,
    ) -> u16 {
        if reduced_motion {
            return 0;
        }
        match state {
            InteractiveState::Rest | InteractiveState::Hover => self.hover_duration_ms,
            InteractiveState::Press => self.press_duration_ms,
            InteractiveState::Focus => self.focus_duration_ms,
            InteractiveState::Disabled => self.disabled_duration_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_and_light_invert_contrast_steps() {
        let dark = InteractiveStateStyle::dark();
        let light = InteractiveStateStyle::light();
        let d_hover = dark.resolve(ControlKind::Button, InteractiveState::Hover);
        let l_hover = light.resolve(ControlKind::Button, InteractiveState::Hover);
        assert!(d_hover.surface_contrast_step > 0.0);
        assert!(l_hover.surface_contrast_step < 0.0);
        assert_eq!(d_hover.elevation_dp, l_hover.elevation_dp);
    }

    #[test]
    fn focus_ring_only_appears_in_focus_state() {
        let style = InteractiveStateStyle::dark();
        let controls = [
            ControlKind::Button,
            ControlKind::Row,
            ControlKind::Input,
            ControlKind::Toggle,
            ControlKind::Slider,
        ];
        for control in controls {
            let focus = style.resolve(control, InteractiveState::Focus);
            let hover = style.resolve(control, InteractiveState::Hover);
            assert!(focus.focus_ring_dp > 0.0);
            assert_eq!(hover.focus_ring_dp, 0.0);
        }
    }

    #[test]
    fn disabled_and_reduced_motion_policies_hold() {
        let style = InteractiveStateStyle::light();
        let disabled = style.resolve(ControlKind::Input, InteractiveState::Disabled);
        assert_eq!(disabled.elevation_dp, 0.0);
        assert_eq!(disabled.focus_ring_dp, 0.0);
        assert!(disabled.content_opacity < 0.5);
        assert_eq!(
            style.effective_transition_ms(InteractiveState::Press, true),
            0
        );
        assert_eq!(
            style.effective_transition_ms(InteractiveState::Press, false),
            style.press_duration_ms
        );
    }
}
