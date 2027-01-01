//! REQ-515: production panic / crash recovery screen (wired to [`crate::backup`]).
//!
//! When an uncaught fatal error occurs a host must not silently exit. This
//! module is the platform-agnostic, pure *model* of the recovery frame the host
//! shows instead: it carries the diagnostic log text, the list of actions the
//! screen offers, and — when one is available — a reference to the automatic
//! backup that can be restored.
//!
//! The three actions required by the request are always modelled explicitly:
//!
//! * [`RecoveryAction::CopyErrorLog`] — copy the diagnostic log to the clipboard.
//! * [`RecoveryAction::RestoreFromBackup`] — restore the most recent completed
//!   automatic backup (only offered when the [`BackupHistory`] ledger has one).
//! * [`RecoveryAction::SafeRestart`] — restart into a known-good state without
//!   attempting a restore.
//!
//! # Host flow
//!
//! ```
//! use ame_ui::backup::{BackupHistory, BackupTrigger, BackupState};
//! use ame_ui::crash_recovery::RecoveryScreen;
//!
//! let mut ledger = BackupHistory::default();
//! let id = ledger.record("Auto-save", BackupTrigger::AutoSave, 1024);
//! ledger.mark(id, BackupState::Completed, None);
//!
//! let screen = RecoveryScreen::from_panic_message("fatal: index out of bounds", &ledger);
//! assert!(screen.has_action("copy_error_log"));
//! assert!(screen.has_action("restore_from_backup"));
//! assert!(screen.has_action("safe_restart"));
//! assert!(screen.diagnostic_log().contains("fatal: index out of bounds"));
//! ```
//!
//! Rendering, clipboard I/O and process restart all stay in the host. Keeping
//! the decision data pure makes the recovery path testable without a runtime.

use std::any::Any;

use crate::backup::{BackupHistory, BackupSnapshot};

/// A reference to the automatic backup a recovery screen can restore from.
///
/// This is metadata only — the host owns the snapshot bytes and performs the
/// actual restore. It is derived from a completed [`BackupSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRestoreRef {
    /// Id of the snapshot in the [`BackupHistory`] ledger.
    pub snapshot_id: u64,
    /// Human-readable label shown next to the restore action.
    pub label: String,
    /// Size of the snapshot, for the host's confirmation step.
    pub size_bytes: u64,
}

impl BackupRestoreRef {
    fn from_snapshot(snapshot: &BackupSnapshot) -> Self {
        Self {
            snapshot_id: snapshot.id,
            label: snapshot.label.clone(),
            size_bytes: snapshot.size_bytes,
        }
    }
}

/// Validates that a serialized restoration payload is non-empty, within
/// `max_bytes`, and valid UTF-8 before a host attempts to parse it.
pub fn is_valid_restore_payload(bytes: &[u8], max_bytes: usize) -> bool {
    !bytes.is_empty() && bytes.len() <= max_bytes && std::str::from_utf8(bytes).is_ok()
}

/// Truncates a diagnostic log on a valid UTF-8 boundary so crash-recovery
/// clipboard or report exports stay bounded.
pub fn bounded_diagnostic_log(log: &str, max_bytes: usize) -> &str {
    if log.len() <= max_bytes {
        return log;
    }
    let mut end = max_bytes;
    while end > 0 && !log.is_char_boundary(end) {
        end -= 1;
    }
    &log[..end]
}

/// Select the restore target from a backup ledger: the most recently recorded
/// *completed* snapshot. Returns `None` for an empty or all-failed ledger.
///
/// This is the single point where the recovery screen is wired to `backup.rs`.
pub fn select_restore_target(ledger: &BackupHistory) -> Option<BackupRestoreRef> {
    ledger
        .latest_successful()
        .map(BackupRestoreRef::from_snapshot)
}

/// One action offered by the recovery screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryAction {
    /// Copy [`RecoveryScreen::diagnostic_log`] to the clipboard.
    CopyErrorLog,
    /// Restore from an automatic backup. Present only when the ledger has a
    /// completed snapshot; the carried reference identifies which one.
    RestoreFromBackup(BackupRestoreRef),
    /// Restart the application without attempting a restore.
    SafeRestart,
}

impl RecoveryAction {
    /// Stable machine id used by hosts to dispatch the action and by tests to
    /// pin that an action is present.
    pub fn id(&self) -> &'static str {
        match self {
            Self::CopyErrorLog => "copy_error_log",
            Self::RestoreFromBackup(_) => "restore_from_backup",
            Self::SafeRestart => "safe_restart",
        }
    }

    /// User-facing label for the button/menu item.
    pub fn label(&self) -> String {
        match self {
            Self::CopyErrorLog => "Copy error log".to_owned(),
            Self::RestoreFromBackup(reference) => {
                format!("Restore from automatic backup: {}", reference.label)
            }
            Self::SafeRestart => "Safe restart".to_owned(),
        }
    }
}

/// A structured panic description supplied by a host that has more context
/// than a raw panic payload (e.g. a `std::panic::PanicHookInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PanicPayload {
    /// The fatal error message. Always present in the diagnostic log.
    pub message: String,
    /// Optional `file:line:column` location.
    pub location: Option<String>,
    /// Optional thread name the panic happened on.
    pub thread: Option<String>,
}

impl PanicPayload {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            location: None,
            thread: None,
        }
    }
}

/// Extract the message from a real Rust panic payload (the `Box<dyn Any +
/// Send>` delivered by `catch_unwind`/`set_hook`). Unknown payload types get a
/// stable placeholder so log generation never itself panics.
pub fn message_from_panic_payload(payload: &(dyn Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "unknown fatal error".to_owned()
    }
}

/// The pure model of the crash recovery screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryScreen {
    options: Vec<RecoveryAction>,
    log_text: String,
    restore: Option<BackupRestoreRef>,
}

impl RecoveryScreen {
    /// Build a recovery screen from a structured panic payload and the backup
    /// ledger. The panic message is always copied into the diagnostic log, and
    /// a restore action is added only when a completed backup exists.
    pub fn from_panic(payload: &PanicPayload, ledger: &BackupHistory) -> Self {
        let restore = select_restore_target(ledger);
        let mut options = Vec::with_capacity(3);
        options.push(RecoveryAction::CopyErrorLog);
        if let Some(reference) = &restore {
            options.push(RecoveryAction::RestoreFromBackup(reference.clone()));
        }
        options.push(RecoveryAction::SafeRestart);

        let log_text = format!(
            "AmeUI crash recovery diagnostic log\n\
             thread: {}\n\
             location: {}\n\
             panic: {}",
            payload.thread.as_deref().unwrap_or("unknown"),
            payload.location.as_deref().unwrap_or("unknown"),
            payload.message,
        );

        Self {
            options,
            log_text,
            restore,
        }
    }

    /// Convenience host API for a plain panic message (no thread/location).
    pub fn from_panic_message(message: impl Into<String>, ledger: &BackupHistory) -> Self {
        Self::from_panic(&PanicPayload::new(message), ledger)
    }

    /// Convenience host API for a real `catch_unwind` / panic-hook payload.
    pub fn from_panic_payload(payload: &(dyn Any + Send), ledger: &BackupHistory) -> Self {
        let payload = PanicPayload {
            message: message_from_panic_payload(payload),
            ..PanicPayload::default()
        };
        Self::from_panic(&payload, ledger)
    }

    /// Actions the screen offers, in display order.
    pub fn options(&self) -> &[RecoveryAction] {
        &self.options
    }

    /// The full diagnostic log text a host copies to the clipboard.
    pub fn diagnostic_log(&self) -> &str {
        &self.log_text
    }

    /// Alias used by the "Copy error log" action handler.
    pub fn error_log_text(&self) -> &str {
        self.diagnostic_log()
    }

    /// The automatic backup this screen can restore, if any.
    pub fn restore_target(&self) -> Option<&BackupRestoreRef> {
        self.restore.as_ref()
    }

    /// The restore action, when offered.
    pub fn restore_action(&self) -> Option<&RecoveryAction> {
        self.options
            .iter()
            .find(|action| matches!(action, RecoveryAction::RestoreFromBackup(_)))
    }

    /// Whether an action with the given stable id is present.
    pub fn has_action(&self, id: &str) -> bool {
        self.options.iter().any(|action| action.id() == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{BackupState, BackupTrigger};

    fn ledger_with_completed_backup() -> BackupHistory {
        let mut ledger = BackupHistory::default();
        let id = ledger.record("Auto-save · 12:00", BackupTrigger::AutoSave, 4096);
        ledger.mark(id, BackupState::Completed, None);
        ledger
    }

    // Completion condition, part 1: the recovery path must offer a backup
    // restore action (and diagnostic-log retrieval must work).
    #[test]
    fn recovery_path_offers_restore_action_and_diagnostic_log_contains_panic() {
        let screen = RecoveryScreen::from_panic_message(
            "fatal: assertion failed at core.rs:42",
            &ledger_with_completed_backup(),
        );

        assert!(
            screen.has_action("copy_error_log"),
            "error log copy action must be offered"
        );
        assert!(
            screen.has_action("restore_from_backup"),
            "backup restore action must be offered by the recovery path"
        );
        assert!(
            screen.has_action("safe_restart"),
            "safe restart action must be offered"
        );

        let restore = screen
            .restore_action()
            .and_then(|action| match action {
                RecoveryAction::RestoreFromBackup(reference) => Some(reference),
                _ => None,
            })
            .expect("restore action must carry a backup reference");
        assert_eq!(restore.label, "Auto-save · 12:00");
        assert_eq!(restore.size_bytes, 4096);
        assert_eq!(screen.restore_target(), Some(restore));

        // Diagnostic-log retrieval works and includes the panic text verbatim.
        let log = screen.diagnostic_log();
        assert!(log.contains("fatal: assertion failed at core.rs:42"));
        assert_eq!(screen.error_log_text(), log);
    }

    // Completion condition, part 2: with no completed backup, the screen is
    // safe — it still offers log copy + safe restart and never offers restore.
    #[test]
    fn no_completed_backup_is_safe_without_restore_action() {
        let empty = BackupHistory::default();
        let screen = RecoveryScreen::from_panic_message("boom", &empty);

        assert!(!screen.has_action("restore_from_backup"));
        assert!(screen.restore_target().is_none());
        assert!(screen.restore_action().is_none());
        assert!(screen.has_action("copy_error_log"));
        assert!(screen.has_action("safe_restart"));
        assert_eq!(screen.options().len(), 2);
        assert!(screen.diagnostic_log().contains("boom"));

        // An all-failed ledger is the same safe case.
        let mut failed = BackupHistory::default();
        let id = failed.record("bad", BackupTrigger::AutoSave, 10);
        failed.mark(id, BackupState::Failed, Some("io error".to_owned()));
        let screen = RecoveryScreen::from_panic_message("boom", &failed);
        assert!(!screen.has_action("restore_from_backup"));
        assert_eq!(screen.options().len(), 2);
    }

    #[test]
    fn select_restore_target_prefers_latest_completed_snapshot() {
        let mut ledger = BackupHistory::default();
        let first = ledger.record("first", BackupTrigger::AutoSave, 100);
        ledger.mark(first, BackupState::Completed, None);
        let failed = ledger.record("failed", BackupTrigger::Scheduled, 200);
        ledger.mark(failed, BackupState::Failed, None);
        let latest = ledger.record("latest", BackupTrigger::PreRestore, 300);
        ledger.mark(latest, BackupState::Completed, None);

        let target = select_restore_target(&ledger).expect("a completed backup exists");
        assert_eq!(target.snapshot_id, latest);
        assert_eq!(target.label, "latest");
        assert_eq!(target.size_bytes, 300);
    }

    #[test]
    fn real_panic_payload_and_structured_payload_are_both_supported() {
        let ledger = ledger_with_completed_backup();

        let message = "payload panic";
        let screen = RecoveryScreen::from_panic_payload(&message as &(dyn Any + Send), &ledger);
        assert!(screen.diagnostic_log().contains("payload panic"));
        assert!(screen.has_action("restore_from_backup"));

        let owned = String::from("owned panic");
        let screen = RecoveryScreen::from_panic_payload(&owned as &(dyn Any + Send), &ledger);
        assert!(screen.diagnostic_log().contains("owned panic"));

        let unknown = 42u32;
        let screen = RecoveryScreen::from_panic_payload(&unknown as &(dyn Any + Send), &ledger);
        assert!(screen.diagnostic_log().contains("unknown fatal error"));

        let payload = PanicPayload {
            message: "structured panic".to_owned(),
            location: Some("src/x.rs:9:3".to_owned()),
            thread: Some("main".to_owned()),
        };
        let screen = RecoveryScreen::from_panic(&payload, &ledger);
        let log = screen.diagnostic_log();
        assert!(log.contains("structured panic"));
        assert!(log.contains("src/x.rs:9:3"));
        assert!(log.contains("main"));
    }

    #[test]
    fn action_ids_and_labels_are_stable() {
        let ledger = ledger_with_completed_backup();
        let screen = RecoveryScreen::from_panic_message("x", &ledger);
        let labels: Vec<(String, String)> = screen
            .options()
            .iter()
            .map(|action| (action.id().to_owned(), action.label()))
            .collect();
        assert_eq!(
            labels,
            vec![
                ("copy_error_log".to_owned(), "Copy error log".to_owned()),
                (
                    "restore_from_backup".to_owned(),
                    "Restore from automatic backup: Auto-save · 12:00".to_owned()
                ),
                ("safe_restart".to_owned(), "Safe restart".to_owned()),
            ]
        );
    }

    #[test]
    fn restore_payload_validation_and_log_truncation_are_utf8_safe() {
        assert!(!is_valid_restore_payload(&[], 64));
        assert!(!is_valid_restore_payload(&[0xff, 0xfe], 64));
        assert!(!is_valid_restore_payload(br#"{"v":1}"#, 3));
        assert!(is_valid_restore_payload(br#"{"v":1}"#, 64));

        assert_eq!(bounded_diagnostic_log("a😀b", 2), "a");
        assert_eq!(bounded_diagnostic_log("a😀b", 5), "a😀");
        assert_eq!(bounded_diagnostic_log("a😀b", 100), "a😀b");
    }
}
