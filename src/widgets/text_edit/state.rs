//! Text editor state and bounded edit history.

use super::*;

#[derive(Clone, Default, PartialEq)]
pub(in crate::widgets) struct TextEditorState {
    pub(in crate::widgets) observed_value: String,
    pub(in crate::widgets) cursor: usize,
    pub(in crate::widgets) anchor: usize,
    pub(in crate::widgets) cursor_affinity: Affinity,
    pub(in crate::widgets) anchor_affinity: Affinity,
    pub(in crate::widgets) preedit: String,
    pub(in crate::widgets) preedit_cursor: Option<(usize, usize)>,
    pub(in crate::widgets) horizontal_scroll: f32,
    pub(in crate::widgets) vertical_scroll: f32,
    pub(in crate::widgets) preferred_x: Option<f32>,
    pub(in crate::widgets) undo: Vec<TextEditSnapshot>,
    pub(in crate::widgets) redo: Vec<TextEditSnapshot>,
    pub(in crate::widgets) last_insert: Option<Instant>,
    pub(in crate::widgets) last_insert_cursor: Option<usize>,
    pub(in crate::widgets) password_revealed: bool,
}

#[derive(Clone, PartialEq)]
pub(in crate::widgets) struct TextEditSnapshot {
    pub(in crate::widgets) value: String,
    pub(in crate::widgets) cursor: usize,
    pub(in crate::widgets) anchor: usize,
    pub(in crate::widgets) cursor_affinity: Affinity,
    pub(in crate::widgets) anchor_affinity: Affinity,
}

pub(in crate::widgets) const TEXT_EDIT_HISTORY_LIMIT: usize = 100;
pub(in crate::widgets) const TEXT_EDIT_HISTORY_BYTE_LIMIT: usize = 1024 * 1024;
pub(in crate::widgets) const TEXT_EDIT_GROUP_INTERVAL: std::time::Duration =
    std::time::Duration::from_millis(750);

impl TextEditorState {
    pub(in crate::widgets) fn synchronize_controlled_value(&mut self, value: &str) {
        if self.observed_value == value {
            return;
        }

        // A controlled value changed outside this editor (for example, when a
        // document is selected or a form is reset). Old undo entries and IME
        // composition belong to the previous value and must not leak across.
        self.observed_value = value.to_owned();
        self.cursor = value.len();
        self.anchor = self.cursor;
        self.cursor_affinity = Affinity::Before;
        self.anchor_affinity = Affinity::Before;
        self.preedit.clear();
        self.preedit_cursor = None;
        self.horizontal_scroll = 0.0;
        self.vertical_scroll = 0.0;
        self.preferred_x = None;
        self.undo.clear();
        self.redo.clear();
        self.last_insert = None;
        self.last_insert_cursor = None;
        self.password_revealed = false;
    }
}

pub(in crate::widgets) fn push_text_history(
    history: &mut Vec<TextEditSnapshot>,
    snapshot: TextEditSnapshot,
) {
    if snapshot.value.len() > TEXT_EDIT_HISTORY_BYTE_LIMIT {
        return;
    }
    history.push(snapshot);
    let mut total_bytes: usize = history.iter().map(|entry| entry.value.len()).sum();
    let mut drop_count = 0usize;
    while history.len().saturating_sub(drop_count) > TEXT_EDIT_HISTORY_LIMIT
        || total_bytes > TEXT_EDIT_HISTORY_BYTE_LIMIT
    {
        total_bytes = total_bytes.saturating_sub(history[drop_count].value.len());
        drop_count += 1;
    }
    if drop_count > 0 {
        history.drain(0..drop_count);
    }
}
