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
    /// Applies a raw downward drag delta and returns `true` on the frame the threshold is newly crossed.
    pub fn apply_pull(&mut self, raw_pull: f32) -> bool {
        if self.refreshing {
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
        if !self.refreshing && self.offset >= self.threshold {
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
        assert!(!s.apply_pull(80.0)); // offset = 40 < 72
        assert!(s.apply_pull(160.0)); // offset = 80 >= 72 (triggers haptic)
        assert!(!s.apply_pull(180.0)); // already crossed
        assert!(s.release());
        assert!(s.refreshing);
        s.reset();
        assert_eq!(s.offset, 0.0);
        assert!(!s.refreshing);
    }
}
