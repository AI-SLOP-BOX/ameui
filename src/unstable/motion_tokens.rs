//! Shared motion tokens unifying curves and springs across disclosure, tabs,
//! lists, and toasts (`#614`).

/// Standard cubic-bezier curve `(x1, y1, x2, y2)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

/// Damped-spring feel descriptor shared across interactive components.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringFeel {
    pub stiffness: f32,
    pub damping: f32,
}

/// Duration + easing pair for timed transitions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionCurve {
    pub duration_ms: u64,
    pub easing: CubicBezier,
}

/// Cohesive motion palette for panel disclosure, tab switching, list mutations,
/// and toast notifications.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTokens {
    pub disclosure: MotionCurve,
    pub tabs: SpringFeel,
    pub list_item: MotionCurve,
    pub toast_enter: MotionCurve,
    pub toast_exit: MotionCurve,
    pub reduced_motion: bool,
}

impl Default for MotionTokens {
    fn default() -> Self {
        Self::standard()
    }
}

impl MotionTokens {
    /// Standard cohesive tactile rhythm.
    #[must_use]
    pub const fn standard() -> Self {
        let ease_out = CubicBezier {
            x1: 0.22,
            y1: 1.0,
            x2: 0.36,
            y2: 1.0,
        };
        let ease_in = CubicBezier {
            x1: 0.64,
            y1: 0.0,
            x2: 0.78,
            y2: 0.0,
        };
        Self {
            disclosure: MotionCurve {
                duration_ms: 180,
                easing: ease_out,
            },
            tabs: SpringFeel {
                stiffness: 420.0,
                damping: 34.0,
            },
            list_item: MotionCurve {
                duration_ms: 160,
                easing: ease_out,
            },
            toast_enter: MotionCurve {
                duration_ms: 200,
                easing: ease_out,
            },
            toast_exit: MotionCurve {
                duration_ms: 140,
                easing: ease_in,
            },
            reduced_motion: false,
        }
    }

    /// Returns a reduced-motion variant with zero timed durations.
    #[must_use]
    pub const fn reduced() -> Self {
        let base = Self::standard();
        Self {
            disclosure: MotionCurve {
                duration_ms: 0,
                easing: base.disclosure.easing,
            },
            tabs: base.tabs,
            list_item: MotionCurve {
                duration_ms: 0,
                easing: base.list_item.easing,
            },
            toast_enter: MotionCurve {
                duration_ms: 0,
                easing: base.toast_enter.easing,
            },
            toast_exit: MotionCurve {
                duration_ms: 0,
                easing: base.toast_exit.easing,
            },
            reduced_motion: true,
        }
    }

    /// Returns effective duration in milliseconds, honoring `reduced_motion`.
    #[must_use]
    pub const fn effective_duration_ms(&self, curve: MotionCurve) -> u64 {
        if self.reduced_motion {
            0
        } else {
            curve.duration_ms
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_and_reduced_motion_tokens_are_consistent() {
        let std_tokens = MotionTokens::standard();
        assert!(!std_tokens.reduced_motion);
        assert!(std_tokens.disclosure.duration_ms > 0);
        assert!(std_tokens.toast_exit.duration_ms < std_tokens.toast_enter.duration_ms);
        assert!(std_tokens.tabs.stiffness > std_tokens.tabs.damping);

        let reduced = MotionTokens::reduced();
        assert!(reduced.reduced_motion);
        assert_eq!(reduced.effective_duration_ms(reduced.disclosure), 0);
        assert_eq!(reduced.effective_duration_ms(reduced.list_item), 0);
        assert_eq!(reduced.effective_duration_ms(reduced.toast_enter), 0);
        assert_eq!(reduced.effective_duration_ms(reduced.toast_exit), 0);
    }
}
