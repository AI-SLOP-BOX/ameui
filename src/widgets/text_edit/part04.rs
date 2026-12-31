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
            if text.is_empty() {
                return None;
            }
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

    /// Replaces the whole focused editor value (used by accessibility
    /// `SetValue`). Keeps the widget's local state, selection, caret and undo
    /// history in sync with the new value before the host state catches up.
    pub(crate) fn replace_focused_text(&mut self, raw: &str) -> Option<(ViewId, String)> {
        let field = self.focused_field()?.clone();
        if !field.editable {
            return None;
        }
        let normalized = if field.multiline {
            raw.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            raw.to_owned()
        };
        let filtered: String = normalized
            .chars()
            .filter(|character| {
                if field.multiline {
                    !character.is_control() || matches!(character, '\n' | '\t')
                } else {
                    !character.is_control()
                }
            })
            .collect();
        let (clamped, _) = crate::cap_policy::clamp_paste_text(&filtered);
        if clamped == field.value {
            return None;
        }
        let text = clamped.to_owned();
        let host_undo = self.host_text_undo_enabled;
        let path = field.identity.clone();
        let previous_value = field.value;
        let mut next_value = previous_value.clone();
        field.editor.update(|editor| {
            if !host_undo {
                push_text_history(
                    &mut editor.undo,
                    TextEditSnapshot {
                        value: previous_value.clone(),
                        cursor: editor.cursor,
                        anchor: editor.anchor,
                        cursor_affinity: editor.cursor_affinity,
                        anchor_affinity: editor.anchor_affinity,
                    },
                );
            }
            next_value = text.clone();
            editor.cursor = text.len();
            editor.anchor = text.len();
            editor.preferred_x = None;
            editor.preedit.clear();
            editor.preedit_cursor = None;
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
            editor.redo.clear();
        });
        self.machines.ime.cancel();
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
            let mut ranges = ranges
                .into_iter()
                .filter(|range| {
                    range.start <= range.end
                        && range.end <= field.value.len()
                        && field.value.is_char_boundary(range.start)
                        && field.value.is_char_boundary(range.end)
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
            if !ranges.iter().any(|range| range.start < range.end) {
                return None;
            }
            let rows = ranges
                .iter()
                .map(|range| field.value[range.clone()].to_owned())
                .collect::<Vec<_>>();
            return Some(rows.join("\n"));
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
                editor.preferred_x = None;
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
            editor.preferred_x = None;
            editor.block_selection = None;
            editor.block_selection_anchor = None;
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
        let cursor_range = cursor_range.map(|(start, end)| {
            let start = floor_boundary(&text, start);
            let end = floor_boundary(&text, end);
            (start.min(end), start.max(end))
        });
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
        true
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

    /// Captures a bounded UTF-16 surrounding-text snapshot for the focused editor (#1315).
    ///
    /// Password fields are redacted to empty text and zero selection range.
    pub fn surrounding_text_snapshot(
        &mut self,
        session_id: u64,
    ) -> Option<crate::platform::SurroundingTextSnapshot> {
        let field = self.focused_field()?;
        let hint = if field.password {
            crate::platform::InputHint::Password
        } else {
            crate::platform::InputHint::Normal
        };
        let (start, end) = selection_range(&field.editor.get(), &field.value);
        Some(crate::platform::SurroundingTextSnapshot::capture(
            session_id,
            &field.value,
            start,
            end,
            crate::platform::InputHints::new(hint),
        ))
    }

    /// Atomically replaces a UTF-16 range in the focused editable field for the active IME session (#1315).
    ///
    /// Rejects stale `request_session_id`, invalid UTF-16 surrogate boundaries, and read-only fields.
    /// Records an undo snapshot and clears transient IME preedit on success.
    pub fn replace_surrounding_text_utf16(
        &mut self,
        active_session_id: u64,
        request_session_id: u64,
        start_utf16: usize,
        end_utf16: usize,
        replacement: &str,
    ) -> Option<(ViewId, String)> {
        let (replacement, _) = crate::cap_policy::clamp_paste_text(replacement);
        let field = self.focused_field()?.clone();
        if !field.editable || field.password {
            return None;
        }
        let normalized = if field.multiline {
            replacement.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            replacement.to_owned()
        };
        let sanitized: String = normalized
            .chars()
            .filter(|character| {
                if field.multiline {
                    !character.is_control() || matches!(character, '\n' | '\t')
                } else {
                    !character.is_control()
                }
            })
            .collect();
        let next_value = crate::platform::apply_ime_replacement(
            active_session_id,
            request_session_id,
            &field.value,
            start_utf16,
            end_utf16,
            &sanitized,
        )?;
        let start_byte = crate::platform::utf16_offset_to_utf8(&field.value, start_utf16)?;
        let next_cursor = (start_byte + sanitized.len()).min(next_value.len());
        let host_undo = self.host_text_undo_enabled;
        let path = field.identity.clone();
        let prev_value = field.value.clone();
        field.editor.update(|editor| {
            if next_value != prev_value && !host_undo {
                push_text_history(
                    &mut editor.undo,
                    TextEditSnapshot {
                        value: prev_value,
                        cursor: editor.cursor,
                        anchor: editor.anchor,
                        cursor_affinity: editor.cursor_affinity,
                        anchor_affinity: editor.anchor_affinity,
                    },
                );
                editor.redo.clear();
            }
            editor.cursor = next_cursor;
            editor.anchor = next_cursor;
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            editor.preedit.clear();
            editor.preedit_cursor = None;
            editor.preferred_x = None;
            editor.last_insert = None;
            editor.last_insert_cursor = None;
        });
        self.machines.ime.finish();
        self.update_cached_value(&path, &next_value);
        Some((field.id, next_value))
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

    #[test]
    fn surrounding_text_and_utf16_replace_handle_japanese_emoji_and_stale_session() {
        let mut renderer = WidgetRenderer::new();
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let theme = Theme::dark();
        let viewport = Viewport {
            width: 400,
            height: 120,
        };
        let tree = View::TextField(TextFieldView::new("a😀bあ", "placeholder"))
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

        let snap = renderer
            .surrounding_text_snapshot(42)
            .expect("snapshot available");
        assert_eq!(snap.session_id, 42);
        assert_eq!(snap.text, "a😀bあ");

        // Stale session and mid-surrogate UTF-16 offset must be rejected.
        assert!(
            renderer
                .replace_surrounding_text_utf16(42, 41, 1, 3, "X")
                .is_none()
        );
        assert!(
            renderer
                .replace_surrounding_text_utf16(42, 42, 2, 3, "X")
                .is_none()
        );

        // Replace emoji (UTF-16 range 1..3) atomically and clear preedit.
        assert!(renderer.update_preedit("仮".to_owned(), Some((0, 3))));
        let updated = renderer.replace_surrounding_text_utf16(42, 42, 1, 3, "Z");
        assert_eq!(updated, Some((id, "aZbあ".to_owned())));
        let field = renderer.focused_field().expect("field still focused");
        assert!(field.editor.get().preedit.is_empty());
        assert_eq!(field.editor.get().undo.len(), 1);
    }

    #[test]
    fn surrounding_text_redacts_password_field() {
        let mut renderer = WidgetRenderer::new();
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let theme = Theme::dark();
        let viewport = Viewport {
            width: 400,
            height: 120,
        };
        let tree = View::TextField(TextFieldView::new("secret", "pw").password(true))
            .build()
            .expect("builds")
            .tree;
        let mut scene = vello::Scene::new();
        renderer
            .draw(&mut scene, &tree, viewport, &mut states, &theme, 1.0)
            .expect("draws password field");
        let b = renderer.text_field_bounds[0].clone();
        assert!(renderer.set_focus_at(
            f64::from(b.x + b.width - 12.0),
            f64::from(b.y + b.height * 0.5)
        ));
        let snap = renderer
            .surrounding_text_snapshot(7)
            .expect("snapshot available");
        assert!(snap.text.is_empty());
        assert_eq!(snap.selection_start_utf16, 0);
        assert_eq!(snap.selection_end_utf16, 0);
    }
}
