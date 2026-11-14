use super::*;

impl WidgetRenderer {
    pub(crate) fn set_animation_time_override(&mut self, now: Option<Instant>) {
        self.animation_time_override = now;
    }

    pub(crate) fn animation_now(&self) -> Instant {
        self.animation_time_override.unwrap_or_else(Instant::now)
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
                eased_fraction: tween.sample(now),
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
        let from = self
            .card_hover_tweens
            .get(identity)
            .map_or(if target > 0.0 { 0.0 } else { 1.0 }, |tween| {
                tween.sample(now)
            });
        if (from - target).abs() < f32::EPSILON {
            self.card_hover_tweens.remove(identity);
            return;
        }
        self.card_hover_tweens.insert(
            identity.clone(),
            SplitPaneTween {
                target,
                from,
                started: now,
                duration: std::time::Duration::from_millis(u64::from(duration_ms)),
                animation: crate::view::AnimationSpec::new(duration_ms, easing),
            },
        );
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
        let Some(tween) = self.card_hover_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.card_hover_tweens.remove(identity);
            target
        } else {
            tween.sample(now).clamp(0.0, 1.0)
        }
    }

    pub(crate) fn has_active_animations(&self) -> bool {
        self.presence_records_active()
            || (!self.reduced_motion && self.active_animated_images)
            || self
                .split_pane_tweens
                .values()
                .chain(self.opacity_tweens.values())
                .chain(self.scale_tweens.values())
                .chain(self.card_hover_tweens.values())
                .any(|tween| tween.from != tween.target)
            || self
                .frame_tweens
                .values()
                .any(|tween| tween.from != tween.target)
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
        if self
            .opacity_tweens
            .get(identity)
            .is_some_and(|tween| tween.target.to_bits() != target.to_bits())
        {
            let from = self
                .opacity_tweens
                .get(identity)
                .map_or(target, |tween| tween.sample(now));
            self.opacity_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    animation: animation.clone(),
                },
            );
        } else if !self.opacity_tweens.contains_key(identity) {
            self.opacity_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from: target,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    animation: animation.clone(),
                },
            );
        }
        let Some(tween) = self.opacity_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.opacity_tweens.remove(identity);
            target
        } else {
            tween.sample(now)
        }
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
        if self
            .frame_tweens
            .get(identity)
            .is_some_and(|tween| tween.target != target)
        {
            let from = self
                .frame_tweens
                .get(identity)
                .map_or(target, |tween| tween.sample(now));
            self.frame_tweens.insert(
                identity.clone(),
                FrameTween {
                    target,
                    from,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    animation: animation.clone(),
                },
            );
        } else if !self.frame_tweens.contains_key(identity) {
            self.frame_tweens.insert(
                identity.clone(),
                FrameTween {
                    target,
                    from: target,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    animation: animation.clone(),
                },
            );
        }
        let Some(tween) = self.frame_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            if tween.from != tween.target
                && let Some(tween) = self.frame_tweens.get_mut(identity)
            {
                tween.from = tween.target;
            }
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
        if self
            .scale_tweens
            .get(identity)
            .is_some_and(|tween| tween.target.to_bits() != target.to_bits())
        {
            let from = self
                .scale_tweens
                .get(identity)
                .map_or(target, |tween| tween.sample(now));
            self.scale_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    animation: animation.clone(),
                },
            );
        } else if !self.scale_tweens.contains_key(identity) {
            self.scale_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from: target,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    animation: animation.clone(),
                },
            );
        }
        let Some(tween) = self.scale_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.scale_tweens.remove(identity);
            target
        } else {
            tween.sample(now)
        }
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
        if self
            .split_pane_tweens
            .get(identity)
            .is_some_and(|tween| tween.target.to_bits() != target.to_bits())
        {
            let from = self
                .split_pane_tweens
                .get(identity)
                .map_or(target, |tween| tween.sample(now));
            self.split_pane_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    animation: animation.clone(),
                },
            );
        } else if !self.split_pane_tweens.contains_key(identity) {
            self.split_pane_tweens.insert(
                identity.clone(),
                SplitPaneTween {
                    target,
                    from: target,
                    started: now,
                    duration: std::time::Duration::from_millis(u64::from(animation.duration_ms)),
                    animation: animation.clone(),
                },
            );
        }

        let Some(tween) = self.split_pane_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.split_pane_tweens.remove(identity);
            target
        } else {
            tween.sample(now)
        }
    }
}
