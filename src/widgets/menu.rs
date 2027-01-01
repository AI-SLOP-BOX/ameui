use super::*;

#[path = "menu/curve_and_gradient.rs"]
mod curve_and_gradient;
#[path = "menu/part01.rs"]
mod part01;
#[path = "menu/part02.rs"]
mod part02;

/// Outcome of a pointer-down inside (or outside) command palette bounds.
#[derive(Debug, Clone, PartialEq)]
pub enum PalettePointerOutcome {
    /// No palette owned the pointer; normal button logic continues.
    None,
    /// A previously focused palette lost focus; the pointer is consumed.
    Blurred,
    /// The click focused a palette's query row.
    Focused(ViewId),
    /// The click activated a command row: the palette's `ViewId` and the
    /// command's stable `id`.
    Activated(ViewId, String),
}

impl WidgetRenderer {
    fn palette_state(
        &self,
        states: &mut ViewStateStore,
        identity: &crate::view::NodePath,
    ) -> Option<crate::state::State<crate::view::CommandPaletteState>> {
        states
            .state_for(identity, crate::view::CommandPaletteState::default())
            .ok()
    }

    /// Reports whether a palette's query row currently owns keyboard input.
    pub fn palette_focused(&self) -> bool {
        self.active_palette.is_some()
    }

    /// Releases palette keyboard focus, for example when a click lands
    /// elsewhere. Returns whether focus changed.
    pub fn blur_palette(&mut self) -> bool {
        let had = self.active_palette.take().is_some();
        self.palette_preedit.clear();
        if had {
            self.invalidate_paint_cache();
        }
        had
    }

    pub(crate) fn focus_palette_identity(&mut self, identity: crate::view::NodePath) {
        self.active_palette = Some(identity);
        self.palette_preedit.clear();
        self.focused_text_field = None;
        self.focused_button = None;
        self.focused_slider = None;
        self.focused_timeline = None;
        self.focused_split_pane = None;
        self.focused_drag_source = None;
        self.focused_pagination = None;
        self.invalidate_paint_cache();
    }

    /// Focuses a palette by its view id, for synthetic accessibility nodes
    /// (query field and command rows). Returns false when no painted palette
    /// matches the id.
    pub fn focus_palette_by_id(&mut self, id: ViewId) -> bool {
        let Some(identity) = self
            .palette_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| bounds.identity.clone())
        else {
            return false;
        };
        if self.active_palette.as_ref() != Some(&identity) {
            self.focus_palette_identity(identity);
        }
        true
    }

    /// Replaces the query of the palette identified by `id`, as a screen
    /// reader's SetValue action does. Returns true when the palette exists.
    pub fn palette_set_query(
        &mut self,
        states: &mut ViewStateStore,
        id: ViewId,
        query: &str,
    ) -> bool {
        let Some(bounds) = self
            .palette_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .cloned()
        else {
            return false;
        };
        if self.active_palette.as_ref() != Some(&bounds.identity) {
            self.focus_palette_identity(bounds.identity.clone());
        }
        let (clamped, _) = crate::cap_policy::clamp_paste_text(query);
        let filtered: String = clamped.chars().filter(|c| !c.is_control()).collect();
        let Some(state) = self.palette_state(states, &bounds.identity) else {
            return false;
        };
        let mut next = state.get();
        next.query = filtered;
        next.selected = 0;
        let query_changed = next != state.get();
        let cleared_preedit = !self.palette_preedit.is_empty();
        self.palette_preedit.clear();
        if query_changed {
            state.set(next);
        }
        if cleared_preedit || query_changed {
            self.invalidate_paint_cache();
        }
        true
    }

    /// Activates a specific visible palette row by its rendered row index,
    /// used by screen-reader Click/Focus actions on synthetic row nodes.
    pub fn palette_activate_row(
        &mut self,
        states: &mut ViewStateStore,
        id: ViewId,
        row_index: usize,
    ) -> Option<(ViewId, String)> {
        let bounds = self
            .palette_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .cloned()?;
        let state = self.palette_state(states, &bounds.identity)?;
        let current = state.get();
        let (_, _, rows) = palette_visible_layout(
            &bounds.commands,
            None,
            [bounds.x, bounds.y, bounds.width, bounds.height],
            &current.query,
            current.selected,
            &current.recent,
        );
        let entry = rows.get(row_index)?.0;
        if entry.disabled {
            return None;
        }
        self.focus_palette_identity(bounds.identity.clone());
        self.record_palette_use(states, &bounds.identity, &entry.id);
        Some((bounds.id, entry.id.clone()))
    }

    /// Focuses or activates a palette under the pointer. Clicking the query
    /// row focuses the palette; clicking a filtered command row activates it.
    pub fn palette_pointer_down(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        y: f64,
    ) -> PalettePointerOutcome {
        let target = self.palette_bounds.iter().rev().find(|bounds| {
            let (local_x, local_y) = paint_local_point(bounds.paint_transform, x, y);
            local_x >= f64::from(bounds.x)
                && local_y >= f64::from(bounds.y)
                && local_x < f64::from(bounds.x + bounds.width)
                && local_y < f64::from(bounds.y + bounds.height)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        });
        let Some(target) = target.cloned() else {
            return if self.blur_palette() {
                PalettePointerOutcome::Blurred
            } else {
                PalettePointerOutcome::None
            };
        };
        let Some(state) = self.palette_state(states, &target.identity) else {
            return PalettePointerOutcome::None;
        };
        let current = state.get();
        let filtered = palette_filter(&target.commands, &current.query, &current.recent);
        let preview_height =
            if palette_preview_text(&target.commands, &filtered, current.selected).is_some() {
                PALETTE_PREVIEW_ROW_HEIGHT
            } else {
                0.0
            };
        let rows_area = target.height - PALETTE_QUERY_ROW_HEIGHT - 12.0 - preview_height;
        let visible_rows =
            ((rows_area / PALETTE_ROW_HEIGHT).floor() as usize).min(PALETTE_MAX_ROWS);
        let selected_clamped = current.selected.min(filtered.len().saturating_sub(1));
        let scroll_offset = if visible_rows == 0 || selected_clamped < visible_rows {
            0
        } else {
            selected_clamped + 1 - visible_rows
        };
        let (_, local_y) = paint_local_point(target.paint_transform, x, y);
        let row = ((local_y - f64::from(target.y + PALETTE_QUERY_ROW_HEIGHT))
            / f64::from(PALETTE_ROW_HEIGHT)) as usize;
        if local_y >= f64::from(target.y + PALETTE_QUERY_ROW_HEIGHT)
            && row < visible_rows
            && let Some(&command_index) = filtered.get(scroll_offset + row)
            && let Some(command) = target.commands.get(command_index)
            && !command.disabled
        {
            self.focus_palette_identity(target.identity.clone());
            self.record_palette_use(states, &target.identity, &command.id);
            return PalettePointerOutcome::Activated(target.id, command.id.clone());
        }
        if self.active_palette.as_ref() != Some(&target.identity) {
            self.focus_palette_identity(target.identity.clone());
        }
        PalettePointerOutcome::Focused(target.id)
    }

    /// Appends typed text to the focused palette's query.
    pub fn palette_append_text(&mut self, states: &mut ViewStateStore, text: &str) -> bool {
        self.palette_append_query(states, text, true)
    }

    fn palette_append_query(
        &mut self,
        states: &mut ViewStateStore,
        text: &str,
        commit_preedit: bool,
    ) -> bool {
        let Some(identity) = self.active_palette.clone() else {
            return false;
        };
        let (clamped, _) = crate::cap_policy::clamp_paste_text(text);
        let filtered: String = clamped.chars().filter(|c| !c.is_control()).collect();
        let cleared_preedit = commit_preedit && !self.palette_preedit.is_empty();
        if commit_preedit {
            self.palette_preedit.clear();
        }
        if filtered.is_empty() {
            if cleared_preedit {
                self.invalidate_paint_cache();
            }
            return false;
        }
        let Some(state) = self.palette_state(states, &identity) else {
            return false;
        };
        let mut next = state.get();
        next.query.push_str(&filtered);
        next.selected = 0;
        let changed = next != state.get();
        if changed {
            state.set(next);
            self.invalidate_paint_cache();
        }
        changed
    }

    /// Deletes the last query character (a full IME preedit first).
    pub fn palette_backspace(&mut self, states: &mut ViewStateStore) -> bool {
        let Some(identity) = self.active_palette.clone() else {
            return false;
        };
        let Some(state) = self.palette_state(states, &identity) else {
            return false;
        };
        let mut next = state.get();
        if !self.palette_preedit.is_empty() {
            self.palette_preedit.clear();
            self.invalidate_paint_cache();
            return true;
        }
        let Some((last_idx, _)) =
            unicode_segmentation::UnicodeSegmentation::grapheme_indices(next.query.as_str(), true)
                .next_back()
        else {
            return false;
        };
        next.query.truncate(last_idx);
        next.selected = 0;
        state.set(next);
        self.invalidate_paint_cache();
        true
    }

    /// Updates the IME preedit text shown inside the query row.
    pub fn palette_update_preedit(&mut self, text: &str) -> bool {
        if self.active_palette.is_none() {
            return false;
        }
        let (text, _clipped) = crate::cap_policy::clamp_paste_text(text);
        if self.palette_preedit == text {
            return false;
        }
        self.palette_preedit = text.to_owned();
        self.invalidate_paint_cache();
        true
    }

    /// Clear IME preedit state for every transient search surface.
    pub fn clear_search_preedits(&mut self) {
        let _ = self.select_search_clear_preedit();
        let _ = self.palette_clear_preedit();
    }

    /// Commits or clears the IME preedit. Empty commits clear it.
    pub fn palette_clear_preedit(&mut self) -> bool {
        if self.palette_preedit.is_empty() {
            return false;
        }
        self.palette_preedit.clear();
        self.invalidate_paint_cache();
        true
    }

    /// Moves the highlighted filtered row by one step in `direction`.
    pub fn palette_move_selection(&mut self, states: &mut ViewStateStore, direction: i32) -> bool {
        let Some(identity) = self.active_palette.clone() else {
            return false;
        };
        let Some(bounds) = self
            .palette_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)
            .cloned()
        else {
            return false;
        };
        let Some(state) = self.palette_state(states, &identity) else {
            return false;
        };
        let current = state.get();
        let filtered = palette_filter(&bounds.commands, &current.query, &current.recent);
        if filtered.is_empty() {
            return false;
        }
        let count = filtered.len();
        let raw_selected = state.get().selected;
        let current = raw_selected.min(count - 1);
        let enabled = |row: usize| {
            filtered
                .get(row)
                .and_then(|&command_index| bounds.commands.get(command_index))
                .is_some_and(|command| !command.disabled)
        };
        let mut next = current;
        let mut found = false;
        let steps = direction.unsigned_abs() as usize;
        if steps >= count {
            let edge = if direction < 0 {
                (0..count).find(|&row| enabled(row))
            } else {
                (0..count).rev().find(|&row| enabled(row))
            };
            if let Some(row) = edge {
                next = row;
                found = true;
            }
        } else {
            let mut taken = 0usize;
            for _ in 0..count {
                next = if direction < 0 {
                    next.checked_sub(1).unwrap_or(count - 1)
                } else {
                    (next + 1) % count
                };
                if enabled(next) {
                    taken += 1;
                    if taken == steps {
                        found = true;
                        break;
                    }
                }
            }
        }
        if !found || next == current {
            if raw_selected != current {
                let mut clamped = state.get();
                clamped.selected = current;
                state.set(clamped);
                self.invalidate_paint_cache();
                return true;
            }
            return false;
        }
        let mut next_state = state.get();
        next_state.selected = next;
        state.set(next_state);
        self.invalidate_paint_cache();
        true
    }

    /// Commits the highlighted command (Enter). Returns the palette's
    /// `ViewId` and the command's stable `id`.
    pub fn commit_palette(&mut self, states: &mut ViewStateStore) -> Option<(ViewId, String)> {
        let identity = self.active_palette.clone()?;
        let bounds = self
            .palette_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)
            .cloned()?;
        let state = self.palette_state(states, &identity)?;
        let current = state.get();
        let filtered = palette_filter(&bounds.commands, &current.query, &current.recent);
        if filtered.is_empty() {
            return None;
        }
        let selected = current.selected.min(filtered.len() - 1);
        let command_index = *filtered.get(selected)?;
        let command = bounds.commands.get(command_index)?;
        if command.disabled {
            return None;
        }
        self.record_palette_use(states, &identity, &command.id);
        Some((bounds.id, command.id.clone()))
    }

    /// Records a command activation in the palette's recently-used history
    /// (most recent first, bounded), so empty queries surface it first.
    fn record_palette_use(
        &mut self,
        states: &mut ViewStateStore,
        identity: &crate::view::NodePath,
        command_id: &str,
    ) {
        let Some(state) = self.palette_state(states, identity) else {
            return;
        };
        let mut next = state.get();
        next.recent.retain(|id| id != command_id);
        next.recent.insert(0, command_id.to_owned());
        next.recent.truncate(PALETTE_RECENT_LIMIT);
        if next != state.get() {
            state.set(next);
            self.invalidate_paint_cache();
        }
    }

    /// Clears the focused palette's query (Escape). Returns whether the
    /// query changed.
    pub fn clear_palette_query(&mut self, states: &mut ViewStateStore) -> bool {
        let Some(identity) = self.active_palette.clone() else {
            return false;
        };
        let Some(state) = self.palette_state(states, &identity) else {
            return false;
        };
        let mut next = state.get();
        if next.query.is_empty() && self.palette_preedit.is_empty() {
            return false;
        }
        self.palette_preedit.clear();
        next.query.clear();
        next.selected = 0;
        state.set(next);
        self.invalidate_paint_cache();
        true
    }

    /// Returns the focused palette's `ViewId` and current query text.
    pub fn focused_palette_query(
        &mut self,
        states: &mut ViewStateStore,
    ) -> Option<(ViewId, String)> {
        let identity = self.active_palette.clone()?;
        let bounds = self
            .palette_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)?;
        let id = bounds.id;
        let state = self.palette_state(states, &identity)?;
        Some((id, state.get().query))
    }

    /// Center of a palette's query row, for pointer-target activation.
    pub fn palette_query_center(&self, id: crate::view::ViewId) -> Option<(f64, f64)> {
        let bounds = self.palette_bounds.iter().find(|bounds| bounds.id == id)?;
        let point = bounds.paint_transform
            * vello::kurbo::Point::new(
                f64::from(bounds.x + bounds.width * 0.5),
                f64::from(bounds.y + PALETTE_QUERY_ROW_HEIGHT * 0.5),
            );
        Some((point.x, point.y))
    }

    /// Returns the query caret rect for IME candidate-window anchoring.
    pub fn palette_ime_cursor_geometry(&self) -> Option<(f32, f32, f32, f32)> {
        let identity = self.active_palette.as_ref()?;
        let bounds = self
            .palette_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)?;
        let (rx, ry, rw, rh) = bounds.ime_cursor_rect.unwrap_or((
            bounds.x + 18.0,
            bounds.y + 4.0,
            1.0,
            (PALETTE_QUERY_ROW_HEIGHT - 8.0).max(1.0),
        ));
        let p0 = bounds.paint_transform * vello::kurbo::Point::new(f64::from(rx), f64::from(ry));
        let p1 = bounds.paint_transform
            * vello::kurbo::Point::new(f64::from(rx + rw), f64::from(ry + rh));
        Some((
            p0.x.min(p1.x) as f32,
            p0.y.min(p1.y) as f32,
            (p1.x - p0.x).abs().max(1.0) as f32,
            (p1.y - p0.y).abs().max(1.0) as f32,
        ))
    }
}

#[cfg(test)]
mod palette_disabled_navigation_tests {
    use super::*;
    use crate::view::{CommandEntry, NodePath, ViewId};

    fn renderer_with_disabled_palette() -> (WidgetRenderer, StateContext, NodePath) {
        let identity = NodePath {
            segments: Vec::new(),
        };
        let mut renderer = WidgetRenderer::new();
        renderer.palette_bounds.push(CommandPaletteBounds {
            id: ViewId(7),
            identity: identity.clone(),
            commands: vec![
                CommandEntry::new("a", "Alpha"),
                CommandEntry::new("b", "Beta").with_disabled(true),
                CommandEntry::new("c", "Gamma"),
            ],
            autofocus: false,
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 300.0,
            clips: Vec::new(),
            ime_cursor_rect: None,
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        renderer.active_palette = Some(identity.clone());
        (renderer, StateContext::default(), identity)
    }

    #[test]
    fn palette_keyboard_navigation_skips_disabled_commands() {
        let (mut renderer, context, identity) = renderer_with_disabled_palette();
        let mut states = context.view_state_store();
        let state = renderer
            .palette_state(&mut states, &identity)
            .expect("palette state");
        let mut value = state.get();
        value.selected = 0;
        state.set(value);

        // Down from Alpha must land on Gamma, not the disabled Beta row that
        // paints no highlight and can never commit.
        assert!(renderer.palette_move_selection(&mut states, 1));
        assert_eq!(state.get().selected, 2);
        // Wrapping down skips Beta again.
        assert!(renderer.palette_move_selection(&mut states, 1));
        assert_eq!(state.get().selected, 0);
        // Up wraps back to the last enabled row, skipping Beta.
        assert!(renderer.palette_move_selection(&mut states, -1));
        assert_eq!(state.get().selected, 2);

        // A stale selection that rests on the disabled row still moves to the
        // next enabled command.
        let mut value = state.get();
        value.selected = 1;
        state.set(value);
        assert!(renderer.palette_move_selection(&mut states, 1));
        assert_eq!(state.get().selected, 2);
        // From Gamma, Up skips Beta and returns to Alpha.
        assert!(renderer.palette_move_selection(&mut states, -1));
        assert_eq!(state.get().selected, 0);
    }

    #[test]
    fn palette_home_end_and_page_steps_honor_their_direction_magnitude() {
        let (mut renderer, context, identity) = renderer_with_disabled_palette();
        renderer.palette_bounds[0]
            .commands
            .push(CommandEntry::new("d", "Delta"));
        let mut states = context.view_state_store();
        let state = renderer
            .palette_state(&mut states, &identity)
            .expect("palette state");
        let mut value = state.get();
        value.selected = 0;
        state.set(value);

        // End jumps to the last enabled row, Home back to the first.
        assert!(renderer.palette_move_selection(&mut states, 10_000));
        assert_eq!(state.get().selected, 3);
        assert!(renderer.palette_move_selection(&mut states, -10_000));
        assert_eq!(state.get().selected, 0);

        // Multi-row steps move that many enabled rows (skipping Beta).
        assert!(renderer.palette_move_selection(&mut states, 2));
        assert_eq!(state.get().selected, 3);
    }
}
