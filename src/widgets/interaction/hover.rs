use super::*;
use std::time::Duration;

/// One resolved tooltip hover target. Button tooltips and real `.tooltip()`
/// wrappers both feed the same hover machine with their own identity/rect.
struct TooltipHover {
    identity: crate::view::NodePath,
    rect: [f32; 4],
    delay: Duration,
}

impl WidgetRenderer {
    pub fn hover_exit_deadline(&self) -> Option<Instant> {
        self.active_hover_actions
            .values()
            .filter_map(|active| active.exit_deadline)
            .min()
    }

    /// Takes queued hover enter/exit actions as `(target, action_id)` pairs.
    pub fn take_hover_actions(&mut self) -> Vec<(ViewId, String)> {
        std::mem::take(&mut self.pending_hover_actions)
    }

    /// Fires exit actions whose delay elapsed. Returns whether any state
    /// changed so the host can redraw and dispatch the queued actions.
    pub fn activate_hover_exits_if_due(&mut self, now: Instant) -> bool {
        let mut due = self
            .active_hover_actions
            .iter()
            .filter_map(|(identity, active)| {
                active
                    .exit_deadline
                    .is_some_and(|deadline| deadline <= now)
                    .then_some((identity.clone(), active.id.0))
            })
            .collect::<Vec<_>>();
        due.sort_by_key(|(_, id)| std::cmp::Reverse(*id));
        let mut changed = false;
        let mut exited_groups = std::collections::HashSet::new();
        for (identity, _) in due {
            let Some(active) = self.active_hover_actions.get(&identity).cloned() else {
                continue;
            };
            if active.hover_group_id.as_ref().is_some_and(|group| {
                self.active_hover_actions.values().any(|member| {
                    member.hover_group_id.as_ref() == Some(group) && member.exit_deadline.is_none()
                })
            }) {
                continue;
            }
            let first_group_exit = active
                .hover_group_id
                .as_ref()
                .is_none_or(|group| exited_groups.insert(group.clone()));
            if let Some(group) = &active.hover_group_id {
                self.active_hover_actions
                    .retain(|_, member| member.hover_group_id.as_ref() != Some(group));
            } else {
                self.active_hover_actions.remove(&identity);
            }
            if first_group_exit && let Some(action_id) = active.exit_action_id {
                self.pending_hover_actions.push((active.id, action_id));
            }
            changed = true;
        }
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }

    /// Ends every hover-driven state as if the pointer left the window,
    /// firing delayed exits immediately.
    pub fn clear_hover_immediately(&mut self) {
        let now = self.animation_now();
        for active in self.active_hover_actions.values_mut() {
            active.exit_deadline = Some(now);
        }
        self.hovered_card = None;
        self.hovered_rating_values.clear();
        self.machines.hover.clear();
        self.tooltip_warmup = None;
        self.dynamic_canvas_tooltip = None;
        self.pointer_position = None;
        self.hover_pointer_sample = None;
    }

    pub fn set_dynamic_canvas_tooltip(
        &mut self,
        canvas_id: &str,
        text: Option<String>,
        x: f64,
        y: f64,
    ) {
        let cleaned = text.and_then(|t| {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        });
        match cleaned {
            Some(text) => {
                let mut identity = crate::view::NodePath::default();
                identity.segments.push(crate::view::NodePathSegment::Key(
                    crate::view::StableKey::String(format!(
                        "__ame_canvas_tooltip__{canvas_id}:{text}"
                    )),
                ));
                let rect = [x as f32 - 8.0, y as f32 - 8.0, 16.0, 16.0];
                let changed = self.dynamic_canvas_tooltip.as_ref().is_none_or(|prev| {
                    prev.canvas_id != canvas_id || prev.text != text || prev.rect != rect
                });
                self.dynamic_canvas_tooltip = Some(DynamicCanvasTooltip {
                    canvas_id: canvas_id.to_owned(),
                    text,
                    rect,
                    identity,
                });
                if changed {
                    self.invalidate_paint_cache();
                }
            }
            None => {
                if let Some(prev) = self.dynamic_canvas_tooltip.take()
                    && self.machines.hover.shown_target() == Some(&prev.identity)
                {
                    self.invalidate_paint_cache();
                }
            }
        }
    }

    pub fn sync_canvas_tooltip_for_point(
        &mut self,
        x: f64,
        y: f64,
        query: impl FnOnce(&str, f64, f64) -> Option<String>,
    ) {
        if self.pointer_blocked_by_overlay(x, y) {
            self.set_dynamic_canvas_tooltip("", None, x, y);
            return;
        }
        let hit = self.canvas_at(x, y).map(|(id, _)| id.to_owned());
        if let Some(canvas_id) = hit {
            let (local_x, local_y) = self.canvas_local_point(&canvas_id, x, y);
            let text = query(&canvas_id, local_x, local_y);
            self.set_dynamic_canvas_tooltip(&canvas_id, text, x, y);
        } else {
            self.set_dynamic_canvas_tooltip("", None, x, y);
        }
    }

    /// Updates persistent hover state using a structural node identity.
    pub fn update_hover(&mut self, x: f64, y: f64) -> bool {
        let mut changed = false;
        let now = self.animation_now();
        let pointer_velocity = match self.hover_pointer_sample {
            Some((px, py, at)) if self.pointer_position == Some((px, py)) => {
                let dt = now.saturating_duration_since(at).as_secs_f32();
                if dt > 0.0005 && dt <= 0.25 {
                    ((x - px) as f32 / dt, (y - py) as f32 / dt)
                } else {
                    (0.0, 0.0)
                }
            }
            _ => (0.0, 0.0),
        };
        self.hover_pointer_sample = Some((x, y, now));
        if self.pointer_position != Some((x, y)) {
            self.pointer_position = Some((x, y));
            changed = true;
        }
        // Hover-action targets: enter fires immediately, exit honors its
        // optional delay and stays open while any group member is hovered.
        let blocked = self.pointer_blocked_by_overlay(x, y);
        if !self.hover_action_bounds.is_empty() || !self.active_hover_actions.is_empty() {
            let mut hovered_actions = HashSet::new();
            let mut hovered_groups = HashSet::new();
            if !blocked {
                for bounds in &self.hover_action_bounds {
                    if self.overlay_allows_identity(&bounds.identity)
                        && contains_hover_action(bounds, x, y)
                    {
                        hovered_actions.insert(bounds.identity.clone());
                        if let Some(group) = &bounds.hover_group_id {
                            hovered_groups.insert(group.as_str());
                        }
                    }
                }
            }
            let mut exited = self
                .active_hover_actions
                .keys()
                .filter(|identity| !hovered_actions.contains(*identity))
                .cloned()
                .collect::<Vec<_>>();
            exited.sort_by_key(|identity| {
                std::cmp::Reverse(
                    self.active_hover_actions
                        .get(identity)
                        .map_or(0, |active| active.id.0),
                )
            });
            let mut exited_groups = HashSet::new();
            for identity in exited {
                let Some(active) = self.active_hover_actions.get_mut(&identity) else {
                    continue;
                };
                let group_is_hovered = active
                    .hover_group_id
                    .as_deref()
                    .is_some_and(|group| hovered_groups.contains(group));
                if group_is_hovered {
                    active.exit_deadline = None;
                } else if active.exit_delay.is_zero() {
                    if let Some(active) = self.active_hover_actions.remove(&identity) {
                        let first_group_exit = active
                            .hover_group_id
                            .as_ref()
                            .is_none_or(|group| exited_groups.insert(group.clone()));
                        if first_group_exit && let Some(action_id) = active.exit_action_id {
                            self.pending_hover_actions.push((active.id, action_id));
                        }
                    }
                } else if active.exit_deadline.is_none() {
                    active.exit_deadline = Some(now + active.exit_delay);
                }
                changed = true;
            }
            for identity in &hovered_actions {
                // Re-entering the same hover target before its delayed exit is due
                // cancels that queued exit instead of firing a stale action.
                if let Some(active) = self.active_hover_actions.get_mut(identity)
                    && active.exit_deadline.take().is_some()
                {
                    changed = true;
                }
            }
            for bounds in &self.hover_action_bounds {
                if hovered_actions.contains(&bounds.identity)
                    && !self.active_hover_actions.contains_key(&bounds.identity)
                {
                    let group_already_active =
                        bounds.hover_group_id.as_ref().is_some_and(|group| {
                            self.active_hover_actions.values().any(|active| {
                                active.hover_group_id.as_ref() == Some(group)
                                    && active.exit_deadline.is_none()
                            })
                        });
                    if !group_already_active && let Some(action_id) = &bounds.enter_action_id {
                        self.pending_hover_actions
                            .push((bounds.id, action_id.clone()));
                    }
                    self.active_hover_actions.insert(
                        bounds.identity.clone(),
                        ActiveHoverAction {
                            id: bounds.id,
                            exit_action_id: bounds.exit_action_id.clone(),
                            exit_delay: std::time::Duration::from_millis(u64::from(
                                bounds.exit_delay_ms,
                            )),
                            hover_group_id: bounds.hover_group_id.clone(),
                            exit_deadline: None,
                        },
                    );
                    changed = true;
                }
            }
        }
        let next_card = self
            .card_bounds
            .iter()
            .rev()
            .find(|bounds| {
                !blocked
                    && self.overlay_allows_identity(&bounds.identity)
                    && contains_card(bounds, x, y)
            })
            .map(|bounds| bounds.identity.clone());
        if next_card != self.hovered_card {
            if let Some(previous) = self.hovered_card.clone() {
                self.retarget_card_hover(&previous, 0.0);
            }
            if let Some(current) = next_card.as_ref() {
                self.retarget_card_hover(current, 1.0);
            }
            self.hovered_card = next_card;
            changed = true;
        }
        let hovered_indices = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .filter(|index| {
                self.button_bounds
                    .get(*index)
                    .is_some_and(|bounds| !bounds.disabled && contains(bounds, x, y))
            })
            .collect::<Vec<_>>();
        let mut next_rating_values = HashMap::new();
        for index in &hovered_indices {
            let Some(bounds) = self.button_bounds.get(*index) else {
                continue;
            };
            let Some((rating, _)) = bounds.tooltip.as_deref().and_then(parse_rating_tooltip) else {
                continue;
            };
            // The tooltip carries the one-based star number, keeping transient
            // hover preview separate from the app-owned committed value.
            let mut group = bounds.identity.clone();
            group.segments.pop();
            next_rating_values.insert(group, rating);
        }
        if next_rating_values != self.hovered_rating_values {
            self.hovered_rating_values = next_rating_values;
            changed = true;
        }
        // Button tooltips keep priority (no regression for the existing
        // hover/warmup pins). A `.tooltip()` wrapper is the fallback target:
        // its marker recorded the real Tooltip node's identity and delay.
        let tooltip_hover = hovered_indices
            .iter()
            .find_map(|index| {
                self.button_bounds.get(*index).and_then(|bounds| {
                    bounds.tooltip.as_ref().map(|_| TooltipHover {
                        identity: bounds.identity.clone(),
                        rect: [bounds.x, bounds.y, bounds.width, bounds.height],
                        delay: crate::hover_machine::TOOLTIP_DELAY,
                    })
                })
            })
            .or_else(|| {
                if blocked {
                    return None;
                }
                let tip = self.dynamic_canvas_tooltip.as_ref()?;
                let &index = self.canvas_by_id.get(&tip.canvas_id)?;
                let (_, bounds) = self.canvas_bounds.get(index)?;
                let transform = self
                    .canvas_paint_transforms
                    .get(index)
                    .copied()
                    .unwrap_or(vello::kurbo::Affine::IDENTITY);
                let (local_x, local_y) = paint_local_point(transform, x, y);
                if local_x < f64::from(bounds.clip_x)
                    || local_y < f64::from(bounds.clip_y)
                    || local_x >= f64::from(bounds.clip_x + bounds.clip_width)
                    || local_y >= f64::from(bounds.clip_y + bounds.clip_height)
                {
                    return None;
                }
                Some(TooltipHover {
                    identity: tip.identity.clone(),
                    rect: tip.rect,
                    delay: crate::hover_machine::TOOLTIP_DELAY,
                })
            })
            .or_else(|| {
                if blocked {
                    return None;
                }
                self.cursor_bounds.iter().rev().find_map(|bounds| {
                    let marker = bounds.tooltip.as_ref()?;
                    if !self.overlay_allows_identity(&marker.identity) {
                        return None;
                    }
                    if !hit_bounds_contains(
                        bounds.x,
                        bounds.y,
                        bounds.width,
                        bounds.height,
                        &bounds.clips,
                        bounds.paint_transform,
                        x,
                        y,
                    ) {
                        return None;
                    }
                    Some(TooltipHover {
                        identity: marker.identity.clone(),
                        rect: [bounds.x, bounds.y, bounds.width, bounds.height],
                        delay: marker
                            .delay_ms
                            .map_or(crate::hover_machine::TOOLTIP_DELAY, |ms| {
                                Duration::from_millis(u64::from(ms))
                            }),
                    })
                })
            });
        // REQ-446: a new hover on an adjacent control inside the shared warmup
        // window is due immediately. Any other hover pays the normal delay and
        // ends the stale warmup so it cannot leak across groups.
        let warm = tooltip_hover.as_ref().and_then(|hover| {
            self.tooltip_warmup
                .as_ref()
                .filter(|warm| warm.is_active(now) && warm.is_adjacent(&hover.identity, hover.rect))
                .map(|_| ())
        });
        let delay = if warm.is_some() {
            Duration::ZERO
        } else {
            tooltip_hover
                .as_ref()
                .map_or(crate::hover_machine::TOOLTIP_DELAY, |hover| hover.delay)
        };
        let to_target = tooltip_hover.as_ref().map_or((0.0, 0.0), |hover| {
            (
                hover.rect[0] + hover.rect[2] * 0.5 - x as f32,
                hover.rect[1] + hover.rect[3] * 0.5 - y as f32,
            )
        });
        changed |= self.machines.hover.step_with_intent(
            tooltip_hover.as_ref().map(|hover| hover.identity.clone()),
            now,
            delay,
            pointer_velocity,
            to_target,
        );
        if tooltip_hover.is_some() && warm.is_none() {
            self.tooltip_warmup = None;
        }
        // A warm hover's deadline is `now`; promote it on this same pointer
        // move so the tooltip is visible in the frame the pointer arrives.
        if self.machines.hover.tooltip_deadline() == Some(now) {
            changed |= self.activate_tooltip_if_due(now);
        }
        let next_hovered = hovered_indices
            .iter()
            .filter_map(|index| self.button_bounds.get(*index))
            .map(|bounds| bounds.identity.clone())
            .collect::<HashSet<_>>();
        for identity in self.hovered_button_identities.difference(&next_hovered) {
            if let Some(index) = self.button_hit_index.by_identity.get(identity)
                && let Some(bounds) = self.button_bounds.get(*index)
                && bounds.hovered.get()
            {
                bounds.hovered.set(false);
                changed = true;
            }
        }
        for identity in next_hovered.difference(&self.hovered_button_identities) {
            if let Some(index) = self.button_hit_index.by_identity.get(identity)
                && let Some(bounds) = self.button_bounds.get(*index)
                && !bounds.hovered.get()
            {
                bounds.hovered.set(true);
                changed = true;
            }
        }
        self.hovered_button_identities = next_hovered;
        if let Some(path) = self.machines.press.pointer_target()
            && let Some(index) = self.button_hit_index.by_identity.get(path)
            && let Some(bounds) = self.button_bounds.get(*index)
        {
            let pressed = !bounds.disabled && contains(bounds, x, y);
            if bounds.pressed.get() != pressed {
                bounds.pressed.set(pressed);
                changed = true;
            }
        }
        if let Some(open) = &mut self.open_context_menu
            && x >= f64::from(open.x)
            && x < f64::from(open.x + open.width)
            && y >= f64::from(open.y + 6.0)
            && y < f64::from(open.y + open.height - 6.0)
        {
            let index = open.start_index + ((y as f32 - open.y - 6.0) / 32.0).floor() as usize;
            let available = open
                .items
                .get(index)
                .is_some_and(|item| !item.disabled && !item.separator);
            if available && open.selected != index {
                open.selected = index;
                changed = true;
            }
        }
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }
}
