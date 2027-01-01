use super::*;
use crate::wasm_time::Instant;

impl<A: App> UiTestHarness<A> {
    /// Send a key press to the focused text control or an app-wide shortcut.
    ///
    /// Text edits use the renderer's normal cursor, selection, undo, and redo
    /// logic. When no text control owns focus, opted-in apps receive their
    /// shortcut callback before the normalized key event, as in the window
    /// runtime.
    pub fn press_key(
        &mut self,
        key: &str,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<bool, UiTestError> {
        let event = crate::event::AmeEvent::Key {
            key: key.to_owned(),
            pressed: true,
            repeat: false,
            modifiers,
        };
        // Open searchable select menus handle Backspace, mirroring the window runtime.
        if self.renderer.searchable_select_open()
            && key == "Named(Backspace)"
            && self.renderer.select_search_backspace()
        {
            self.renderer.invalidate_paint_cache();
            self.draw_current()?;
            return Ok(true);
        }
        // Open select menus commit with Enter, mirroring the window runtime.
        if self.renderer.select_menu_open()
            && key == "Named(Enter)"
            && let Some((id, value)) = self.renderer.commit_open_select()
        {
            self.actions.invoke_select_change(id, value.clone());
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                id,
                crate::event::ActionKind::SelectChange,
                Some(crate::event::ActionValue::Text(value)),
            ) {
                self.app.on_event(&action);
            }
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
            return Ok(true);
        }
        // Palette keyboard routing mirrors the window runtime: the focused
        // palette consumes Enter, the vertical arrows, Backspace, and Escape.
        if self.renderer.palette_focused() {
            let handled = match key {
                "Named(Enter)" => self
                    .renderer
                    .commit_palette(&mut self.state)
                    .map(|(id, command_id)| {
                        self.actions.invoke_palette_selection(id, command_id);
                        true
                    })
                    .unwrap_or(false),
                "Named(ArrowDown)" | "Named(ArrowUp)" => self.renderer.palette_move_selection(
                    &mut self.state,
                    if key == "Named(ArrowDown)" { 1 } else { -1 },
                ),
                "Named(Backspace)" => self
                    .renderer
                    .palette_backspace(&mut self.state)
                    .then(|| {
                        if let Some((id, query)) =
                            self.renderer.focused_palette_query(&mut self.state)
                        {
                            self.actions.invoke_palette_query(id, query);
                        }
                    })
                    .is_some(),
                "Named(Escape)" => self.renderer.clear_palette_query(&mut self.state),
                _ => false,
            };
            if handled {
                self.renderer.invalidate_paint_cache();
                self.rebuild()?;
                return Ok(true);
            }
        }
        // Notification inbox keyboard routing mirrors the window runtime:
        // when the panel is open and no text input is focused, arrows cycle
        // the tone filter chips and Enter/Space toggles the focused chip.
        if self.renderer.notification_center_is_open()
            && self.renderer.focused_text_field_id().is_none()
            && !self.renderer.palette_focused()
        {
            if key == "Named(Escape)" {
                // Desktop closes the inbox on Escape; mirror that here.
                self.renderer.close_notification_center();
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(true);
            }
            let mut handled = false;
            match key {
                "Named(ArrowLeft)" | "Named(ArrowUp)" => {
                    handled = self.renderer.notification_panel_move(-1);
                }
                "Named(ArrowRight)" | "Named(ArrowDown)" => {
                    handled = self.renderer.notification_panel_move(1);
                }
                "Named(Tab)" => {
                    handled =
                        self.renderer
                            .notification_panel_move(if modifiers.shift { -1 } else { 1 });
                }
                "Named(Enter)" | "Named(Space)" => {
                    handled = match self.renderer.notification_panel_activate_focused() {
                        Some(crate::widgets::toast_overlay::NotificationPanelAction::Retry(
                            action_id,
                        )) => {
                            self.app
                                .on_event(&crate::event::AmeEvent::NotificationRetry { action_id });
                            true
                        }
                        Some(crate::widgets::toast_overlay::NotificationPanelAction::Cancel(
                            action_id,
                        )) => {
                            self.app
                                .on_event(&crate::event::AmeEvent::NotificationCancel {
                                    action_id,
                                });
                            true
                        }
                        Some(_) => true,
                        None => false,
                    };
                }
                _ => {}
            }
            if handled {
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(true);
            }
        }
        let has_text_target = self.renderer.focused_text_field_id().is_some();
        // Selection groups (Tree rows / selectable Table rows) mirror the
        // window pump: Up/Down move focus, Home/End jump to the group's
        // first/last row, PageUp/PageDown move ten rows, Enter activates.
        if !self.renderer.focused_text_editable() && matches!(key, "Named(Enter)" | "Named(Space)")
        {
            let activated = self.renderer.focused_button_id().and_then(|id| {
                self.tree.node(id).and_then(|node| match &node.kind {
                    crate::view::ViewKind::SelectionItem { action_id, key, .. } => {
                        Some((action_id.clone(), key.clone()))
                    }
                    _ => None,
                })
            });
            if let Some((action_id, row_key)) = activated {
                self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                    target: self.renderer.focused_button_id().expect("resolved above"),
                    action_id,
                    value: Some(crate::event::ActionValue::Text(row_key)),
                });
                self.renderer.invalidate_paint_cache();
                self.rebuild()?;
                return Ok(true);
            }
        }
        // Search-box arrows (REQ-235): when the single-line TextField is
        // focused, Up/Down navigate the selection list; the search keeps
        // focus. Mirrors the window runtime's event_keys arm.
        if self.renderer.has_text_focus()
            && !self.renderer.focused_text_area()
            && matches!(key, "Named(ArrowUp)" | "Named(ArrowDown)")
        {
            let platform = crate::platform::DesktopPlatform::current();
            if let Some((id, value)) = self.renderer.move_search_selection_focus(
                if key == "Named(ArrowDown)" { 1 } else { -1 },
                modifiers,
                platform,
            ) {
                let action_id = self.tree.node(id).and_then(|node| match &node.kind {
                    crate::view::ViewKind::SelectionItem { action_id, .. } => {
                        Some(action_id.clone())
                    }
                    _ => None,
                });
                if let Some(action_id) = action_id {
                    self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                        target: id,
                        action_id,
                        value: Some(value),
                    });
                }
                self.renderer.invalidate_paint_cache();
                self.rebuild()?;
                return Ok(true);
            }
        }
        if !self.renderer.focused_text_editable() {
            let platform = crate::platform::DesktopPlatform::current();
            let selection_move: Option<(ViewId, crate::event::ActionValue)> = match key {
                "Named(ArrowUp)" | "Named(ArrowDown)" => self.renderer.move_focused_selection(
                    if key == "Named(ArrowUp)" { -1 } else { 1 },
                    modifiers,
                    platform,
                ),
                "Named(Home)" | "Named(End)" => self.renderer.move_focused_selection_to_edge(
                    key == "Named(Home)",
                    modifiers,
                    platform,
                ),
                "Named(PageUp)" | "Named(PageDown)" => self.renderer.move_focused_selection_by(
                    if key == "Named(PageUp)" { -1 } else { 1 },
                    10,
                    modifiers,
                    platform,
                ),
                _ => None,
            };
            if let Some((id, value)) = selection_move {
                let action_id = self.tree.node(id).and_then(|node| match &node.kind {
                    crate::view::ViewKind::SelectionItem { action_id, .. } => {
                        Some(action_id.clone())
                    }
                    crate::view::ViewKind::Button {
                        action_id: Some(action_id),
                        ..
                    } => Some(action_id.clone()),
                    _ => None,
                });
                if let Some(action_id) = action_id {
                    self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                        target: id,
                        action_id,
                        value: Some(value),
                    });
                    self.renderer.invalidate_paint_cache();
                    self.rebuild()?;
                    return Ok(true);
                }
            }
        }
        if key == "Named(Tab)" {
            return self.tab_and_rebuild(modifiers.shift);
        }
        if key == "Named(Escape)" {
            if self.renderer.close_select_menu() || self.renderer.close_context_menu() {
                self.renderer.invalidate_paint_cache();
                self.draw_current()?;
                return Ok(true);
            }
            if let Some(id) = self.renderer.active_overlay_dismiss_target()
                && let Some(crate::view::ViewKind::Overlay {
                    dismiss_action_id: Some(action_id),
                }) = self.tree.node(id).map(|n| &n.kind)
            {
                let action_id = action_id.clone();
                self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                    target: id,
                    action_id,
                    value: None,
                });
                self.renderer.invalidate_paint_cache();
                self.rebuild()?;
                return Ok(true);
            }
        }
        if !self.renderer.focused_text_editable()
            && self.app.has_global_shortcuts()
            && self.app.on_shortcut(key, modifiers)
        {
            self.app_key_event_count = self.app_key_event_count.saturating_add(1);
            self.app.on_event(&event);
            self.rebuild()?;
            return Ok(true);
        }
        self.app_key_event_count = self.app_key_event_count.saturating_add(1);
        self.app.on_event(&event);
        if !has_text_target {
            return Ok(false);
        }
        if let Some((id, value)) = self.renderer.edit_key(key, modifiers) {
            self.notify_text_change(id, value);
            self.rebuild()?;
        } else {
            // Cursor-only keys still change paint state even though the value
            // callback correctly remains silent. REQ-456: the caret glide is
            // paint-time state, so bypass the scene cache for this frame.
            self.renderer.invalidate_paint_cache();
            self.draw_current()?;
        }
        Ok(true)
    }

    /// Move the synthetic pointer in logical viewport coordinates.
    ///
    /// This exercises the same renderer hover hit-testing used by the desktop
    /// event loop and emits `PointerMoved` to the app, so headless scenarios
    /// can verify hover-dependent views without relying on OS input.
    pub fn move_pointer(&mut self, x: f64, y: f64) -> Result<bool, UiTestError> {
        self.move_pointer_timed(x, y).map(|(changed, _)| changed)
    }

    /// Move the synthetic pointer while holding the given modifier keys for
    /// hover canvas events (`Enter` / `Moved`).
    pub fn move_pointer_with_modifiers(
        &mut self,
        x: f64,
        y: f64,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<bool, UiTestError> {
        self.move_pointer_timed_with_modifiers(x, y, modifiers)
            .map(|(changed, _)| changed)
    }

    fn emit_canvas_hover_phase(
        &mut self,
        canvas_id: &str,
        phase: crate::app::CanvasPointerPhase,
        x: f64,
        y: f64,
        modifiers: crate::event::KeyModifiers,
    ) -> bool {
        self.app.on_canvas_pointer_event(
            canvas_id,
            crate::app::CanvasPointerEvent {
                phase,
                kind: crate::app::CanvasPointerKind::Mouse,
                pointer_id: None,
                x,
                y,
                button: None,
                modifiers,
                pressure: None,
                tilt: None,
                coalesced_samples: Vec::new(),
                click_count: 1,
                space_pressed: false,
                delta_x: 0.0,
                delta_y: 0.0,
                locked: false,
            },
        )
    }

    /// Move the synthetic pointer and return the renderer hit-test time in ms.
    /// The timing excludes the app callback and any redraw after hover changes.
    pub fn move_pointer_timed(&mut self, x: f64, y: f64) -> Result<(bool, f64), UiTestError> {
        self.move_pointer_timed_with_modifiers(x, y, crate::event::KeyModifiers::default())
    }

    /// Like [`Self::move_pointer_timed`], but hover events carry `modifiers`.
    pub fn move_pointer_timed_with_modifiers(
        &mut self,
        x: f64,
        y: f64,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<(bool, f64), UiTestError> {
        if !x.is_finite() || !y.is_finite() {
            return Ok((false, 0.0));
        }
        self.app
            .on_event(&crate::event::AmeEvent::PointerMoved { x, y });
        let next_canvas = self
            .renderer
            .canvas_at(x, y)
            .map(|(id, bounds)| (id.to_owned(), bounds));
        let mut canvas_changed = false;
        if self.hovered_canvas.as_deref() != next_canvas.as_ref().map(|(id, _)| id.as_str()) {
            if let Some(prev_id) = self.hovered_canvas.take() {
                let (lx, ly) = self
                    .renderer
                    .canvas_bounds(&prev_id)
                    .map_or((0.0, 0.0), |b| (x - f64::from(b.x), y - f64::from(b.y)));
                canvas_changed |= self.emit_canvas_hover_phase(
                    &prev_id,
                    crate::app::CanvasPointerPhase::Leave,
                    lx,
                    ly,
                    modifiers,
                );
            }
            if let Some((new_id, bounds)) = &next_canvas {
                self.hovered_canvas = Some(new_id.clone());
                canvas_changed |= self.emit_canvas_hover_phase(
                    new_id,
                    crate::app::CanvasPointerPhase::Enter,
                    x - f64::from(bounds.x),
                    y - f64::from(bounds.y),
                    modifiers,
                );
            }
        }
        if let Some((id, bounds)) = next_canvas {
            canvas_changed |= self.emit_canvas_hover_phase(
                &id,
                crate::app::CanvasPointerPhase::Moved,
                x - f64::from(bounds.x),
                y - f64::from(bounds.y),
                modifiers,
            );
        }
        let hit_test_started = Instant::now();
        self.renderer
            .sync_canvas_tooltip_for_point(x, y, |canvas_id, lx, ly| {
                self.app.canvas_tooltip(canvas_id, lx, ly)
            });
        let changed = self.renderer.update_hover(x, y);
        let hit_test_ms = hit_test_started.elapsed().as_secs_f64() * 1000.0;
        let hover_actions = self.renderer.take_hover_actions();
        if changed || canvas_changed {
            self.draw_current()?;
        }
        for (target, action_id) in hover_actions {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
        Ok((changed, hit_test_ms))
    }

    /// Send a synthetic pointer-leave event and clear renderer hover state.
    ///
    /// Clearing both sides matters for tests that move between windows: a
    /// stale hover must not remain painted after the pointer leaves the view.
    pub fn pointer_left(&mut self) -> Result<bool, UiTestError> {
        self.app.on_event(&crate::event::AmeEvent::PointerLeft);
        let mut canvas_changed = false;
        if let Some(prev_id) = self.hovered_canvas.take() {
            canvas_changed = self.emit_canvas_hover_phase(
                &prev_id,
                crate::app::CanvasPointerPhase::Leave,
                0.0,
                0.0,
                crate::event::KeyModifiers::default(),
            );
        }
        let changed = self.renderer.clear_hover();
        if changed || canvas_changed {
            self.draw_current()?;
        }
        Ok(changed)
    }

    /// Deliver a synthetic system/hardware back request (`AmeEvent::BackRequested`),
    /// returning whether `App::on_back_requested()` requested exit.
    pub fn send_back_requested(&mut self) -> Result<bool, UiTestError> {
        self.app.on_event(&crate::event::AmeEvent::BackRequested);
        let should_exit = self.app.on_back_requested() || self.app.exit_requested();
        self.rebuild()?;
        Ok(should_exit)
    }

    /// Deliver an app-defined message (`AmeEvent::AppMessage`) and rebuild so
    /// polling/message-driven UIs can be verified headlessly (`REQ-671`).
    pub fn send_app_message(&mut self, message: &str) -> Result<(), UiTestError> {
        self.app
            .on_event(&crate::event::AmeEvent::AppMessage(message.to_owned()));
        self.rebuild()
    }

    /// Alias for [`Self::pointer_left`] used by interaction suites that read
    /// like a pointer session: move, hover, leave.
    pub fn pointer_leave(&mut self) -> Result<bool, UiTestError> {
        self.pointer_left()
    }

    /// Drag across a focused text control to create a text selection.
    ///
    /// The start hit establishes the selection anchor; the end hit moves the
    /// caret while preserving that anchor, matching native drag selection.
    pub fn drag_select_text(
        &mut self,
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
    ) -> Result<bool, UiTestError> {
        if ![start_x, start_y, end_x, end_y]
            .into_iter()
            .all(f64::is_finite)
        {
            return Ok(false);
        }
        let button = crate::event::PointerButton::Primary;
        self.app.on_event(&crate::event::AmeEvent::PointerDown {
            button,
            x: start_x,
            y: start_y,
        });
        if !self.renderer.set_focus_at(start_x, start_y) || !self.renderer.has_text_focus() {
            self.app.on_event(&crate::event::AmeEvent::PointerUp {
                button,
                x: start_x,
                y: start_y,
            });
            return Ok(false);
        }
        // Native pointer-down begins a fresh selection at the clicked point.
        self.renderer.begin_text_selection(start_x, start_y);
        self.app
            .on_event(&crate::event::AmeEvent::PointerMoved { x: end_x, y: end_y });
        let changed = self.renderer.select_to_point(end_x, end_y);
        self.app.on_event(&crate::event::AmeEvent::PointerUp {
            button,
            x: end_x,
            y: end_y,
        });
        if changed {
            self.draw_current()?;
        }
        Ok(changed)
    }

    /// REQ-055 pin: the focused text field's observed selection range
    /// `(start, end)` in byte offsets, clamped to its value, or `None`
    /// when no text field has focus.
    pub fn selection_range(&mut self) -> Option<(usize, usize)> {
        self.renderer.focused_selection_range()
    }

    /// Chooses a `Select` option by its stable option ID, mirroring the
    /// interaction path of the native dropdown.
    pub fn choose_select_option(
        &mut self,
        id: ViewId,
        option_id: &str,
    ) -> Result<bool, UiTestError> {
        let Some(node) = self.tree.node(id) else {
            return Ok(false);
        };
        let crate::view::ViewKind::Select {
            options, disabled, ..
        } = &node.kind
        else {
            return Ok(false);
        };
        if *disabled || self.layout_bounds(id).is_none() {
            return Ok(false);
        }
        let Some(option) = options.iter().find(|option| option.id == option_id) else {
            return Ok(false);
        };
        let value = option.id.clone();
        self.renderer.invalidate_paint_cache();
        self.actions.invoke_select_change(id, value.clone());
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::SelectChange,
            Some(crate::event::ActionValue::Text(value)),
        ) {
            self.app.on_event(&action);
        }
        self.rebuild()?;
        Ok(true)
    }

    /// Click the center of any pointer-activatable target in the current tree.
    pub fn click_interactive(&mut self, id: ViewId) -> Result<bool, UiTestError> {
        if let Some((x, y)) = self.renderer.palette_query_center(id) {
            return Ok(matches!(
                self.renderer.palette_pointer_down(&mut self.state, x, y),
                crate::widgets::PalettePointerOutcome::Focused(_)
                    | crate::widgets::PalettePointerOutcome::Activated(_, _)
            ));
        }
        let Some((x, y)) = self.renderer.interactive_center(id) else {
            return Ok(false);
        };
        Ok(self.click(x, y)? == Some(id) || self.renderer.focused_text_field_id() == Some(id))
    }

    /// Send a synthetic scroll gesture at a logical pointer position.
    ///
    /// `delta_x` and `delta_y` use pixel-like logical units, matching the
    /// renderer's native scroll path. Set `precise` for trackpad-style deltas;
    /// ordinary wheel input uses line-style handling.
    /// Scroll vertical `ScrollView` containers until the button with
    /// `action_id` has a visible, clickable center in the viewport (#427).
    /// Returns `Ok(true)` once revealed (or if already visible), or `Ok(false)`
    /// if the action could not be brought into view.
    pub fn reveal_action(&mut self, action_id: &str) -> Result<bool, UiTestError> {
        if let Some(id) = self.find_button_by_action(action_id)
            && self.renderer.button_visible_center(id).is_some()
        {
            return Ok(true);
        }
        let viewports = self.renderer.scroll_viewport_centers();
        for (cx, cy, step) in viewports {
            for _ in 0..32 {
                if !self.scroll_at(cx, cy, 0.0, -step, false)? {
                    break;
                }
                if let Some(id) = self.find_button_by_action(action_id)
                    && self.renderer.button_visible_center(id).is_some()
                {
                    return Ok(true);
                }
            }
            for _ in 0..32 {
                if !self.scroll_at(cx, cy, 0.0, step, false)? {
                    break;
                }
                if let Some(id) = self.find_button_by_action(action_id)
                    && self.renderer.button_visible_center(id).is_some()
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn scroll_at(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
    ) -> Result<bool, UiTestError> {
        if ![x, y, delta_x, delta_y].into_iter().all(f64::is_finite) {
            return Ok(false);
        }
        self.app
            .on_event(&crate::event::AmeEvent::Scroll { delta_x, delta_y });
        // Preserve the native routing priority so a wheel over an open
        // inspector or Select menu does not accidentally scroll the page.
        let inspector_scrolled = self.app.show_layout_inspector_overlay()
            && self
                .renderer
                .scroll_inspector_at(x as f32, y as f32, delta_y);
        let menu_scrolled =
            !inspector_scrolled && self.renderer.scroll_select_menu_at(x, y, delta_y);
        let content_scrolled = !inspector_scrolled
            && !menu_scrolled
            && self
                .renderer
                .scroll_at_with_axes(x, y, delta_x, delta_y, precise);
        if menu_scrolled {
            self.renderer.invalidate_paint_cache();
        }
        let changed = inspector_scrolled || menu_scrolled || content_scrolled;
        if changed {
            // Scrolling can move hover targets beneath a stationary pointer.
            self.renderer.update_hover(x, y);
            if content_scrolled {
                // Virtual lists may need a different window after the offset
                // changed; feed the requested ranges back exactly like the
                // native window runtime does before rebuilding.
                if let Ok(ranges) = self.renderer.requested_virtual_list_ranges(&mut self.state) {
                    self.app.set_virtual_list_ranges(&ranges);
                }
                self.rebuild()?;
            } else {
                self.draw_current()?;
            }
        }
        Ok(changed)
    }

    /// Focus the editable control under a logical pointer position.
    pub fn focus_at(&mut self, x: f64, y: f64) -> bool {
        let changed = self.renderer.set_focus_at(x, y);
        self.notify_text_focus_transitions();
        if changed {
            self.renderer.invalidate_paint_cache();
            let _ = self.draw_current();
        }
        self.renderer.has_text_focus()
    }

    /// Test/debug accessor: the focused text field's identity path.
    #[doc(hidden)]
    pub fn debug_focused_text_identity(&self) -> Option<String> {
        self.renderer
            .focused_text_field_identity()
            .map(|path| format!("{path:?}"))
    }

    /// Delivers a timeline scrub to the Rust callback and the language-neutral
    /// action path; implicit binding actions update the Float playhead state.
    pub(crate) fn notify_timeline_scrub(&mut self, id: ViewId, time: f64) {
        self.actions.invoke_timeline_scrub(id, time);
        self.dispatch_timeline_action(id, crate::event::TimelineInput::Scrub(time));
    }

    /// Delivers timeline navigation (zoom and pan offset) to attached Rust callbacks.
    pub(crate) fn notify_timeline_navigation(&mut self, id: ViewId, zoom: f32, offset: f64) {
        self.actions.invoke_timeline_zoom(id, zoom);
        self.actions.invoke_timeline_pan(id, offset);
        self.actions.invoke_timeline_navigation(id, zoom, offset);
        self.dispatch_timeline_action(id, crate::event::TimelineInput::Navigate { zoom, offset });
    }

    pub(crate) fn notify_timeline_marker_add(&mut self, id: ViewId, time: f64) {
        self.actions.invoke_timeline_marker_add(id, time);
        self.dispatch_timeline_action(id, crate::event::TimelineInput::MarkerAdd(time));
    }

    pub(crate) fn notify_timeline_marker_delete(&mut self, id: ViewId, index: usize) {
        self.actions.invoke_timeline_marker_delete(id, index);
        self.dispatch_timeline_action(id, crate::event::TimelineInput::MarkerDelete(index));
    }

    pub(crate) fn dispatch_timeline_action(
        &mut self,
        id: ViewId,
        input: crate::event::TimelineInput,
    ) {
        if let Some(action) = crate::event::timeline_action_invoked(&self.tree, id, input) {
            self.app.on_event(&action);
        }
    }
}

#[path = "harness_drag.rs"]
mod harness_drag;
pub use harness_drag::DragStepTrace;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{ButtonView, View};

    struct ReclickApp {
        step: u32,
        second_clicks: u32,
    }

    impl App for ReclickApp {
        fn view(&mut self) -> View {
            let mut items = vec![View::Button(ButtonView::new("First").action_id("first"))];
            if self.step >= 1 {
                items.push(View::Text(format!("Step {}", self.step)));
            }
            items.push(View::Button(ButtonView::new("Second").action_id("second")));
            View::VStack(items)
        }

        fn on_event(&mut self, event: &crate::event::AmeEvent) {
            if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
                match action_id.as_str() {
                    "first" => self.step += 1,
                    "second" => self.second_clicks += 1,
                    _ => {}
                }
            }
        }
    }

    struct LongScrollApp {
        hits: u32,
    }

    impl App for LongScrollApp {
        fn view(&mut self) -> View {
            let mut rows = Vec::new();
            for i in 0..25 {
                rows.push(View::Text(format!("Row {i}")));
            }
            rows.push(View::Button(
                ButtonView::new("Bottom Action").action_id("bottom_btn"),
            ));
            View::ScrollView {
                height: 220,
                follow_bottom: false,
                scroll_to: None,
                children: vec![View::VStack(rows)],
            }
        }

        fn on_event(&mut self, event: &crate::event::AmeEvent) {
            if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event
                && action_id == "bottom_btn"
            {
                self.hits += 1;
            }
        }
    }

    #[test]
    fn second_click_after_repainting_press_hits_moved_sibling() {
        let mut harness = UiTestHarness::new(
            ReclickApp {
                step: 0,
                second_clicks: 0,
            },
            Viewport {
                width: 400,
                height: 300,
            },
        )
        .expect("harness");
        let first = harness.find_button_by_action("first").expect("first");
        assert!(harness.click_button(first).expect("click first"));
        let second = harness.find_button_by_action("second").expect("second");
        assert!(harness.click_button(second).expect("click second"));
        assert_eq!(harness.app().second_clicks, 1);
    }

    #[test]
    fn reveal_action_scrolls_offscreen_button_into_view_and_clicks_it() {
        let mut harness = UiTestHarness::new(
            LongScrollApp { hits: 0 },
            Viewport {
                width: 400,
                height: 220,
            },
        )
        .expect("harness");
        assert!(harness.reveal_action("bottom_btn").expect("reveal"));
        let id = harness
            .find_button_by_action("bottom_btn")
            .expect("bottom_btn");
        assert!(harness.click_button(id).expect("click bottom_btn"));
        assert_eq!(harness.app().hits, 1);
    }
}
