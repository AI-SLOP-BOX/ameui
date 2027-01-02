use super::super::*;

impl WidgetRenderer {
    pub fn keyboard_drag_active(&self) -> bool {
        self.keyboard_drag.is_some()
    }

    /// Picks up the focused source and returns its normal drag-start action.
    pub fn begin_keyboard_drag(&mut self) -> Option<(ViewId, String, String)> {
        if self.keyboard_drag.is_some() {
            return None;
        }
        let identity = self.focused_drag_source.as_ref()?;
        let source_index = self.drag_source_identity_index.index_of(
            self.drag_source_bounds.len(),
            |index| self.drag_source_bounds[index].identity.clone(),
            identity,
        )?;
        let source = self
            .drag_source_bounds
            .get(source_index)
            .filter(|source| drag_source_visible(source))?
            .clone();
        let target = self
            .drop_target_bounds
            .iter()
            .find(|target| {
                drop_target_visible(target)
                    && source
                        .identity
                        .segments
                        .starts_with(&target.identity.segments)
            })
            .or_else(|| {
                self.drop_target_bounds
                    .iter()
                    .find(|target| drop_target_visible(target))
            })?;
        self.keyboard_drag = Some(KeyboardDrag {
            source: source.clone(),
            target_identity: target.identity.clone(),
            scroll_identity: target.scroll_identity.clone(),
            position: crate::event::DropPosition::Inside,
        });
        Some((source.id, source.action_id, source.payload))
    }

    /// Moves the keyboard drop target through visible targets, scrolling a
    /// containing vertical viewport when navigation reaches its visible edge.
    pub fn move_keyboard_drag(&mut self, direction: i32) -> bool {
        if direction == 0 {
            return false;
        }
        let Some((target_identity, scroll_identity)) = self
            .keyboard_drag
            .as_ref()
            .map(|drag| (drag.target_identity.clone(), drag.scroll_identity.clone()))
        else {
            return false;
        };
        let visible_targets = self
            .drop_target_bounds
            .iter()
            .filter(|target| {
                drop_target_visible(target) && target.scroll_identity == scroll_identity
            })
            .collect::<Vec<_>>();
        if visible_targets.is_empty() {
            return false;
        }
        let Some(index) = visible_targets
            .iter()
            .position(|target| target.identity == target_identity)
        else {
            // A virtualized row can disappear from the materialized window
            // after scrolling. Re-anchor the keyboard drag at the new visible
            // edge so the following key press continues through the list.
            let edge = if direction > 0 {
                visible_targets.first()
            } else {
                visible_targets.last()
            };
            let Some(edge) = edge else {
                return false;
            };
            let Some(drag) = self.keyboard_drag.as_mut() else {
                return false;
            };
            drag.target_identity = edge.identity.clone();
            drag.position = if direction < 0 {
                crate::event::DropPosition::Before
            } else {
                crate::event::DropPosition::After
            };
            self.invalidate_paint_cache();
            return true;
        };
        let next = if direction < 0 {
            index.checked_sub(1)
        } else {
            index
                .checked_add(1)
                .filter(|next| *next < visible_targets.len())
        };
        let Some(next) = next else {
            let current = visible_targets[index];
            let center_x = current.x + current.width * 0.5;
            let center_y = current.y + current.height * 0.5;
            let scroll_index = scroll_identity.as_ref().and_then(|identity| {
                self.scroll_identity_index.last_index_of(
                    self.scroll_bounds.len(),
                    |index| self.scroll_bounds[index].identity.clone(),
                    identity,
                )
            });
            if let Some(scroll) = scroll_index
                .and_then(|index| self.scroll_bounds.get(index))
                .filter(|bounds| {
                    !bounds.horizontal
                        && center_x >= bounds.x
                        && center_x <= bounds.x + bounds.width
                        && center_y >= bounds.y
                        && center_y <= bounds.y + bounds.height
                        && bounds.clips.iter().all(|clip| {
                            center_x >= clip.x
                                && center_x <= clip.x + clip.width
                                && center_y >= clip.y
                                && center_y <= clip.y + clip.height
                        })
                })
            {
                let motion = scroll.motion.get();
                let step = (current.height.max(24.0) * 1.25).clamp(24.0, 80.0);
                let offset = finite_scroll_offset(
                    motion.offset + step * direction.signum() as f32,
                    scroll.max_offset,
                );
                if offset != motion.offset {
                    scroll.motion.set(ScrollMotion {
                        offset,
                        velocity: 0.0,
                        ..scroll.motion.get()
                    });
                    self.invalidate_paint_cache();
                    return true;
                }
            }

            // At a real scroll boundary, continue in visual tree order into
            // the adjacent target. This lets keyboard users leave one list
            // and enter another without dropping and picking up again.
            let all_visible_targets = self
                .drop_target_bounds
                .iter()
                .filter(|target| drop_target_visible(target))
                .collect::<Vec<_>>();
            let Some(global_index) = all_visible_targets
                .iter()
                .position(|target| target.identity == target_identity)
            else {
                return false;
            };
            let adjacent = if direction < 0 {
                global_index.checked_sub(1)
            } else {
                global_index
                    .checked_add(1)
                    .filter(|next| *next < all_visible_targets.len())
            };
            let Some(adjacent) = adjacent else {
                return false;
            };
            let target = all_visible_targets[adjacent];
            let Some(drag) = self.keyboard_drag.as_mut() else {
                return false;
            };
            drag.target_identity = target.identity.clone();
            drag.scroll_identity = target.scroll_identity.clone();
            drag.position = if direction < 0 {
                crate::event::DropPosition::Before
            } else {
                crate::event::DropPosition::After
            };
            self.invalidate_paint_cache();
            return true;
        };
        let Some(drag) = self.keyboard_drag.as_mut() else {
            return false;
        };
        drag.target_identity = visible_targets[next].identity.clone();
        drag.position = if direction < 0 {
            crate::event::DropPosition::Before
        } else {
            crate::event::DropPosition::After
        };
        true
    }

    pub fn finish_keyboard_drag(
        &mut self,
    ) -> Option<(ViewId, String, String, crate::event::DropPosition)> {
        let drag = self.keyboard_drag.take()?;
        let target_index = self.drop_target_identity_index.index_of(
            self.drop_target_bounds.len(),
            |index| self.drop_target_bounds[index].identity.clone(),
            &drag.target_identity,
        )?;
        let target = self.drop_target_bounds.get(target_index)?;
        Some((
            target.id,
            target.action_id.clone(),
            drag.source.payload,
            drag.position,
        ))
    }

    pub fn cancel_keyboard_drag(&mut self) -> bool {
        self.keyboard_drag.take().is_some()
    }

    /// The selectable rectangles this renderer actually tests against, in
    /// stable tree order as `(group, key, [x, y, width, height])`. These are the
    /// post-chrome post-transform interaction bounds, so callers driving a drag
    /// can derive corners without guessing the window inset.
    #[doc(hidden)]
    pub fn marquee_target_bounds(&self) -> Vec<(String, String, [f32; 4])> {
        self.marquee_targets()
            .into_iter()
            .map(|(_, group, key, rect)| (group, key, rect))
            .collect()
    }

    fn marquee_targets(&self) -> Vec<(ViewId, String, String, [f32; 4])> {
        let mut targets =
            Vec::with_capacity(self.selection_bounds.len() + self.button_bounds.len());
        for bounds in &self.selection_bounds {
            targets.push((
                bounds.id,
                bounds.group.clone(),
                bounds.key.clone(),
                [bounds.x, bounds.y, bounds.width, bounds.height],
            ));
        }
        for bounds in &self.button_bounds {
            if bounds.disabled {
                continue;
            }
            let (Some(group), Some(key)) = (&bounds.selection_group, &bounds.selection_key) else {
                continue;
            };
            targets.push((
                bounds.id,
                group.clone(),
                key.clone(),
                [bounds.x, bounds.y, bounds.width, bounds.height],
            ));
        }
        targets
    }

    /// REQ-464: resolve a rubber-band drag into host-owned selection requests.
    ///
    /// `start_*` is the pointer-down corner and `end_*` the release corner; the
    /// two may be in any diagonal order. The existing selection pointer-drag
    /// FSM ([`crate::selection_machine::SelectionMachine`]) supplies the
    /// committed origin/anchor, so a click or a sub-threshold nudge produces no
    /// selection (a degenerate rectangle would not intersect anything anyway).
    /// The geometry itself is the pure [`super::marquee`] slice: corners are
    /// canonicalized with `normalize_rect` and tested against every selectable
    /// item materialized this frame (`SelectionItem` and selectable buttons)
    /// with `marquee_select`.
    ///
    /// The first intersecting item emits `Replace` (clearing any prior
    /// selection), the rest emit `Toggle` (adding), so applying the returned
    /// intents in order leaves exactly the intersecting item ids in the host's
    /// selection set. Items are emitted in stable tree order and deduplicated
    /// by `(group, key)`, never by hash order.
    pub fn marquee_selection_actions(
        &self,
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
    ) -> Vec<(ViewId, crate::event::ActionValue)> {
        let mut machine = crate::selection_machine::SelectionMachine::default();
        machine.begin_at([start_x, start_y]);
        let _activated = machine.move_to([end_x, end_y]);
        machine.extend([end_x, end_y]);
        let Some(active) = machine.release([end_x, end_y]) else {
            return Vec::new();
        };
        let rect = super::marquee::normalize_rect(
            active.origin[0] as f32,
            active.origin[1] as f32,
            active.anchor[0] as f32,
            active.anchor[1] as f32,
        );

        let targets = self.marquee_targets();
        let rects: Vec<[f32; 4]> = targets.iter().map(|target| target.3).collect();

        let mut seen: HashSet<(String, String)> = HashSet::new();
        let mut actions = Vec::new();
        for index in super::marquee::marquee_select(rect, &rects) {
            let (id, group, key, _) = &targets[index];
            if !seen.insert((group.clone(), key.clone())) {
                continue;
            }
            let mode = if actions.is_empty() {
                crate::event::SelectionMode::Replace
            } else {
                crate::event::SelectionMode::Toggle
            };
            actions.push((
                *id,
                crate::event::ActionValue::Selection {
                    group: group.clone(),
                    key: key.clone(),
                    mode,
                    anchor_key: None,
                },
            ));
        }
        if actions.is_empty()
            && let Some((id, group, _, _)) = targets.first()
        {
            // REQ-524: a real drag over empty space clears the prior selection.
            // A single Replace intent with an empty key is the host's
            // "select nothing" signal (degenerate clicks return above).
            actions.push((
                *id,
                crate::event::ActionValue::Selection {
                    group: group.clone(),
                    key: String::new(),
                    mode: crate::event::SelectionMode::Clear,
                    anchor_key: None,
                },
            ));
        }
        actions
    }

    pub(crate) fn keyboard_drop_position(
        &self,
        identity: &crate::view::NodePath,
    ) -> Option<crate::event::DropPosition> {
        let drag = self.keyboard_drag.as_ref()?;
        (drag.target_identity == *identity).then_some(drag.position)
    }
}
