use super::*;

impl WidgetRenderer {
    pub fn begin_rating_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self.button_bounds.iter().find(|bounds| {
            !bounds.disabled
                && contains(bounds, x, y)
                && bounds
                    .tooltip
                    .as_deref()
                    .and_then(parse_rating_tooltip)
                    .is_some()
        }) else {
            return false;
        };
        let Some((rating, _)) = bounds.tooltip.as_deref().and_then(parse_rating_tooltip) else {
            return false;
        };
        self.rating_drag_group = Some(rating_group_for_path(&bounds.identity));
        self.rating_drag_value = Some(rating);
        true
    }

    pub fn update_rating_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String, String)> {
        let group = self.rating_drag_group.as_ref()?;
        let bounds = self.button_bounds.iter().find(|bounds| {
            !bounds.disabled
                && contains(bounds, x, y)
                && rating_group_for_path(&bounds.identity) == *group
                && bounds
                    .tooltip
                    .as_deref()
                    .and_then(parse_rating_tooltip)
                    .is_some()
        })?;
        let (rating, _) = bounds.tooltip.as_deref().and_then(parse_rating_tooltip)?;
        if self.rating_drag_value == Some(rating) {
            return None;
        }
        let id = bounds.id;
        let action_id = bounds.action_id.clone()?;
        let value = bounds.action_value.clone()?;
        self.rating_drag_value = Some(rating);
        Some((id, action_id, value))
    }

    pub fn end_rating_drag(&mut self) {
        self.rating_drag_group = None;
        self.rating_drag_value = None;
    }

    pub(crate) fn tooltip_deadline(&self) -> Option<Instant> {
        self.machines.hover.tooltip_deadline()
    }

    pub(crate) fn activate_tooltip_if_due(&mut self, now: Instant) -> bool {
        let shown = self.machines.hover.activate_if_due(now);
        let is_shown = shown.is_some();
        if let Some(target) = shown {
            self.record_tooltip_warmup(&target, now);
            // The scene cache would otherwise replay a frame without the
            // tooltip that just became due (no pointer move on this tick).
            self.invalidate_paint_cache();
        }
        is_shown
    }

    /// REQ-446: remember which control opened the shared warmup window and
    /// where it sat, so adjacent siblings can skip the tooltip delay.
    fn record_tooltip_warmup(&mut self, target: &crate::view::NodePath, now: Instant) {
        let rect = self
            .button_bounds
            .iter()
            .find(|bounds| &bounds.identity == target)
            .map(|bounds| [bounds.x, bounds.y, bounds.width, bounds.height])
            .or_else(|| {
                self.cursor_bounds.iter().find_map(|bounds| {
                    bounds
                        .tooltip
                        .as_ref()
                        .filter(|marker| &marker.identity == target)
                        .map(|_| [bounds.x, bounds.y, bounds.width, bounds.height])
                })
            });
        if let Some(rect) = rect {
            self.tooltip_warmup = Some(crate::widgets::tooltip::TooltipWarmup {
                shown_at: now,
                identity: target.clone(),
                rect,
            });
        }
    }

    /// Resolved tooltip bubble rect `[left, top, right, bottom]` for the
    /// currently visible tooltip, in logical viewport pixels.
    pub fn painted_tooltip_rect(&self) -> Option<[f32; 4]> {
        self.machines
            .hover
            .shown_target()
            .and(self.painted_tooltip_rect_value.as_ref())
            .copied()
    }

    /// View id of the control whose tooltip is currently visible.
    pub fn tooltip_shown_target(&self) -> Option<ViewId> {
        let identity = self.machines.hover.shown_target()?;
        self.button_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .map(|bounds| bounds.id)
            .or_else(|| {
                self.cursor_bounds.iter().find_map(|bounds| {
                    bounds
                        .tooltip
                        .as_ref()
                        .filter(|marker| &marker.identity == identity)
                        .map(|marker| marker.id)
                })
            })
    }

    /// Whether a tooltip was shown recently enough to warm adjacent controls.
    pub fn tooltip_warmup_active(&self) -> bool {
        self.tooltip_warmup
            .as_ref()
            .is_some_and(|warm| warm.is_active(self.animation_now()))
    }

    /// Begins a pointer press and returns its button target, if any.
    pub fn begin_button_press(&mut self, x: f64, y: f64) -> Option<ViewId> {
        self.cancel_button_press();
        let index = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.button_bounds
                    .get(*index)
                    .is_some_and(|bounds| !bounds.disabled && contains(bounds, x, y))
            })?;
        let bounds = self.button_bounds.get(index)?;
        bounds.pressed.set(true);
        let _ = crate::press_machine::step(
            &mut self.machines.press,
            crate::press_machine::PressEvent::PointerDown(bounds.identity.clone()),
        );
        Some(bounds.id)
    }

    pub fn begin_overlay_dismiss(&mut self, x: f64, y: f64) {
        self.pending_overlay_dismiss = self
            .overlay_hit_index
            .candidates(
                self.overlay_dismiss_bounds.len(),
                |index| {
                    let bounds = &self.overlay_dismiss_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.overlay_dismiss_bounds.get(index))
            .find(|bounds| {
                contains_overlay(bounds, x, y)
                    && !(x >= f64::from(bounds.content_x)
                        && x <= f64::from(bounds.content_x + bounds.content_width)
                        && y >= f64::from(bounds.content_y)
                        && y <= f64::from(bounds.content_y + bounds.content_height))
            })
            .map(|bounds| bounds.identity.clone());
    }

    pub fn end_overlay_dismiss(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let identity = self.pending_overlay_dismiss.take()?;
        self.overlay_dismiss_bounds
            .iter()
            .rev()
            .find(|bounds| {
                bounds.identity == identity
                    && contains_overlay(bounds, x, y)
                    && !(x >= f64::from(bounds.content_x)
                        && x <= f64::from(bounds.content_x + bounds.content_width)
                        && y >= f64::from(bounds.content_y)
                        && y <= f64::from(bounds.content_y + bounds.content_height))
            })
            .map(|bounds| bounds.id)
    }

    pub fn active_overlay_dismiss_target(&self) -> Option<ViewId> {
        self.overlay_dismiss_bounds.last().map(|bounds| bounds.id)
    }

    pub(crate) fn pointer_blocked_by_overlay(&self, x: f64, y: f64) -> bool {
        let Some(bounds) = self.overlay_dismiss_bounds.last() else {
            return false;
        };
        contains_overlay(bounds, x, y)
            && !(x >= f64::from(bounds.content_x)
                && x <= f64::from(bounds.content_x + bounds.content_width)
                && y >= f64::from(bounds.content_y)
                && y <= f64::from(bounds.content_y + bounds.content_height))
    }

    pub(crate) fn overlay_allows_identity(&self, identity: &crate::view::NodePath) -> bool {
        self.overlay_dismiss_bounds.last().is_none_or(|bounds| {
            crate::dsl_runtime_parity::scope_contains(identity, &bounds.identity)
        })
    }

    /// Ends the current pointer press; only returns a button if released inside it.
    pub fn end_button_press(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let path = self.machines.press.pointer_target().cloned()?;
        let index = self.button_hit_index.index_of(&self.button_bounds, &path)?;
        let bounds = self.button_bounds.get(index)?;
        let inside = !bounds.disabled && contains(bounds, x, y);
        let _ = crate::press_machine::step(
            &mut self.machines.press,
            crate::press_machine::PressEvent::PointerUp(inside.then_some(path.clone())),
        );
        bounds.pressed.set(false);
        if inside {
            return Some(bounds.id);
        }

        // Rating is composed from regular buttons. If a pointer starts on one
        // star and ends on another in the same rating row, commit the star at
        // the release point instead of treating the gesture as a cancelled click.
        if !is_rating_button(bounds) {
            return None;
        }
        let mut rating_group = bounds.identity.clone();
        rating_group.segments.pop();
        self.button_hit_index
            .candidates(&self.button_bounds, x, y)
            .iter()
            .rev()
            .filter_map(|index| self.button_bounds.get(*index))
            .find(|candidate| {
                !candidate.disabled
                    && candidate.identity != path
                    && is_rating_button(candidate)
                    && candidate.identity.segments.len() == rating_group.segments.len() + 1
                    && candidate
                        .identity
                        .segments
                        .starts_with(&rating_group.segments)
                    && contains(candidate, x, y)
            })
            .map(|candidate| candidate.id)
    }

    pub fn cancel_button_press(&mut self) -> bool {
        let Some(path) = self.machines.press.pointer_target().cloned() else {
            return false;
        };
        let _ = crate::press_machine::step(
            &mut self.machines.press,
            crate::press_machine::PressEvent::PointerCancel,
        );
        if let Some(index) = self.button_hit_index.index_of(&self.button_bounds, &path)
            && let Some(bounds) = self.button_bounds.get(index)
        {
            bounds.pressed.set(false);
        }
        true
    }

    /// Shows the focused button's pressed appearance while Enter or Space is held.
    pub fn press_focused_button(&mut self) -> bool {
        let Some(path) = self.focused_button.as_ref() else {
            return false;
        };
        // Focus traversal already records a stable identity; resolve it through
        // the frame's index so keyboard activation does not rescan every button.
        let Some(index) = self.button_hit_index.index_of(&self.button_bounds, path) else {
            return false;
        };
        let Some(bounds) = self
            .button_bounds
            .get(index)
            .filter(|bounds| !bounds.disabled)
        else {
            return false;
        };
        bounds.pressed.set(true);
        let _ = crate::press_machine::step(
            &mut self.machines.press,
            crate::press_machine::PressEvent::KeyboardDown(bounds.identity.clone()),
        );
        true
    }

    /// Clears the pressed appearance when the activating key is released.
    pub fn release_focused_button(&mut self) -> bool {
        let Some(path) = self.machines.press.keyboard_target().cloned() else {
            return false;
        };
        let _ = crate::press_machine::step(
            &mut self.machines.press,
            crate::press_machine::PressEvent::KeyboardUp,
        );
        if let Some(index) = self.button_hit_index.index_of(&self.button_bounds, &path)
            && let Some(bounds) = self.button_bounds.get(index)
        {
            bounds.pressed.set(false);
        }
        true
    }

    pub fn clear_hover(&mut self) -> bool {
        self.pointer_position = None;
        let mut changed = self.cancel_button_press();
        if let Some(previous) = self.hovered_card.take() {
            self.retarget_card_hover(&previous, 0.0);
            changed = true;
        }
        changed |= !self.hovered_rating_values.is_empty();
        self.hovered_rating_values.clear();
        changed |= self.machines.hover.clear();
        self.tooltip_warmup = None;
        self.button_hit_index.ensure(&self.button_bounds);
        for identity in std::mem::take(&mut self.hovered_button_identities) {
            if let Some(index) = self.button_hit_index.by_identity.get(&identity)
                && let Some(bounds) = self.button_bounds.get(*index)
                && bounds.hovered.get()
            {
                bounds.hovered.set(false);
                changed = true;
            }
        }
        changed
    }

    /// Begins dragging the topmost enabled slider under the pointer.
    pub fn begin_slider_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        // A painted transform handle captures the gesture before any slider,
        // knob, or other drag can claim the same pointer press.
        if let Some(captured) = self.begin_transform_drag(x, y) {
            return Some(captured);
        }
        // REQ-578: a painted rotary knob owns the gesture; generic slider
        // bounds must not scrub it horizontally.
        if let Some(knob) = self.begin_knob_drag(x, y) {
            return Some(knob);
        }
        let slider_indices: Vec<usize> = if self
            .slider_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.slider_bounds.len()).collect()
        } else {
            self.slider_hit_index
                .candidates(
                    self.slider_bounds.len(),
                    |index| {
                        let bounds = &self.slider_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let target_index = slider_indices.into_iter().rev().find(|index| {
            self.slider_bounds
                .get(*index)
                .is_some_and(|bounds| !bounds.disabled && contains_slider(bounds, x, y))
        })?;
        let target = self.slider_bounds.get(target_index)?.clone();
        // REQ-542: compact DragValue boxes reuse the slider gesture path but
        // scrub relative to the pointer-down x with the declared step/fineStep.
        if let Some(spec) = target.scrub {
            let (local_x, _) = super::hit_test::paint_local_point(target.paint_transform, x, y);
            self.drag_value_state = CompactScrubState {
                start_x: local_x,
                alt: self.drag_value_state.alt,
                changed: false,
            };
            let value = if self.drag_value_state.alt {
                crate::view::quantize_scrub(
                    crate::view::reset_value(spec.default_value, spec.min),
                    spec.min,
                    spec.max,
                    spec.step,
                )
            } else {
                target.value
            };
            let session = self
                .slider_undo
                .entry(target.id.0)
                .or_insert_with(|| crate::undo_coalesce::DragUndoSession::new(value, 64));
            if session.is_open() {
                session.cancel();
            }
            session.sync_current(value);
            let _ = session.begin("DragValue scrub");
            self.active_slider = Some(target.identity.clone());
            self.slider_drag_origin = Some((target.identity, value));
            if let Some(bounds) = self.slider_bounds.get_mut(target_index) {
                bounds.value = value;
            }
            if self.drag_value_state.alt {
                self.drag_value_state.changed = value != target.value;
            }
            return Some((target.id, value));
        }
        // REQ-435: the track's usable width is the scrub's full travel. The
        // matcher is anchored at the track's left edge (start = 0), so feeding
        // the pointer's absolute offset reproduces the old linear fraction
        // exactly while routing live drags through gesture_scrub's policy.
        // A zero positional threshold keeps sliders committing at any position.
        let usable_width = (f64::from(target.width) - 16.0).max(1.0);
        self.slider_scrub = crate::gesture_scrub::ScrubState::new(
            crate::gesture_scrub::ScrubConfig::position_only(usable_width, 0.0),
        );
        self.slider_scrub.begin_at(0.0);
        // REQ-462: open one undo transaction for the whole gesture. Every move
        // sample updates this session; only the release records an undo step.
        let session = self
            .slider_undo
            .entry(target.id.0)
            .or_insert_with(|| crate::undo_coalesce::DragUndoSession::new(target.value, 64));
        if session.is_open() {
            session.cancel();
        }
        session.sync_current(target.value);
        let _ = session.begin("Slider drag");
        self.active_slider = Some(target.identity.clone());
        self.slider_drag_origin = Some((target.identity, target.value));
        self.update_slider_drag(x, y)
    }

    /// Updates the captured slider even after the pointer leaves its bounds.
    /// Begins a color picker drag at the hovered region (field or hue bar).
    /// Handles a pointer-down on pagination's ◀/▶ buttons and returns the
    /// new page value.
    pub fn click_pagination(&mut self, x: f64, y: f64) -> Option<(ViewId, i64)> {
        let pagination_indices: Vec<usize> = if self
            .pagination_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.pagination_bounds.len()).collect()
        } else {
            self.pagination_hit_index
                .candidates(
                    self.pagination_bounds.len(),
                    |index| {
                        let bounds = &self.pagination_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let target_index = pagination_indices.into_iter().rev().find(|index| {
            self.pagination_bounds
                .get(*index)
                .is_some_and(|bounds| contains_pagination(bounds, x, y))
        })?;
        let bounds = self.pagination_bounds.get(target_index)?;
        let (local_x, _) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        let button = 32.0f64;
        let direction: i64 = if local_x - f64::from(bounds.x) < button {
            -1
        } else if f64::from(bounds.x + bounds.width) - local_x < button {
            1
        } else {
            return None;
        };
        let next = (bounds.page + direction).clamp(1, bounds.total_pages.max(1));
        if next == bounds.page {
            return None;
        }
        Some((bounds.id, next))
    }

    /// Handles a pointer-down on an accordion header: toggles the
    /// node-scoped expanded state. Returns whether the section was hit.
    pub fn click_accordion(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self
            .accordion_bounds
            .iter()
            .rev()
            .find(|bounds| {
                let (rect_x, rect_y) =
                    super::hit_test::paint_local_point(bounds.paint_transform, x, y);
                rect_x >= f64::from(bounds.x)
                    && rect_y >= f64::from(bounds.y)
                    && rect_x < f64::from(bounds.x + bounds.width)
                    && rect_y < f64::from(bounds.y + bounds.header_height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
        else {
            return false;
        };
        bounds.hovered.update(|expanded| *expanded = !*expanded);
        self.accordion_expanded
            .insert(bounds.identity, bounds.hovered.get());
        true
    }

    /// Handles a pointer-down on a stepper's −/+ buttons and returns the
    /// adjusted value.
    /// Reads each accordion's node-scoped expanded state before layout so
    /// the layout pass can show or hide bodies.
    pub fn prepare_accordions(
        &mut self,
        node: &crate::view::ViewNode,
        states: &mut ViewStateStore,
    ) {
        fn collect(
            node: &crate::view::ViewNode,
            target: &mut WidgetRenderer,
            states: &mut ViewStateStore,
        ) {
            if let crate::view::ViewKind::Accordion { expanded, .. } = &node.kind
                && let Ok(state) = states.state_for(&node.identity, *expanded)
            {
                if let Some(prev) = target
                    .accordion_prop_expanded
                    .insert(node.identity.clone(), *expanded)
                    && prev != *expanded
                {
                    state.set(*expanded);
                }
                target
                    .accordion_expanded
                    .insert(node.identity.clone(), state.get());
            }
            for child in &node.children {
                collect(child, target, states);
            }
        }
        collect(node, self, states);
    }

    pub fn click_stepper(&mut self, x: f64, y: f64) -> Option<(ViewId, f32)> {
        let stepper_indices: Vec<usize> = if self
            .stepper_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.stepper_bounds.len()).collect()
        } else {
            self.stepper_hit_index
                .candidates(
                    self.stepper_bounds.len(),
                    |index| {
                        let bounds = &self.stepper_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let target_index = stepper_indices.into_iter().rev().find(|index| {
            self.stepper_bounds
                .get(*index)
                .is_some_and(|bounds| !bounds.disabled && contains_stepper(bounds, x, y))
        })?;
        let bounds = self.stepper_bounds.get_mut(target_index)?;
        let (local_x, _) = super::hit_test::paint_local_point(bounds.paint_transform, x, y);
        let button_width = 28.0f64;
        let direction = if local_x - f64::from(bounds.x) < button_width {
            -1.0
        } else if f64::from(bounds.x + bounds.width) - local_x < button_width {
            1.0
        } else {
            return None;
        };
        if !bounds.value.is_finite() || !bounds.step.is_finite() || !bounds.min.is_finite() || !bounds.max.is_finite() {
            return None;
        }
        let (lo, hi) = (bounds.min.min(bounds.max), bounds.min.max(bounds.max));
        let next = (bounds.value + direction * bounds.step).clamp(lo, hi);
        if next == bounds.value {
            return None;
        }
        bounds.value = next;
        Some((bounds.id, next))
    }

    /// Handles a pointer-down on a date picker: nav buttons shift the
    /// displayed month (local repaint only); a day cell reports the picked
    /// date as `(id, "YYYY-MM-DD")`.
    /// Shifts a date picker's displayed month (node-scoped navigation state).
    pub fn shift_displayed_month(&mut self, identity: &crate::view::NodePath, direction: i32) {
        if let Some(bounds) = self
            .date_picker_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .cloned()
        {
            bounds
                .displayed
                .update(|displayed| *displayed = displayed.shifted(direction));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-435 / wiring): a real pointer drag over a slider drives
    /// gesture_scrub's ScrubState with a 1:1 distance->progress map and runs
    /// its `decide` policy on release. The undo step is recorded only when the
    /// shared policy returns Commit.
    #[test]
    fn slider_drag_flows_through_gesture_scrub() {
        let tree = crate::view::View::Slider(crate::view::SliderView::new(20.0, 0.0, 100.0))
            .frame(Some(200), Some(24))
            .build()
            .expect("slider builds")
            .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        let viewport = Viewport {
            width: 300,
            height: 120,
        };
        let theme = Theme::light();
        renderer
            .draw(&mut Scene::new(), &tree, viewport, &mut states, &theme, 1.0)
            .expect("slider draws");

        let bounds = renderer
            .slider_bounds
            .first()
            .cloned()
            .expect("slider bounds");
        let usable = (f64::from(bounds.width) - 16.0).max(1.0);
        let center_y = f64::from(bounds.y + bounds.height * 0.5);
        let start_x = f64::from(bounds.x) + 8.0 + usable * 0.5;

        let (id, _) = renderer
            .begin_slider_drag(start_x, center_y)
            .expect("pointer-down engages slider");
        assert!(
            renderer.slider_scrub.is_active(),
            "begin_slider_drag arms the real scrub state"
        );
        assert_eq!(renderer.slider_scrub.config().travel, usable);
        assert_eq!(renderer.slider_scrub.config().commit_threshold, 0.0);

        // A real pointer move to 75% of the track: 1:1, no easing.
        let target_x = f64::from(bounds.x) + 8.0 + usable * 0.75;
        let (_, value) = renderer
            .update_slider_drag(target_x, center_y)
            .expect("pointer move changes the value");
        assert!(
            (renderer.slider_scrub.progress() - 0.75).abs() < 1e-9,
            "scrub progress tracks the pointer: {}",
            renderer.slider_scrub.progress()
        );
        assert!(
            (value - 75.0).abs() < 1e-3,
            "slider value follows the same progress: {value}"
        );

        let (released_id, released_value) = renderer
            .end_slider_drag()
            .expect("release reports the final value");
        assert_eq!(released_id, id);
        assert_eq!(released_value, value);

        // The decision applied by the handler is gesture_scrub::decide on the
        // retained release snapshot; a 0.0 threshold always commits.
        let snapshot = &renderer.slider_scrub;
        let decision = crate::gesture_scrub::decide(
            snapshot.progress(),
            snapshot.velocity(),
            snapshot.config(),
        );
        assert_eq!(decision, crate::gesture_scrub::ScrubDecision::Commit);
        assert!(!snapshot.is_active(), "release ends the scrub");
        let session = renderer
            .slider_undo_session(id)
            .expect("drag opened an undo session");
        assert_eq!(
            session.history().undo_len(),
            1,
            "decide(Commit) records one undo step"
        );
    }
}
