use super::*;

impl WidgetRenderer {
    pub fn edit_key(&mut self, key: &str, modifiers: KeyModifiers) -> Option<(ViewId, String)> {
        let field = self.focused_field()?.clone();
        if !field.editable
            && !matches!(
                key,
                "Named(ArrowLeft)"
                    | "Named(ArrowRight)"
                    | "Named(ArrowUp)"
                    | "Named(ArrowDown)"
                    | "Named(Home)"
                    | "Named(End)"
            )
            && !(crate::platform::DesktopPlatform::current().is_primary_modifier(modifiers)
                && key.eq_ignore_ascii_case("a"))
        {
            return None;
        }
        if matches!(key, "Named(Backspace)" | "Named(Delete)")
            && field.editor.get().block_selection.is_some()
        {
            return self.delete_selection();
        }
        let path = field.identity.clone();
        let mut next_value = field.value.clone();
        let mut changed = false;
        let vertical_target =
            if field.multiline && matches!(key, "Named(ArrowUp)" | "Named(ArrowDown)") {
                let editor = field.editor.get();
                self.text_area_vertical_target(
                    &next_value,
                    (field.width - 24.0).max(1.0),
                    editor.cursor,
                    field.font_size,
                    editor.preferred_x,
                    key == "Named(ArrowUp)",
                )
            } else if field.multiline && matches!(key, "Named(PageUp)" | "Named(PageDown)") {
                let editor = field.editor.get();
                let line_height = (field.font_size * 1.45).max(1.0);
                let page_lines = ((field.height - 16.0) / line_height).floor().max(1.0) as usize;
                let mut cursor = editor.cursor;
                let mut preferred_x = editor.preferred_x;
                let upward = key == "Named(PageUp)";
                for _ in 0..page_lines {
                    if let Some((next_cursor, next_pref)) = self.text_area_vertical_target(
                        &next_value,
                        (field.width - 24.0).max(1.0),
                        cursor,
                        field.font_size,
                        preferred_x,
                        upward,
                    ) {
                        if next_cursor == cursor {
                            break;
                        }
                        cursor = next_cursor;
                        preferred_x = Some(next_pref);
                    } else {
                        break;
                    }
                }
                preferred_x.map(|pref| (cursor, pref))
            } else {
                None
            };
        let visual_line_edge = if field.multiline
            && matches!(key, "Named(Home)" | "Named(End)")
            && !modifiers.control
            && !modifiers.super_key
        {
            let cursor = field.editor.get().cursor;
            self.text_area_visual_line_edge(
                &next_value,
                (field.width - 24.0).max(1.0),
                cursor,
                field.font_size,
                key == "Named(End)",
            )
        } else {
            None
        };
        let host_undo = self.host_text_undo_enabled;
        let mut queued_undo: Option<crate::app::TextEditUndoAction> = None;
        field.editor.update(|editor| {
            editor.last_insert = None;
            editor.last_insert_cursor = None;
            editor.block_selection = None;
            editor.block_selection_anchor = None;
            let previous = TextEditSnapshot {
                value: next_value.clone(),
                cursor: editor.cursor,
                anchor: editor.anchor,
                cursor_affinity: editor.cursor_affinity,
                anchor_affinity: editor.anchor_affinity,
            };
            if (key == "z" || key == "Z") && (modifiers.control || modifiers.super_key) {
                if host_undo {
                    queued_undo = Some(if modifiers.shift {
                        crate::app::TextEditUndoAction::Redo
                    } else {
                        crate::app::TextEditUndoAction::Undo
                    });
                    return;
                }
                let snapshot = if modifiers.shift {
                    editor.redo.pop().inspect(|_| {
                        push_text_history(&mut editor.undo, previous);
                    })
                } else {
                    editor.undo.pop().inspect(|_| {
                        push_text_history(&mut editor.redo, previous);
                    })
                };
                if let Some(snapshot) = snapshot {
                    next_value = snapshot.value;
                    editor.cursor = clamp_boundary(&next_value, snapshot.cursor);
                    editor.anchor = clamp_boundary(&next_value, snapshot.anchor);
                    editor.cursor_affinity = snapshot.cursor_affinity;
                    editor.anchor_affinity = snapshot.anchor_affinity;
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                    editor.preferred_x = None;
                    editor.block_selection = None;
                    editor.block_selection_anchor = None;
                    changed = next_value != field.value;
                }
                return;
            }
            if (key == "y" || key == "Y") && (modifiers.control || modifiers.super_key) {
                if host_undo {
                    queued_undo = Some(crate::app::TextEditUndoAction::Redo);
                    return;
                }
                if let Some(snapshot) = editor.redo.pop() {
                    push_text_history(&mut editor.undo, previous);
                    next_value = snapshot.value;
                    editor.cursor = clamp_boundary(&next_value, snapshot.cursor);
                    editor.anchor = clamp_boundary(&next_value, snapshot.anchor);
                    editor.cursor_affinity = snapshot.cursor_affinity;
                    editor.anchor_affinity = snapshot.anchor_affinity;
                    editor.preedit.clear();
                    editor.preedit_cursor = None;
                    editor.preferred_x = None;
                    editor.block_selection = None;
                    editor.block_selection_anchor = None;
                    changed = next_value != field.value;
                }
                return;
            }
            if !matches!(
                key,
                "Named(ArrowUp)" | "Named(ArrowDown)" | "Named(PageUp)" | "Named(PageDown)"
            ) {
                editor.preferred_x = None;
            }
            let (start, end) = selection_range(editor, &next_value);
            let word_modifier =
                crate::platform::DesktopPlatform::current().is_word_modifier(modifiers);
            match key {
                "a" | "A" if modifiers.control || modifiers.super_key => {
                    editor.block_selection = None;
                    editor.block_selection_anchor = None;
                    editor.anchor = 0;
                    editor.cursor = next_value.len();
                }
                "Named(Backspace)" | "Named(Delete)" if start != end => {
                    next_value.replace_range(start..end, "");
                    editor.cursor = start;
                    editor.anchor = start;
                    changed = true;
                }
                "Named(Backspace)" if start > 0 => {
                    let previous = if modifiers.super_key {
                        line_at_byte(&next_value, start).1
                    } else if word_modifier {
                        previous_word_boundary(&next_value, start)
                    } else {
                        previous_boundary(&next_value, start)
                    };
                    if previous < start {
                        next_value.replace_range(previous..start, "");
                        editor.cursor = previous;
                        editor.anchor = previous;
                        changed = true;
                    }
                }
                "Named(Delete)" if end < next_value.len() => {
                    let next = if modifiers.super_key {
                        line_end_boundary(&next_value, end)
                    } else if word_modifier {
                        next_word_boundary(&next_value, end)
                    } else {
                        next_boundary(&next_value, end)
                    };
                    if next > end {
                        next_value.replace_range(end..next, "");
                        editor.cursor = end;
                        editor.anchor = end;
                        changed = true;
                    }
                }
                "Named(ArrowLeft)" => {
                    let cursor = if !modifiers.shift && start != end {
                        start
                    } else if modifiers.super_key {
                        if field.multiline {
                            line_at_byte(&next_value, editor.cursor).1
                        } else {
                            0
                        }
                    } else if word_modifier && !field.password && Self::has_rtl_text(&next_value) {
                        self.visual_word_move(super::super::bidi::VisualMoveSpec {
                            text: &next_value,
                            font_size: field.font_size,
                            width: if field.multiline {
                                field.width - 24.0
                            } else {
                                field.width
                            },
                            index: editor.cursor,
                            affinity: editor.cursor_affinity,
                            left: true,
                            multiline: field.multiline,
                        })
                        .map(|(index, affinity)| {
                            editor.cursor_affinity = affinity;
                            index
                        })
                        .unwrap_or_else(|| previous_word_boundary(&next_value, editor.cursor))
                    } else if word_modifier {
                        previous_word_boundary(&next_value, editor.cursor)
                    } else if !field.password && Self::has_rtl_text(&next_value) {
                        self.visual_caret_move(super::super::bidi::VisualMoveSpec {
                            text: &next_value,
                            font_size: field.font_size,
                            width: if field.multiline {
                                field.width - 24.0
                            } else {
                                field.width
                            },
                            index: editor.cursor,
                            affinity: editor.cursor_affinity,
                            left: true,
                            multiline: field.multiline,
                        })
                        .map(|(index, affinity)| {
                            editor.cursor_affinity = affinity;
                            index
                        })
                        .unwrap_or_else(|| previous_boundary(&next_value, editor.cursor))
                    } else {
                        previous_boundary(&next_value, editor.cursor)
                    };
                    editor.cursor = cursor;
                    if !modifiers.shift {
                        editor.anchor = cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(ArrowRight)" => {
                    let cursor = if !modifiers.shift && start != end {
                        end
                    } else if modifiers.super_key {
                        if field.multiline {
                            line_end_boundary(&next_value, editor.cursor)
                        } else {
                            next_value.len()
                        }
                    } else if word_modifier && !field.password && Self::has_rtl_text(&next_value) {
                        self.visual_word_move(super::super::bidi::VisualMoveSpec {
                            text: &next_value,
                            font_size: field.font_size,
                            width: if field.multiline {
                                field.width - 24.0
                            } else {
                                field.width
                            },
                            index: editor.cursor,
                            affinity: editor.cursor_affinity,
                            left: false,
                            multiline: field.multiline,
                        })
                        .map(|(index, affinity)| {
                            editor.cursor_affinity = affinity;
                            index
                        })
                        .unwrap_or_else(|| next_word_boundary(&next_value, editor.cursor))
                    } else if word_modifier {
                        next_word_boundary(&next_value, editor.cursor)
                    } else if !field.password && Self::has_rtl_text(&next_value) {
                        self.visual_caret_move(super::super::bidi::VisualMoveSpec {
                            text: &next_value,
                            font_size: field.font_size,
                            width: if field.multiline {
                                field.width - 24.0
                            } else {
                                field.width
                            },
                            index: editor.cursor,
                            affinity: editor.cursor_affinity,
                            left: false,
                            multiline: field.multiline,
                        })
                        .map(|(index, affinity)| {
                            editor.cursor_affinity = affinity;
                            index
                        })
                        .unwrap_or_else(|| next_boundary(&next_value, editor.cursor))
                    } else {
                        next_boundary(&next_value, editor.cursor)
                    };
                    editor.cursor = cursor;
                    if !modifiers.shift {
                        editor.anchor = cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(ArrowUp)" if modifiers.super_key => {
                    editor.cursor = 0;
                    editor.preferred_x = None;
                    if !modifiers.shift {
                        editor.anchor = 0;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(ArrowDown)" if modifiers.super_key => {
                    editor.cursor = next_value.len();
                    editor.preferred_x = None;
                    if !modifiers.shift {
                        editor.anchor = next_value.len();
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(ArrowUp)" if field.multiline => {
                    let (cursor, preferred_x) = vertical_target.unwrap_or_else(|| {
                        (
                            vertical_line_target(&next_value, editor.cursor, false),
                            editor.preferred_x.unwrap_or_default(),
                        )
                    });
                    editor.cursor = cursor;
                    editor.preferred_x = Some(preferred_x);
                    if !modifiers.shift {
                        editor.anchor = cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(ArrowDown)" if field.multiline => {
                    let (cursor, preferred_x) = vertical_target.unwrap_or_else(|| {
                        (
                            vertical_line_target(&next_value, editor.cursor, true),
                            editor.preferred_x.unwrap_or_default(),
                        )
                    });
                    editor.cursor = cursor;
                    editor.preferred_x = Some(preferred_x);
                    if !modifiers.shift {
                        editor.anchor = cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(PageUp)" | "Named(PageDown)" if field.multiline => {
                    if let Some((cursor, preferred_x)) = vertical_target {
                        editor.cursor = cursor;
                        editor.preferred_x = Some(preferred_x);
                        if !modifiers.shift {
                            editor.anchor = cursor;
                            editor.anchor_affinity = editor.cursor_affinity;
                        }
                    }
                }
                "Named(Home)" => {
                    editor.cursor = if modifiers.control || modifiers.super_key || !field.multiline
                    {
                        0
                    } else {
                        visual_line_edge
                            .unwrap_or_else(|| line_at_byte(&next_value, editor.cursor).1)
                    };
                    if !modifiers.shift {
                        editor.anchor = editor.cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                "Named(End)" => {
                    editor.cursor = if modifiers.control || modifiers.super_key || !field.multiline
                    {
                        next_value.len()
                    } else {
                        visual_line_edge.unwrap_or_else(|| {
                            let start = line_at_byte(&next_value, editor.cursor).1;
                            start
                                + next_value[start..]
                                    .find('\n')
                                    .unwrap_or(next_value.len() - start)
                        })
                    };
                    if !modifiers.shift {
                        editor.anchor = editor.cursor;
                        editor.anchor_affinity = editor.cursor_affinity;
                    }
                }
                _ => {}
            }
            if changed && next_value != previous.value {
                if !host_undo {
                    push_text_history(&mut editor.undo, previous);
                }
                editor.redo.clear();
            }
        });
        if let Some(action) = queued_undo {
            self.pending_text_undo_requests.push((field.id, action));
            return None;
        }
        if changed {
            self.update_cached_value(&path, &next_value);
            Some((field.id, next_value))
        } else {
            None
        }
    }

    pub fn set_host_text_undo_enabled(&mut self, enabled: bool) {
        self.host_text_undo_enabled = enabled;
    }

    pub fn take_text_undo_requests(&mut self) -> Vec<(ViewId, crate::app::TextEditUndoAction)> {
        std::mem::take(&mut self.pending_text_undo_requests)
    }

    pub fn take_text_edit_records(&mut self) -> Vec<crate::app::TextEditUndoRecord> {
        std::mem::take(&mut self.pending_text_edit_records)
    }

    pub(crate) fn update_cached_value(&mut self, path: &crate::view::NodePath, value: &str) {
        let index = self.text_field_identity_index.index_of(
            self.text_field_bounds.len(),
            |index| self.text_field_bounds[index].identity.clone(),
            path,
        );
        let Some(index) = index else {
            return;
        };
        let field = &self.text_field_bounds[index];
        if self.host_text_undo_enabled && field.value != value {
            let previous = field.value.clone();
            let can_merge = value
                .strip_prefix(&previous)
                .or_else(|| previous.strip_prefix(value))
                .is_some_and(|suffix| suffix.chars().count() == 1);
            self.pending_text_edit_records
                .push(crate::app::TextEditUndoRecord {
                    view_id: field.id,
                    previous_value: previous,
                    new_value: value.to_owned(),
                    can_merge,
                });
        }
        if let Some(field) = self.text_field_bounds.get_mut(index) {
            field.value = value.to_owned();
            field.editor.update(|editor| {
                editor.observed_value = value.to_owned();
                editor.pending_local_edit = true;
            });
        }
    }

    pub(crate) fn focused_field(&mut self) -> Option<&TextFieldBounds> {
        // This lookup is used for each key/text/IME event; build the map once
        // per bounds frame instead of scanning all text fields per event.
        let path = self.focused_text_field.as_ref()?.clone();
        let index = self.text_field_identity_index.index_of(
            self.text_field_bounds.len(),
            |index| self.text_field_bounds[index].identity.clone(),
            &path,
        )?;
        self.text_field_bounds.get(index)
    }
}

#[cfg(test)]
mod host_undo_tests {
    use super::*;
    use crate::app::Viewport;
    use crate::view::{TextFieldView, View};

    #[test]
    fn host_text_undo_skips_local_history_and_queues_undo_redo_requests() {
        let context = crate::state::StateContext::default();
        let built = View::TextField(TextFieldView::new("hello", "Name"))
            .build()
            .expect("text field builds");
        let mut renderer = WidgetRenderer::new();
        renderer.set_host_text_undo_enabled(true);
        let mut view_state = context.view_state_store();
        renderer
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                Viewport {
                    width: 240,
                    height: 80,
                },
                &mut view_state,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws");
        assert!(renderer.move_focus(false));

        let edited = renderer.insert_text("!").expect("insert succeeds");
        assert_eq!(edited.1, "hello!");
        let field = renderer.focused_field().expect("focused");
        assert!(
            field.editor.get().undo.is_empty(),
            "local undo stack must remain empty when host undo is enabled"
        );

        let ctrl = KeyModifiers {
            control: true,
            ..Default::default()
        };
        assert_eq!(renderer.edit_key("z", ctrl), None);
        let requests = renderer.take_text_undo_requests();
        assert_eq!(
            requests,
            vec![(edited.0, crate::app::TextEditUndoAction::Undo)]
        );
    }

    #[test]
    fn host_undo_merges_multi_byte_character_edits() {
        let context = crate::state::StateContext::default();
        let built = View::TextField(TextFieldView::new("", "Name"))
            .build()
            .expect("text field builds");
        let mut renderer = WidgetRenderer::new();
        renderer.set_host_text_undo_enabled(true);
        let mut view_state = context.view_state_store();
        renderer
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                Viewport {
                    width: 240,
                    height: 80,
                },
                &mut view_state,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws");
        assert!(renderer.move_focus(false));

        renderer.insert_text("あ").expect("insert succeeds");
        renderer.insert_text("い").expect("insert succeeds");
        let records = renderer.take_text_edit_records();
        assert_eq!(records.len(), 2);
        assert!(
            records[1].can_merge,
            "typing multi-byte characters must coalesce into one undo step"
        );
    }

    #[test]
    fn super_backspace_at_line_start_is_a_noop() {
        let mut renderer = WidgetRenderer::new();
        let state_context = crate::state::StateContext::default();
        let mut store = state_context.view_state_store();
        let view =
            crate::view::View::TextArea(crate::view::TextAreaView::new("first\nsecond", "Edit"));
        let tree = view.build().expect("builds").tree;
        let mut scene = vello::Scene::new();
        renderer
            .draw(
                &mut scene,
                &tree,
                crate::app::Viewport {
                    width: 320,
                    height: 180,
                },
                &mut store,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("draws");
        assert!(renderer.move_focus(false));
        let field = renderer.focused_field().expect("focused");
        field.editor.update(|ed| {
            ed.cursor = 6; // start of line 2 ("second")
            ed.anchor = 6;
        });
        let super_mod = KeyModifiers {
            super_key: true,
            ..Default::default()
        };
        assert_eq!(renderer.edit_key("Named(Backspace)", super_mod), None);
        assert_eq!(
            renderer.focused_text_value(),
            Some("first\nsecond".to_owned())
        );
        assert!(
            renderer
                .focused_field()
                .expect("focused")
                .editor
                .get()
                .undo
                .is_empty()
        );
    }

    #[test]
    fn text_area_page_up_and_page_down_move_caret_and_extend_selection() {
        let context = crate::state::StateContext::default();
        let lines = (0..12)
            .map(|i| format!("line-{i:02}"))
            .collect::<Vec<_>>()
            .join("\n");
        let built = View::TextArea(crate::view::TextAreaView::new(&lines, "Body"))
            .build()
            .expect("text area builds");
        let mut renderer = WidgetRenderer::new();
        let mut view_state = context.view_state_store();
        renderer
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                Viewport {
                    width: 240,
                    height: 96,
                },
                &mut view_state,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws");
        assert!(renderer.move_focus(false));
        let start_field = renderer.focused_field().expect("focused").clone();
        start_field.editor.update(|editor| {
            editor.cursor = 0;
            editor.anchor = 0;
        });

        assert!(
            renderer
                .edit_key("Named(PageDown)", KeyModifiers::default())
                .is_none()
        );
        let after_down = renderer.focused_field().expect("focused").editor.get();
        assert!(
            after_down.cursor > 0,
            "PageDown must advance caret in TextArea"
        );
        assert_eq!(after_down.cursor, after_down.anchor);

        let shift = KeyModifiers {
            shift: true,
            ..Default::default()
        };
        assert!(renderer.edit_key("Named(PageUp)", shift).is_none());
        let after_up = renderer.focused_field().expect("focused").editor.get();
        assert!(
            after_up.cursor < after_down.cursor,
            "PageUp must move caret upward"
        );
        assert_eq!(
            after_up.anchor, after_down.cursor,
            "Shift+PageUp must preserve anchor"
        );
    }
}

#[cfg(test)]
mod text_editing_regression_tests {
    use super::*;

    fn focused_area(value: &str) -> (WidgetRenderer, ViewId) {
        let context = crate::state::StateContext::default();
        let mut states = context.view_state_store();
        let built = crate::view::View::TextArea(crate::view::TextAreaView::new(value, "Body"))
            .build()
            .expect("text area builds");
        let id = built.tree.root.id;
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                Viewport {
                    width: 320,
                    height: 180,
                },
                &mut states,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws");
        assert!(renderer.move_focus(false));
        (renderer, id)
    }

    fn set_editor(
        renderer: &mut WidgetRenderer,
        cursor: usize,
        anchor: usize,
        block: Option<Vec<std::ops::Range<usize>>>,
    ) {
        let field = renderer.focused_field().expect("focused");
        field.editor.update(|editor| {
            editor.cursor = cursor;
            editor.anchor = anchor;
            editor.block_selection = block;
        });
    }

    #[test]
    fn block_selection_backspace_deletes_every_column_range() {
        let (mut renderer, id) = focused_area("abc\ndef\nghi");
        set_editor(&mut renderer, 0, 0, Some(vec![0..1, 4..5]));
        let edited = renderer
            .edit_key("Named(Backspace)", KeyModifiers::default())
            .expect("block delete changes the value");
        assert_eq!(edited, (id, "bc\nef\nghi".to_owned()));
        assert!(
            renderer
                .focused_field()
                .expect("focused")
                .editor
                .get()
                .block_selection
                .is_none()
        );
    }

    #[test]
    fn caret_navigation_clears_a_block_selection() {
        let (mut renderer, _) = focused_area("abc\ndef");
        set_editor(&mut renderer, 0, 0, Some(vec![0..1, 4..5]));
        renderer.edit_key("Named(ArrowRight)", KeyModifiers::default());
        let editor = renderer.focused_field().expect("focused").editor.get();
        assert_eq!(editor.cursor, 1);
        assert!(editor.block_selection.is_none());
        assert!(editor.block_selection_anchor.is_none());
    }

    #[test]
    fn undo_clears_stale_vertical_preferred_x() {
        let (mut renderer, id) = focused_area("abc\ndef");
        set_editor(&mut renderer, 2, 2, None);
        assert_eq!(
            renderer.insert_text("X"),
            Some((id, "abXc\ndef".to_owned()))
        );
        renderer
            .focused_field()
            .expect("focused")
            .editor
            .update(|editor| editor.preferred_x = Some(72.0));
        assert!(
            renderer
                .edit_key(
                    "z",
                    KeyModifiers {
                        control: true,
                        ..Default::default()
                    },
                )
                .is_some()
        );
        let editor = renderer.focused_field().expect("focused").editor.get();
        assert_eq!(editor.preferred_x, None);
    }

    #[test]
    fn super_delete_removes_to_the_end_of_the_current_line() {
        let (mut renderer, id) = focused_area("first\nsecond");
        set_editor(&mut renderer, 2, 2, None);
        let edited = renderer
            .edit_key(
                "Named(Delete)",
                KeyModifiers {
                    super_key: true,
                    ..Default::default()
                },
            )
            .expect("super delete changes the value");
        assert_eq!(edited, (id, "fi\nsecond".to_owned()));
        let editor = renderer.focused_field().expect("focused").editor.get();
        assert_eq!(editor.cursor, 2);
    }

    #[test]
    fn super_right_at_a_line_break_advances_to_the_next_line_end() {
        let (mut renderer, _) = focused_area("first\nsecond");
        set_editor(&mut renderer, 5, 5, None);
        renderer.edit_key(
            "Named(ArrowRight)",
            KeyModifiers {
                super_key: true,
                ..Default::default()
            },
        );
        let editor = renderer.focused_field().expect("focused").editor.get();
        assert_eq!(editor.cursor, "first\nsecond".len());
    }
}
