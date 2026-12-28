//! Pointer-driven selection and clipboard text extraction.

use super::*;

impl WidgetRenderer {
    pub fn select_to(&mut self, x: f64) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        self.select_to_point(x, f64::from(field.y + field.height / 2.0))
    }

    pub fn select_to_point(&mut self, x: f64, y: f64) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let cursor = self.cursor_index_at(&field, x, y);
        let before = field.editor.get();
        field.editor.update(|editor| {
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.cursor = cursor;
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        before.cursor != field.editor.get().cursor
    }

    pub fn select_word_at(&mut self, x: f64, y: f64) -> bool {
        self.select_text_unit_at(x, y, TextSelectionUnit::Word)
    }

    pub fn select_line_at(&mut self, x: f64, y: f64) -> bool {
        self.select_text_unit_at(x, y, TextSelectionUnit::Line)
    }

    fn select_text_unit_at(&mut self, x: f64, y: f64, unit: TextSelectionUnit) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        if !field.editable && field.password {
            return false;
        }
        let cursor = self.cursor_index_at(&field, x, y);
        let range = match unit {
            TextSelectionUnit::Word => word_selection_range(&field.value, cursor),
            TextSelectionUnit::Line => line_selection_range(&field.value, cursor),
        };
        field.editor.update(|editor| {
            editor.anchor = range.start;
            editor.cursor = range.end;
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        self.invalidate_paint_cache();
        true
    }

    pub fn selected_text(&self) -> Option<String> {
        let field = self.focused_field()?;
        if field.masked {
            return None;
        }
        let (start, end) = selection_range(&field.editor.get(), &field.value);
        (start != end).then(|| field.value[start..end].to_owned())
    }

    pub(crate) fn select_all_focused_text(&mut self) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let end = field.value.len();
        field.editor.update(|editor| {
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.anchor = 0;
            editor.cursor = end;
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        self.invalidate_paint_cache();
        true
    }

    pub fn delete_selection(&mut self) -> Option<(ViewId, String)> {
        let field = self.focused_field()?.clone();
        if !field.editable {
            return None;
        }
        let host_undo = self.host_text_undo_enabled;
        let path = field.identity.clone();
        let mut next_value = field.value.clone();
        let mut deleted = false;
        field.editor.update(|editor| {
            let (start, end) = selection_range(editor, &next_value);
            if start == end {
                return;
            }
            if !host_undo {
                push_text_history(
                    &mut editor.undo,
                    TextEditSnapshot {
                        value: next_value.clone(),
                        cursor: editor.cursor,
                        anchor: editor.anchor,
                        cursor_affinity: editor.cursor_affinity,
                        anchor_affinity: editor.anchor_affinity,
                    },
                );
            }
            next_value.replace_range(start..end, "");
            editor.cursor = start;
            editor.anchor = start;
            editor.preedit.clear();
            editor.preedit_cursor = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
            editor.redo.clear();
            deleted = true;
        });
        if !deleted {
            return None;
        }
        self.update_cached_value(&path, &next_value);
        Some((field.id, next_value))
    }
}
