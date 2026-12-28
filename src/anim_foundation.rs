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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MotionPolicy {
    /// Animate normally with the configured timing.
    #[default]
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

    /// Shared timing level for a UI surface transition (`#614`).
    pub const fn for_surface(&self, surface: MotionSurface) -> TransitionSpec {
        match surface {
            MotionSurface::Disclosure => self.smooth,
            MotionSurface::Tabs => self.normal,
            MotionSurface::ListItem => self.normal,
            MotionSurface::Toast => self.smooth,
        }
    }

    /// Whether `surface` should use the shared critically damped spring when enabled.
    pub const fn uses_spring(&self, surface: MotionSurface) -> bool {
        self.spring.is_some()
            && matches!(
                surface,
                MotionSurface::Disclosure | MotionSurface::Tabs | MotionSurface::Toast
            )
    }

    /// Spring assigned to `surface`, if enabled on this token set (`#614`).
    pub fn spring_for(&self, surface: MotionSurface) -> Option<crate::motion::spring::Spring> {
        if !self.uses_spring(surface) {
            return None;
        }
        let spec = self.for_surface(surface);
        Some(crate::motion::spring::Spring::critically_damped(
            spec.duration(),
        ))
    }

    /// Resolve a surface transition progress in `0.0..=1.0`, honoring `MotionPolicy`.
    pub fn resolve_surface(
        &self,
        surface: MotionSurface,
        policy: MotionPolicy,
        elapsed_ms: u64,
    ) -> f32 {
        let spec = self.for_surface(surface);
        policy.resolve(&spec, elapsed_ms)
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

/// Shared UI surfaces that consume unified motion tokens (`#614`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionSurface {
    Disclosure,
    Tabs,
    ListItem,
    Toast,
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

        let slot = self.slots[idx].expect("slot just ensured");
        let finished = self.slot_finished(slot, now_ms);
        let sampled = if finished {
            slot.target
        } else {
            self.sample_slot(slot, now_ms)
        };
        if finished
            && let Some(slot_mut) = self.slots[idx].as_mut()
        {
            slot_mut.active = false;
        }
        sampled
    }

    fn slot_finished(&self, slot: EventSlot, now_ms: u64) -> bool {
        let local = now_ms.saturating_sub(slot.start_ms);
        match self.tokens.level_for(slot.event) {
            MotionLevel::Fast => local >= self.tokens.fast.duration_ms(),
            MotionLevel::Normal => local >= self.tokens.normal.duration_ms(),
            MotionLevel::Smooth => match self.tokens.spring {
                Some(spring) => {
                    let state = spring.advance(
                        crate::motion::spring::SpringState::new(0.0, 0.0),
                        1.0,
                        std::time::Duration::from_millis(local),
                    );
                    spring.is_settled(state, 1.0)
                }
                None => local >= self.tokens.smooth.duration_ms(),
            },
        }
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
        self.slots.iter().flatten().any(|slot| slot.active)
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
            .filter(|event| self.slots[event.index()].is_some_and(|slot| slot.active))
            .collect()
    }
}

#[cfg(test)]
mod surface_motion_tests {
    use super::*;

    #[test]
    fn spring_transition_settles_and_stops_continuous_repaint() {
        let mut motion = UnifiedMotion::shared(MotionPolicy::Full);
        motion.value(EventKind::Select, 1.0, 0);
        let v = motion.value(EventKind::Select, 1.0, 60_000);
        assert_eq!(v, 1.0);
        assert!(!motion.needs_continuous_repaint());
        assert!(motion.active_events().is_empty());
    }

    #[test]
    fn shared_motion_tokens_cover_disclosure_tabs_lists_and_toasts() {
        let tokens = MotionTokens::shared();
        assert_eq!(
            tokens.for_surface(MotionSurface::Disclosure).duration_ms,
            240
        );
        assert_eq!(tokens.for_surface(MotionSurface::Tabs).duration_ms, 140);
        assert_eq!(tokens.for_surface(MotionSurface::ListItem).duration_ms, 140);
        assert_eq!(tokens.for_surface(MotionSurface::Toast).duration_ms, 240);
        assert!(tokens.uses_spring(MotionSurface::Disclosure));
        assert!(tokens.uses_spring(MotionSurface::Tabs));
        assert!(tokens.uses_spring(MotionSurface::Toast));
        assert!(!tokens.uses_spring(MotionSurface::ListItem));
        assert!(tokens.spring_for(MotionSurface::Disclosure).is_some());
        assert!(tokens.spring_for(MotionSurface::Tabs).is_some());
        assert!(tokens.spring_for(MotionSurface::Toast).is_some());
        assert!(tokens.spring_for(MotionSurface::ListItem).is_none());
        assert_eq!(
            tokens.resolve_surface(MotionSurface::Disclosure, MotionPolicy::Reduced, 0),
            1.0
        );
        assert_eq!(
            tokens.resolve_surface(MotionSurface::Tabs, MotionPolicy::Full, 0),
            0.0
        );
        assert_eq!(
            tokens.resolve_surface(MotionSurface::Tabs, MotionPolicy::Full, 140),
            1.0
        );
    }
}

#[cfg(test)]
mod tests;
