//! Declarative feel modifiers (#3172, #3179, #3180, #3182, #3184, #3177).
//!
//! Each modifier is represented as a single transparent wrapper node
//! ([`crate::view::View::Feel`]) so the parser/lowering layer only needs one
//! wrapper kind while the renderer decides the per-frame behaviour from the
//! [`FeelModifier`] payload:
//!
//! - [`FeelModifier::SnapToChildren`]: scroll snap points derived from the
//!   direct children of the wrapped scroll view.
//! - [`FeelModifier::SnapToOthers`]: magnetic snap against other painted
//!   element bounds, plus alignment guides.
//! - [`FeelModifier::Marquee`]: rubber-band multi-selection on a selectable
//!   surface.
//! - [`FeelModifier::Nudge`]: arrow-key nudge spec for the focused item.
//! - [`FeelModifier::ScrollDriven`]: map an enclosing scroll view's offset to
//!   a painted property.
//! - [`FeelModifier::CaretMotionDuration`]: paint duration for caret glides.
//! - [`FeelModifier::Stagger`]: sequential entrance of wrapped children
//!   (REQ-429).
//! - [`FeelModifier::TextStagger`]: per-character reveal of wrapped text
//!   (REQ-438).
//!
//! The pure math lives in the `widgets::*` modules and `nudge`; this module
//! only carries validated, serializable declarations.

use serde::{Deserialize, Serialize};

/// Which edge/centre of a child snaps to the viewport edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapAlignment {
    #[default]
    Start,
    Center,
    End,
}

impl SnapAlignment {
    /// Fraction along the child's extent that aligns with the viewport start.
    pub fn anchor_fraction(self) -> f32 {
        match self {
            Self::Start => 0.0,
            Self::Center => 0.5,
            Self::End => 1.0,
        }
    }
}

/// Painted property a scroll position drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrivenProperty {
    #[default]
    Opacity,
    TranslateX,
    TranslateY,
    Scale,
}

/// Named easing curve used by the stagger entrance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaggerEase {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl StaggerEase {
    /// Curve name understood by [`crate::widgets::stagger::eased_progress`].
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseIn => "ease_in",
            Self::EaseOut => "ease_out",
            Self::EaseInOut => "ease_in_out",
        }
    }
}

/// One declarative feel modifier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum FeelModifier {
    /// Snap the enclosing scroll view to child boundaries on release (#3172).
    SnapToChildren {
        /// Maximum distance in logical pixels to snap.
        threshold: f32,
        /// Which child edge/centre aligns with the viewport start.
        alignment: SnapAlignment,
    },
    /// Magnetic snapping against other painted elements (#3179).
    SnapToOthers {
        /// Maximum distance in logical pixels to snap.
        threshold: f32,
    },
    /// Enable rubber-band multi-selection on this surface (#3180).
    Marquee { enabled: bool },
    /// Arrow-key nudge specification for a focused item (#3177).
    Nudge {
        step: f64,
        fine_step: f64,
        shift_multiplier: f64,
    },
    /// Drive a property from the enclosing scroll view's offset (#3184).
    ScrollDriven {
        start: f32,
        end: f32,
        property: DrivenProperty,
        from: f32,
        to: f32,
    },
    /// Caret glide duration for text fields inside the subtree (#3182).
    CaretMotionDuration { duration_ms: u64 },
    /// Per-scroll-view fling tuning (#3173): friction time constant and max speed.
    ScrollFling {
        decay_seconds: f32,
        max_velocity: f32,
    },
    /// Stagger the wrapped children's entrance in sequence (REQ-429).
    Stagger {
        interval_ms: u64,
        duration_ms: u64,
        easing: StaggerEase,
        rise_px: f32,
    },
    /// Stagger the characters of wrapped text (REQ-438).
    TextStagger {
        interval_ms: u64,
        duration_ms: u64,
        slide_px: f32,
    },
}

impl FeelModifier {
    /// Default scroll-snap distance in logical pixels.
    pub const DEFAULT_SNAP_THRESHOLD: f32 = 16.0;
    /// Default magnetic snap distance in logical pixels.
    pub const DEFAULT_MAGNETIC_THRESHOLD: f32 = 8.0;
    /// Default fling decay time constant in seconds.
    pub const DEFAULT_FLING_DECAY_SECONDS: f32 = 0.35;
    /// Default maximum fling velocity in logical pixels per second.
    pub const DEFAULT_FLING_MAX_VELOCITY: f32 = 5_000.0;
    /// Default delay between consecutive staggered children.
    pub const DEFAULT_STAGGER_INTERVAL_MS: u64 = 60;
    /// Default entrance duration of one staggered child.
    pub const DEFAULT_STAGGER_DURATION_MS: u64 = 240;
    /// Default upward entrance travel of a staggered child.
    pub const DEFAULT_STAGGER_RISE_PX: f32 = 12.0;
    /// Default per-character slide of a text stagger.
    pub const DEFAULT_TEXT_STAGGER_SLIDE_PX: f32 = 8.0;

    pub fn snap_to_children(threshold: f32, alignment: SnapAlignment) -> Self {
        Self::SnapToChildren {
            threshold: if threshold.is_finite() && threshold >= 0.0 {
                threshold
            } else {
                Self::DEFAULT_SNAP_THRESHOLD
            },
            alignment,
        }
    }

    pub fn snap_to_others(threshold: f32) -> Self {
        Self::SnapToOthers {
            threshold: if threshold.is_finite() && threshold >= 0.0 {
                threshold
            } else {
                Self::DEFAULT_MAGNETIC_THRESHOLD
            },
        }
    }

    pub fn scroll_fling(decay_seconds: f32, max_velocity: f32) -> Self {
        let decay = if decay_seconds.is_finite() {
            decay_seconds.clamp(0.05, 2.0)
        } else {
            Self::DEFAULT_FLING_DECAY_SECONDS
        };
        let max_velocity = if max_velocity.is_finite() {
            max_velocity.clamp(100.0, 20_000.0)
        } else {
            Self::DEFAULT_FLING_MAX_VELOCITY
        };
        Self::ScrollFling {
            decay_seconds: decay,
            max_velocity,
        }
    }

    pub fn stagger(
        interval_ms: u64,
        duration_ms: u64,
        easing: StaggerEase,
        rise_px: f32,
    ) -> Self {
        let rise_px = if rise_px.is_finite() {
            rise_px.clamp(0.0, 200.0)
        } else {
            Self::DEFAULT_STAGGER_RISE_PX
        };
        Self::Stagger {
            interval_ms: interval_ms.min(10_000),
            duration_ms: duration_ms.min(10_000),
            easing,
            rise_px,
        }
    }

    pub fn text_stagger(interval_ms: u64, duration_ms: u64, slide_px: f32) -> Self {
        let slide_px = if slide_px.is_finite() {
            slide_px.clamp(0.0, 200.0)
        } else {
            Self::DEFAULT_TEXT_STAGGER_SLIDE_PX
        };
        Self::TextStagger {
            interval_ms: interval_ms.min(10_000),
            duration_ms: duration_ms.min(10_000),
            slide_px,
        }
    }

    pub fn scroll_driven(
        start: f32,
        end: f32,
        property: DrivenProperty,
        from: f32,
        to: f32,
    ) -> Self {
        let finite = |value: f32, fallback: f32| {
            if value.is_finite() { value } else { fallback }
        };
        Self::ScrollDriven {
            start: finite(start, 0.0),
            end: finite(end, 0.0),
            property,
            from: finite(from, 0.0),
            to: finite(to, 1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_thresholds_fall_back_to_defaults() {
        let snap = FeelModifier::snap_to_children(f32::NAN, SnapAlignment::Start);
        match snap {
            FeelModifier::SnapToChildren { threshold, .. } => {
                assert_eq!(threshold, FeelModifier::DEFAULT_SNAP_THRESHOLD);
            }
            other => panic!("unexpected {other:?}"),
        }
        let other = FeelModifier::snap_to_others(-1.0);
        match other {
            FeelModifier::SnapToOthers { threshold } => {
                assert_eq!(threshold, FeelModifier::DEFAULT_MAGNETIC_THRESHOLD);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn scroll_driven_is_json_round_trip_safe() {
        let spec = FeelModifier::scroll_driven(0.0, 120.0, DrivenProperty::TranslateY, 0.0, -24.0);
        let json = serde_json::to_string(&spec).expect("serializes");
        let parsed: FeelModifier = serde_json::from_str(&json).expect("parses");
        assert_eq!(parsed, spec);
    }
}
