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
    pub(crate) fn scalar_tween_step(
        &mut self,
        which: TweenMap,
        identity: &crate::view::NodePath,
        target: f32,
        animation: crate::view::AnimationSpec,
        now: Instant,
    ) -> f32 {
        let duration = std::time::Duration::from_millis(u64::from(animation.duration_ms));
        let existing = match which {
            TweenMap::Opacity => self.opacity_tweens.get_mut(identity),
            TweenMap::Scale => self.scale_tweens.get_mut(identity),
            TweenMap::SplitPane => self.split_pane_tweens.get_mut(identity),
            TweenMap::CardHover => self.card_hover_tweens.get_mut(identity),
            TweenMap::ControlHover => self.control_hover_tweens.get_mut(identity),
            TweenMap::ControlPress => self.control_press_tweens.get_mut(identity),
            TweenMap::ControlValue => self.control_value_tweens.get_mut(identity),
        };
        let mismatch = existing
            .as_deref()
            .is_some_and(|tween| tween.target.to_bits() != target.to_bits());
        // REQ-356 phase 3: a SplitPane drag released with momentum carries
        // its outgoing flick velocity into the next spring-physics tween for
        // this identity, regardless of which way the binding retargets it.
        let flick_velocity = if matches!(which, TweenMap::SplitPane) {
            self.split_pane_flick_velocity.take()
        } else {
            None
        };
        if mismatch {
            let (position, velocity) = existing.as_deref().map_or((target, 0.0), |tween| {
                // Resample to gather current position/velocity, matching
                // what the paint path would have produced. Correctness
                // over mutation duplication.
                let position = tween.position_at(now);
                let velocity = tween.spring_velocity();
                (position, velocity)
            });
            let mut tween =
                SplitPaneTween::new_scalar(target, position, now, duration, animation.clone());
            if let Some(driver) = tween.spring.as_mut() {
                driver.state.velocity = flick_velocity.unwrap_or(velocity);
            }
            match which {
                TweenMap::Opacity => self.opacity_tweens.insert(identity.clone(), tween),
                TweenMap::Scale => self.scale_tweens.insert(identity.clone(), tween),
                TweenMap::SplitPane => self.split_pane_tweens.insert(identity.clone(), tween),
                TweenMap::CardHover => self.card_hover_tweens.insert(identity.clone(), tween),
                TweenMap::ControlHover => self.control_hover_tweens.insert(identity.clone(), tween),
                TweenMap::ControlPress => self.control_press_tweens.insert(identity.clone(), tween),
                TweenMap::ControlValue => self.control_value_tweens.insert(identity.clone(), tween),
            };
        } else if existing.is_none() {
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
                match which {
                    TweenMap::Opacity => self.opacity_tweens.insert(identity.clone(), tween),
                    TweenMap::Scale => self.scale_tweens.insert(identity.clone(), tween),
                    TweenMap::SplitPane => self.split_pane_tweens.insert(identity.clone(), tween),
                    TweenMap::CardHover => self.card_hover_tweens.insert(identity.clone(), tween),
                    TweenMap::ControlHover => self.control_hover_tweens.insert(identity.clone(), tween),
                    TweenMap::ControlPress => self.control_press_tweens.insert(identity.clone(), tween),
                    TweenMap::ControlValue => self.control_value_tweens.insert(identity.clone(), tween),
                };
                return self
                    .split_pane_tweens
                    .get(identity)
                    .expect("spring tween just inserted")
                    .position_at(now);
            }
            let tween =
                SplitPaneTween::new_scalar(target, target, now, duration, animation.clone());
            match which {
                TweenMap::Opacity => self.opacity_tweens.insert(identity.clone(), tween),
                TweenMap::Scale => self.scale_tweens.insert(identity.clone(), tween),
                TweenMap::SplitPane => self.split_pane_tweens.insert(identity.clone(), tween),
                TweenMap::CardHover => self.card_hover_tweens.insert(identity.clone(), tween),
                TweenMap::ControlHover => self.control_hover_tweens.insert(identity.clone(), tween),
                TweenMap::ControlPress => self.control_press_tweens.insert(identity.clone(), tween),
                TweenMap::ControlValue => self.control_value_tweens.insert(identity.clone(), tween),
            };
        }
        let tween = match which {
            TweenMap::Opacity => self.opacity_tweens.get_mut(identity),
            TweenMap::Scale => self.scale_tweens.get_mut(identity),
            TweenMap::SplitPane => self.split_pane_tweens.get_mut(identity),
            TweenMap::CardHover => self.card_hover_tweens.get_mut(identity),
            TweenMap::ControlHover => self.control_hover_tweens.get_mut(identity),
            TweenMap::ControlPress => self.control_press_tweens.get_mut(identity),
            TweenMap::ControlValue => self.control_value_tweens.get_mut(identity),
        };
        let Some(tween) = tween else {
            return target;
        };
        if tween.is_finished(now) {
            match which {
                TweenMap::Opacity => self.opacity_tweens.remove(identity),
                TweenMap::Scale => self.scale_tweens.remove(identity),
                TweenMap::SplitPane => self.split_pane_tweens.remove(identity),
                TweenMap::CardHover => self.card_hover_tweens.remove(identity),
                TweenMap::ControlHover => self.control_hover_tweens.remove(identity),
                TweenMap::ControlPress => self.control_press_tweens.remove(identity),
                TweenMap::ControlValue => self.control_value_tweens.remove(identity),
            };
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
            let time_fraction = elapsed.as_secs_f32() / tween.duration.as_secs_f32();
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
                    let time_fraction = elapsed.as_secs_f32() / tween.duration.as_secs_f32();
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
        // REQ-456: an in-flight caret glide needs continuous repaints in a
        // native window, otherwise the scene-cache fast path can replay a
        // stale frame between redraw requests. REQ-445: same for the tab
        // indicator glide.
        self.caret_motion_is_active()
            || self.tab_indicator_motion_is_active()
            || (!self.reduced_motion
                && (self.presence_records_active() || self.reentry_records_active()))
            || !self.global_toasts.is_empty()
            || (!self.reduced_motion
                && (self.active_animated_images || self.active_time_animations.get()))
            || self
                .split_pane_tweens
                .values()
                .chain(self.opacity_tweens.values())
                .chain(self.scale_tweens.values())
                .chain(self.card_hover_tweens.values())
                .chain(self.control_hover_tweens.values())
                .chain(self.control_press_tweens.values())
                .chain(self.control_value_tweens.values())
                .any(|tween| tween.spring.is_some() || tween.from != tween.target)
            || self
                .frame_tweens
                .values()
                .any(|tween| tween.spring.is_some() || tween.from != tween.target)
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
            self.frame_tweens.remove(identity);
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
