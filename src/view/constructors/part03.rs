use super::*;

impl View {
    /// Swings the subtree around its top edge with damped sinusoidal motion,
    /// settling at rest like a hanging pendulum.
    pub fn pendulum(self) -> Self {
        Self::Pendulum {
            frequency_hz: 1.1,
            amplitude_rad: 0.28,
            damping_seconds: 2.4,
            child: Box::new(self),
        }
    }

    /// Declarative feel modifier wrapper (#3172, #3179, #3180, #3177,
    /// #3184, #3182).
    pub fn feel(self, spec: crate::feel_modifiers::FeelModifier) -> Self {
        Self::Feel {
            spec,
            child: Box::new(self),
        }
    }

    /// Snap the wrapped scroll view to child boundaries on release honestly
    /// enough to be read by hosts (`threshold` in logical pixels).
    pub fn snap_to_children(self, threshold: f32) -> Self {
        self.feel(crate::feel_modifiers::FeelModifier::snap_to_children(
            threshold,
            crate::feel_modifiers::SnapAlignment::Start,
        ))
    }

    /// Magnetic snapping against other painted element bounds.
    pub fn snap_to_others(self, threshold: f32) -> Self {
        self.feel(crate::feel_modifiers::FeelModifier::snap_to_others(
            threshold,
        ))
    }

    /// Enable rubber-band multi-selection on this surface.
    pub fn marquee(self) -> Self {
        self.feel(crate::feel_modifiers::FeelModifier::Marquee { enabled: true })
    }

    /// Declare arrow-key nudge for a focused item.
    pub fn nudge(self, spec: crate::nudge::NudgeSpec) -> Self {
        self.feel(crate::feel_modifiers::FeelModifier::Nudge {
            step: spec.step,
            fine_step: spec.fine_step,
            shift_multiplier: spec.shift_multiplier,
        })
    }

    /// Drive a property from the enclosing scroll view's offset.
    pub fn scroll_driven(
        self,
        start: f32,
        end: f32,
        property: crate::feel_modifiers::DrivenProperty,
        from: f32,
        to: f32,
    ) -> Self {
        self.feel(crate::feel_modifiers::FeelModifier::scroll_driven(
            start, end, property, from, to,
        ))
    }

    /// Caret glide duration for text fields inside the subtree.
    pub fn caret_motion_duration(self, duration_ms: u64) -> Self {
        self.feel(crate::feel_modifiers::FeelModifier::CaretMotionDuration { duration_ms })
    }

    /// Stagger the wrapped children's entrance in sequence (REQ-429).
    pub fn stagger(
        self,
        interval_ms: u64,
        duration_ms: u64,
        easing: crate::feel_modifiers::StaggerEase,
        rise_px: f32,
    ) -> Self {
        self.feel(crate::feel_modifiers::FeelModifier::stagger(
            interval_ms,
            duration_ms,
            easing,
            rise_px,
        ))
    }

    /// Stagger the characters of wrapped text (REQ-438).
    pub fn text_stagger(self, interval_ms: u64, duration_ms: u64, slide_px: f32) -> Self {
        self.feel(crate::feel_modifiers::FeelModifier::text_stagger(
            interval_ms,
            duration_ms,
            slide_px,
        ))
    }

    /// Tactile tap spring-scale: the subtree sinks to `min_scale` while pressed
    /// and springs back on release.
    pub fn tactile_press_scale(self, min_scale: f32) -> Self {
        Self::PressScale {
            min_scale,
            child: Box::new(self),
        }
    }

    /// Expanding tap ripple ring that fades over `duration_ms`.
    pub fn ripple(self, duration_ms: u32) -> Self {
        Self::Ripple {
            duration_ms,
            child: Box::new(self),
        }
    }

    /// Elastic rubber-band drag with spring-back inertia on release.
    pub fn drag_inertia(self, stiffness: f32, damping: f32, max_offset: f32) -> Self {
        Self::DragInertia {
            stiffness,
            damping,
            max_offset,
            child: Box::new(self),
        }
    }

    /// Renders an organic liquid surface behind the subtree. The surface
    /// slowly breathes against the panel with drifting blobs.
    pub fn liquid(self) -> Self {
        Self::Liquid {
            child: Box::new(self),
        }
    }

    /// Directional motion-blur ghost of the subtree — reads as speed.
    pub fn motion_blur(self) -> Self {
        Self::MotionBlur {
            spread: 6.0,
            child: Box::new(self),
        }
    }

    /// A corner peel on the card — page-curl hint toward the viewer.
    pub fn page_curl(self) -> Self {
        Self::PageCurl {
            peel_deg: 34.0,
            child: Box::new(self),
        }
    }

    /// Children sway phase-offset like links of a chain.
    pub fn chain(self) -> Self {
        Self::Chain {
            frequency_hz: 1.6,
            child: Box::new(self),
        }
    }

    /// Bounce a child against its container floor with squash on impact.
    pub fn collide(self) -> Self {
        Self::Collision {
            frequency_hz: 1.1,
            child: Box::new(self),
        }
    }

    /// Boids-style wandering flock of dots painted inside the wrapper.
    pub fn flock(self) -> Self {
        Self::Flocking {
            child: Box::new(self),
        }
    }

    /// Reveals the subtree top-to-bottom, ideal for accordion panels.
    pub fn height_reveal(self) -> Self {
        Self::HeightReveal {
            duration_ms: 420,
            child: Box::new(self),
        }
    }

    /// Soul-shrink the subtree into a bottom dock slot — minimize to dock.
    pub fn minimize(self) -> Self {
        Self::Minimize {
            duration_ms: 680,
            child: Box::new(self),
        }
    }

    /// Odometer-style rolling digits from `value`.
    pub fn rolling_number(self, value: i64) -> Self {
        Self::RollingNumber {
            value,
            duration_ms: 650,
            child: Box::new(self),
        }
    }

    /// A glowing polyline draws itself left-to-right.
    pub fn chart_line(self) -> Self {
        Self::ChartLine {
            duration_ms: 1_100,
            child: Box::new(self),
        }
    }

    /// Bar fills over `duration_ms` then morphs into a confirmation check.
    pub fn progress_morph(self) -> Self {
        Self::ProgressMorph {
            duration_ms: 1_400,
            child: Box::new(self),
        }
    }

    /// Sweeps a translucent diagonal highlight across the subtree
    /// continuously with an explicit duration.
    pub fn shimmer_with(self, duration_ms: u32) -> Self {
        Self::Shimmer {
            duration_ms,
            child: Box::new(self),
        }
    }

    /// Continuously magnifies the subtree based on pointer proximity.
    /// `max_scale` is the scale at the pointer position and `radius` is the
    /// falloff radius (measured in logical pixels from the node center).
    pub fn dock(self, max_scale: f32, radius: f32) -> Self {
        Self::Magnify {
            max_scale,
            radius,
            child: Box::new(self),
        }
    }

    /// Scales this subtree around its center while leaving sibling layout unchanged.
    pub fn scale(self, factor: f32) -> Self {
        Self::Scale {
            factor,
            animation: None,
            child: Box::new(self),
        }
    }

    /// Animates a center anchored scale while preserving the layout slot and hit target.
    pub fn animated_scale(self, factor: f32, duration_ms: u32, easing: Easing) -> Self {
        Self::Scale {
            factor,
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
        }
    }

    /// Wraps this view with an animated opacity transition.
    pub fn transition(self, opacity: f32, duration_ms: u32, easing: Easing) -> OpacityView {
        OpacityView::new(opacity, self).animate(duration_ms, easing)
    }

    /// Convenience helper to smoothly fade this view in with the specified duration and easing.
    pub fn fade_in(self, duration_ms: u32, easing: Easing) -> OpacityView {
        self.transition(1.0, duration_ms, easing)
    }

    /// Convenience helper to smoothly fade this view out with the specified duration and easing.
    pub fn fade_out(self, duration_ms: u32, easing: Easing) -> OpacityView {
        self.transition(0.0, duration_ms, easing)
    }
}
