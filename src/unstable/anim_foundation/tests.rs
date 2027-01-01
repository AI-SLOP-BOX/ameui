use super::*;

/// Establish a slot at `from`, start a transition toward `to` at t=0, and
/// sample it at `elapsed_ms`, exercising the real `value` path.
fn ramp(motion: &mut UnifiedMotion, event: EventKind, from: f32, to: f32, elapsed_ms: u64) -> f32 {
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
    let mut motion = UnifiedMotion::new(TransitionSpec::new(200, Ease::Linear), MotionPolicy::Full);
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

#[test]
fn completed_transition_deactivates_slot_and_stops_repaint() {
    let spec = TransitionSpec::new(200, Ease::Linear);
    let mut motion = UnifiedMotion::new(spec, MotionPolicy::Full);

    motion.value(EventKind::Hover, 0.0, 0);
    motion.value(EventKind::Hover, 1.0, 0);
    assert!(motion.has_active_transitions());
    assert!(motion.needs_continuous_repaint());

    let done = motion.value(EventKind::Hover, 1.0, 200);
    assert_eq!(done, 1.0);
    assert!(!motion.has_active_transitions());
    assert!(!motion.needs_continuous_repaint());
    assert!(motion.active_events().is_empty());
}

/// A completed transition stays settled: seeding at the current value does not
/// start a tween, and later samples with the same target do not re-arm one.
#[test]
fn completed_transition_does_not_restart_or_request_endless_repaint() {
    let mut motion = UnifiedMotion::new(TransitionSpec::new(100, Ease::Linear), MotionPolicy::Full);

    assert_eq!(motion.value(EventKind::Hover, 0.5, 0), 0.5);
    assert!(
        !motion.has_active_transitions(),
        "first observation seeds the slot instead of starting a tween"
    );

    motion.value(EventKind::Hover, 1.0, 0);
    assert!(motion.needs_continuous_repaint());
    assert_eq!(motion.value(EventKind::Hover, 1.0, 100), 1.0);
    assert!(!motion.needs_continuous_repaint());

    assert_eq!(motion.value(EventKind::Hover, 1.0, 1_000), 1.0);
    assert!(
        !motion.needs_continuous_repaint(),
        "a completed transition must not be re-armed by steady-state sampling"
    );
}
