//! Exit-retention ghost state machine (REQ-384 phase 3).
//!
//! Tracks the life of a fading copy of a node that is leaving the tree: its
//! identity is pinned, its opacity decays over time, and the machine returns
//! to `Idle` once the fade completes. Kept explicit so the timeline is
//! headlessly testable before wiring into the render pipeline.

use std::time::Duration;

use crate::view::NodePath;

/// Total lifetime of a retained exit ghost.
#[allow(dead_code)] // fade helpers used by the presence renderer on a later pass
pub(crate) const RETENTION_DURATION: Duration = Duration::from_millis(240);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExitRetentionMachine {
    Idle,
    Retaining { path: NodePath, elapsed: Duration },
}

impl Default for ExitRetentionMachine {
    fn default() -> Self {
        Self::Idle
    }
}

impl ExitRetentionMachine {
    /// Begin retaining `path` as a fading ghost.
    pub(crate) fn begin(&mut self, path: NodePath) {
        *self = Self::Retaining {
            path,
            elapsed: Duration::ZERO,
        };
    }

    /// Advance by `dt`; returns true when the ghost has fully faded and the
    /// machine returned to `Idle` on this step.
    #[allow(dead_code)]
    pub(crate) fn step(&mut self, dt: Duration) -> bool {
        let Self::Retaining { elapsed, .. } = self else {
            return false;
        };
        *elapsed = elapsed.saturating_add(dt);
        if *elapsed >= RETENTION_DURATION {
            *self = Self::Idle;
            true
        } else {
            false
        }
    }

    /// Current opacity 1.0 → 0.0 over the retention window.
    #[allow(dead_code)]
    pub(crate) fn alpha(&self) -> f32 {
        match self {
            Self::Idle => 0.0,
            Self::Retaining { elapsed, .. } => {
                1.0 - (elapsed.as_secs_f32() / RETENTION_DURATION.as_secs_f32()).clamp(0.0, 1.0)
            }
        }
    }

    #[allow(dead_code)]
    pub(crate) fn retained_path(&self) -> Option<&NodePath> {
        match self {
            Self::Retaining { path, .. } => Some(path),
            Self::Idle => None,
        }
    }

    /// Drop the ghost immediately without finishing the fade.
    #[allow(dead_code)]
    pub(crate) fn cancel(&mut self) -> bool {
        if matches!(self, Self::Idle) {
            false
        } else {
            *self = Self::Idle;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path() -> NodePath {
        NodePath::default().child_slot(3)
    }

    #[test]
    fn ghost_fades_to_idle_over_retention_window() {
        let mut m = ExitRetentionMachine::default();
        assert_eq!(m.alpha(), 0.0);
        m.begin(path());
        assert_eq!(m.retained_path(), Some(&path()));
        assert!((m.alpha() - 1.0).abs() < f32::EPSILON);
        assert!(!m.step(Duration::from_millis(120)));
        assert!((m.alpha() - 0.5).abs() < 0.01);
        assert!(m.step(Duration::from_millis(120)));
        assert_eq!(m, ExitRetentionMachine::Idle);
        assert_eq!(m.alpha(), 0.0);
    }

    #[test]
    fn cancel_drops_ghost_immediately() {
        let mut m = ExitRetentionMachine::default();
        m.begin(path());
        assert!(m.cancel());
        assert_eq!(m, ExitRetentionMachine::Idle);
        assert!(!m.cancel());
    }
}
