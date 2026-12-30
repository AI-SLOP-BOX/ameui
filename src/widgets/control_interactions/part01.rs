use super::*;

impl WidgetRenderer {
    pub fn begin_rating_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(bounds) = self.button_bounds.iter().rev().find(|bounds| {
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
        let bounds = self.button_bounds.iter().rev().find(|bounds| {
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
            })
            .or_else(|| {
                self.dynamic_canvas_tooltip
                    .as_ref()
                    .filter(|tip| &tip.identity == target)
                    .map(|tip| tip.rect)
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
        self.tactile_pointer_down = true;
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
        self.tactile_pointer_down = false;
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
        self.tactile_pointer_down = false;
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
}

#[path = "part01_controls.rs"]
mod part01_controls;

#[cfg(test)]
#[path = "part01_tests.rs"]
mod tests;
