//! Pure state machine for temporary press-and-hold interactions (#764).
//!
//! Guarantees that once a hold starts, `HoldEvent::Ended` is emitted at most
//! once on pointer release, pointer cancel, window focus loss, or unmount, and
//! that stale pending transitions never fire after cancellation or reset.
//! Widget / event / DSL wiring can drive this state machine directly.

use std::time::{Duration, Instant};

/// Configuration for [`PressAndHoldState`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressAndHoldConfig {
    /// Delay before a press promotes to an active hold.
    pub hold_delay: Duration,
    /// Maximum pointer drift (in logical pixels) allowed while waiting for the
    /// hold delay to elapse before the gesture is cancelled.
    pub touch_slop: f32,
}

impl Default for PressAndHoldConfig {
    fn default() -> Self {
        Self {
            hold_delay: Duration::from_millis(350),
            touch_slop: 10.0,
        }
    }
}

/// Output transition returned by [`PressAndHoldState`] methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldEvent {
    /// No visible hold state transition occurred.
    None,
    /// The hold delay elapsed and the active hold state began.
    Started { generation: u64 },
    /// An active hold ended due to release, cancel, focus loss, or unmount.
    Ended { generation: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Pending {
        pointer_id: u64,
        origin_x: f32,
        origin_y: f32,
        started_at: Instant,
        generation: u64,
    },
    Holding {
        pointer_id: u64,
        generation: u64,
    },
}

/// Headless press-and-hold state machine with guaranteed release semantics.
#[derive(Debug, Clone, PartialEq)]
pub struct PressAndHoldState {
    config: PressAndHoldConfig,
    phase: Phase,
    next_generation: u64,
}

impl Default for PressAndHoldState {
    fn default() -> Self {
        Self::new(PressAndHoldConfig::default())
    }
}

impl PressAndHoldState {
    pub fn new(config: PressAndHoldConfig) -> Self {
        Self {
            config,
            phase: Phase::Idle,
            next_generation: 0,
        }
    }

    pub fn config(&self) -> PressAndHoldConfig {
        self.config
    }

    /// Whether a hold is currently active.
    pub fn is_holding(&self) -> bool {
        matches!(self.phase, Phase::Holding { .. })
    }

    /// Whether a press is waiting for `hold_delay`.
    pub fn is_pending(&self) -> bool {
        matches!(self.phase, Phase::Pending { .. })
    }

    /// Generation of the active or pending press, if any.
    pub fn active_generation(&self) -> Option<u64> {
        match self.phase {
            Phase::Idle => None,
            Phase::Pending { generation, .. } | Phase::Holding { generation, .. } => {
                Some(generation)
            }
        }
    }

    /// Begin tracking a new pointer down event. If a prior hold was somehow
    /// still active, it is ended cleanly before starting the new pending press.
    pub fn pointer_down(&mut self, pointer_id: u64, x: f32, y: f32, now: Instant) -> HoldEvent {
        let ended = self.end_active_if_any();
        self.next_generation = self.next_generation.wrapping_add(1);
        let generation = self.next_generation;
        self.phase = Phase::Pending {
            pointer_id,
            origin_x: x,
            origin_y: y,
            started_at: now,
            generation,
        };
        ended
    }

    /// Update pointer position. Exceeding `touch_slop` while pending cancels
    /// the hold before it starts.
    pub fn pointer_move(&mut self, pointer_id: u64, x: f32, y: f32) -> HoldEvent {
        if let Phase::Pending {
            pointer_id: active_id,
            origin_x,
            origin_y,
            ..
        } = self.phase
            && active_id == pointer_id
        {
            if !x.is_finite() || !y.is_finite() {
                self.phase = Phase::Idle;
                return HoldEvent::None;
            }
            let dx = x - origin_x;
            let dy = y - origin_y;
            let slop = self.config.touch_slop.max(0.0);
            if !dx.is_finite() || !dy.is_finite() || dx.hypot(dy) > slop {
                self.phase = Phase::Idle;
            }
        }
        HoldEvent::None
    }

    /// Promote a pending press to `Holding` once `hold_delay` has elapsed.
    pub fn tick(&mut self, now: Instant) -> HoldEvent {
        if let Phase::Pending {
            pointer_id,
            started_at,
            generation,
            ..
        } = self.phase
            && now.saturating_duration_since(started_at) >= self.config.hold_delay
        {
            self.phase = Phase::Holding {
                pointer_id,
                generation,
            };
            return HoldEvent::Started { generation };
        }
        HoldEvent::None
    }

    /// Guarded tick for async timer callbacks: ignores ticks whose generation
    /// no longer matches the current pending press.
    pub fn tick_generation(&mut self, generation: u64, now: Instant) -> HoldEvent {
        if self.active_generation() != Some(generation) {
            return HoldEvent::None;
        }
        self.tick(now)
    }

    /// Handle pointer release for `pointer_id`.
    pub fn pointer_up(&mut self, pointer_id: u64) -> HoldEvent {
        self.finish_for_pointer(pointer_id)
    }

    /// Handle pointer cancellation for `pointer_id`.
    pub fn pointer_cancel(&mut self, pointer_id: u64) -> HoldEvent {
        self.finish_for_pointer(pointer_id)
    }

    /// Always restore to `Idle` when the window loses focus.
    pub fn window_blur(&mut self) -> HoldEvent {
        self.end_active_if_any()
    }

    /// Always restore to `Idle` when the owning widget unmounts/disposes.
    pub fn unmount(&mut self) -> HoldEvent {
        self.end_active_if_any()
    }

    fn finish_for_pointer(&mut self, pointer_id: u64) -> HoldEvent {
        match self.phase {
            Phase::Pending {
                pointer_id: active_id,
                ..
            } if active_id == pointer_id => {
                self.phase = Phase::Idle;
                HoldEvent::None
            }
            Phase::Holding {
                pointer_id: active_id,
                generation,
            } if active_id == pointer_id => {
                self.phase = Phase::Idle;
                HoldEvent::Ended { generation }
            }
            _ => HoldEvent::None,
        }
    }

    fn end_active_if_any(&mut self) -> HoldEvent {
        match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Holding { generation, .. } => HoldEvent::Ended { generation },
            Phase::Pending { .. } | Phase::Idle => HoldEvent::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_after_delay_and_ends_once_on_up() {
        let mut state = PressAndHoldState::new(PressAndHoldConfig {
            hold_delay: Duration::from_millis(200),
            touch_slop: 8.0,
        });
        let t0 = Instant::now();
        assert_eq!(state.pointer_down(1, 10.0, 20.0, t0), HoldEvent::None);
        let generation = state.active_generation().unwrap();
        assert_eq!(state.tick(t0 + Duration::from_millis(199)), HoldEvent::None);
        assert_eq!(
            state.tick(t0 + Duration::from_millis(200)),
            HoldEvent::Started { generation }
        );
        assert!(state.is_holding());
        assert_eq!(state.pointer_up(1), HoldEvent::Ended { generation });
        assert!(!state.is_holding());
        // Subsequent release / blur / unmount must not double-emit Ended.
        assert_eq!(state.pointer_up(1), HoldEvent::None);
        assert_eq!(state.window_blur(), HoldEvent::None);
        assert_eq!(state.unmount(), HoldEvent::None);
    }

    #[test]
    fn cancels_pending_when_drift_exceeds_touch_slop() {
        let mut state = PressAndHoldState::default();
        let t0 = Instant::now();
        state.pointer_down(1, 0.0, 0.0, t0);
        // Within slop: stays pending.
        assert_eq!(state.pointer_move(1, 6.0, 7.0), HoldEvent::None);
        assert!(state.is_pending());
        // Exceeds 10px slop: cancels cleanly.
        assert_eq!(state.pointer_move(1, 12.0, 0.0), HoldEvent::None);
        assert!(!state.is_pending());
        assert_eq!(state.tick(t0 + Duration::from_secs(1)), HoldEvent::None);
    }

    #[test]
    fn blur_and_unmount_end_active_hold_and_ignore_stale_timer() {
        let mut state = PressAndHoldState::new(PressAndHoldConfig {
            hold_delay: Duration::from_millis(100),
            touch_slop: 10.0,
        });
        let t0 = Instant::now();
        state.pointer_down(1, 0.0, 0.0, t0);
        let stale_gen = state.active_generation().unwrap();
        state.pointer_cancel(1);
        assert_eq!(
            state.tick_generation(stale_gen, t0 + Duration::from_secs(1)),
            HoldEvent::None
        );

        state.pointer_down(2, 0.0, 0.0, t0);
        let gen2 = state.active_generation().unwrap();
        assert_eq!(
            state.tick(t0 + Duration::from_millis(100)),
            HoldEvent::Started { generation: gen2 }
        );
        assert_eq!(state.window_blur(), HoldEvent::Ended { generation: gen2 });

        state.pointer_down(3, 0.0, 0.0, t0);
        let gen3 = state.active_generation().unwrap();
        assert_eq!(
            state.tick(t0 + Duration::from_millis(100)),
            HoldEvent::Started { generation: gen3 }
        );
        assert_eq!(state.unmount(), HoldEvent::Ended { generation: gen3 });
    }
}
