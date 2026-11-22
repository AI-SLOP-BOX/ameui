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
        // A fresh press supersedes any stretch still decaying from the last
        // release, and starts a new trailing-window of pointer samples.
        self.drag_release_stretch = None;
        self.drag_release_source = None;
        self.drag_release_samples.clear();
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
        if let Some(source) = source {
            self.drag_release_source = Some(source.identity.clone());
            self.drag_release_samples.push((Instant::now(), (x, y)));
            self.machines.drag.begin(
                source.id,
                source.action_id.clone(),
                source.payload.clone(),
                source.width,
                source.height,
                x,
                y,
            );
        }
        self.last_drag_autoscroll_tick = None;
        self.machines.drag.has_pending()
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
        self.push_drag_release_sample(x, y);
        let activated = self.machines.drag.update(x, y);
        if activated.is_some() {
            self.last_drag_autoscroll_tick = Some(Instant::now());
        }
        activated
    }

    /// Append a trailing pointer sample for release-speed estimation. Samples
    /// older than the window are dropped so a slow final drift cannot dilute
    /// a quick flick at release (REQ-259).
    fn push_drag_release_sample(&mut self, x: f64, y: f64) {
        if self.drag_release_samples.is_empty() {
            return;
        }
        let now = Instant::now();
        self.drag_release_samples.push((now, (x, y)));
        let cutoff = now.checked_sub(DRAG_RELEASE_SAMPLE_WINDOW);
        let keep = self
            .drag_release_samples
            .iter()
            .position(|(stamp, _)| cutoff.map_or(true, |cutoff| *stamp >= cutoff));
        match keep {
            Some(index) => {
                self.drag_release_samples.drain(..index);
            }
            None => self.drag_release_samples.clear(),
        }
    }

    /// Pointer speed (logical px/s) over the trailing drag samples, or 0 when
    /// there are fewer than two usable samples in the window (REQ-259).
    fn drag_release_speed(&self) -> f32 {
        let samples = &self.drag_release_samples;
        if samples.len() < 2 {
            return 0.0;
        }
        let last = samples.last().expect("samples are non-empty");
        let first_index = samples
            .iter()
            .position(|(stamp, _)| {
                last.0.saturating_duration_since(*stamp) <= DRAG_RELEASE_SAMPLE_WINDOW
            })
            .unwrap_or(samples.len() - 1);
        if samples.len() - first_index < 2 {
            return 0.0;
        }
        let first = &samples[first_index];
        let dt = last.0.saturating_duration_since(first.0).as_secs_f32();
        if dt <= 1e-3 {
            return 0.0;
        }
        let dx = last.1.0 - first.1.0;
        let dy = last.1.1 - first.1.1;
        ((dx * dx + dy * dy).sqrt() / f64::from(dt)) as f32
    }

    /// Current stretch factor for `identity`: the recorded peak spring-decayed
    /// toward 1.0, or `None` once it has settled. Expired entries are cleared.
    pub(crate) fn sample_drag_release_stretch(
        &mut self,
        identity: &crate::view::NodePath,
    ) -> Option<f32> {
        let now = Instant::now();
        let expired = self
            .drag_release_stretch
            .as_ref()
            .is_some_and(|(_, stamp, _)| {
                now.saturating_duration_since(*stamp) >= DRAG_RELEASE_STRETCH_HORIZON
            });
        if expired {
            self.drag_release_stretch = None;
            return None;
        }
        let (source, stamp, factor) = self.drag_release_stretch.as_ref()?;
        if source != identity {
            return None;
        }
        let elapsed = now.saturating_duration_since(*stamp).as_secs_f32();
        let sampled = 1.0 + (factor - 1.0) * (-elapsed / DRAG_RELEASE_STRETCH_TAU_SECS).exp();
        (sampled > 1.0 + 1e-4).then_some(sampled)
    }

    /// Whether a drag release left a stretch still waiting to be painted.
    /// Hosts use this to request one redraw so the effect is actually shown.
    pub(crate) fn has_pending_drag_release_stretch(&self) -> bool {
        self.drag_release_stretch.is_some()
    }

    #[cfg(test)]
    pub(crate) fn recorded_drag_release_stretch(&self) -> Option<(crate::view::NodePath, f32)> {
        self.drag_release_stretch
            .as_ref()
            .map(|(identity, _, factor)| (identity.clone(), *factor))
    }

    #[cfg(test)]
    pub(crate) fn set_drag_release_stretch_stamp(&mut self, stamp: Instant) {
        if let Some((_, current, _)) = self.drag_release_stretch.as_mut() {
            *current = stamp;
        }
    }

    /// Ends a drag and returns the hovered target's action and source payload.
    pub fn end_pointer_drag(&mut self, x: f64, y: f64) -> DragRelease {
        let (was_drag, drop_action, released_payload) = self.end_pointer_drag_inner(x, y);
        if was_drag {
            let stretch = drag_release_stretch(self.drag_release_speed());
            if stretch > 1.0 + 1e-4
                && let Some(identity) = self.drag_release_source.take()
            {
                self.drag_release_stretch = Some((identity, Instant::now(), stretch));
            }
            self.drag_release_samples.clear();
        }
        (was_drag, drop_action, released_payload)
    }

    fn end_pointer_drag_inner(&mut self, x: f64, y: f64) -> DragRelease {
        let (was_active, drag_data) = self.machines.drag.end();
        self.last_drag_autoscroll_tick = None;
        let Some((_source_id, _action_id, payload)) = drag_data else {
            return (false, None, None);
        };
        if !was_active {
            return (false, None, Some(payload));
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
                .filter(|target| drop_target_accepts_internal(&target.accepts, &payload))
        });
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
        let cancelled = self.machines.drag.cancel();
        self.last_drag_autoscroll_tick = None;
        self.drag_release_samples.clear();
        self.drag_release_source = None;
        cancelled
    }

    pub fn pointer_drag_active(&self) -> bool {
        self.machines.drag.is_active()
    }

    /// Resolve the focused drag source through the lazy frame identity index.
    /// Test accessor for the first registered drag source's screen rect.
    #[cfg(test)]
    pub(crate) fn first_drag_source_bounds(&self) -> Option<[f32; 4]> {
        self.drag_source_bounds
            .first()
            .map(|b| [b.x, b.y, b.width, b.height])
    }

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

    pub(super) fn keyboard_drop_position(
        &self,
        identity: &crate::view::NodePath,
    ) -> Option<crate::event::DropPosition> {
        let drag = self.keyboard_drag.as_ref()?;
        (drag.target_identity == *identity).then_some(drag.position)
    }
}
