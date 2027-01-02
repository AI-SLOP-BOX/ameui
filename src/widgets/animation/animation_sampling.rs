use super::*;

/// Which scalar tween map to operate on. Keeps the step helper uniform.
#[derive(Clone, Copy)]
pub(crate) enum TweenMap {
    Opacity,
    Scale,
    SplitPane,
    CardHover,
    ControlHover,
    ControlPress,
    ControlValue,
}

impl WidgetRenderer {
    pub(crate) fn set_animation_time_override(&mut self, now: Option<Instant>) {
        self.animation_time_override = now;
    }

    pub(crate) fn animation_now(&self) -> Instant {
        self.animation_time_override.unwrap_or_else(Instant::now)
    }

    /// Unified scalar tween step (REQ-356). Handles creation, mid-flight
    /// retargeting, spring physics (velocity-carrying) and deadline settle,
    /// returning the current position. `map` selects which map on self to use.
    fn tween_map_mut(
        &mut self,
        which: TweenMap,
    ) -> &mut HashMap<crate::view::NodePath, SplitPaneTween> {
        match which {
            TweenMap::Opacity => &mut self.opacity_tweens,
            TweenMap::Scale => &mut self.scale_tweens,
            TweenMap::SplitPane => &mut self.split_pane_tweens,
            TweenMap::CardHover => &mut self.card_hover_tweens,
            TweenMap::ControlHover => &mut self.control_hover_tweens,
            TweenMap::ControlPress => &mut self.control_press_tweens,
            TweenMap::ControlValue => &mut self.control_value_tweens,
        }
    }

    pub(crate) fn scalar_tween_step(
        &mut self,
        which: TweenMap,
        identity: &crate::view::NodePath,
        target: f32,
        animation: crate::view::AnimationSpec,
        now: Instant,
    ) -> f32 {
        let duration = std::time::Duration::from_millis(u64::from(animation.duration_ms));
        let existing_state = self.tween_map_mut(which).get_mut(identity).map(|tween| {
            let retargeted = tween.target.to_bits() != target.to_bits();
            if retargeted {
                let position = tween.sample(now);
                let velocity = tween.spring_velocity();
                (true, position, velocity)
            } else {
                (false, tween.target, 0.0)
            }
        });
        // REQ-356 phase 3: a SplitPane drag released with momentum carries
        // its outgoing flick velocity into the next spring-physics tween for
        // this identity, regardless of which way the binding retargets it.
        let flick_velocity = if matches!(which, TweenMap::SplitPane) {
            self.split_pane_flick_velocity.take()
        } else {
            None
        };
        match existing_state {
            Some((true, position, velocity)) => {
                let mut tween =
                    SplitPaneTween::new_scalar(target, position, now, duration, animation.clone());
                if let Some(driver) = tween.spring.as_mut() {
                    driver.state.velocity = flick_velocity.unwrap_or(velocity);
                }
                self.tween_map_mut(which).insert(identity.clone(), tween);
            }
            None => {
                // REQ-356 phase 3: a SplitPane released with a flick must
                // start its settle spring from the position the user actually
                // left the divider at, carrying the release velocity. Using
                // `target` as both ends would teleport the pane.
                if matches!(which, TweenMap::SplitPane)
                    && let Some(velocity) = flick_velocity
                    && let Some(bounds) = self
                        .split_pane_bounds
                        .iter()
                        .find(|bounds| &bounds.identity == identity)
                {
                    let from = bounds.ratio;
                    let mut tween =
                        SplitPaneTween::new_scalar(target, from, now, duration, animation.clone());
                    if let Some(driver) = tween.spring.as_mut() {
                        driver.state.velocity = velocity;
                    }
                    let pos = tween.position_at(now);
                    self.tween_map_mut(which).insert(identity.clone(), tween);
                    return pos;
                }
                let tween =
                    SplitPaneTween::new_scalar(target, target, now, duration, animation.clone());
                self.tween_map_mut(which).insert(identity.clone(), tween);
            }
            Some((false, _, _)) => {}
        }
        let Some(tween) = self.tween_map_mut(which).get_mut(identity) else {
            return target;
        };
        if tween.is_finished(now) {
            // Keep the settled tween as the baseline so the next target change
            // animates from `target` instead of snapping (#1482).
            tween.from = target;
            tween.pin_spring_to_target(target);
            return target;
        }
        tween.sample(now)
    }

    /// Deterministic progress of an active retained-widget animation for the
    /// given identity, used by headless measurement reports.
    pub(crate) fn animation_progress(
        &self,
        identity: &crate::view::NodePath,
        now: Instant,
    ) -> Option<crate::testing::AnimationProgress> {
        fn describe(
            property: &'static str,
            tween: &SplitPaneTween,
            now: Instant,
        ) -> Option<crate::testing::AnimationProgress> {
            if tween.from == tween.target {
                return None;
            }
            let raw_elapsed = now.saturating_duration_since(tween.started);
            let delay = std::time::Duration::from_millis(u64::from(tween.animation.delay_ms));
            if raw_elapsed >= tween.duration + delay {
                return None;
            }
            let elapsed = raw_elapsed.saturating_sub(delay);
            let time_fraction = if tween.duration.is_zero() {
                1.0
            } else {
                elapsed.as_secs_f32() / tween.duration.as_secs_f32()
            };
            Some(crate::testing::AnimationProgress {
                property,
                elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
                duration_ms: u64::try_from(tween.duration.as_millis()).unwrap_or(u64::MAX),
                time_fraction,
                eased_fraction: tween.inspect_position(now),
                easing: tween.animation.easing,
            })
        }

        self.split_pane_tweens
            .get(identity)
            .and_then(|tween| describe("split_pane", tween, now))
            .or_else(|| {
                self.opacity_tweens
                    .get(identity)
                    .and_then(|tween| describe("opacity", tween, now))
            })
            .or_else(|| {
                self.scale_tweens
                    .get(identity)
                    .and_then(|tween| describe("scale", tween, now))
            })
            .or_else(|| {
                self.frame_tweens.get(identity).and_then(|tween| {
                    if tween.from == tween.target {
                        return None;
                    }
                    let raw_elapsed = now.saturating_duration_since(tween.started);
                    let delay =
                        std::time::Duration::from_millis(u64::from(tween.animation.delay_ms));
                    if raw_elapsed >= tween.duration + delay {
                        return None;
                    }
                    let elapsed = raw_elapsed.saturating_sub(delay);
                    let time_fraction = if tween.duration.is_zero() {
                        1.0
                    } else {
                        elapsed.as_secs_f32() / tween.duration.as_secs_f32()
                    };
                    Some(crate::testing::AnimationProgress {
                        property: "size",
                        elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
                        duration_ms: u64::try_from(tween.duration.as_millis()).unwrap_or(u64::MAX),
                        time_fraction,
                        eased_fraction: crate::testing::AnimationProgress::default_eased(
                            tween.animation.easing,
                            time_fraction,
                        )
                        .eased_fraction,
                        easing: tween.animation.easing,
                    })
                })
            })
            .or_else(|| {
                self.card_hover_tweens
                    .get(identity)
                    .and_then(|tween| describe("hover", tween, now))
            })
    }

    pub(crate) fn retarget_card_hover(&mut self, identity: &crate::view::NodePath, target: f32) {
        let (duration_ms, easing) = self
            .card_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .map_or((140, crate::view::Easing::EaseOut), |bounds| {
                (bounds.hover_duration_ms, bounds.hover_easing)
            });
        let now = self.animation_now();
        let animation = crate::view::AnimationSpec::new(duration_ms, easing);
        let _ = self.scalar_tween_step(TweenMap::CardHover, identity, target, animation, now);
    }

    pub(crate) fn sample_control_transition(
        &mut self,
        which: TweenMap,
        identity: &crate::view::NodePath,
        target: f32,
        duration_ms: u32,
    ) -> f32 {
        if self.reduced_motion {
            match which {
                TweenMap::ControlHover => {
                    self.control_hover_tweens.remove(identity);
                }
                TweenMap::ControlPress => {
                    self.control_press_tweens.remove(identity);
                }
                TweenMap::ControlValue => {
                    self.control_value_tweens.remove(identity);
                }
                _ => {}
            }
            return target;
        }
        let now = self.animation_now();
        let spec = crate::view::AnimationSpec::new(duration_ms, crate::view::Easing::EaseOut);
        self.scalar_tween_step(which, identity, target, spec, now)
            .clamp(0.0, 1.0)
    }

    pub(crate) fn sample_card_hover(&mut self, identity: &crate::view::NodePath) -> f32 {
        let target = if self.hovered_card.as_ref() == Some(identity) {
            1.0
        } else {
            0.0
        };
        if self.reduced_motion {
            self.card_hover_tweens.remove(identity);
            return target;
        }
        let now = self.animation_now();
        let spec = self
            .card_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .map(|bounds| {
                crate::view::AnimationSpec::new(bounds.hover_duration_ms, bounds.hover_easing)
            })
            .unwrap_or_else(|| crate::view::AnimationSpec::new(140, crate::view::Easing::EaseOut));
        self.scalar_tween_step(TweenMap::CardHover, identity, target, spec, now)
            .clamp(0.0, 1.0)
    }

    pub(crate) fn has_active_animations(&self) -> bool {
        if !self.global_toasts.is_empty() {
            return true;
        }
        if self.reduced_motion {
            return false;
        }
        // REQ-456: an in-flight caret glide needs continuous repaints in a
        // native window, otherwise the scene-cache fast path can replay a
        // stale frame between redraw requests. REQ-445: same for the tab
        // indicator glide.
        self.caret_motion_is_active()
            || self.tab_indicator_motion_is_active()
            || self.property_transitions_active()
            || self.presence_records_active()
            || self.reentry_records_active()
            || self.active_animated_images
            || self.has_active_scroll_animation()
            || self.active_time_animations.get()
            || self
                .split_pane_tweens
                .values()
                .chain(self.opacity_tweens.values())
                .chain(self.scale_tweens.values())
                .chain(self.card_hover_tweens.values())
                .chain(self.control_hover_tweens.values())
                .chain(self.control_press_tweens.values())
                .chain(self.control_value_tweens.values())
                .any(SplitPaneTween::is_animating)
            || self.frame_tweens.values().any(FrameTween::is_animating)
            || (self.layout_motion_enabled && !self.layout_motion_tweens.is_empty())
    }

    pub(crate) fn sample_opacity(
        &mut self,
        identity: &crate::view::NodePath,
        target: f32,
        animation: Option<crate::view::AnimationSpec>,
    ) -> f32 {
        let Some(animation) = animation else {
            self.opacity_tweens.remove(identity);
            return target;
        };
        if self.reduced_motion {
            self.opacity_tweens.remove(identity);
            return target;
        }
        let now = self.animation_now();
        self.scalar_tween_step(TweenMap::Opacity, identity, target, animation, now)
    }

    /// Samples animated `Frame` width/height toward the declared targets.
    pub(crate) fn sample_frame(
        &mut self,
        identity: &crate::view::NodePath,
        target: [Option<f32>; 2],
        animation: Option<crate::view::AnimationSpec>,
    ) -> [Option<f32>; 2] {
        let Some(animation) = animation else {
            self.frame_tweens.remove(identity);
            return target;
        };
        if self.reduced_motion {
            self.frame_tweens.remove(identity);
            return target;
        }
        let now = self.animation_now();
        let duration = std::time::Duration::from_millis(u64::from(animation.duration_ms));
        if self
            .frame_tweens
            .get(identity)
            .is_some_and(|tween| tween.target != target)
        {
            let (from, velocity) =
                self.frame_tweens
                    .get_mut(identity)
                    .map_or((target, [0.0; 2]), |tween| {
                        (
                            tween.sample(now),
                            [tween.spring_velocity_at(0), tween.spring_velocity_at(1)],
                        )
                    });
            let mut tween = FrameTween::new_frame(target, from, now, duration, animation.clone());
            // Carry momentum across retargets per axis for spring-physics specs.
            if let Some(drivers) = tween.spring.as_mut() {
                for (axis, driver) in drivers.iter_mut().enumerate() {
                    if let Some(driver) = driver.as_mut() {
                        driver.state.velocity = velocity[axis];
                    }
                }
            }
            self.frame_tweens.insert(identity.clone(), tween);
        } else if !self.frame_tweens.contains_key(identity) {
            self.frame_tweens.insert(
                identity.clone(),
                FrameTween::new_frame(target, target, now, duration, animation.clone()),
            );
        }
        let Some(tween) = self.frame_tweens.get_mut(identity) else {
            return target;
        };
        if tween.is_finished(now) {
            // Retain the baseline, matching scalar tweens, so a later change
            // starts from this settled value instead of snapping.
            tween.from = target;
            tween.pin_springs_to_target();
            target
        } else {
            tween.sample(now)
        }
    }

    pub(crate) fn sample_scale(
        &mut self,
        identity: &crate::view::NodePath,
        target: f32,
        animation: Option<crate::view::AnimationSpec>,
    ) -> f32 {
        let Some(animation) = animation else {
            self.scale_tweens.remove(identity);
            return target;
        };
        if self.reduced_motion {
            self.scale_tweens.remove(identity);
            return target;
        }
        let now = self.animation_now();
        self.scalar_tween_step(TweenMap::Scale, identity, target, animation, now)
    }

    pub(crate) fn sample_split_pane_ratio(
        &mut self,
        identity: &crate::view::NodePath,
        target: f32,
        animation: Option<crate::view::AnimationSpec>,
    ) -> f32 {
        let Some(animation) = animation else {
            self.split_pane_tweens.remove(identity);
            return target;
        };
        if self.active_split_pane.as_ref() == Some(identity) {
            self.split_pane_tweens.remove(identity);
            return target;
        }
        if self.reduced_motion {
            self.split_pane_tweens.remove(identity);
            return target;
        }

        let now = self.animation_now();
        self.scalar_tween_step(TweenMap::SplitPane, identity, target, animation, now)
    }
}

#[cfg(test)]
mod baseline_retention_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn settled_scalar_tween_retains_baseline_for_next_change() {
        let mut renderer = WidgetRenderer::new();
        let identity = crate::view::NodePath::default();
        let spec = crate::view::AnimationSpec {
            duration_ms: 100,
            delay_ms: 0,
            easing: crate::view::Easing::Linear,
            keyframes: Vec::new(),
        };
        let t0 = Instant::now();
        assert_eq!(
            renderer.scalar_tween_step(TweenMap::Opacity, &identity, 0.0, spec.clone(), t0),
            0.0
        );
        assert_eq!(
            renderer.scalar_tween_step(
                TweenMap::Opacity,
                &identity,
                1.0,
                spec.clone(),
                t0 + Duration::from_millis(10)
            ),
            0.0
        );
        let mid = renderer.scalar_tween_step(
            TweenMap::Opacity,
            &identity,
            1.0,
            spec.clone(),
            t0 + Duration::from_millis(60),
        );
        assert!((mid - 0.5).abs() < 0.01, "expected ~0.5, got {mid}");
        let settled = renderer.scalar_tween_step(
            TweenMap::Opacity,
            &identity,
            1.0,
            spec.clone(),
            t0 + Duration::from_millis(110),
        );
        assert_eq!(settled, 1.0);
        // After settling, reversing to 0 must start from 1.0 instead of snapping to 0.0.
        let reversed = renderer.scalar_tween_step(
            TweenMap::Opacity,
            &identity,
            0.0,
            spec,
            t0 + Duration::from_millis(500),
        );
        assert_eq!(reversed, 1.0);
    }

    fn spring_spec() -> crate::view::AnimationSpec {
        crate::view::AnimationSpec::new(
            200,
            crate::view::Easing::SpringPhysics {
                stiffness: 180,
                damping: 22,
                mass_milli: 1000,
            },
        )
    }

    #[test]
    fn settled_spring_tween_does_not_keep_the_redraw_loop_alive() {
        let mut renderer = WidgetRenderer::new();
        let identity = crate::view::NodePath::default();
        let spec = spring_spec();
        let t0 = Instant::now();
        renderer.set_animation_time_override(Some(t0));
        let _ = renderer.sample_opacity(&identity, 1.0, Some(spec.clone()));
        let _ = renderer.sample_opacity(&identity, 0.0, Some(spec.clone()));
        renderer.set_animation_time_override(Some(t0 + Duration::from_millis(16)));
        let _ = renderer.sample_opacity(&identity, 0.0, Some(spec.clone()));
        assert!(renderer.has_active_animations());

        renderer.set_animation_time_override(Some(t0 + Duration::from_secs(5)));
        let _ = renderer.sample_opacity(&identity, 0.0, Some(spec));
        assert!(
            !renderer.has_active_animations(),
            "a retained settled spring tween must stop requesting frames"
        );
    }

    #[test]
    fn settled_frame_tween_retains_baseline_for_next_change() {
        let mut renderer = WidgetRenderer::new();
        let identity = crate::view::NodePath::default();
        let animation = crate::view::AnimationSpec::new(100, crate::view::Easing::Linear);
        let t0 = Instant::now();
        renderer.set_animation_time_override(Some(t0));
        let _ = renderer.sample_frame(&identity, [Some(100.0), None], Some(animation.clone()));

        renderer.set_animation_time_override(Some(t0 + Duration::from_millis(10)));
        assert_eq!(
            renderer.sample_frame(&identity, [Some(200.0), None], Some(animation.clone())),
            [Some(100.0), None]
        );
        renderer.set_animation_time_override(Some(t0 + Duration::from_millis(60)));
        assert_eq!(
            renderer.sample_frame(&identity, [Some(200.0), None], Some(animation.clone())),
            [Some(150.0), None]
        );
        renderer.set_animation_time_override(Some(t0 + Duration::from_millis(120)));
        assert_eq!(
            renderer.sample_frame(&identity, [Some(200.0), None], Some(animation.clone())),
            [Some(200.0), None]
        );
        assert!(!renderer.has_active_animations());

        renderer.set_animation_time_override(Some(t0 + Duration::from_millis(130)));
        assert_eq!(
            renderer.sample_frame(&identity, [Some(300.0), None], Some(animation)),
            [Some(200.0), None],
            "the next frame-size change must animate from the retained baseline"
        );
        assert!(renderer.has_active_animations());
    }
}
