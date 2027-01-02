//! Android Predictive Back gesture progress event contract (`BackEventCompat`) (#877).

/// Screen edge where a predictive back swipe started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwipeEdge {
    Left,
    Right,
}

/// Lifecycle phase of a predictive back gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackGesturePhase {
    Started,
    Progressed,
    Committed,
    Cancelled,
}

impl BackGesturePhase {
    /// Returns `true` when the gesture has finished (`Committed` or `Cancelled`).
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Committed | Self::Cancelled)
    }
}

/// Live predictive back gesture event carrying normalized progress (`0.0..=1.0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackGestureEvent {
    pub phase: BackGesturePhase,
    pub progress: f32,
    pub swipe_edge: SwipeEdge,
    pub touch_x: f32,
    pub touch_y: f32,
}

impl BackGestureEvent {
    /// Returns a copy with `progress` clamped to `0.0..=1.0` (`NaN` mapped to `0.0`).
    #[must_use]
    pub fn clamped(self) -> Self {
        Self {
            progress: if self.progress.is_nan() {
                0.0
            } else {
                self.progress.clamp(0.0, 1.0)
            },
            ..self
        }
    }

    /// Returns `true` when the back gesture was committed.
    #[must_use]
    pub const fn is_committed(self) -> bool {
        matches!(self.phase, BackGesturePhase::Committed)
    }

    /// Returns `true` when the back gesture was cancelled.
    #[must_use]
    pub const fn is_cancelled(self) -> bool {
        matches!(self.phase, BackGesturePhase::Cancelled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_back_gesture_progress() {
        let ev = BackGestureEvent {
            phase: BackGesturePhase::Progressed,
            progress: 1.5,
            swipe_edge: SwipeEdge::Left,
            touch_x: 12.0,
            touch_y: 240.0,
        };
        assert_eq!(ev.clamped().progress, 1.0);
        assert!(!ev.phase.is_terminal());
        let nan_ev = BackGestureEvent {
            progress: f32::NAN,
            ..ev
        };
        assert_eq!(nan_ev.clamped().progress, 0.0);

        let done = BackGestureEvent {
            phase: BackGesturePhase::Committed,
            ..ev
        };
        assert!(done.phase.is_terminal());
        assert!(done.is_committed());
        assert!(!done.is_cancelled());
    }
}
