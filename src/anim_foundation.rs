//! REQ-538 — unified animation foundation for layout / value / state changes.
//!
//! Interactive UI changes (a card becoming hovered, a button being pressed, a
//! tab becoming selected, a field taking focus) are all *the same kind of
//! event*: a scalar moves from its current value to a new destination. They
//! should therefore share one timing contract instead of each growing its own
//! ad-hoc duration/easing. This module is the small, deterministic, `std`-only
//! core of that contract:
//!
//! * [`EventKind`] names the four state changes that share the foundation.
//! * [`TransitionSpec`] is the single `(duration, easing)` config. One spec is
//!   applied identically to every [`EventKind`]; changing it changes all of
//!   them together (there is no per-event timing to drift out of sync).
//! * [`MotionPolicy`] is `Full` or `Reduced`. Reduced motion suppresses the
//!   tween — the value jumps straight to its destination — but never changes
//!   *which* state is represented, so hovered vs. not-hovered, selected vs.
//!   not-selected remain distinguishable.
//! * [`retarget`] provides interruption / reversal continuity by delegating to
//!   the existing velocity-preserving pure core in `crate::spring_retarget`,
//!   so a retarget never jumps in position or velocity.
//!
//! The foundation is also explicit about repaint: a running tween needs a
//! continuous local repaint of the region whose value is moving, while reduced
//! motion needs only a single repaint (it lands on the destination immediately).
//! [`UnifiedMotion::needs_continuous_repaint`] and
//! [`UnifiedMotion::active_events`] report exactly that, so hosts can scope the
//! repaint to the active events instead of redrawing the whole scene.
//!
//! There is no clock, widget state or renderer dependency here: elapsed time is
//! supplied by the caller in milliseconds (matching the `.ame`
//! `duration_ms:` / `delay_ms:` fields). Event / paint / DSL wiring is pending;
//! the pure API and its pins are consumed today.

use std::time::Duration;

use crate::spring_retarget::{RetargetSpring, SpringState};
use crate::transition::Ease;

/// The state changes that share one unified timing config.
///
/// Keeping this list closed (via [`EventKind::ALL`]) is what makes the
/// "one config drives every event type" guarantee checkable: a host cannot
/// silently introduce a fifth event type with its own private timing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
    Hover,
    Press,
    Select,
    Focus,
}

impl EventKind {
    /// Every event kind, in a stable order. Pinned so enumeration and the
    /// per-event slot storage stay in agreement.
    pub const ALL: [EventKind; 4] = [
        EventKind::Hover,
        EventKind::Press,
        EventKind::Select,
        EventKind::Focus,
    ];

    /// Stable lowercase name, useful for diagnostics/paint dispatch.
    pub const fn as_str(self) -> &'static str {
        match self {
            EventKind::Hover => "hover",
            EventKind::Press => "press",
            EventKind::Select => "select",
            EventKind::Focus => "focus",
        }
    }

    /// Dense index into a host's per-event storage.
    pub const fn index(self) -> usize {
        match self {
            EventKind::Hover => 0,
            EventKind::Press => 1,
            EventKind::Select => 2,
            EventKind::Focus => 3,
        }
    }
}

/// The single timing config shared by every animated state change.
///
/// One `TransitionSpec` value is the *only* source of duration/easing for
/// hover, press, select and focus transitions. There is deliberately no way to
/// attach a spec to one event kind and not another: a [`UnifiedMotion`] owns
/// exactly one spec, and every event reads from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitionSpec {
    duration_ms: u64,
    ease: Ease,
}

impl TransitionSpec {
    /// A comfortable default: 160 ms with a symmetric smoothstep.
    pub const DEFAULT: Self = Self {
        duration_ms: 160,
        ease: Ease::InOut,
    };

    /// Builds a spec from an explicit duration (ms) and easing curve.
    pub const fn new(duration_ms: u64, ease: Ease) -> Self {
        Self { duration_ms, ease }
    }

    /// Duration in milliseconds.
    pub const fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    /// The shared easing curve.
    pub const fn ease(&self) -> Ease {
        self.ease
    }

    /// Duration as a `Duration` (useful to hosts driving a frame loop).
    pub fn duration(&self) -> Duration {
        Duration::from_millis(self.duration_ms)
    }

    /// Eased progress in `[0, 1]` at `elapsed_ms`.
    ///
    /// A zero duration (or reaching the duration) yields `1.0` immediately, so
    /// a single config naturally covers both "animate" and "jump" cases without
    /// a divide-by-zero. Easing is applied through the pure `transition::Ease`
    /// core, so its finite/clamp guarantees carry over.
    pub fn sample_ms(&self, elapsed_ms: u64) -> f32 {
        if elapsed_ms >= self.duration_ms || self.duration_ms == 0 {
            return 1.0;
        }
        let linear = (elapsed_ms as f64 / self.duration_ms as f64) as f32;
        self.ease.apply(linear.clamp(0.0, 1.0))
    }
}

impl Default for TransitionSpec {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How the foundation honours the user's reduced-motion preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MotionPolicy {
    /// Animate normally with the configured timing.
    Full,
    /// Suppress the tween: jump straight to the destination. State values are
    /// unchanged, so different states remain visually distinguishable.
    Reduced,
}

impl MotionPolicy {
    /// Builds a policy from the `accessibility { reduced_motion: ... }` flag.
    pub const fn from_reduced_motion(reduced_motion: bool) -> Self {
        if reduced_motion {
            MotionPolicy::Reduced
        } else {
            MotionPolicy::Full
        }
    }

    /// The originating `reduced_motion` boolean.
    pub const fn reduced_motion(self) -> bool {
        matches!(self, MotionPolicy::Reduced)
    }

    /// Resolves eased progress under this policy.
    ///
    /// `Reduced` always returns `1.0`, i.e. the destination — there is no
    /// in-between frame — while `Full` consults the shared spec.
    pub fn resolve(self, spec: &TransitionSpec, elapsed_ms: u64) -> f32 {
        match self {
            MotionPolicy::Full => spec.sample_ms(elapsed_ms),
            MotionPolicy::Reduced => 1.0,
        }
    }

    /// Whether an in-flight transition needs a continuous repaint.
    ///
    /// Reduced motion lands on the destination in one step, so it never needs
    /// continuous repaint — only a single final paint of the new state.
    pub const fn continuous_repaint(self) -> bool {
        matches!(self, MotionPolicy::Full)
    }
}

impl Default for MotionPolicy {
    fn default() -> Self {
        MotionPolicy::Full
    }
}

/// Continuity helper for interruptions / reversals.
///
/// Installing a new target on a running motion normally throws away the
/// momentum it had at the interruption instant, so the value stops dead and
/// accelerates from zero — a visible jump in velocity. This delegates to the
/// existing velocity-preserving pure core: only the goal and physical
/// parameters are replaced, and the returned state is exactly the pre-interrupt
/// `position`/`velocity` the new motion continues from.
pub fn retarget(
    spring: &mut RetargetSpring,
    target: f32,
    stiffness: f32,
    damping: f32,
) -> SpringState {
    spring.retarget(target, stiffness, damping)
}

/// One animated scalar slot for a single event kind.
#[derive(Debug, Clone, Copy, PartialEq)]
struct EventSlot {
    /// Which shared level owns this slot.
    event: EventKind,
    /// Value at the start of the current transition (continuity anchor).
    from: f32,
    /// Destination value; encodes the distinguishable state (e.g. 1 = hovered).
    target: f32,
    /// Timestamp (ms) at which the current transition began.
    start_ms: u64,
    /// Whether a tween is currently running.
    active: bool,
}

/// Three shared motion levels. A click must feel immediate, hover/focus must
/// feel responsive without twitchiness, and selection/panel movement may take
/// longer with a spring so it settles organically instead of mechanically.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTokens {
    /// Press feedback: 70ms, ease-out.
    pub fast: TransitionSpec,
    /// Hover / focus feedback: 140ms, ease-out.
    pub normal: TransitionSpec,
    /// Selection / panel movement: 240ms easing fallback.
    pub smooth: TransitionSpec,
    /// Spring used for the smooth level by the shared preset. `None` keeps
    /// legacy `UnifiedMotion::new(spec, ..)` behaviour: one spec for all events.
    pub spring: Option<crate::motion::spring::Spring>,
}

impl MotionTokens {
    /// Shared preset used by every AmeUI surface.
    pub fn shared() -> Self {
        Self {
            fast: TransitionSpec::new(70, Ease::Out),
            normal: TransitionSpec::new(140, Ease::Out),
            smooth: TransitionSpec::new(240, Ease::Out),
            spring: Some(crate::motion::spring::Spring::critically_damped(
                std::time::Duration::from_millis(240),
            )),
        }
    }

    /// Legacy single-spec conversion: all three levels use `spec`.
    pub fn from_spec(spec: TransitionSpec) -> Self {
        Self {
            fast: spec,
            normal: spec,
            smooth: spec,
            spring: None,
        }
    }

    /// The level that owns `event`.
    pub const fn level_for(&self, event: EventKind) -> MotionLevel {
        match event {
            EventKind::Press => MotionLevel::Fast,
            EventKind::Hover | EventKind::Focus => MotionLevel::Normal,
            EventKind::Select => MotionLevel::Smooth,
        }
    }
}

/// Which shared token an event reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionLevel {
    Fast,
    Normal,
    Smooth,
}

/// The unified motion owner: one timing config, one policy, all event kinds.
///
/// A host keeps one of these and feeds each event's current target plus the
/// current timestamp to [`UnifiedMotion::value`]. The returned value is always
/// sampled from the single shared [`TransitionSpec`]; when an event's target
/// changes mid-flight the new transition starts from the *current* value, so an
/// interruption never jumps in position.
#[derive(Debug, Clone)]
pub struct UnifiedMotion {
    /// Legacy single spec (kept for hosts that still call `set_spec`).
    pub spec: TransitionSpec,
    /// Per-event shared timing levels.
    pub tokens: MotionTokens,
    policy: MotionPolicy,
    slots: [Option<EventSlot>; 4],
}

impl UnifiedMotion {
    /// Builds a motion with the given shared spec and policy.
    pub fn new(spec: TransitionSpec, policy: MotionPolicy) -> Self {
        Self {
            spec,
            tokens: MotionTokens::from_spec(spec),
            policy,
            slots: [None, None, None, None],
        }
    }

    /// Build with the three shared levels (70 / 140 / 240 ms).
    pub fn shared(policy: MotionPolicy) -> Self {
        let tokens = MotionTokens::shared();
        Self {
            spec: tokens.fast,
            tokens,
            policy,
            slots: [None, None, None, None],
        }
    }

    /// Replace all three levels at once.
    pub fn set_tokens(&mut self, tokens: MotionTokens) {
        self.tokens = tokens;
    }

    /// Current motion policy.
    pub const fn policy(&self) -> MotionPolicy {
        self.policy
    }

    /// Replaces the policy (e.g. after a live accessibility change).
    pub fn set_policy(&mut self, policy: MotionPolicy) {
        self.policy = policy;
        // Under reduced motion there are no in-flight tweens to keep.
        if policy == MotionPolicy::Reduced {
            self.slots = [None, None, None, None];
        }
    }

    /// Replaces the single shared timing config. Every event kind reads from
    /// this one spec, so the change applies uniformly to all of them.
    pub fn set_spec(&mut self, spec: TransitionSpec) {
        self.spec = spec;
        self.tokens = MotionTokens::from_spec(spec);
    }

    /// Samples the value of `event` at `now_ms` given its new `target`.
    ///
    /// * First observation: the slot is seeded at `target` (no spurious
    ///   animation from an arbitrary zero).
    /// * Target change mid-flight: the new tween starts from the currently
    ///   sampled value, so position is continuous.
    /// * `Reduced` policy: returns `target` directly and retires the slot — the
    ///   transition is suppressed while the destination still encodes state.
    pub fn value(&mut self, event: EventKind, target: f32, now_ms: u64) -> f32 {
        let idx = event.index();

        // Read the current sampled value before touching the slot.
        let current = match self.slots[idx] {
            Some(slot) => self.sample_slot(slot, now_ms),
            None => target,
        };

        let needs_new = match self.slots[idx] {
            None => true,
            Some(slot) => !slot.active || slot.target != target,
        };
        if needs_new {
            self.slots[idx] = Some(EventSlot {
                event,
                from: current,
                target,
                start_ms: now_ms,
                active: true,
            });
        }

        if self.policy == MotionPolicy::Reduced {
            // Suppress the tween; keep only the destination state.
            self.slots[idx] = None;
            return target;
        }

        self.sample_slot(self.slots[idx].expect("slot just ensured"), now_ms)
    }

    /// Eased value of a slot at `now_ms`, using its shared level.
    fn sample_slot(&self, slot: EventSlot, now_ms: u64) -> f32 {
        let local = now_ms.saturating_sub(slot.start_ms);
        let progress = match self.tokens.level_for(slot.event) {
            MotionLevel::Fast => self.tokens.fast.sample_ms(local),
            MotionLevel::Normal => self.tokens.normal.sample_ms(local),
            MotionLevel::Smooth => match self.tokens.spring {
                Some(spring) => spring
                    .advance(
                        crate::motion::spring::SpringState::new(0.0, 0.0),
                        1.0,
                        std::time::Duration::from_millis(local),
                    )
                    .position
                    .clamp(0.0, 1.0),
                None => self.tokens.smooth.sample_ms(local),
            },
        };
        slot.from + (slot.target - slot.from) * progress
    }

    /// Whether any transition is currently running.
    pub fn has_active_transitions(&self) -> bool {
        self.slots.iter().any(|slot| slot.is_some())
    }

    /// Whether a continuous (local) repaint is required right now.
    ///
    /// Reduced motion never requests one: it has already landed on the final
    /// state, so a single paint suffices.
    pub fn needs_continuous_repaint(&self) -> bool {
        self.policy.continuous_repaint() && self.has_active_transitions()
    }

    /// The events with an in-flight transition, for locally scoped repaint.
    pub fn active_events(&self) -> Vec<EventKind> {
        EventKind::ALL
            .iter()
            .copied()
            .filter(|event| self.slots[event.index()].is_some())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Establish a slot at `from`, start a transition toward `to` at t=0, and
    /// sample it at `elapsed_ms`, exercising the real `value` path.
    fn ramp(
        motion: &mut UnifiedMotion,
        event: EventKind,
        from: f32,
        to: f32,
        elapsed_ms: u64,
    ) -> f32 {
        motion.value(event, from, 0);
        motion.value(event, to, 0);
        motion.value(event, to, elapsed_ms)
    }

    /// PIN (REQ-538 / completion): ONE timing config is applied to every event
    /// type. All four events sampled with the same spec at the same elapsed time
    /// produce the same eased progress, and replacing the single spec changes
    /// all four identically — a host cannot give hover/press/select/focus
    /// private timings.
    #[test]
    fn one_spec_applies_to_every_event_kind() {
        let spec = TransitionSpec::new(200, Ease::In);
        let mut motion = UnifiedMotion::new(spec, MotionPolicy::Full);

        let values: Vec<(EventKind, f32)> = EventKind::ALL
            .iter()
            .copied()
            .map(|event| (event, ramp(&mut motion, event, 0.0, 1.0, 100)))
            .collect();
        // Ease::In at t=0.5 squares it to 0.25.
        assert_eq!(spec.sample_ms(100), 0.25);
        for (event, value) in &values {
            assert_eq!(*value, 0.25, "{event:?} did not use the shared spec");
        }

        // Swapping the shared spec retimes ALL events together: linear easing
        // at the same elapsed time moves every event from 0.25 to 0.5.
        motion.set_spec(TransitionSpec::new(200, Ease::Linear));
        for (event, _) in &values {
            assert_eq!(
                motion.value(*event, 1.0, 100),
                0.5,
                "{event:?} kept private timing"
            );
        }
    }

    /// PIN (REQ-538 / completion): reduced motion suppresses the transition
    /// (the value jumps straight to its destination, no in-between frame) while
    /// distinct states remain distinguishable — suppression must not collapse
    /// hovered/unhovered or selected/unselected onto the same value.
    #[test]
    fn reduced_motion_suppresses_transition_but_keeps_state_distinguishable() {
        let spec = TransitionSpec::new(400, Ease::InOut);
        let mut full = UnifiedMotion::new(spec, MotionPolicy::Full);
        let mut reduced = UnifiedMotion::new(spec, MotionPolicy::from_reduced_motion(true));

        assert!(reduced.policy().reduced_motion());

        // Full: a tween is in flight, so the value is still short of target.
        let full_value = ramp(&mut full, EventKind::Hover, 0.0, 1.0, 100);
        assert!(
            full_value > 0.0 && full_value < 1.0,
            "full motion must tween: {full_value}"
        );
        // Reduced: no tween — the destination is reached immediately.
        let reduced_value = ramp(&mut reduced, EventKind::Hover, 0.0, 1.0, 100);
        assert_eq!(reduced_value, 1.0, "reduced motion must jump to target");

        // Distinguishability: two different states keep two different values
        // under reduced motion, for both a boolean-style and a select-style pair.
        let hovered = ramp(&mut reduced, EventKind::Hover, 0.0, 1.0, 50);
        let not_hovered = ramp(&mut reduced, EventKind::Hover, 1.0, 0.0, 50);
        assert_ne!(
            hovered, not_hovered,
            "hover state must stay distinguishable"
        );
        let selected = ramp(&mut reduced, EventKind::Select, 0.0, 1.0, 50);
        let unselected = ramp(&mut reduced, EventKind::Select, 1.0, 0.0, 50);
        assert_ne!(
            selected, unselected,
            "select state must stay distinguishable"
        );

        // Switching a live motion to reduced motion retires the in-flight tween.
        full.set_policy(MotionPolicy::Reduced);
        assert_eq!(full.value(EventKind::Hover, 1.0, 150), 1.0);
        assert!(!full.has_active_transitions());
    }

    /// PIN (REQ-538): an interruption never jumps in position. Flipping an
    /// event's target mid-flight re-anchors the new tween at the exact value
    /// currently displayed.
    #[test]
    fn retargeting_an_event_has_no_position_jump() {
        let mut motion =
            UnifiedMotion::new(TransitionSpec::new(200, Ease::Linear), MotionPolicy::Full);
        motion.value(EventKind::Press, 0.0, 0);
        motion.value(EventKind::Press, 1.0, 0);
        let mid = motion.value(EventKind::Press, 1.0, 100);
        assert_eq!(mid, 0.5);

        // Reverse toward 0 at t=100: the value at that instant must be exactly
        // the pre-interrupt value (no jump), then it eases toward the new goal.
        let at_interrupt = motion.value(EventKind::Press, 0.0, 100);
        assert_eq!(at_interrupt, mid, "retarget must not jump in position");
        let later = motion.value(EventKind::Press, 0.0, 150);
        assert!(
            later < mid && later > 0.0,
            "value should ease back down: {later}"
        );
    }

    /// PIN (REQ-538): interruption continuity preserves BOTH position and
    /// velocity via the existing pure spring core.
    #[test]
    fn spring_retarget_preserves_position_and_velocity() {
        let mut spring = RetargetSpring::with_defaults(0.0, 100.0);
        for _ in 0..10 {
            spring.advance(Duration::from_millis(16));
        }
        let position = spring.position();
        let velocity = spring.velocity();
        assert!(velocity > 0.0, "expected momentum toward the target");

        let initial = retarget(&mut spring, -50.0, 180.0, 22.0);
        assert_eq!(initial.position, position, "no positional jump");
        assert_eq!(initial.velocity, velocity, "no velocity jump");
        assert_eq!(spring.target, -50.0);
    }

    /// PIN (REQ-538, discriminating): a velocity-preserving reversal diverges
    /// immediately from a naive restart-at-current-position (velocity 0). This
    /// is the behavior that forces hosts to use the continuity helper rather
    /// than silently dropping momentum on interruption.
    #[test]
    fn velocity_preserving_retarget_differs_from_zero_velocity_restart() {
        let dt = Duration::from_millis(16);
        let mut spring = RetargetSpring::with_defaults(0.0, 200.0);
        for _ in 0..10 {
            spring.advance(dt);
        }
        let velocity_before = spring.velocity();
        let position_before = spring.position();

        retarget(&mut spring, -100.0, 180.0, 22.0);
        let mut naive = RetargetSpring::new(position_before, -100.0, 180.0, 22.0);
        assert_eq!(naive.velocity(), 0.0);

        spring.advance(dt);
        naive.advance(dt);
        assert!(
            spring.position() > naive.position() + 1.0,
            "carried momentum must travel further than a zero-velocity restart"
        );
        assert!(velocity_before > 0.0);
    }

    /// PIN (REQ-538): repaint stays local and reduced motion requests no
    /// continuous repaint. Only the event whose value is moving is reported.
    #[test]
    fn repaint_is_local_and_reduced_motion_needs_no_continuous_repaint() {
        let spec = TransitionSpec::new(200, Ease::Linear);
        let mut motion = UnifiedMotion::new(spec, MotionPolicy::Full);

        motion.value(EventKind::Hover, 0.0, 0);
        motion.value(EventKind::Hover, 1.0, 0);
        motion.value(EventKind::Focus, 0.0, 0);
        motion.value(EventKind::Focus, 1.0, 0);
        assert!(motion.needs_continuous_repaint());
        assert_eq!(
            motion.active_events(),
            vec![EventKind::Hover, EventKind::Focus]
        );

        motion.set_policy(MotionPolicy::Reduced);
        assert!(
            !motion.needs_continuous_repaint(),
            "reduced motion must not repaint continuously"
        );
        assert!(motion.active_events().is_empty());
    }

    /// All easing curves hit both endpoints through the shared spec, and a zero
    /// duration always resolves to the destination.
    #[test]
    fn shared_spec_endpoints_and_zero_duration() {
        for ease in [Ease::Linear, Ease::In, Ease::Out, Ease::InOut] {
            let spec = TransitionSpec::new(100, ease);
            assert_eq!(spec.sample_ms(0), 0.0);
            assert_eq!(spec.sample_ms(100), 1.0);
            assert_eq!(spec.sample_ms(u64::MAX), 1.0);
        }
        assert_eq!(TransitionSpec::new(0, Ease::In).sample_ms(0), 1.0);
        assert_eq!(
            MotionPolicy::Reduced.resolve(&TransitionSpec::new(100, Ease::In), 10),
            1.0
        );
    }
}

#[cfg(test)]
mod motion_token_tests {
    use super::*;

    #[test]
    fn shared_tokens_define_three_distinct_levels() {
        let tokens = MotionTokens::shared();
        assert_eq!(tokens.fast.duration_ms(), 70);
        assert_eq!(tokens.fast.ease(), Ease::Out);
        assert_eq!(tokens.normal.duration_ms(), 140);
        assert_eq!(tokens.normal.ease(), Ease::Out);
        assert_eq!(tokens.smooth.duration_ms(), 240);
        let spring = tokens.spring.expect("shared preset uses a spring");
        assert!(spring.stiffness > 0.0 && spring.damping > 0.0);
        assert_eq!(tokens.level_for(EventKind::Press), MotionLevel::Fast);
        assert_eq!(tokens.level_for(EventKind::Hover), MotionLevel::Normal);
        assert_eq!(tokens.level_for(EventKind::Focus), MotionLevel::Normal);
        assert_eq!(tokens.level_for(EventKind::Select), MotionLevel::Smooth);
    }

    #[test]
    fn press_settles_before_hover_and_select_settles_last() {
        let mut motion = UnifiedMotion::shared(MotionPolicy::Full);
        // First observation seeds each slot, then a target change starts a tween.
        let _ = motion.value(EventKind::Press, 0.0, 0);
        let _ = motion.value(EventKind::Hover, 0.0, 0);
        let _ = motion.value(EventKind::Select, 0.0, 0);
        let _ = motion.value(EventKind::Press, 1.0, 10);
        let _ = motion.value(EventKind::Hover, 1.0, 10);
        let _ = motion.value(EventKind::Select, 1.0, 10);
        let press = motion.value(EventKind::Press, 1.0, 90);
        let hover = motion.value(EventKind::Hover, 1.0, 90);
        let select = motion.value(EventKind::Select, 1.0, 90);
        assert!(press > hover, "press must be faster: {press} vs {hover}");
        assert!(
            hover > select,
            "select spring must be slower: {hover} vs {select}"
        );
        assert!((press - 1.0).abs() < 1e-6, "press must land by 70ms");
    }
}
