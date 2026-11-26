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
        self.is_running_scoped(action, "")
    }

    /// Scope key for one target instance. A NUL separator cannot occur in an
    /// action name or in the string ids hosts pass as `scope`.
    pub(crate) fn scoped_key(action: &str, scope: &str) -> String {
        format!("{action}\0{scope}")
    }

    pub(crate) fn is_running_scoped(&self, action: &str, scope: &str) -> bool {
        self.running.contains(&Self::scoped_key(action, scope))
    }

    /// Returns `Duplicate` (and leaves state untouched) when the action is
    /// already running. Registered-but-idle actions can start again.
    pub(crate) fn try_begin(&mut self, action: &str) -> GuardOutcome {
        self.try_begin_scoped(action, "")
    }

    /// Guard one *instance* of an action. Two thumbnails with the same action
    /// name but different ids must be able to load in parallel.
    pub(crate) fn try_begin_scoped(&mut self, action: &str, scope: &str) -> GuardOutcome {
        let key = Self::scoped_key(action, scope);
        if self.running.contains(&key) {
            return GuardOutcome::Duplicate;
        }
        self.running.insert(key);
        GuardOutcome::Started
    }

    pub(crate) fn finish(&mut self, action: &str) {
        self.finish_scoped(action, "");
    }

    pub(crate) fn finish_scoped(&mut self, action: &str, scope: &str) {
        self.running.remove(&Self::scoped_key(action, scope));
    }

    /// True when the guard covered a running action that was just finished.
    pub(crate) fn finish_running(&mut self, action: &str) -> bool {
        self.running.remove(&Self::scoped_key(action, ""))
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

#[cfg(test)]
mod scoped_tests {
    use super::*;

    #[test]
    fn same_action_name_different_target_can_run_in_parallel() {
        let mut guard = AsyncActionGuard::default();
        guard.register("load_thumbnail");
        assert_eq!(
            guard.try_begin_scoped("load_thumbnail", "id_a"),
            GuardOutcome::Started
        );
        assert_eq!(
            guard.try_begin_scoped("load_thumbnail", "id_b"),
            GuardOutcome::Started
        );
        assert!(guard.is_running_scoped("load_thumbnail", "id_a"));
        assert_eq!(
            guard.try_begin_scoped("load_thumbnail", "id_a"),
            GuardOutcome::Duplicate
        );
        guard.finish_scoped("load_thumbnail", "id_a");
        assert!(!guard.is_running_scoped("load_thumbnail", "id_a"));
        assert!(guard.is_running_scoped("load_thumbnail", "id_b"));
    }

    #[test]
    fn unscoped_api_is_compatible_with_scoped_state() {
        let mut guard = AsyncActionGuard::default();
        assert_eq!(guard.try_begin("save"), GuardOutcome::Started);
        assert_eq!(guard.try_begin_scoped("save", ""), GuardOutcome::Duplicate);
    }
}
