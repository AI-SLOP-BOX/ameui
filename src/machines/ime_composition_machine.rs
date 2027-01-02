//! IME composition state machine (REQ-384 phase 3).
//!
//! Mirrors the native IME contract: preedit updates replace the in-progress
//! composition text, a commit finalizes it into the editor, and a cancel
//! discards it. Kept as an explicit machine so the timeline is testable
//! headlessly before wiring into the renderer's text editing paths.

/// One IME composition timeline.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum ImeCompositionMachine {
    #[default]
    Idle,
    Preedit {
        text: String,
        cursor: usize,
    },
    Committed {
        text: String,
    },
}

impl ImeCompositionMachine {
    /// Begin or replace an in-progress preedit. Returns true when state changed.
    pub(crate) fn update_preedit(&mut self, text: String, cursor: usize) -> bool {
        match self {
            ImeCompositionMachine::Preedit {
                text: old,
                cursor: old_cursor,
            } if (old.as_str(), *old_cursor) == (text.as_str(), cursor) => false,
            _ => {
                *self = ImeCompositionMachine::Preedit { text, cursor };
                true
            }
        }
    }

    /// Commit the current preedit (or a direct string when idle) and return
    /// the committed text. Returns None for an empty commit.
    pub(crate) fn commit(&mut self, text: &str) -> Option<String> {
        let committed = if text.is_empty() {
            match std::mem::take(self) {
                ImeCompositionMachine::Preedit { text, .. } if !text.is_empty() => text,
                ImeCompositionMachine::Preedit { .. } => return None,
                other => {
                    *self = other;
                    return None;
                }
            }
        } else {
            text.to_owned()
        };
        *self = ImeCompositionMachine::Committed {
            text: committed.clone(),
        };
        Some(committed)
    }

    /// Abort composition without committing. Returns true if anything was
    /// in progress.
    pub(crate) fn cancel(&mut self) -> bool {
        match std::mem::replace(self, ImeCompositionMachine::Idle) {
            ImeCompositionMachine::Preedit { .. } => true,
            other => {
                *self = other;
                false
            }
        }
    }

    /// Commit like [`Self::commit`] and immediately reset to `Idle` so no
    /// stale `Committed` state lingers if the caller handles delivery inline.
    #[allow(dead_code)]
    pub(crate) fn commit_and_reset(&mut self, text: &str) -> Option<String> {
        let committed = self.commit(text);
        self.finish();
        committed
    }

    /// Borrow the active preedit text and cursor offset, if composing.
    #[allow(dead_code)]
    pub(crate) fn active_preedit(&self) -> Option<(&str, usize)> {
        match self {
            ImeCompositionMachine::Preedit { text, cursor } => Some((text.as_str(), *cursor)),
            _ => None,
        }
    }

    /// Reset to Idle after the committed text has been delivered.
    pub(crate) fn finish(&mut self) {
        *self = ImeCompositionMachine::Idle;
    }

    #[cfg(test)]
    pub(crate) fn is_composing(&self) -> bool {
        matches!(self, ImeCompositionMachine::Preedit { .. })
    }

    #[cfg(test)]
    pub(crate) fn preedit_text(&self) -> Option<&str> {
        match self {
            ImeCompositionMachine::Preedit { text, .. } => Some(text),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preedit_update_commit_and_finish_follow_ime_timeline() {
        let mut m = ImeCompositionMachine::default();
        assert!(!m.is_composing());
        assert!(m.update_preedit("予定".to_owned(), 2));
        assert_eq!(m.preedit_text(), Some("予定"));
        assert!(m.update_preedit("予定の確認".to_owned(), 5));
        assert_eq!(m.preedit_text(), Some("予定の確認"));
        assert!(!m.update_preedit("予定の確認".to_owned(), 5));
        assert_eq!(m.commit(""), Some("予定の確認".to_owned()));
        assert_eq!(
            m,
            ImeCompositionMachine::Committed {
                text: "予定の確認".to_owned()
            }
        );
        m.finish();
        assert_eq!(m, ImeCompositionMachine::default());
    }

    #[test]
    fn cancel_discards_preedit_and_direct_commit_is_accepted() {
        let mut m = ImeCompositionMachine::default();
        assert!(m.update_preedit("途中".to_owned(), 2));
        assert!(m.cancel());
        assert!(!m.is_composing());
        assert_eq!(m.commit("直接入力"), Some("直接入力".to_owned()));
    }

    #[test]
    fn empty_preedit_commit_returns_none_and_resets_to_idle() {
        let mut m = ImeCompositionMachine::default();
        assert!(m.update_preedit(String::new(), 0));
        assert!(m.is_composing());
        assert_eq!(m.commit(""), None);
        assert_eq!(m, ImeCompositionMachine::Idle);
    }

    #[test]
    fn active_preedit_and_commit_and_reset_work_for_direct_and_buffered_commits() {
        let mut m = ImeCompositionMachine::default();
        assert_eq!(m.active_preedit(), None);
        assert!(m.update_preedit("かな".to_owned(), 2));
        assert_eq!(m.active_preedit(), Some(("かな", 2)));
        assert_eq!(m.commit_and_reset("仮名"), Some("仮名".to_owned()));
        assert_eq!(m, ImeCompositionMachine::Idle);
        assert_eq!(m.active_preedit(), None);

        assert!(m.commit("確定").is_some());
        assert_eq!(m.commit_and_reset(""), None);
        assert_eq!(m, ImeCompositionMachine::Idle);
    }

    #[test]
    fn multi_segment_japanese_conversion_commits_the_final_segment() {
        let mut m = ImeCompositionMachine::default();
        // Each candidate conversion replaces the preedit; only the accepted
        // final segment is delivered.
        assert!(m.update_preedit("にほん".to_owned(), 9));
        assert!(m.update_preedit("にほんご".to_owned(), 12));
        assert!(m.update_preedit("日本語".to_owned(), 9));
        assert!(m.update_preedit("日本語の".to_owned(), 12));
        assert!(m.update_preedit("日本語の確認".to_owned(), 18));
        assert_eq!(m.active_preedit(), Some(("日本語の確認", 18)));
        assert_eq!(m.commit(""), Some("日本語の確認".to_owned()));
        assert_eq!(
            m,
            ImeCompositionMachine::Committed {
                text: "日本語の確認".to_owned()
            }
        );
        m.finish();
        assert_eq!(m, ImeCompositionMachine::Idle);
    }

    #[test]
    fn enter_commits_and_escape_cancels_while_composing() {
        let mut composing_enter = ImeCompositionMachine::default();
        assert!(composing_enter.update_preedit("へんかん".to_owned(), 12));
        assert!(composing_enter.update_preedit("変換".to_owned(), 6));
        // Enter: commit using the active preedit.
        assert_eq!(composing_enter.commit(""), Some("変換".to_owned()));
        composing_enter.finish();
        assert_eq!(composing_enter, ImeCompositionMachine::Idle);

        let mut composing_escape = ImeCompositionMachine::default();
        assert!(composing_escape.update_preedit("破棄".to_owned(), 6));
        // Escape: discard the preedit without committing anything.
        assert!(composing_escape.cancel());
        assert_eq!(composing_escape, ImeCompositionMachine::Idle);
        assert_eq!(composing_escape.commit(""), None);

        // Escape while idle must not poison a subsequent direct commit.
        assert!(!composing_escape.cancel());
        assert_eq!(composing_escape.commit("直接"), Some("直接".to_owned()));
    }

    #[test]
    fn focus_loss_mid_composition_aborts_preedit_and_survives_resize() {
        let mut m = ImeCompositionMachine::default();
        assert!(m.update_preedit("編集中".to_owned(), 9));
        // Focus loss (window blur / pointer cancel / focus moving to another
        // field) clears the preedit so stale text cannot leak into the next
        // field.
        assert!(m.cancel());
        assert_eq!(m, ImeCompositionMachine::Idle);
        assert_eq!(m.active_preedit(), None);

        // A window resize during composition leaves the preedit intact; the
        // host only recomputes the candidate rectangle for the new viewport.
        assert!(m.update_preedit("途中".to_owned(), 6));
        assert_eq!(m.active_preedit(), Some(("途中", 6)));
        assert_eq!(m.commit(""), Some("途中".to_owned()));
        m.finish();
        assert_eq!(m, ImeCompositionMachine::Idle);
    }
}
