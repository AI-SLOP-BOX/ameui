//! Unified interactive state polish tokens for buttons, rows, inputs, toggles,
//! and sliders in dark and light themes (#612).
//!
//! Pure, deterministic state-resolution and contrast/elevation token helpers
//! matching the shared `MotionTokens` cadence (`70ms` press, `140ms` hover and
//! focus). Renderers can sample these tokens without duplicating per-widget
//! alpha, elevation, focus-ring, or disabled constants.

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
/// Built-in interactive control family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InteractiveSurfaceKind {
    Button,
    Row,
    Input,
    Toggle,
    Slider,
}

/// Resolved visual interaction state in priority order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InteractiveStateKind {
    Idle,
    Hovered,
    Pressed,
    Focused,
    Disabled,
}

impl InteractiveStateKind {
    /// Stable lowercase name for diagnostics and telemetry.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Hovered => "hovered",
            Self::Pressed => "pressed",
            Self::Focused => "focused",
            Self::Disabled => "disabled",
        }
    }
}

/// Theme polarity used to balance tint strength across dark and light modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InteractiveThemeMode {
    Dark,
    Light,
}

/// Resolves the interaction tint polarity from the active theme's canvas
/// luminance so renderers follow the theme instead of assuming dark.
pub(crate) fn interactive_theme_mode_for(theme: &crate::theme::Theme) -> InteractiveThemeMode {
    let background = theme.background.to_rgba8();
    let luma = 0.299 * f32::from(background.r)
        + 0.587 * f32::from(background.g)
        + 0.114 * f32::from(background.b);
    if luma >= 128.0 {
        InteractiveThemeMode::Light
    } else {
        InteractiveThemeMode::Dark
    }
}

/// Unified visual and timing tokens for a single interactive state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InteractiveStateTokens {
    /// Strength of the foreground hover/press overlay tint in `[0.0, 1.0]`.
    pub(crate) surface_tint_alpha: f32,
    /// Subtle vertical elevation shift in logical pixels (`< 0` lift, `> 0` sink).
    pub(crate) elevation_offset_px: f32,
    /// Overall control opacity (`1.0` when enabled, reduced when disabled).
    pub(crate) opacity: f32,
    /// Keyboard focus ring stroke width in logical pixels (`0.0` when unfocused).
    pub(crate) focus_ring_width_px: f32,
    /// Recommended transition duration in milliseconds.
    pub(crate) transition_ms: u64,
    /// Subtle uniform scale factor (used for press feedback).
    pub(crate) scale: f32,
}

impl InteractiveStateTokens {
    /// Returns `true` when the control is enabled (`opacity > 0.5`).
    pub(crate) const fn is_enabled(self) -> bool {
        self.opacity > 0.5
    }
}

/// Resolves overlapping interaction flags into a single canonical state.
///
/// Priority: `Disabled > Pressed > Hovered > Focused > Idle`.
pub(crate) const fn resolve_interactive_state(
    hovered: bool,
    pressed: bool,
    focused: bool,
    disabled: bool,
) -> InteractiveStateKind {
    if disabled {
        InteractiveStateKind::Disabled
    } else if pressed {
        InteractiveStateKind::Pressed
    } else if hovered {
        InteractiveStateKind::Hovered
    } else if focused {
        InteractiveStateKind::Focused
    } else {
        InteractiveStateKind::Idle
    }
}

/// Returns unified contrast, elevation, focus-ring, scale, and transition
/// tokens for `(surface, state, theme)`.
pub(crate) const fn interactive_state_tokens(
    surface: InteractiveSurfaceKind,
    state: InteractiveStateKind,
    theme: InteractiveThemeMode,
) -> InteractiveStateTokens {
    let (hover_tint, press_tint) = match theme {
        // Dark surfaces need slightly higher overlay alpha for equal perceived contrast.
        InteractiveThemeMode::Dark => (0.08, 0.14),
        InteractiveThemeMode::Light => (0.05, 0.10),
    };

    match state {
        InteractiveStateKind::Idle => InteractiveStateTokens {
            surface_tint_alpha: 0.0,
            elevation_offset_px: 0.0,
            opacity: 1.0,
            focus_ring_width_px: 0.0,
            transition_ms: 140,
            scale: 1.0,
        },
        InteractiveStateKind::Hovered => InteractiveStateTokens {
            surface_tint_alpha: match surface {
                InteractiveSurfaceKind::Input => hover_tint * 0.6,
                _ => hover_tint,
            },
            elevation_offset_px: match surface {
                InteractiveSurfaceKind::Button | InteractiveSurfaceKind::Toggle => -0.5,
                _ => 0.0,
            },
            opacity: 1.0,
            focus_ring_width_px: 0.0,
            transition_ms: 140,
            scale: 1.0,
        },
        InteractiveStateKind::Pressed => InteractiveStateTokens {
            surface_tint_alpha: press_tint,
            elevation_offset_px: match surface {
                InteractiveSurfaceKind::Button | InteractiveSurfaceKind::Toggle => 0.5,
                _ => 0.0,
            },
            opacity: 1.0,
            focus_ring_width_px: 0.0,
            transition_ms: 70,
            scale: match surface {
                InteractiveSurfaceKind::Button => 0.97,
                InteractiveSurfaceKind::Toggle | InteractiveSurfaceKind::Slider => 0.99,
                InteractiveSurfaceKind::Row | InteractiveSurfaceKind::Input => 1.0,
            },
        },
        InteractiveStateKind::Focused => InteractiveStateTokens {
            surface_tint_alpha: match surface {
                InteractiveSurfaceKind::Row => hover_tint,
                _ => 0.0,
            },
            elevation_offset_px: 0.0,
            opacity: 1.0,
            focus_ring_width_px: 2.0,
            transition_ms: 140,
            scale: 1.0,
        },
        InteractiveStateKind::Disabled => InteractiveStateTokens {
            surface_tint_alpha: 0.0,
            elevation_offset_px: 0.0,
            opacity: 0.45,
            focus_ring_width_px: 0.0,
            transition_ms: 140,
            scale: 1.0,
        },
    }
}

/// Blends an overlay tint color on top of `base` using `alpha` clamped to `[0.0, 1.0]`.
pub(crate) fn apply_tint_rgba(base: [f32; 4], tint: [f32; 4], alpha: f32) -> [f32; 4] {
    let a = alpha.clamp(0.0, 1.0);
    [
        (base[0] * (1.0 - a) + tint[0] * a).clamp(0.0, 1.0),
        (base[1] * (1.0 - a) + tint[1] * a).clamp(0.0, 1.0),
        (base[2] * (1.0 - a) + tint[2] * a).clamp(0.0, 1.0),
        base[3].clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_state_priority_canonically() {
        assert_eq!(
            resolve_interactive_state(true, true, true, true),
            InteractiveStateKind::Disabled
        );
        assert_eq!(
            resolve_interactive_state(true, true, true, false),
            InteractiveStateKind::Pressed
        );
        assert_eq!(
            resolve_interactive_state(true, false, true, false),
            InteractiveStateKind::Hovered
        );
        assert_eq!(
            resolve_interactive_state(false, false, true, false),
            InteractiveStateKind::Focused
        );
        assert_eq!(
            resolve_interactive_state(false, false, false, false),
            InteractiveStateKind::Idle
        );
    }

    #[test]
    fn dark_theme_uses_stronger_hover_and_press_contrast_than_light() {
        let dark_hover = interactive_state_tokens(
            InteractiveSurfaceKind::Button,
            InteractiveStateKind::Hovered,
            InteractiveThemeMode::Dark,
        );
        let light_hover = interactive_state_tokens(
            InteractiveSurfaceKind::Button,
            InteractiveStateKind::Hovered,
            InteractiveThemeMode::Light,
        );
        assert!(dark_hover.surface_tint_alpha > light_hover.surface_tint_alpha);

        let dark_press = interactive_state_tokens(
            InteractiveSurfaceKind::Button,
            InteractiveStateKind::Pressed,
            InteractiveThemeMode::Dark,
        );
        assert!(dark_press.surface_tint_alpha > dark_hover.surface_tint_alpha);
        assert_eq!(dark_press.transition_ms, 70);
        assert_eq!(dark_hover.transition_ms, 140);
        assert!(dark_hover.elevation_offset_px < 0.0);
        assert!(dark_press.elevation_offset_px > 0.0);
        assert_eq!(dark_press.scale, 0.97);
    }

    #[test]
    fn focus_ring_and_disabled_opacity_are_consistent() {
        for surface in [
            InteractiveSurfaceKind::Button,
            InteractiveSurfaceKind::Row,
            InteractiveSurfaceKind::Input,
            InteractiveSurfaceKind::Toggle,
            InteractiveSurfaceKind::Slider,
        ] {
            let focused = interactive_state_tokens(
                surface,
                InteractiveStateKind::Focused,
                InteractiveThemeMode::Dark,
            );
            assert_eq!(focused.focus_ring_width_px, 2.0);
            assert_eq!(focused.opacity, 1.0);

            let disabled = interactive_state_tokens(
                surface,
                InteractiveStateKind::Disabled,
                InteractiveThemeMode::Light,
            );
            assert!(focused.is_enabled());
            assert!(!disabled.is_enabled());
            assert_eq!(InteractiveStateKind::Focused.as_str(), "focused");
            assert_eq!(InteractiveStateKind::Disabled.as_str(), "disabled");
            assert_eq!(disabled.opacity, 0.45);
            assert_eq!(disabled.focus_ring_width_px, 0.0);
            assert_eq!(disabled.scale, 1.0);
        }
    }

    #[test]
    fn interactive_theme_mode_follows_active_theme() {
        let light = crate::theme::Theme::light();
        let dark = crate::theme::Theme::dark();
        assert_eq!(
            interactive_theme_mode_for(&light),
            InteractiveThemeMode::Light
        );
        assert_eq!(
            interactive_theme_mode_for(&dark),
            InteractiveThemeMode::Dark
        );
        assert_eq!(
            interactive_theme_mode_for(&crate::theme::Theme::default()),
            InteractiveThemeMode::Light
        );
    }

    #[test]
    fn light_theme_controls_receive_light_hover_and_press_tokens() {
        let light_mode = interactive_theme_mode_for(&crate::theme::Theme::light());
        for surface in [
            InteractiveSurfaceKind::Button,
            InteractiveSurfaceKind::Toggle,
        ] {
            let hovered =
                interactive_state_tokens(surface, InteractiveStateKind::Hovered, light_mode);
            let pressed =
                interactive_state_tokens(surface, InteractiveStateKind::Pressed, light_mode);
            assert!((hovered.surface_tint_alpha - 0.05).abs() < 1e-6);
            assert!((pressed.surface_tint_alpha - 0.10).abs() < 1e-6);
        }
    }

    #[test]
    fn apply_tint_rgba_preserves_base_alpha_and_clamps() {
        let base = [0.2, 0.2, 0.2, 0.85];
        let tint = [1.0, 1.0, 1.0, 1.0];
        let out = apply_tint_rgba(base, tint, 0.5);
        assert!((out[0] - 0.6).abs() < 1e-6);
        assert!((out[3] - 0.85).abs() < 1e-6);
        assert_eq!(apply_tint_rgba(base, tint, -1.0), base);
        assert_eq!(apply_tint_rgba(base, tint, 2.0), [1.0, 1.0, 1.0, 0.85]);
    }
}
