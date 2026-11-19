use super::*;

impl WidgetRenderer {
    /// Indices of drop targets to consider for a hit test: all of them when any
    /// target carries a non-identity paint transform (the grid prunes on raw
    /// laid-out geometry and would drop the transformed hit).
    fn drop_target_indices_for(&mut self, x: f64, y: f64) -> Vec<usize> {
        if self
            .drop_target_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            return (0..self.drop_target_bounds.len()).collect();
        }
        self.drop_target_hit_index
            .candidates(
                self.drop_target_bounds.len(),
                |index| {
                    let bounds = &self.drop_target_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .collect()
    }
}

impl WidgetRenderer {
    /// Topmost `GestureSurface` under `(x, y)`, inclusive of invisible
    /// (`pointer-events: none`) surfaces — an OS gesture has no hit-opacity
    /// semantics, and layout bounds still claim it.
    pub(crate) fn gesture_surface_at(
        &self,
        x: f64,
        y: f64,
    ) -> Option<crate::widgets::GestureSurfaceBounds> {
        self.gesture_surface_bounds
            .iter()
            .rev()
            .find(|bounds| super::hit_test::contains_gesture_surface(bounds, x, y))
            .cloned()
    }

    pub fn begin_pointer_drag(&mut self, x: f64, y: f64) -> bool {
        self.keyboard_drag = None;
        let source_indices = if self
            .drag_source_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.drag_source_bounds.len()).collect::<Vec<_>>()
        } else {
            self.drag_source_hit_index
                .candidates(
                    self.drag_source_bounds.len(),
                    |index| {
                        let bounds = &self.drag_source_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let source_index = source_indices.into_iter().rev().find(|index| {
            self.drag_source_bounds
                .get(*index)
                .is_some_and(|bounds| contains_drag_source(bounds, x, y))
        });
        let source = source_index.and_then(|index| self.drag_source_bounds.get(index));
        self.pending_pointer_drag = source.map(|source| PendingPointerDrag {
            source_id: source.id,
            action_id: source.action_id.clone(),
            payload: source.payload.clone(),
            source_width: source.width,
            source_height: source.height,
            start_x: x,
            start_y: y,
            current_x: x,
            current_y: y,
            active: false,
        });
        self.last_drag_autoscroll_tick = None;
        self.pending_pointer_drag.is_some()
    }

    pub fn update_external_file_drag(&mut self, path: String, x: f64, y: f64) {
        self.external_file_drag = Some(ExternalFileDrag { path, x, y });
        self.invalidate_paint_cache();
    }

    pub fn move_external_file_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(drag) = self.external_file_drag.as_mut() else {
            return false;
        };
        if drag.x == x && drag.y == y {
            return false;
        }
        drag.x = x;
        drag.y = y;
        self.invalidate_paint_cache();
        true
    }

    pub fn clear_external_file_drag(&mut self) -> bool {
        if self.external_file_drag.take().is_none() {
            return false;
        }
        self.invalidate_paint_cache();
        true
    }

    pub fn external_drop_target_at(
        &mut self,
        x: f64,
        y: f64,
        path: &str,
    ) -> Option<(ViewId, String, crate::event::DropPosition)> {
        let target_index = self
            .drop_target_indices_for(x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.drop_target_bounds.get(*index).is_some_and(|target| {
                    drop_target_accepts_file(&target.accepts, path)
                        && contains_drop_target(target, x, y)
                })
            })?;
        let target = self.drop_target_bounds.get(target_index)?;
        Some((
            target.id,
            target.action_id.clone(),
            drop_position(target, y),
        ))
    }

    /// Returns the source action once the pointer crosses a small drag threshold.
    pub fn update_pointer_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String, String)> {
        let pending = self.pending_pointer_drag.as_mut()?;
        pending.current_x = x;
        pending.current_y = y;
        if pending.active {
            return None;
        }
        let distance = (x - pending.start_x).hypot(y - pending.start_y);
        if !distance.is_finite() || distance < 5.0 {
            return None;
        }
        pending.active = true;
        self.last_drag_autoscroll_tick = Some(Instant::now());
        Some((
            pending.source_id,
            pending.action_id.clone(),
            pending.payload.clone(),
        ))
    }

    /// Ends a drag and returns the hovered target's action and source payload.
    pub fn end_pointer_drag(&mut self, x: f64, y: f64) -> DragRelease {
        let (was_drag, drop_action, released_payload) = self.end_pointer_drag_inner(x, y);
        (was_drag, drop_action, released_payload)
    }

    fn end_pointer_drag_inner(&mut self, x: f64, y: f64) -> DragRelease {
        let Some(pending) = self.pending_pointer_drag.take() else {
            return (false, None, None);
        };
        self.last_drag_autoscroll_tick = None;
        if !pending.active {
            return (false, None, Some(pending.payload));
        }
        let target_index = self
            .drop_target_indices_for(x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.drop_target_bounds
                    .get(*index)
                    .is_some_and(|bounds| contains_drop_target(bounds, x, y))
            });
        let target = target_index.and_then(|index| {
            self.drop_target_bounds
                .get(index)
                .filter(|target| drop_target_accepts_internal(&target.accepts, &pending.payload))
        });
        let payload = pending.payload;
        (
            true,
            target.map(|target| {
                (
                    target.id,
                    target.action_id.clone(),
                    payload.clone(),
                    drop_position_for_rect(
                        target.preview,
                        [target.x, target.y, target.width, target.height],
                        x,
                        y,
                    ),
                )
            }),
            Some(payload),
        )
    }

    pub fn cancel_pointer_drag(&mut self) -> bool {
        let cancelled = self.pending_pointer_drag.take().is_some();
        self.last_drag_autoscroll_tick = None;
        cancelled
    }

    pub fn pointer_drag_active(&self) -> bool {
        self.pending_pointer_drag
            .as_ref()
            .is_some_and(|pending| pending.active)
    }

    /// Resolve the focused drag source through the lazy frame identity index.
    pub fn focused_drag_source_id(&mut self) -> Option<ViewId> {
        let identity = self.focused_drag_source.as_ref()?;
        let index = self.drag_source_identity_index.index_of(
            self.drag_source_bounds.len(),
            |index| self.drag_source_bounds[index].identity.clone(),
            identity,
        )?;
        self.drag_source_bounds.get(index).map(|source| source.id)
    }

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

    pub(super) fn keyboard_drop_position(
        &self,
        identity: &crate::view::NodePath,
    ) -> Option<crate::event::DropPosition> {
        let drag = self.keyboard_drag.as_ref()?;
        (drag.target_identity == *identity).then_some(drag.position)
    }
}
