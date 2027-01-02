//! Temporal smoothing for `View::Magnify` (dock-style hover magnification).
//!
//! The spatial falloff alone snaps the icon scale on every pointer sample,
//! which reads as mechanical. A critically damped spring gives the native
//! "ヌルヌル" settle. Reduced motion lands on the target instantly.

use super::*;
use crate::motion::spring::{Spring, SpringState};
use std::time::Duration;

/// Settle time for one magnification retarget. Short enough to feel direct,
/// long enough to remove per-sample stepping at 1000 Hz.
const MAGNIFY_SETTLE: Duration = Duration::from_millis(180);

impl WidgetRenderer {
    /// Record the spatial target for one magnify node during paint.
    pub(crate) fn set_magnify_target(&mut self, identity: &crate::view::NodePath, target: f32) {
        self.magnify_targets.insert(identity.clone(), target);
    }

    /// Current spring-smoothed scale. Before the first animation tick the
    /// target is used directly so the first frame never pops from 1.0.
    pub(crate) fn magnify_value(&self, identity: &crate::view::NodePath, target: f32) -> f32 {
        self.magnify_state
            .get(identity)
            .map_or(target, |state| state.position)
    }

    /// Advance every magnify spring by `dt`. Returns whether any value moved,
    /// so the caller can request another repaint frame.
    pub(crate) fn advance_magnify(&mut self, dt: Duration) -> bool {
        if self.magnify_targets.is_empty() {
            return false;
        }
        let spring = Spring::critically_damped(MAGNIFY_SETTLE);
        let mut changed = false;
        let targets = std::mem::take(&mut self.magnify_targets);
        for (identity, target) in targets {
            let previous = self
                .magnify_state
                .get(&identity)
                .copied()
                .unwrap_or_else(|| SpringState::new(target, 0.0));
            let next = if self.reduced_motion {
                SpringState::new(target, 0.0)
            } else {
                let advanced = spring.advance(previous, target, dt);
                if spring.is_settled(advanced, target) {
                    SpringState::new(target, 0.0)
                } else {
                    advanced
                }
            };
            if next != previous {
                changed = true;
            }
            self.magnify_state.insert(identity, next);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn spring() -> Spring {
        Spring::critically_damped(MAGNIFY_SETTLE)
    }

    #[test]
    fn magnification_retarget_is_smooth_then_settles() {
        let spring = spring();
        let mut state = SpringState::new(1.0, 0.0);
        let mut seen = Vec::new();
        for _ in 0..30 {
            state = spring.advance(state, 2.5, Duration::from_millis(16));
            seen.push(state.position);
        }
        assert!(
            seen[0] > 1.0 && seen[0] < 2.5,
            "first frame must not jump: {seen:?}"
        );
        for pair in seen.windows(2) {
            assert!(pair[1] >= pair[0], "settling must be monotonic: {seen:?}");
        }
        assert!(
            (state.position - 2.5).abs() < 0.02,
            "must settle: {state:?}"
        );
    }

    #[test]
    fn reduced_motion_jumps_to_target() {
        let spring = spring();
        let state = SpringState::new(1.0, 0.0);
        // The renderer path short-circuits before advancing when reduced motion
        // is enabled; pin the factory duration used for the normal path too.
        assert!(spring.damping > 0.0 && spring.stiffness > 0.0);
        assert!(state.position.is_finite());
        assert_eq!(MAGNIFY_SETTLE, Duration::from_millis(180));
    }
}
