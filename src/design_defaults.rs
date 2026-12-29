//! AmeUI design-system defaults: the aesthetic decisions that used to live as
//! anonymous literals in `Theme` constructors.
//!
//! Every value here is a *decision*, not an algorithm. Widgets and theme
//! presets reference these names so a design change is one edit with one
//! digest, instead of a hunt through paint code.

/// Base spacing unit. All panel padding is an integer multiple of this.
pub const BASE_SPACING: f64 = 4.0;

/// Light-theme panel padding: 6 and 4.5 base units (24px / 18px).
pub const LIGHT_PADDING: (f64, f64) = (BASE_SPACING * 6.0, BASE_SPACING * 4.5);

/// Dark-theme panel padding: 5 and 4 base units (20px / 16px).
pub const DARK_PADDING: (f64, f64) = (BASE_SPACING * 5.0, BASE_SPACING * 4.0);

/// Shared type ladder refined for dense desktop apps (issue #598).
pub const BODY_FONT_SIZE: f32 = 13.0;
pub const TITLE_FONT_SIZE: f32 = 18.0;
pub const CAPTION_FONT_SIZE: f32 = 11.5;
/// Line height as a multiple of the body size (13 * 1.45 ≈ 19px).
pub const LINE_HEIGHT_RATIO: f32 = 1.45;

/// Hairline border alpha: 28% — visible on dark glass, quiet on light.
pub const BORDER_ALPHA: f64 = 0.28;

/// Nested corner radius: a child surface inside a padded parent uses
/// `parent - padding`, never the parent's radius (REQ-440).
pub const NESTED_RADIUS_RATIO: f32 = 1.0;

/// Resolve a child radius from its parent's radius and inset.
pub fn nested_radius(parent: f32, inset: f32) -> f32 {
    let parent = if parent.is_finite() {
        parent.max(0.0)
    } else {
        0.0
    };
    let inset = if inset.is_finite() {
        inset.max(0.0)
    } else {
        0.0
    };
    (parent - inset * NESTED_RADIUS_RATIO).max(0.0)
}

/// Interactive control state for unified state polish (`#612`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractiveState {
    Idle,
    Hover,
    Press,
    Focus,
    Disabled,
}

/// Unified contrast step, subtle elevation shift, and transition duration for
/// built-in buttons, rows, inputs, toggles, and sliders (`#612`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InteractiveStatePolish {
    /// Relative luminance step delta (negative darkens on light mode; positive
    /// lifts on dark mode) applied to the resting control fill.
    pub surface_shift_light: f32,
    pub surface_shift_dark: f32,
    /// Subtle vertical elevation offset in logical px (negative lifts, positive presses).
    pub elevation_y_px: f32,
    /// Content opacity multiplier for disabled/active polish.
    pub opacity: f32,
    /// Focus ring stroke width in logical px (`0.0` when not focused).
    pub focus_ring_px: f32,
    /// Transition duration in ms aligned with `MotionTokens::shared()`.
    pub transition_ms: u64,
}

impl InteractiveStatePolish {
    /// Shared state polish parameters for `state`.
    pub const fn for_state(state: InteractiveState) -> Self {
        match state {
            InteractiveState::Idle => Self {
                surface_shift_light: 0.0,
                surface_shift_dark: 0.0,
                elevation_y_px: 0.0,
                opacity: 1.0,
                focus_ring_px: 0.0,
                transition_ms: 140,
            },
            InteractiveState::Hover => Self {
                surface_shift_light: -0.04,
                surface_shift_dark: 0.05,
                elevation_y_px: -0.5,
                opacity: 1.0,
                focus_ring_px: 0.0,
                transition_ms: 140,
            },
            InteractiveState::Press => Self {
                surface_shift_light: -0.09,
                surface_shift_dark: 0.10,
                elevation_y_px: 0.5,
                opacity: 0.96,
                focus_ring_px: 0.0,
                transition_ms: 70,
            },
            InteractiveState::Focus => Self {
                surface_shift_light: 0.0,
                surface_shift_dark: 0.0,
                elevation_y_px: 0.0,
                opacity: 1.0,
                focus_ring_px: 2.0,
                transition_ms: 140,
            },
            InteractiveState::Disabled => Self {
                surface_shift_light: 0.02,
                surface_shift_dark: -0.04,
                elevation_y_px: 0.0,
                opacity: 0.52,
                focus_ring_px: 0.0,
                transition_ms: 140,
            },
        }
    }
}

/// Unified motion rhythm defaults for disclosure, tabs, lists, and toasts (`#614`).
///
/// Mirrors `crate::anim_foundation::MotionTokens::shared()` so widgets and
/// design-system docs share one canonical timing table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionSurfaceDefaults {
    pub duration_ms: u64,
    pub uses_spring: bool,
}

impl MotionSurfaceDefaults {
    /// Canonical motion defaults for `surface`, derived from `MotionTokens::shared()`.
    pub fn for_surface(surface: crate::anim_foundation::MotionSurface) -> Self {
        let tokens = crate::anim_foundation::MotionTokens::shared();
        Self {
            duration_ms: tokens.for_surface(surface).duration_ms(),
            uses_spring: tokens.uses_spring(surface),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_defaults_are_base_unit_multiples() {
        assert_eq!(LIGHT_PADDING, (24.0, 18.0));
        assert_eq!(DARK_PADDING, (20.0, 16.0));
        assert!(LIGHT_PADDING.0 > DARK_PADDING.0);
    }

    #[test]
    fn nested_radius_never_equals_parent_and_never_goes_negative() {
        assert_eq!(nested_radius(28.0, 12.0), 16.0);
        assert_eq!(nested_radius(8.0, 40.0), 0.0);
    }

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn typography_ladder_is_shared_and_balanced() {
        assert_eq!(
            (BODY_FONT_SIZE, TITLE_FONT_SIZE, CAPTION_FONT_SIZE),
            (13.0, 18.0, 11.5)
        );
        assert!(TITLE_FONT_SIZE > BODY_FONT_SIZE && BODY_FONT_SIZE > CAPTION_FONT_SIZE);
        assert!((1.3..=1.6).contains(&LINE_HEIGHT_RATIO));
        assert!((BODY_FONT_SIZE * LINE_HEIGHT_RATIO - 19.0).abs() < 1.0);
    }

    #[test]
    fn border_alpha_is_quiet_but_visible() {
        assert!((0.2..=0.35).contains(&BORDER_ALPHA));
    }

    #[test]
    fn interactive_state_polish_matches_shared_motion_and_elevation_rules() {
        let idle = InteractiveStatePolish::for_state(InteractiveState::Idle);
        let hover = InteractiveStatePolish::for_state(InteractiveState::Hover);
        let press = InteractiveStatePolish::for_state(InteractiveState::Press);
        let focus = InteractiveStatePolish::for_state(InteractiveState::Focus);
        let disabled = InteractiveStatePolish::for_state(InteractiveState::Disabled);

        assert!(hover.surface_shift_light < idle.surface_shift_light);
        assert!(press.surface_shift_light < hover.surface_shift_light);
        assert!(hover.surface_shift_dark > idle.surface_shift_dark);
        assert!(press.surface_shift_dark > hover.surface_shift_dark);
        assert!(hover.elevation_y_px < 0.0);
        assert!(press.elevation_y_px > 0.0);
        assert_eq!(press.transition_ms, 70);
        assert_eq!(hover.transition_ms, 140);
        assert_eq!(focus.focus_ring_px, 2.0);
        assert!(disabled.opacity < 0.7 && disabled.opacity > 0.3);
    }

    #[test]
    fn motion_surface_defaults_align_with_shared_motion_tokens() {
        use crate::anim_foundation::{MotionSurface, MotionTokens};

        let tokens = MotionTokens::shared();
        for surface in [
            MotionSurface::Disclosure,
            MotionSurface::Tabs,
            MotionSurface::ListItem,
            MotionSurface::Toast,
        ] {
            let defaults = MotionSurfaceDefaults::for_surface(surface);
            assert_eq!(
                defaults.duration_ms,
                tokens.for_surface(surface).duration_ms()
            );
            assert_eq!(defaults.uses_spring, tokens.uses_spring(surface));
        }
        assert_eq!(
            MotionSurfaceDefaults::for_surface(MotionSurface::Disclosure),
            MotionSurfaceDefaults {
                duration_ms: 240,
                uses_spring: true,
            }
        );
        assert_eq!(
            MotionSurfaceDefaults::for_surface(MotionSurface::ListItem),
            MotionSurfaceDefaults {
                duration_ms: 140,
                uses_spring: false,
            }
        );
    }
}

/// Minimum WCAG AA contrast ratio for normal body and accent text.
pub const MIN_CONTRAST_RATIO: f64 = 4.5;

/// Shared motion tokens: one deceleration curve and three durations.
pub const MOTION_EASE_OUT: [f32; 4] = [0.22, 1.0, 0.36, 1.0];
pub const MOTION_DURATION_SHORT_MS: u64 = 120;
pub const MOTION_DURATION_MEDIUM_MS: u64 = 200;
pub const MOTION_DURATION_LONG_MS: u64 = 320;

/// OpenType tabular-lining numerals feature tag for live readouts/KPIs/timelines.
pub const TABULAR_NUMS_FEATURE: &str = "tnum";

/// Resolves a nested child corner radius clamped to at least 4 logical pixels.
pub fn nested_radius_clamped(parent: f32, inset: f32) -> f32 {
    nested_radius(parent, inset).max(4.0)
}

/// Returns `0` when `prefers-reduced-motion` is active, otherwise `duration_ms`.
pub const fn effective_motion_duration_ms(duration_ms: u64, reduced_motion: bool) -> u64 {
    if reduced_motion { 0 } else { duration_ms }
}

/// Clamps restored window `(x, y, width, height)` inside a connected monitor work area
/// `(mx, my, mw, mh)` so windows never open off-screen after disconnecting a display.
pub fn clamp_window_bounds_to_monitor(
    bounds: (f32, f32, f32, f32),
    monitor: (f32, f32, f32, f32),
) -> (f32, f32, f32, f32) {
    let (mx, my, mw, mh) = monitor;
    if !mw.is_finite() || !mh.is_finite() || mw <= 0.0 || mh <= 0.0 {
        return bounds;
    }
    let mx = if mx.is_finite() { mx } else { 0.0 };
    let my = if my.is_finite() { my } else { 0.0 };
    let w = if bounds.2.is_finite() {
        bounds.2.clamp(1.0, mw)
    } else {
        mw
    };
    let h = if bounds.3.is_finite() {
        bounds.3.clamp(1.0, mh)
    } else {
        mh
    };
    let max_x = mx + (mw - w).max(0.0);
    let max_y = my + (mh - h).max(0.0);
    let x = if bounds.0.is_finite() {
        bounds.0.clamp(mx, max_x)
    } else {
        mx
    };
    let y = if bounds.1.is_finite() {
        bounds.1.clamp(my, max_y)
    } else {
        my
    };
    (x, y, w, h)
}

#[cfg(test)]
mod motion_and_monitor_tests {
    use super::*;

    #[test]
    fn non_finite_monitor_origin_does_not_panic() {
        assert_eq!(
            clamp_window_bounds_to_monitor(
                (100.0, 100.0, 800.0, 600.0),
                (f32::NAN, f32::INFINITY, 1920.0, 1080.0)
            ),
            (100.0, 100.0, 800.0, 600.0)
        );
    }

    #[test]
    fn reduced_motion_collapses_duration_to_zero() {
        assert_eq!(effective_motion_duration_ms(200, false), 200);
        assert_eq!(effective_motion_duration_ms(200, true), 0);
        assert_eq!(nested_radius_clamped(12.0, 10.0), 4.0);
        assert_eq!(nested_radius_clamped(16.0, 4.0), 12.0);
    }

    #[test]
    fn clamps_offscreen_window_into_connected_monitor() {
        assert_eq!(
            clamp_window_bounds_to_monitor(
                (2500.0, 100.0, 800.0, 600.0),
                (0.0, 0.0, 1920.0, 1080.0)
            ),
            (1120.0, 100.0, 800.0, 600.0)
        );
        assert_eq!(
            clamp_window_bounds_to_monitor(
                (-500.0, -200.0, 2400.0, 1200.0),
                (0.0, 0.0, 1920.0, 1080.0)
            ),
            (0.0, 0.0, 1920.0, 1080.0)
        );
    }
}
