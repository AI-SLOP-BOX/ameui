//! Reusable unsaved-changes close-interception guard for dialogs, modals, and sheets.
//!
//! Pure state machine that intercepts dismiss triggers (`Escape`, system `Back`,
//! window close, and scrim tap) whenever `has_unsaved_changes` is `true`,
//! transitioning into a confirmation prompt with customizable localized labels.

/// Source of an attempted dialog, modal, or sheet dismissal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DismissTrigger {
    Escape,
    SystemBack,
    WindowClose,
    ScrimTap,
}

/// Localized labels for the confirmation prompt shown when dirty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscardPromptLabels {
    pub title: String,
    pub message: String,
    pub keep_editing: String,
    pub discard_changes: String,
}

impl Default for DiscardPromptLabels {
    fn default() -> Self {
        Self {
            title: "Discard unsaved changes?".to_string(),
            message: "Your edits have not been saved yet. Closing now will discard them."
                .to_string(),
            keep_editing: "Keep editing".to_string(),
            discard_changes: "Discard changes".to_string(),
        }
    }
}

/// Current lifecycle phase of a guarded dialog, modal, or sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuardPhase {
    #[default]
    Open,
    ConfirmingDiscard,
    Dismissed,
}

/// Outcome returned when handling a dismiss attempt or prompt response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardDecision {
    /// Proceed with closing the surface (either clean or user confirmed discard).
    AllowDismiss,
    /// Interception triggered: display the discard-confirmation prompt.
    ShowPrompt { trigger: DismissTrigger },
    /// Confirmation prompt was dismissed; return to editing.
    KeepEditing,
    /// Already confirming or already dismissed; ignore duplicate trigger.
    Ignored,
}

/// Stateful close-interception hook for `Modal`, `Dialog`, and `BottomSheet`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsavedChangesGuard {
    has_unsaved_changes: bool,
    phase: GuardPhase,
    pending_trigger: Option<DismissTrigger>,
    labels: DiscardPromptLabels,
}

impl Default for UnsavedChangesGuard {
    fn default() -> Self {
        Self::new(DiscardPromptLabels::default())
    }
}

impl UnsavedChangesGuard {
    /// Creates a new guard in the `Open` phase with no unsaved changes.
    #[must_use]
    pub fn new(labels: DiscardPromptLabels) -> Self {
        Self {
            has_unsaved_changes: false,
            phase: GuardPhase::Open,
            pending_trigger: None,
            labels,
        }
    }

    /// Updates whether the underlying form or editor currently has unsaved edits.
    pub fn set_unsaved_changes(&mut self, dirty: bool) {
        self.has_unsaved_changes = dirty;
        if !dirty && self.phase == GuardPhase::ConfirmingDiscard {
            self.phase = GuardPhase::Open;
            self.pending_trigger = None;
        }
    }

    /// Returns `true` when unsaved edits would block immediate dismissal.
    #[must_use]
    pub fn has_unsaved_changes(&self) -> bool {
        self.has_unsaved_changes
    }

    /// Current guard phase.
    #[must_use]
    pub fn phase(&self) -> GuardPhase {
        self.phase
    }

    /// Returns the dismiss trigger that opened the current confirmation prompt.
    #[must_use]
    pub fn pending_trigger(&self) -> Option<DismissTrigger> {
        self.pending_trigger
    }

    /// Returns the configured confirmation prompt labels.
    #[must_use]
    pub fn labels(&self) -> &DiscardPromptLabels {
        &self.labels
    }

    /// Replaces the confirmation prompt labels (e.g. after locale switch).
    pub fn set_labels(&mut self, labels: DiscardPromptLabels) {
        self.labels = labels;
    }

    /// Requests dismissal from `Escape`, `SystemBack`, `WindowClose`, or `ScrimTap`.
    ///
    /// Clean surfaces dismiss immediately. Dirty surfaces transition to
    /// `ConfirmingDiscard` and emit `GuardDecision::ShowPrompt`.
    pub fn request_dismiss(&mut self, trigger: DismissTrigger) -> GuardDecision {
        match self.phase {
            GuardPhase::Dismissed | GuardPhase::ConfirmingDiscard => GuardDecision::Ignored,
            GuardPhase::Open => {
                if !self.has_unsaved_changes {
                    self.phase = GuardPhase::Dismissed;
                    self.pending_trigger = None;
                    GuardDecision::AllowDismiss
                } else {
                    self.phase = GuardPhase::ConfirmingDiscard;
                    self.pending_trigger = Some(trigger);
                    GuardDecision::ShowPrompt { trigger }
                }
            }
        }
    }

    /// User chooses to stay in the dialog/editor.
    pub fn confirm_keep_editing(&mut self) -> GuardDecision {
        if self.phase != GuardPhase::ConfirmingDiscard {
            return GuardDecision::Ignored;
        }
        self.phase = GuardPhase::Open;
        self.pending_trigger = None;
        GuardDecision::KeepEditing
    }

    /// User confirms discarding unsaved changes and closing the surface.
    pub fn confirm_discard(&mut self) -> GuardDecision {
        if self.phase != GuardPhase::ConfirmingDiscard {
            return GuardDecision::Ignored;
        }
        self.phase = GuardPhase::Dismissed;
        self.has_unsaved_changes = false;
        self.pending_trigger = None;
        GuardDecision::AllowDismiss
    }

    /// Resets the guard back to `Open` when reopening a reused modal or sheet.
    pub fn reset(&mut self) {
        self.has_unsaved_changes = false;
        self.phase = GuardPhase::Open;
        self.pending_trigger = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_surface_allows_all_dismiss_triggers() {
        for trigger in [
            DismissTrigger::Escape,
            DismissTrigger::SystemBack,
            DismissTrigger::WindowClose,
            DismissTrigger::ScrimTap,
        ] {
            let mut guard = UnsavedChangesGuard::default();
            assert_eq!(guard.request_dismiss(trigger), GuardDecision::AllowDismiss);
            assert_eq!(guard.phase(), GuardPhase::Dismissed);
            assert_eq!(guard.request_dismiss(trigger), GuardDecision::Ignored);
        }
    }

    #[test]
    fn dirty_surface_intercepts_and_supports_keep_editing_then_discard() {
        let mut guard = UnsavedChangesGuard::default();
        guard.set_unsaved_changes(true);

        assert_eq!(
            guard.request_dismiss(DismissTrigger::Escape),
            GuardDecision::ShowPrompt {
                trigger: DismissTrigger::Escape
            }
        );
        assert_eq!(guard.phase(), GuardPhase::ConfirmingDiscard);
        assert_eq!(guard.pending_trigger(), Some(DismissTrigger::Escape));
        assert_eq!(
            guard.request_dismiss(DismissTrigger::ScrimTap),
            GuardDecision::Ignored
        );

        assert_eq!(guard.confirm_keep_editing(), GuardDecision::KeepEditing);
        assert_eq!(guard.phase(), GuardPhase::Open);
        assert_eq!(guard.pending_trigger(), None);
        assert!(guard.has_unsaved_changes());

        assert_eq!(
            guard.request_dismiss(DismissTrigger::SystemBack),
            GuardDecision::ShowPrompt {
                trigger: DismissTrigger::SystemBack
            }
        );
        assert_eq!(guard.confirm_discard(), GuardDecision::AllowDismiss);
        assert_eq!(guard.phase(), GuardPhase::Dismissed);
        assert!(!guard.has_unsaved_changes());
    }

    #[test]
    fn clearing_dirty_while_confirming_returns_to_open() {
        let mut guard = UnsavedChangesGuard::default();
        guard.set_unsaved_changes(true);
        let _ = guard.request_dismiss(DismissTrigger::WindowClose);
        guard.set_unsaved_changes(false);

        assert_eq!(guard.phase(), GuardPhase::Open);
        assert_eq!(guard.pending_trigger(), None);
        assert_eq!(
            guard.request_dismiss(DismissTrigger::WindowClose),
            GuardDecision::AllowDismiss
        );
    }

    #[test]
    fn custom_localized_labels_are_preserved_and_updatable() {
        let ja = DiscardPromptLabels {
            title: "未保存の変更を破棄しますか？".to_string(),
            message: "編集中の内容は保存されていません。".to_string(),
            keep_editing: "編集を続ける".to_string(),
            discard_changes: "変更を破棄".to_string(),
        };
        let mut guard = UnsavedChangesGuard::new(ja.clone());
        assert_eq!(guard.labels(), &ja);

        let en = DiscardPromptLabels::default();
        guard.set_labels(en.clone());
        assert_eq!(guard.labels(), &en);
    }
}
