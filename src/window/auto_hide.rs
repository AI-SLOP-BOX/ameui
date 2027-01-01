//! Lifecycle-safe auto-hide / idle-fade controller primitive.
//!
//! Pure clock-driven state machine for media player overlays, auto-hiding
//! sidebars, cinema controls, and temporary highlights. Callers feed input
//! activity, hold-open guards (drag, pinned hover, IME composition), and
//! monotonic timestamps (`now_ms`). No OS timers or dangling callbacks exist.

/// Configuration for [`AutoHideController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoHideConfig {
    /// Idle duration before beginning fade-out.
    pub timeout_ms: u64,
    /// Fade-in transition duration (in milliseconds). `0` snaps immediately.
    pub fade_in_ms: u64,
    /// Fade-out transition duration (in milliseconds). `0` snaps immediately.
    pub fade_out_ms: u64,
}

impl Default for AutoHideConfig {
    fn default() -> Self {
        Self {
            timeout_ms: 2_500,
            fade_in_ms: 150,
            fade_out_ms: 300,
        }
    }
}

/// Reasons to temporarily keep the controlled chrome visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HoldReasons {
    pub dragging: bool,
    pub hovering_pinned: bool,
    pub ime_composing: bool,
}

impl HoldReasons {
    #[must_use]
    pub fn any(self) -> bool {
        self.dragging || self.hovering_pinned || self.ime_composing
    }
}

/// Current visibility phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutoHidePhase {
    #[default]
    Visible,
    FadingIn,
    FadingOut,
    Hidden,
    Disposed,
}

/// Snapshot of the controller state at a point in time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoHideSnapshot {
    pub phase: AutoHidePhase,
    /// Normalized opacity in `0.0..=1.0`.
    pub opacity: f32,
    pub held_open: bool,
}

/// Pure, lifecycle-safe idle-fade controller.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoHideController {
    config: AutoHideConfig,
    phase: AutoHidePhase,
    opacity: f32,
    last_activity_ms: u64,
    transition_start_ms: u64,
    transition_start_opacity: f32,
    holds: HoldReasons,
}

impl Default for AutoHideController {
    fn default() -> Self {
        Self::new(AutoHideConfig::default(), 0)
    }
}

impl AutoHideController {
    /// Creates a new controller starting visible at `now_ms`.
    #[must_use]
    pub fn new(config: AutoHideConfig, now_ms: u64) -> Self {
        Self {
            config,
            phase: AutoHidePhase::Visible,
            opacity: 1.0,
            last_activity_ms: now_ms,
            transition_start_ms: now_ms,
            transition_start_opacity: 1.0,
            holds: HoldReasons::default(),
        }
    }

    #[must_use]
    pub fn config(&self) -> AutoHideConfig {
        self.config
    }

    #[must_use]
    pub fn phase(&self) -> AutoHidePhase {
        self.phase
    }

    #[must_use]
    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    #[must_use]
    pub fn holds(&self) -> HoldReasons {
        self.holds
    }

    #[must_use]
    pub fn snapshot(&self) -> AutoHideSnapshot {
        AutoHideSnapshot {
            phase: self.phase,
            opacity: self.opacity,
            held_open: self.holds.any(),
        }
    }

    /// Registers user activity (pointer move, tap, key press, or focus change).
    /// Resets the idle countdown and fades back in if fading out or hidden.
    pub fn notify_activity(&mut self, now_ms: u64) {
        if self.phase == AutoHidePhase::Disposed {
            return;
        }
        self.last_activity_ms = now_ms;
        if self.phase == AutoHidePhase::Visible {
            self.opacity = 1.0;
            return;
        }
        if self.config.fade_in_ms == 0 {
            self.phase = AutoHidePhase::Visible;
            self.opacity = 1.0;
        } else if self.phase != AutoHidePhase::FadingIn {
            self.phase = AutoHidePhase::FadingIn;
            self.transition_start_ms = now_ms;
            self.transition_start_opacity = self.opacity;
        }
    }

    /// Updates drag / pinned-hover / IME-composition hold guards.
    pub fn set_holds(&mut self, holds: HoldReasons, now_ms: u64) {
        if self.phase == AutoHidePhase::Disposed {
            return;
        }
        let was_held = self.holds.any();
        self.holds = holds;
        if holds.any() {
            self.notify_activity(now_ms);
        } else if was_held {
            self.last_activity_ms = now_ms;
        }
    }

    /// Advances transitions and idle timeout using monotonic `now_ms`.
    pub fn tick(&mut self, now_ms: u64) -> AutoHideSnapshot {
        match self.phase {
            AutoHidePhase::Disposed | AutoHidePhase::Hidden => {}
            AutoHidePhase::Visible => {
                let deadline = self.last_activity_ms.saturating_add(self.config.timeout_ms);
                if !self.holds.any() && now_ms >= deadline {
                    let elapsed = now_ms.saturating_sub(deadline);
                    if self.config.fade_out_ms == 0 || elapsed >= self.config.fade_out_ms {
                        self.phase = AutoHidePhase::Hidden;
                        self.opacity = 0.0;
                    } else {
                        let t = elapsed as f32 / self.config.fade_out_ms as f32;
                        self.phase = AutoHidePhase::FadingOut;
                        self.transition_start_ms = deadline;
                        self.transition_start_opacity = self.opacity;
                        self.opacity = (self.transition_start_opacity * (1.0 - t)).clamp(0.0, 1.0);
                    }
                }
            }
            AutoHidePhase::FadingIn => {
                let elapsed = now_ms.saturating_sub(self.transition_start_ms);
                if self.config.fade_in_ms == 0 || elapsed >= self.config.fade_in_ms {
                    let completed_at = self
                        .transition_start_ms
                        .saturating_add(self.config.fade_in_ms);
                    self.phase = AutoHidePhase::Visible;
                    self.opacity = 1.0;
                    self.last_activity_ms = self.last_activity_ms.max(completed_at);
                    let deadline = self.last_activity_ms.saturating_add(self.config.timeout_ms);
                    if !self.holds.any() && now_ms >= deadline {
                        let out_elapsed = now_ms.saturating_sub(deadline);
                        if self.config.fade_out_ms == 0 || out_elapsed >= self.config.fade_out_ms {
                            self.phase = AutoHidePhase::Hidden;
                            self.opacity = 0.0;
                        } else {
                            let t = out_elapsed as f32 / self.config.fade_out_ms as f32;
                            self.phase = AutoHidePhase::FadingOut;
                            self.transition_start_ms = deadline;
                            self.transition_start_opacity = 1.0;
                            self.opacity = (1.0 - t).clamp(0.0, 1.0);
                        }
                    }
                } else {
                    let t = elapsed as f32 / self.config.fade_in_ms as f32;
                    self.opacity = (self.transition_start_opacity
                        + (1.0 - self.transition_start_opacity) * t)
                        .clamp(0.0, 1.0);
                }
            }
            AutoHidePhase::FadingOut => {
                if self.holds.any() {
                    self.notify_activity(now_ms);
                } else {
                    let elapsed = now_ms.saturating_sub(self.transition_start_ms);
                    if self.config.fade_out_ms == 0 || elapsed >= self.config.fade_out_ms {
                        self.phase = AutoHidePhase::Hidden;
                        self.opacity = 0.0;
                    } else {
                        let t = elapsed as f32 / self.config.fade_out_ms as f32;
                        self.opacity = (self.transition_start_opacity * (1.0 - t)).clamp(0.0, 1.0);
                    }
                }
            }
        }
        self.snapshot()
    }

    /// Cancels active state on unmount or window focus loss.
    pub fn cancel_on_blur_or_unmount(&mut self) {
        self.holds = HoldReasons::default();
        self.phase = AutoHidePhase::Disposed;
        self.opacity = 0.0;
    }

    /// Re-arms a previously disposed controller when remounted or refocused.
    pub fn reset(&mut self, now_ms: u64) {
        self.holds = HoldReasons::default();
        self.phase = AutoHidePhase::Visible;
        self.opacity = 1.0;
        self.last_activity_ms = now_ms;
        self.transition_start_ms = now_ms;
        self.transition_start_opacity = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_timeout_fades_out_to_hidden_then_activity_fades_in() {
        let cfg = AutoHideConfig {
            timeout_ms: 1_000,
            fade_in_ms: 200,
            fade_out_ms: 400,
        };
        let mut ctrl = AutoHideController::new(cfg, 0);

        assert_eq!(ctrl.tick(999).phase, AutoHidePhase::Visible);
        assert_eq!(ctrl.tick(1_000).phase, AutoHidePhase::FadingOut);
        let mid = ctrl.tick(1_200);
        assert_eq!(mid.phase, AutoHidePhase::FadingOut);
        assert!((mid.opacity - 0.5).abs() < 1e-4);

        let hidden = ctrl.tick(1_400);
        assert_eq!(hidden.phase, AutoHidePhase::Hidden);
        assert_eq!(hidden.opacity, 0.0);

        ctrl.notify_activity(2_000);
        assert_eq!(ctrl.phase(), AutoHidePhase::FadingIn);
        let mid_in = ctrl.tick(2_100);
        assert!((mid_in.opacity - 0.5).abs() < 1e-4);
        assert_eq!(ctrl.tick(2_200).phase, AutoHidePhase::Visible);
        assert_eq!(ctrl.opacity(), 1.0);
    }

    #[test]
    fn hold_guards_prevent_hide_and_restart_timeout_on_release() {
        let cfg = AutoHideConfig {
            timeout_ms: 500,
            fade_in_ms: 0,
            fade_out_ms: 0,
        };
        let mut ctrl = AutoHideController::new(cfg, 0);
        ctrl.set_holds(
            HoldReasons {
                dragging: true,
                hovering_pinned: false,
                ime_composing: false,
            },
            100,
        );
        assert_eq!(ctrl.tick(5_000).phase, AutoHidePhase::Visible);

        ctrl.set_holds(HoldReasons::default(), 5_000);
        assert_eq!(ctrl.tick(5_499).phase, AutoHidePhase::Visible);
        assert_eq!(ctrl.tick(5_500).phase, AutoHidePhase::Hidden);
    }

    #[test]
    fn dispose_ignores_subsequent_ticks_and_activity_until_reset() {
        let mut ctrl = AutoHideController::default();
        ctrl.cancel_on_blur_or_unmount();
        assert_eq!(ctrl.phase(), AutoHidePhase::Disposed);
        ctrl.notify_activity(100);
        assert_eq!(ctrl.tick(1_000).phase, AutoHidePhase::Disposed);
        assert_eq!(ctrl.opacity(), 0.0);

        ctrl.reset(2_000);
        assert_eq!(ctrl.phase(), AutoHidePhase::Visible);
        assert_eq!(ctrl.opacity(), 1.0);
    }

    #[test]
    fn activity_during_fade_in_extends_timeout_after_completion() {
        let mut c = AutoHideController::new(
            AutoHideConfig {
                timeout_ms: 100,
                fade_in_ms: 100,
                fade_out_ms: 0,
            },
            0,
        );
        assert_eq!(c.tick(100).phase, AutoHidePhase::Hidden);
        c.notify_activity(150);
        c.notify_activity(400);
        assert_eq!(c.tick(420).phase, AutoHidePhase::Visible);
        assert_eq!(c.tick(499).phase, AutoHidePhase::Visible);
        assert_eq!(c.tick(500).phase, AutoHidePhase::Hidden);
    }

    #[test]
    fn continuous_activity_and_holds_during_fade_in_complete_transition() {
        let mut c = AutoHideController::new(
            AutoHideConfig {
                timeout_ms: 100,
                fade_in_ms: 100,
                fade_out_ms: 0,
            },
            0,
        );
        assert_eq!(c.tick(100).phase, AutoHidePhase::Hidden);
        for t in (110..=210).step_by(10) {
            c.notify_activity(t);
            c.tick(t);
        }
        assert_eq!(c.snapshot().phase, AutoHidePhase::Visible);
        assert_eq!(c.snapshot().opacity, 1.0);

        // Repeat hold updates must also let fade-in complete.
        assert_eq!(c.tick(310).phase, AutoHidePhase::Hidden);
        let hold = HoldReasons {
            dragging: true,
            hovering_pinned: false,
            ime_composing: false,
        };
        for t in (320..=420).step_by(10) {
            c.set_holds(hold, t);
            c.tick(t);
        }
        assert_eq!(c.snapshot().phase, AutoHidePhase::Visible);
        assert_eq!(c.snapshot().opacity, 1.0);
    }
}
