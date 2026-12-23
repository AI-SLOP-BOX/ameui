use super::*;

impl WidgetRenderer {
    pub fn insert_text(&mut self, text: &str) -> Option<(ViewId, String)> {
        // REQ-500: hard safety clamp for every text insertion path (paste,
        // host `TextInput`, IME commits, drag/drop) before any buffer grows.
        let (text, _) = crate::cap_policy::clamp_paste_text(text);
        let field = self.focused_field()?.clone();
        if !field.editable {
            return None;
        }
        // A text insertion finalizes any in-progress IME composition (REQ-384 ph3).
        self.machines.ime.commit(text);
        self.machines.ime.finish();
        let host_undo = self.host_text_undo_enabled;
        let path = field.identity.clone();
        let mut next_value = field.value.clone();
        if let Some(ranges) = field.editor.get().block_selection {
            let text: String = text
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .chars()
                .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
                .collect();
            let mut ranges = ranges
                .into_iter()
                .filter(|range| {
                    range.start <= range.end
                        && range.end <= next_value.len()
                        && next_value.is_char_boundary(range.start)
                        && next_value.is_char_boundary(range.end)
                })
                .collect::<Vec<_>>();
            ranges.sort_by_key(|range| (range.start, range.end));
            ranges.dedup();
            // Ensure strictly non-overlapping ranges so reverse replace_range never panics.
            let mut prev_end = 0usize;
            ranges.retain(|range| {
                if range.start >= prev_end {
                    prev_end = range.end;
                    true
                } else {
                    false
                }
            });
            if !ranges.is_empty() {
                let cursor = ranges[0].start + text.len();
                field.editor.update(|editor| {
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
                    for range in ranges.iter().rev() {
                        next_value.replace_range(range.clone(), &text);
                    }
                    editor.cursor = cursor.min(next_value.len());
                    editor.anchor = editor.cursor;
                    editor.block_selection = None;
                    editor.block_selection_anchor = None;
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                    editor.preferred_x = None;
                    editor.redo.clear();
                    editor.last_insert = None;
                    editor.last_insert_cursor = None;
                });
                self.update_cached_value(&path, &next_value);
                return Some((field.id, next_value));
            }
        }
        let normalized = if field.multiline {
            text.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            text.to_owned()
        };
        let text: String = normalized
            .chars()
            .filter(|character| {
                if field.multiline {
                    !character.is_control() || matches!(character, '\n' | '\t')
                } else {
                    !character.is_control()
                }
            })
            .collect();
        if text.is_empty() {
            return None;
        }
        field.editor.update(|editor| {
            let previous = TextEditSnapshot {
                value: next_value.clone(),
                cursor: editor.cursor,
                anchor: editor.anchor,
                cursor_affinity: editor.cursor_affinity,
                anchor_affinity: editor.anchor_affinity,
            };
            let (start, end) = selection_range(editor, &next_value);
            let grouped = start == end
                && start == previous.cursor
                && editor.last_insert_cursor == Some(start)
                && editor
                    .last_insert
                    .is_some_and(|last| last.elapsed() <= TEXT_EDIT_GROUP_INTERVAL);
            next_value.replace_range(start..end, &text);
            if next_value != previous.value {
                if !grouped && !host_undo {
                    push_text_history(&mut editor.undo, previous);
                }
                editor.redo.clear();
            }
            editor.cursor = start + text.len();
            editor.anchor = editor.cursor;
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.preferred_x = None;
            editor.preedit.clear();
            editor.preedit_cursor = None;
            editor.last_insert = Some(Instant::now());
            editor.last_insert_cursor = Some(editor.cursor);
        });
        self.update_cached_value(&path, &next_value);
        Some((field.id, next_value))
    }

    /// Reads selected text from the focused editor without rescanning fields.
    pub fn selected_text(&mut self) -> Option<String> {
        let field = self.focused_field()?;
        if field.password {
            return None;
        }
        if let Some(ranges) = field.editor.get().block_selection {
            let rows = ranges
                .iter()
                .filter(|range| {
                    range.start < range.end
                        && range.end <= field.value.len()
                        && field.value.is_char_boundary(range.start)
                        && field.value.is_char_boundary(range.end)
                })
                .map(|range| field.value[range.clone()].to_owned())
                .collect::<Vec<_>>();
            return (!rows.is_empty()).then(|| rows.join("\n"));
        }
        let (start, end) = selection_range(&field.editor.get(), &field.value);
        (start != end).then(|| field.value[start..end].to_owned())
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
            if let Some(ranges) = editor.block_selection.take() {
                editor.block_selection_anchor = None;
                let mut ranges = ranges
                    .into_iter()
                    .filter(|range| {
                        range.start < range.end
                            && range.end <= next_value.len()
                            && next_value.is_char_boundary(range.start)
                            && next_value.is_char_boundary(range.end)
                    })
                    .collect::<Vec<_>>();
                ranges.sort_by_key(|range| (range.start, range.end));
                let mut prev_end = 0usize;
                ranges.retain(|range| {
                    if range.start >= prev_end {
                        prev_end = range.end;
                        true
                    } else {
                        false
                    }
                });
                if ranges.is_empty() {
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
                for range in ranges.iter().rev() {
                    next_value.replace_range(range.clone(), "");
                }
                let cursor = ranges[0].start.min(next_value.len());
                editor.cursor = cursor;
                editor.anchor = cursor;
                editor.preedit.clear();
                editor.preedit_cursor = None;
                editor.block_selection_anchor = None;
                editor.redo.clear();
                editor.last_insert = None;
                editor.last_insert_cursor = None;
                deleted = true;
                return;
            }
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

    pub fn update_preedit(&mut self, text: String, cursor_range: Option<(usize, usize)>) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        if !field.editable {
            return false;
        }
        // Enforce REQ-500 text safety caps on transient IME preedit too.
        let (clamped, clipped) = crate::cap_policy::clamp_paste_text(&text);
        let text = if clipped { clamped.to_owned() } else { text };
        let floor_boundary = |s: &str, idx: usize| {
            let mut i = idx.min(s.len());
            while i > 0 && !s.is_char_boundary(i) {
                i -= 1;
            }
            i
        };
        let cursor_range = cursor_range
            .map(|(start, end)| (floor_boundary(&text, start), floor_boundary(&text, end)));
        // Drive the discrete IME timeline (REQ-384 ph3).
        let machine_changed = self.machines.ime.update_preedit(
            text.clone(),
            cursor_range.map(|(start, _)| start).unwrap_or(0),
        );
        let mut field_changed = false;
        field.editor.update(|editor| {
            field_changed = editor.preedit != text || editor.preedit_cursor != cursor_range;
            editor.preedit = text;
            editor.preedit_cursor = cursor_range;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        if machine_changed || field_changed {
            self.invalidate_paint_cache();
        }
        machine_changed || field_changed
    }

    /// Commits any in-progress IME preedit into the focused editable field.
    pub fn commit_preedit(&mut self) -> Option<(ViewId, String)> {
        let field = self.focused_field()?;
        if !field.editable {
            return None;
        }
        let preedit = field.editor.get().preedit;
        if preedit.is_empty() {
            return None;
        }
        self.insert_text(&preedit)
    }

    /// Cancels transient IME composition without changing committed text or selection.
    pub fn cancel_preedit(&mut self) -> bool {
        let mut changed = self.machines.ime.cancel();
        let Some(field) = self.focused_field().cloned() else {
            return changed;
        };
        field.editor.update(|editor| {
            changed |= !editor.preedit.is_empty() || editor.preedit_cursor.is_some();
            editor.preedit.clear();
            editor.preedit_cursor = None;
        });
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }
}

#[cfg(test)]
mod preedit_commit_tests {
    use super::*;
    use crate::{
        theme::Theme,
        view::{TextFieldView, View},
        widgets::WidgetRenderer,
    };

    #[test]
    fn commit_preedit_persists_active_composition_and_clears_state() {
        let mut renderer = WidgetRenderer::new();
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let theme = Theme::dark();
        let viewport = Viewport {
            width: 400,
            height: 120,
        };
        let tree = View::TextField(TextFieldView::new("hello ", "placeholder"))
            .build()
            .expect("builds")
            .tree;
        let id = tree.root.id;
        let mut scene = vello::Scene::new();
        renderer
            .draw(&mut scene, &tree, viewport, &mut states, &theme, 1.0)
            .expect("draws text field");
        let b = renderer.text_field_bounds[0].clone();
        assert!(renderer.set_focus_at(
            f64::from(b.x + b.width - 12.0),
            f64::from(b.y + b.height * 0.5)
        ));
        assert!(renderer.update_preedit("あいう".to_owned(), Some((0, 9))));
        let committed = renderer.commit_preedit();
        assert_eq!(committed, Some((id, "hello あいう".to_owned())));
        assert!(renderer.commit_preedit().is_none());
        let field = renderer.focused_field().expect("field still focused");
        assert!(field.editor.get().preedit.is_empty());
        assert_eq!(field.editor.get().preedit_cursor, None);
    }
}
