//! REQ-513: double-submit guard for host-driven asynchronous actions.
//!
//! A guarded action may only be dispatched once until the host reports its
//! outcome. The guard is deliberately independent of any particular task
//! backend: hosts call [`AsyncActionGuard::try_begin`] before dispatch and
//! [`AsyncActionGuard::finish`] on completion/cancellation.

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuardOutcome {
    Started,
    Duplicate,
}

#[derive(Debug, Default)]
pub(crate) struct AsyncActionGuard {
    registered: HashSet<String>,
    running: HashSet<String>,
}

impl AsyncActionGuard {
    pub(crate) fn register(&mut self, action: &str) {
        self.registered.insert(action.to_owned());
    }

    pub(crate) fn is_registered(&self, action: &str) -> bool {
        self.registered.contains(action)
    }

    pub(crate) fn is_running(&self, action: &str) -> bool {
        self.running.contains(action)
    }

    /// Returns `Duplicate` (and leaves state untouched) when the action is
    /// already running. Registered-but-idle actions can start again.
    pub(crate) fn try_begin(&mut self, action: &str) -> GuardOutcome {
        if self.running.contains(action) {
            return GuardOutcome::Duplicate;
        }
        self.running.insert(action.to_owned());
        GuardOutcome::Started
    }

    pub(crate) fn finish(&mut self, action: &str) {
        self.running.remove(action);
    }

    /// True when the guard covered a running action that was just finished.
    pub(crate) fn finish_running(&mut self, action: &str) -> bool {
        self.running.remove(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_dispatches_are_rejected_until_finished() {
        let mut guard = AsyncActionGuard::default();
        guard.register("load");
        assert!(guard.is_registered("load"));
        assert!(!guard.is_running("load"));
        assert_eq!(guard.try_begin("load"), GuardOutcome::Started);
        assert_eq!(guard.try_begin("load"), GuardOutcome::Duplicate);
        assert!(guard.is_running("load"));
        guard.finish("load");
        assert_eq!(guard.try_begin("load"), GuardOutcome::Started);
    }

    #[test]
    fn finish_running_reports_whether_it_was_busy() {
        let mut guard = AsyncActionGuard::default();
        assert!(!guard.finish_running("never-started"));
        guard.register("save");
        assert_eq!(guard.try_begin("save"), GuardOutcome::Started);
        assert!(guard.finish_running("save"));
        assert!(!guard.is_running("save"));
    }

    #[test]
    fn unregistered_actions_are_not_guarded() {
        let guard = AsyncActionGuard::default();
        assert!(!guard.is_registered("plain"));
        assert!(!guard.is_running("plain"));
    }
}
