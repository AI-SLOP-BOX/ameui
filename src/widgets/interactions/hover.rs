use super::*;

impl WidgetRenderer {
    /// Allows one button activation per debounce window. Keying by retained
    /// node identity keeps separate buttons independent across view rebuilds.
    pub(crate) fn begin_button_action(&mut self, id: ViewId) -> bool {
        let Some(identity) = self
            .button_bounds
            .iter()
            .find(|bounds| bounds.id == id && !bounds.disabled)
            .map(|bounds| bounds.identity.clone())
        else {
            return false;
        };
        let now = self.animation_now();
        if self
            .button_action_debounce
            .get(&identity)
            .is_some_and(|deadline| *deadline > now)
        {
            return false;
        }
        self.button_action_debounce.remove(&identity);
        self.button_action_debounce
            .insert(identity, now + std::time::Duration::from_millis(400));
        true
    }

    pub(in crate::widgets) fn button_debounce_active(
        &mut self,
        identity: &crate::view::NodePath,
    ) -> bool {
        let now = self.animation_now();
        match self.button_action_debounce.get(identity) {
            Some(deadline) if *deadline > now => true,
            Some(_) => {
                self.button_action_debounce.remove(identity);
                false
            }
            None => false,
        }
    }

    pub(crate) fn update_focused_tooltip(&mut self) {
        let focused = self.focused_identity().cloned();
        let target = focused.and_then(|identity| {
            self.tooltip_bounds
                .iter()
                .rev()
                .find(|bounds| identity.segments.starts_with(&bounds.identity.segments))
                .map(|bounds| {
                    (
                        bounds.identity.clone(),
                        std::time::Duration::from_millis(u64::from(bounds.delay_ms)),
                    )
                })
                .or_else(|| {
                    self.button_bounds
                        .iter()
                        .find(|bounds| bounds.identity == identity && bounds.tooltip.is_some())
                        .map(|_| (identity, std::time::Duration::from_millis(500)))
                })
        });
        self.focused_tooltip_since = target.map(|(identity, delay)| TooltipHover {
            identity,
            since: Instant::now(),
            delay,
        });
        self.visible_tooltip = None;
    }

    /// Updates persistent hover state using a structural node identity.
    pub fn update_hover(&mut self, x: f64, y: f64) -> bool {
        let mut changed = false;
        let hovered_scrollbar = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| {
                scroll_track_contains(bounds, x, y)
                    || self
                        .active_scroll_thumb
                        .as_ref()
                        .is_some_and(|drag| drag.identity == bounds.identity)
            })
            .map(|bounds| bounds.identity.clone());
        if hovered_scrollbar != self.hovered_scrollbar {
            if let Some(previous) = self.hovered_scrollbar.clone() {
                self.retarget_scrollbar_hover(&previous, 0.0);
            }
            if let Some(current) = hovered_scrollbar.as_ref() {
                self.retarget_scrollbar_hover(current, 1.0);
            }
            self.hovered_scrollbar = hovered_scrollbar;
            changed = true;
        }
        let hovered_actions = self
            .hover_action_bounds
            .iter()
            .filter(|bounds| contains_hover_action(bounds, x, y))
            .map(|bounds| {
                (
                    bounds.identity.clone(),
                    (
                        bounds.id,
                        bounds.exit_action_id.clone(),
                        bounds.exit_delay_ms,
                        bounds.hover_group_id.clone(),
                    ),
                )
            })
            .collect::<HashMap<_, _>>();
        let hovered_groups = hovered_actions
            .values()
            .filter_map(|(_, _, _, group)| group.clone())
            .collect::<std::collections::HashSet<_>>();
        let exited = self
            .active_hover_actions
            .keys()
            .filter(|identity| !hovered_actions.contains_key(*identity))
            .cloned()
            .collect::<Vec<_>>();
        let mut exited = exited;
        exited.sort_by_key(|identity| {
            std::cmp::Reverse(
                self.active_hover_actions
                    .get(identity)
                    .map_or(0, |active| active.id.0),
            )
        });
        let now = self.animation_now();
        let mut exited_groups = std::collections::HashSet::new();
        for identity in exited {
            let Some(active) = self.active_hover_actions.get_mut(&identity) else {
                continue;
            };
            let group_is_hovered = active
                .hover_group_id
                .as_ref()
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
        for identity in hovered_actions.keys() {
            // Re-entering the same hover target before its delayed exit is due
            // cancels that queued exit instead of firing a stale action.
            if let Some(active) = self.active_hover_actions.get_mut(identity)
                && active.exit_deadline.take().is_some()
            {
                changed = true;
            }
        }
        for bounds in &self.hover_action_bounds {
            if contains_hover_action(bounds, x, y)
                && !self.active_hover_actions.contains_key(&bounds.identity)
            {
                let group_already_active = bounds.hover_group_id.as_ref().is_some_and(|group| {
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
        let hovered_card = self
            .card_bounds
            .iter()
            .rev()
            .find(|bounds| contains_card(bounds, x, y))
            .map(|bounds| bounds.identity.clone());
        if hovered_card != self.hovered_card {
            let previous = self.hovered_card.clone();
            self.hovered_card = hovered_card;
            if let Some(previous) = previous {
                self.retarget_card_hover(&previous, 0.0);
            }
            if let Some(current) = self.hovered_card.clone() {
                self.retarget_card_hover(&current, 1.0);
            }
            changed = true;
        }
        let tooltip_target = self
            .tooltip_bounds
            .iter()
            .rev()
            .find(|bounds| contains_tooltip(bounds, x, y))
            .map(|bounds| {
                (
                    bounds.identity.clone(),
                    std::time::Duration::from_millis(u64::from(bounds.delay_ms)),
                )
            })
            .or_else(|| {
                self.button_bounds
                    .iter()
                    .find(|bounds| {
                        !bounds.disabled && bounds.tooltip.is_some() && contains(bounds, x, y)
                    })
                    .map(|bounds| {
                        (
                            bounds.identity.clone(),
                            std::time::Duration::from_millis(500),
                        )
                    })
            });
        let current_tooltip = self
            .tooltip_hover_since
            .as_ref()
            .map(|hover| &hover.identity);
        if tooltip_target.as_ref().map(|(identity, _)| identity) != current_tooltip {
            self.tooltip_hover_since = tooltip_target.map(|(identity, delay)| TooltipHover {
                identity,
                since: Instant::now(),
                delay,
            });
            self.visible_tooltip = None;
            changed = true;
        }
        let mut button_hover_changes = Vec::new();
        for bounds in &self.button_bounds {
            let hovered = !bounds.disabled && contains(bounds, x, y);
            if bounds.hovered.get() != hovered {
                bounds.hovered.set(hovered);
                button_hover_changes.push((bounds.identity.clone(), hovered));
                changed = true;
            }
        }
        for (identity, hovered) in button_hover_changes {
            self.retarget_button_hover(&identity, if hovered { 1.0 } else { 0.0 });
        }
        if let Some(path) = self.press.pointer_target() {
            for bounds in &self.button_bounds {
                if &bounds.identity == path {
                    let pressed = !bounds.disabled && contains(bounds, x, y);
                    if bounds.pressed.get() != pressed {
                        bounds.pressed.set(pressed);
                        changed = true;
                    }
                }
            }
        }
        if let Some(open) = self.open_context_menu.clone()
            && let Some(panel) = open.panels.iter().rev().find(|panel| {
                x >= f64::from(panel.x)
                    && x < f64::from(panel.x + panel.width)
                    && y >= f64::from(panel.y + 6.0)
                    && y < f64::from(panel.y + panel.height - 6.0)
            })
            && let Some(bounds) = self
                .context_menu_bounds
                .iter()
                .find(|bounds| bounds.identity == open.identity)
            && let Some(items) = crate::widgets::menu_items_at_path(&bounds.items, &panel.path)
        {
            let row_height =
                crate::widgets::menu_item_row_height(self.theme.typography.body_size as f32);
            let index =
                panel.start_index + ((y as f32 - panel.y - 6.0) / row_height).floor() as usize;
            let available = items
                .get(index)
                .is_some_and(|item| !item.disabled && !item.is_separator);
            if available && (open.submenu_path != panel.path || open.selected != index) {
                let open = self
                    .open_context_menu
                    .as_mut()
                    .expect("menu was cloned above");
                open.submenu_path.clone_from(&panel.path);
                open.menu_starts.truncate(panel.path.len() + 1);
                open.selected = index;
                open.panels.truncate(panel.path.len() + 1);
                changed = true;
            }
        }
        if changed {
            self.invalidate_paint_cache();
        }
        changed
    }

    pub(crate) fn take_hover_actions(&mut self) -> Vec<(ViewId, String)> {
        std::mem::take(&mut self.pending_hover_actions)
    }

    pub(crate) fn tooltip_deadline(&self) -> Option<Instant> {
        [
            self.tooltip_hover_since.as_ref(),
            self.focused_tooltip_since.as_ref(),
        ]
        .into_iter()
        .flatten()
        .filter(|tooltip| self.visible_tooltip.as_ref() != Some(&tooltip.identity))
        .map(|tooltip| tooltip.since + tooltip.delay)
        .chain(self.active_toasts.values().map(|toast| toast.expires_at))
        .chain(self.global_toasts.iter().map(|toast| toast.expires_at))
        .min()
    }

    /// Add an app-scoped toast independently of the declarative view tree.
    /// Keep a strict queue cap so a burst of background notifications is bounded.
    pub(crate) fn show_global_toast(
        &mut self,
        message: String,
        duration: std::time::Duration,
        is_error: bool,
    ) {
        let now = Instant::now();
        self.global_toasts.retain(|toast| toast.expires_at > now);
        self.global_toasts.push(GlobalToast {
            message,
            is_error,
            expires_at: now + duration,
        });
        if self.global_toasts.len() > 4 {
            let remove = self.global_toasts.len() - 4;
            self.global_toasts.drain(..remove);
        }
        self.invalidate_paint_cache();
    }

    pub(crate) fn hover_exit_deadline(&self) -> Option<Instant> {
        self.active_hover_actions
            .values()
            .filter_map(|active| active.exit_deadline)
            .min()
    }

    pub(crate) fn activate_hover_exits_if_due(&mut self, now: Instant) -> bool {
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

    pub(crate) fn activate_tooltip_if_due(&mut self, now: Instant) -> bool {
        let expired = self
            .active_toasts
            .iter()
            .filter_map(|(identity, toast)| (toast.expires_at <= now).then_some(identity.clone()))
            .collect::<Vec<_>>();
        let global_len = self.global_toasts.len();
        self.global_toasts.retain(|toast| toast.expires_at > now);
        let mut changed = !expired.is_empty() || self.global_toasts.len() != global_len;
        for identity in expired {
            self.active_toasts.remove(&identity);
        }
        let due_hover = self
            .tooltip_hover_since
            .as_ref()
            .filter(|tooltip| now.saturating_duration_since(tooltip.since) >= tooltip.delay);
        let due_focus = self
            .focused_tooltip_since
            .as_ref()
            .filter(|tooltip| now.saturating_duration_since(tooltip.since) >= tooltip.delay);
        let Some(tooltip) = due_hover.or(due_focus) else {
            if changed {
                self.invalidate_paint_cache();
            }
            return changed;
        };
        if self.visible_tooltip.as_ref() == Some(&tooltip.identity) {
            if changed {
                self.invalidate_paint_cache();
            }
            return changed;
        }
        self.visible_tooltip = Some(tooltip.identity.clone());
        changed = true;
        self.invalidate_paint_cache();
        changed
    }

    /// Begins a pointer press and returns its button target, if any.
    pub fn begin_button_press(&mut self, x: f64, y: f64) -> Option<ViewId> {
        self.cancel_button_press();
        let bounds = self
            .button_bounds
            .iter()
            .rev()
            .find(|bounds| !bounds.disabled && contains(bounds, x, y))?;
        bounds.pressed.set(true);
        let _ = crate::press_machine::step(
            &mut self.press,
            crate::press_machine::PressEvent::PointerDown(bounds.identity.clone()),
        );
        Some(bounds.id)
    }

    pub fn begin_overlay_dismiss(&mut self, x: f64, y: f64) {
        self.pending_overlay_dismiss = self
            .overlay_dismiss_bounds
            .last()
            .filter(|bounds| {
                bounds.modal
                    && contains_overlay(bounds, x, y)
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
            .last()
            .filter(|bounds| {
                bounds.identity == identity
                    && bounds.modal
                    && contains_overlay(bounds, x, y)
                    && !(x >= f64::from(bounds.content_x)
                        && x <= f64::from(bounds.content_x + bounds.content_width)
                        && y >= f64::from(bounds.content_y)
                        && y <= f64::from(bounds.content_y + bounds.content_height))
            })
            .map(|bounds| bounds.id)
    }

    pub fn active_overlay_dismiss_target(&self) -> Option<ViewId> {
        self.overlay_dismiss_bounds
            .last()
            .filter(|bounds| bounds.escape_dismiss)
            .map(|bounds| bounds.id)
    }

    /// Ends the current pointer press; only returns a button if released inside it.
    pub fn end_button_press(&mut self, x: f64, y: f64) -> Option<ViewId> {
        let path = self.press.pointer_target().cloned()?;
        let bounds = self
            .button_bounds
            .iter()
            .find(|bounds| bounds.identity == path)?;
        let inside = !bounds.disabled && contains(bounds, x, y);
        let _ = crate::press_machine::step(
            &mut self.press,
            crate::press_machine::PressEvent::PointerUp(inside.then_some(path.clone())),
        );
        bounds.pressed.set(false);
        inside.then_some(bounds.id)
    }

    pub fn cancel_button_press(&mut self) -> bool {
        let Some(path) = self.press.pointer_target().cloned() else {
            return false;
        };
        let _ = crate::press_machine::step(&mut self.press, crate::press_machine::PressEvent::PointerCancel);
        if let Some(bounds) = self
            .button_bounds
            .iter()
            .find(|bounds| bounds.identity == path)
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
        let Some(bounds) = self
            .button_bounds
            .iter()
            .find(|bounds| &bounds.identity == path && !bounds.disabled)
        else {
            return false;
        };
        bounds.pressed.set(true);
        let _ = crate::press_machine::step(
            &mut self.press,
            crate::press_machine::PressEvent::KeyboardDown(bounds.identity.clone()),
        );
        true
    }

    /// Clears the pressed appearance when the activating key is released.
    pub fn release_focused_button(&mut self) -> bool {
        let Some(path) = self.press.keyboard_target().cloned() else {
            return false;
        };
        let _ = crate::press_machine::step(&mut self.press, crate::press_machine::PressEvent::KeyboardUp);
        if let Some(bounds) = self
            .button_bounds
            .iter()
            .find(|bounds| bounds.identity == path)
        {
            bounds.pressed.set(false);
        }
        true
    }

    pub fn clear_hover(&mut self) -> bool {
        let mut changed = self.cancel_button_press();
        changed |= self.hovered_scrollbar.take().is_some();
        let mut active = self
            .active_hover_actions
            .iter()
            .map(|(identity, active)| (identity.clone(), active.clone()))
            .collect::<Vec<_>>();
        active.sort_by_key(|(_, active)| std::cmp::Reverse(active.id.0));
        let now = self.animation_now();
        let mut exited_groups = std::collections::HashSet::new();
        for (identity, mut active) in active {
            if active.exit_delay.is_zero() {
                self.active_hover_actions.remove(&identity);
                let first_group_exit = active
                    .hover_group_id
                    .as_ref()
                    .is_none_or(|group| exited_groups.insert(group.clone()));
                if first_group_exit && let Some(action_id) = active.exit_action_id {
                    self.pending_hover_actions.push((active.id, action_id));
                }
            } else if active.exit_deadline.is_none() {
                active.exit_deadline = Some(now + active.exit_delay);
                self.active_hover_actions.insert(identity, active);
            }
            changed = true;
        }
        if let Some(previous) = self.hovered_card.take() {
            self.retarget_card_hover(&previous, 0.0);
            changed = true;
        }
        let previous_visible_tooltip = self.visible_tooltip.clone();
        changed |= self.tooltip_hover_since.take().is_some();
        let focused_tooltip = self
            .focused_tooltip_since
            .as_ref()
            .filter(|tooltip| {
                self.focused_identity()
                    .is_some_and(|focused| focused.segments.starts_with(&tooltip.identity.segments))
            })
            .cloned();
        if let Some(tooltip) = &focused_tooltip
            && now.saturating_duration_since(tooltip.since) >= tooltip.delay
        {
            self.visible_tooltip = Some(tooltip.identity.clone());
        } else if self.visible_tooltip.as_ref().is_some_and(|visible| {
            focused_tooltip
                .as_ref()
                .is_none_or(|focus| &focus.identity != visible)
        }) {
            self.visible_tooltip = None;
        }
        changed |= self.visible_tooltip != previous_visible_tooltip;
        let mut unhovered_buttons = Vec::new();
        for bounds in &self.button_bounds {
            if bounds.hovered.get() {
                bounds.hovered.set(false);
                unhovered_buttons.push(bounds.identity.clone());
                changed = true;
            }
        }
        for identity in unhovered_buttons {
            self.retarget_button_hover(&identity, 0.0);
        }
        // Leaving the native window is a hard visibility boundary. Do not
        // leave a half-faded control on screen if the window stops receiving
        // animation frames while unfocused or occluded.
        self.snap_hover_visual_tweens();
        changed
    }

    /// Clears hover immediately when the window loses focus or is suspended.
    pub(crate) fn clear_hover_immediately(&mut self) -> bool {
        let mut changed = self.cancel_button_press();
        changed |= self.hovered_scrollbar.take().is_some();
        let mut active = self
            .active_hover_actions
            .drain()
            .map(|(_, active)| active)
            .collect::<Vec<_>>();
        active.sort_by_key(|active| std::cmp::Reverse(active.id.0));
        let mut exited_groups = std::collections::HashSet::new();
        for active in active {
            let first_group_exit = active
                .hover_group_id
                .as_ref()
                .is_none_or(|group| exited_groups.insert(group.clone()));
            if first_group_exit && let Some(action_id) = active.exit_action_id {
                self.pending_hover_actions.push((active.id, action_id));
            }
            changed = true;
        }
        changed |= self.clear_hover_visual_state();
        changed
    }

    fn clear_hover_visual_state(&mut self) -> bool {
        let mut changed = false;
        if let Some(previous) = self.hovered_card.take() {
            self.retarget_card_hover(&previous, 0.0);
            changed = true;
        }
        changed |= self.tooltip_hover_since.take().is_some();
        changed |= self.focused_tooltip_since.take().is_some();
        changed |= self.visible_tooltip.take().is_some();
        let mut unhovered_buttons = Vec::new();
        for bounds in &self.button_bounds {
            if bounds.hovered.get() {
                bounds.hovered.set(false);
                unhovered_buttons.push(bounds.identity.clone());
                changed = true;
            }
        }
        for identity in unhovered_buttons {
            self.retarget_button_hover(&identity, 0.0);
        }
        self.snap_hover_visual_tweens();
        changed
    }

    fn snap_hover_visual_tweens(&mut self) {
        self.button_hover_tweens.clear();
        self.card_hover_tweens.clear();
        self.scrollbar_hover_tweens.clear();
    }

    fn retarget_scrollbar_hover(&mut self, identity: &crate::view::NodePath, target: f32) {
        if self.reduced_motion {
            self.scrollbar_hover_tweens.remove(identity);
            return;
        }
        let now = self.animation_now();
        let from = self
            .scrollbar_hover_tweens
            .get(identity)
            .map_or(if target > 0.5 { 0.0 } else { 1.0 }, |tween| {
                tween.sample(now)
            });
        let mut animation = crate::view::AnimationSpec::preset(crate::view::MotionPreset::Hover);
        // Scrollbar visibility is a theme-level choice; keep its fade timing
        // independent from the shared control-hover animation preset.
        animation.duration_ms = self.theme.scrollbar_fade_duration_ms;
        let tween = SplitPaneTween {
            target,
            from,
            started: now,
            duration: self.animation_duration(animation.duration_ms),
            easing: animation.easing,
        };
        if tween.duration.is_zero() || (from - target).abs() < f32::EPSILON {
            self.scrollbar_hover_tweens.remove(identity);
        } else {
            self.scrollbar_hover_tweens.insert(identity.clone(), tween);
        }
    }

    pub(in crate::widgets) fn sample_scrollbar_hover(
        &mut self,
        identity: &crate::view::NodePath,
    ) -> f32 {
        let target: f32 = if self.hovered_scrollbar.as_ref() == Some(identity)
            || self
                .active_scroll_thumb
                .as_ref()
                .is_some_and(|drag| &drag.identity == identity)
        {
            1.0
        } else {
            0.0
        };
        if self.reduced_motion {
            self.scrollbar_hover_tweens.remove(identity);
            return target.max(self.scrollbar_activity_visibility());
        }
        let now = self.animation_now();
        let Some(tween) = self.scrollbar_hover_tweens.get(identity) else {
            return target.max(self.scrollbar_activity_visibility());
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.scrollbar_hover_tweens.remove(identity);
            target.max(self.scrollbar_activity_visibility())
        } else {
            tween
                .sample(now)
                .clamp(0.0, 1.0)
                .max(self.scrollbar_activity_visibility())
        }
    }

    fn scrollbar_activity_visibility(&self) -> f32 {
        if !self.theme.scrollbar_auto_hide {
            return 0.0;
        }
        let Some(last_scroll) = self.last_scroll_event else {
            return 0.0;
        };
        let elapsed = self.animation_now().saturating_duration_since(last_scroll);
        let delay = std::time::Duration::from_millis(u64::from(
            self.theme.scrollbar_auto_hide_delay_ms.min(5_000),
        ));
        if elapsed <= delay {
            return 1.0;
        }
        if self.reduced_motion {
            return 0.0;
        }
        let fade = self.animation_duration(self.theme.scrollbar_fade_duration_ms.min(2_000));
        if fade.is_zero() {
            return 0.0;
        }
        (1.0 - elapsed.saturating_sub(delay).as_secs_f32() / fade.as_secs_f32()).clamp(0.0, 1.0)
    }

    fn retarget_button_hover(&mut self, identity: &crate::view::NodePath, target: f32) {
        if self.reduced_motion {
            self.button_hover_tweens.remove(identity);
            return;
        }
        let now = self.animation_now();
        let from = self
            .button_hover_tweens
            .get(identity)
            .map_or(if target > 0.5 { 0.0 } else { 1.0 }, |tween| {
                tween.sample(now)
            });
        let animation = crate::view::AnimationSpec::preset(crate::view::MotionPreset::Hover);
        let tween = SplitPaneTween {
            target,
            from,
            started: now,
            duration: self.animation_duration(animation.duration_ms),
            easing: animation.easing,
        };
        if tween.duration.is_zero() || (from - target).abs() < f32::EPSILON {
            self.button_hover_tweens.remove(identity);
        } else {
            self.button_hover_tweens.insert(identity.clone(), tween);
        }
    }

    pub(in crate::widgets) fn sample_button_hover(
        &mut self,
        identity: &crate::view::NodePath,
        hovered: bool,
    ) -> f32 {
        let target = if hovered { 1.0 } else { 0.0 };
        if self.reduced_motion {
            self.button_hover_tweens.remove(identity);
            return target;
        }
        let now = self.animation_now();
        let Some(tween) = self.button_hover_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.button_hover_tweens.remove(identity);
            target
        } else {
            tween.sample(now).clamp(0.0, 1.0)
        }
    }

    pub(in crate::widgets) fn retarget_card_hover(
        &mut self,
        identity: &crate::view::NodePath,
        target: f32,
    ) {
        if self.reduced_motion {
            self.card_hover_tweens.remove(identity);
            return;
        }
        let now = self.animation_now();
        let from = self
            .card_hover_tweens
            .get(identity)
            .map_or(if target > 0.5 { 0.0 } else { 1.0 }, |tween| {
                tween.sample(now)
            });
        let animation = crate::view::AnimationSpec::preset(crate::view::MotionPreset::Hover);
        let tween = SplitPaneTween {
            target,
            from,
            started: now,
            duration: self.animation_duration(animation.duration_ms),
            easing: animation.easing,
        };
        if tween.duration.is_zero() || (from - target).abs() < f32::EPSILON {
            self.card_hover_tweens.remove(identity);
        } else {
            self.card_hover_tweens.insert(identity.clone(), tween);
        }
    }

    pub(in crate::widgets) fn sample_card_hover(
        &mut self,
        identity: &crate::view::NodePath,
    ) -> f32 {
        let target = if self.hovered_card.as_ref() == Some(identity) {
            1.0
        } else {
            0.0
        };
        if self.reduced_motion {
            self.card_hover_tweens.remove(identity);
            return target;
        }
        let now = self.animation_now();
        let Some(tween) = self.card_hover_tweens.get(identity) else {
            return target;
        };
        if now.duration_since(tween.started) >= tween.duration {
            self.card_hover_tweens.remove(identity);
            target
        } else {
            tween.sample(now).clamp(0.0, 1.0)
        }
    }
}
