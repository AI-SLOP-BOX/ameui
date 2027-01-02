//! Pull-to-refresh gesture state with rubber-band resistance and threshold trigger (#856).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PullToRefreshState {
    pub offset: f32,
    pub threshold: f32,
    pub resistance: f32,
    pub refreshing: bool,
    pub crossed_threshold: bool,
}

impl Default for PullToRefreshState {
    fn default() -> Self {
        Self {
            offset: 0.0,
            threshold: 72.0,
            resistance: 0.5,
            refreshing: false,
            crossed_threshold: false,
        }
    }
}

impl PullToRefreshState {
    /// Returns normalized pull progress in `0.0..=1.0` toward `threshold`.
    #[must_use]
    pub fn progress(self) -> f32 {
        if !self.threshold.is_finite() || self.threshold <= 0.0 || !self.offset.is_finite() {
            return 0.0;
        }
        (self.offset / self.threshold).clamp(0.0, 1.0)
    }

    /// Applies a raw downward drag delta and returns `true` on the frame the threshold is newly crossed.
    pub fn apply_pull(&mut self, raw_pull: f32) -> bool {
        if self.refreshing
            || !raw_pull.is_finite()
            || !self.threshold.is_finite()
            || self.threshold <= 0.0
            || !self.resistance.is_finite()
        {
            return false;
        }
        let clamped = raw_pull.max(0.0);
        self.offset = clamped * self.resistance.clamp(0.1, 1.0);
        let now_crossed = self.offset >= self.threshold;
        let triggered_haptic = now_crossed && !self.crossed_threshold;
        self.crossed_threshold = now_crossed;
        triggered_haptic
    }

    /// Completes a drag release; returns `true` if a refresh cycle should begin.
    pub fn release(&mut self) -> bool {
        if self.refreshing {
            return false;
        }
        if !self.threshold.is_finite() || self.threshold <= 0.0 {
            self.reset();
            return false;
        }
        if self.offset >= self.threshold {
            self.refreshing = true;
            self.offset = self.threshold;
            true
        } else {
            self.reset();
            false
        }
    }

    /// Resets pull state back to idle (`0.0`).
    pub fn reset(&mut self) {
        self.offset = 0.0;
        self.refreshing = false;
        self.crossed_threshold = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn triggers_haptic_once_and_commits_on_release() {
        let mut s = PullToRefreshState::default();
        assert!(!s.apply_pull(f32::NAN));
        assert_eq!(s.offset, 0.0);
        assert_eq!(s.progress(), 0.0);
        assert!(!s.apply_pull(80.0)); // offset = 40 < 72
        assert!(s.progress() > 0.5 && s.progress() < 1.0);
        assert!(s.apply_pull(160.0)); // offset = 80 >= 72 (triggers haptic)
        assert_eq!(s.progress(), 1.0);
        assert!(!s.apply_pull(180.0)); // already crossed
        assert!(s.release());
        assert!(s.refreshing);
        s.reset();
        assert_eq!(s.offset, 0.0);
        assert!(!s.refreshing);
    }
}
