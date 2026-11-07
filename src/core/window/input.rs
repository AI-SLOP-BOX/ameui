use super::*;

fn find_tree_disclosure(
    node: &crate::view::ViewNode,
    key: &str,
    expected_label: &str,
) -> Option<(crate::view::ViewId, String)> {
    if let crate::view::ViewKind::Button {
        label,
        action_id: Some(action_id),
        action_value: Some(action_value),
        ..
    } = &node.kind
        && action_value == key
        && label == expected_label
    {
        return Some((node.id, action_id.clone()));
    }
    node.children
        .iter()
        .find_map(|child| find_tree_disclosure(child, key, expected_label))
}

fn find_tree_disclosure_for_focus(
    node: &crate::view::ViewNode,
    focused: crate::view::ViewId,
    key: &str,
    expected_label: &str,
) -> (bool, Option<(crate::view::ViewId, String)>) {
    if node.id == focused {
        return (true, None);
    }
    let mut focused_child_id = None;
    let mut nested_disclosure = None;
    for child in &node.children {
        let (contains_focus, disclosure) =
            find_tree_disclosure_for_focus(child, focused, key, expected_label);
        if contains_focus {
            focused_child_id = Some(child.id);
            nested_disclosure = disclosure;
            break;
        }
    }
    let Some(focused_child_id) = focused_child_id else {
        return (
            false,
            find_tree_disclosure(node, key, expected_label),
        );
    };

    let sibling_disclosure = node.children.iter().find_map(|sibling| {
        (sibling.id != focused_child_id)
            .then(|| find_tree_disclosure(sibling, key, expected_label))
            .flatten()
    });
    (true, sibling_disclosure.or(nested_disclosure))
}

impl<A: App> AmeApplication<A> {
    fn focused_tree_disclosure_action(
        &mut self,
        key: &str,
    ) -> Option<(crate::view::ViewId, String, String)> {
        let focused = self.runtime.widgets.focused_button_bounds()?.0;
        let tree = self.runtime.last_view_tree.as_ref()?;
        let selected = tree.node(focused)?;
        let crate::view::ViewKind::Button {
            selection_group: Some(_),
            selection_key: Some(row_key),
            ..
        } = &selected.kind
        else {
            return None;
        };
        let expected_label = match key {
            "Named(ArrowRight)" => "›",
            "Named(ArrowLeft)" => "⌄",
            _ => return None,
        };
        let (contains_focus, disclosure) = find_tree_disclosure_for_focus(
            &tree.root,
            focused,
            row_key,
            expected_label,
        );
        if !contains_focus {
            return None;
        }
        let (target, action_id) = disclosure?;
        Some((target, action_id, row_key.clone()))
    }

    pub(super) fn dispatch_widget_pointer_capture(&mut self, event: &AmeEvent) -> bool {
        let capture = self.runtime.widgets.widget_pointer_capture();
        let text_selection_capture = capture.is_none()
            && self.runtime.selecting_text
            && self.runtime.native_pointer_confined;
        if capture.is_none() && !text_selection_capture {
            return false;
        }

        match event {
            AmeEvent::PointerMoved { x, y } => {
                match capture {
                    Some(crate::widgets::WidgetPointerCapture::Slider) => {
                        if let Some((id, value)) = self.runtime.widgets.update_slider_drag(*x, *y) {
                            self.notify_slider_change(id, value);
                        }
                    }
                    Some(crate::widgets::WidgetPointerCapture::SplitPane) => {
                        if let Some((id, ratio)) =
                            self.runtime.widgets.update_split_pane_drag(*x, *y)
                        {
                            self.notify_split_pane_change(id, ratio);
                        }
                    }
                    Some(crate::widgets::WidgetPointerCapture::Scrollbar) => {
                        self.runtime.widgets.update_scroll_thumb_drag(*x, *y);
                    }
                    Some(crate::widgets::WidgetPointerCapture::TableColumn) => {
                        self.runtime.widgets.update_table_column_drag(*x);
                    }
                    None if text_selection_capture => {
                        self.runtime.widgets.select_to_point(*x, *y);
                    }
                    None => {}
                }
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
                true
            }
            AmeEvent::PointerUp {
                button: crate::event::PointerButton::Primary,
                ..
            } => {
                match capture {
                    Some(crate::widgets::WidgetPointerCapture::Slider) => {
                        self.runtime.widgets.end_slider_drag();
                    }
                    Some(crate::widgets::WidgetPointerCapture::SplitPane) => {
                        self.runtime.widgets.end_split_pane_drag();
                    }
                    Some(crate::widgets::WidgetPointerCapture::Scrollbar) => {
                        self.runtime.widgets.end_scroll_thumb_drag();
                    }
                    Some(crate::widgets::WidgetPointerCapture::TableColumn) => {
                        self.runtime.widgets.end_table_column_drag();
                    }
                    None => {}
                }
                self.runtime.selecting_text = false;
                self.runtime.text_drag_origin = None;
                self.release_pointer_after_drag();
                self.runtime.widgets.cancel_button_press();
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
                true
            }
            AmeEvent::PointerLeft => {
                self.runtime.widgets.clear_hover();
                self.notify_hover_actions();
                self.runtime.widgets.clear_inspector_pointer();
                true
            }
            _ => false,
        }
    }

    pub(super) fn refresh_pointer_cursor(&mut self) {
        let (Some(position), Some(window)) = (
            self.runtime.last_cursor_position,
            self.runtime.window.as_ref(),
        ) else {
            return;
        };
        let scale = valid_scale_factor(window.scale_factor());
        let logical_x = position.x / scale;
        let logical_y = position.y / scale;
        let widget_cursor = self.runtime.widgets.cursor_icon_at(logical_x, logical_y);
        let widget_custom_cursor = self
            .runtime
            .widgets
            .custom_cursor_id_at(logical_x, logical_y)
            .and_then(|id| self.runtime.custom_cursors.get(&id).cloned());
        let app_cursor = self.app.pointer_cursor_at(logical_x, logical_y);
        let cursor = match app_cursor {
            Some(crate::platform::PointerCursor::Custom(id)) => self
                .runtime
                .custom_cursors
                .get(&id)
                .cloned()
                .map(winit::window::Cursor::Custom)
                .unwrap_or_else(|| winit::window::Cursor::Icon(widget_cursor)),
            Some(cursor) => winit::window::Cursor::Icon(cursor.to_winit()),
            None => widget_custom_cursor
                .map(winit::window::Cursor::Custom)
                .unwrap_or_else(|| winit::window::Cursor::Icon(widget_cursor)),
        };
        if self.runtime.last_cursor_icon.as_ref() != Some(&cursor) {
            window.set_cursor(cursor.clone());
            self.runtime.last_cursor_icon = Some(cursor);
        }
    }

    pub(super) fn handle_ame_event(&mut self, event_loop: &ActiveEventLoop, event: &AmeEvent) {
        let event_dispatch_started = Instant::now();
        if !matches!(event, AmeEvent::RedrawRequested) {
            // Any intervening input/state event must rebuild the app view;
            // a pending canvas tick may not hide newly changed UI state.
            self.runtime.canvas_only_redraw = false;
        }
        // Pointer motion is frequent (especially while resizing or dragging).
        // Hover and selection changes publish their own StateChanged event, so
        // invalidating here would repaint even when the pointer crosses empty
        // space and none of the retained widgets changed.
        if !matches!(
            event,
            AmeEvent::RedrawRequested | AmeEvent::PointerMoved { .. } | AmeEvent::PointerLeft
        ) {
            self.runtime.widgets.invalidate_paint_cache();
        }
        if let AmeEvent::Key { key, pressed, .. } = event
            && key == "Named(Space)"
        {
            if !pressed {
                self.runtime.space_pan_active = false;
            } else {
                let pointer_over_canvas = self.runtime.pointer_position.is_some_and(|(x, y)| {
                    self.runtime.window.as_ref().is_some_and(|window| {
                        let scale = valid_scale_factor(window.scale_factor());
                        self.runtime
                            .widgets
                            .canvas_at(x / scale, y / scale)
                            .is_some()
                    })
                });
                // SelectableText owns selection/navigation focus, but only an
                // editable field should suppress the canvas's Space-to-pan key.
                self.runtime.space_pan_active = pointer_over_canvas
                    && !self.runtime.ime_composing
                    && !self.runtime.widgets.focused_text_editable();
            }
        }
        // Password fields keep the reveal affordance usable without a mouse.
        // Alt+R is scoped to an opted-in, focused password field and is ignored
        // during IME composition so it cannot steal a conversion keystroke.
        if let AmeEvent::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
            && key.eq_ignore_ascii_case("r")
            && modifiers.alt
            && !self.runtime.ime_composing
            && self.runtime.widgets.toggle_focused_password_reveal()
        {
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
            return;
        }
        if let AmeEvent::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
            && !self.runtime.ime_composing
            && (!self.runtime.widgets.focused_text_editable()
                || modifiers.control
                || modifiers.super_key
                || self.app.captures_keyboard_input())
            && self.app.on_shortcut(key, *modifiers)
        {
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
            return;
        }
        if self.handle_clipboard_event(event) {
            return;
        }
        if self.dispatch_canvas_key(event) {
            return;
        }
        if self.dispatch_widget_pointer_capture(event) {
            return;
        }
        if self.dispatch_canvas_pointer(event) {
            return;
        }
        if self.dispatch_canvas_scroll(event) {
            return;
        }
        if self.dispatch_canvas_gesture(event) {
            return;
        }
        match event {
            AmeEvent::Touch {
                pointer_id,
                phase,
                x,
                y,
            } => match phase {
                crate::event::TouchPhase::Started => self.handle_ame_event(
                    event_loop,
                    &AmeEvent::PointerDown {
                        button: crate::event::PointerButton::Primary,
                        x: *x,
                        y: *y,
                    },
                ),
                crate::event::TouchPhase::Moved => {
                    if self.runtime.canvas_pointer_capture.is_some() {
                        self.handle_ame_event(event_loop, &AmeEvent::PointerMoved { x: *x, y: *y });
                        return;
                    }
                    let touch_scroll = self.runtime.active_touch.as_mut().and_then(|active| {
                        if active.scrolling {
                            let claim = !active.scroll_claimed;
                            active.scroll_claimed = true;
                            Some((
                                active.start_x,
                                active.start_y,
                                active.move_delta_x,
                                active.move_delta_y,
                                claim,
                            ))
                        } else {
                            None
                        }
                    });
                    if let Some((scroll_x, scroll_y, delta_x, delta_y, claim)) = touch_scroll {
                        if claim {
                            self.runtime.selecting_text = false;
                            self.runtime.widgets.cancel_button_press();
                            self.runtime.widgets.cancel_pointer_drag();
                            self.runtime.widgets.end_slider_drag();
                            self.runtime.widgets.end_split_pane_drag();
                        }
                        if self
                            .runtime
                            .widgets
                            .touch_scroll_at_with_axes(scroll_x, scroll_y, delta_x, delta_y)
                            && let Some(window) = &self.runtime.window
                        {
                            window.request_redraw();
                        }
                    } else {
                        self.handle_ame_event(event_loop, &AmeEvent::PointerMoved { x: *x, y: *y });
                    }
                }
                crate::event::TouchPhase::Ended => {
                    if self.runtime.canvas_pointer_capture.is_some()
                        || !self.runtime.active_touch.is_some_and(|active| {
                            active.pointer_id == *pointer_id && active.scrolling
                        })
                    {
                        self.handle_ame_event(
                            event_loop,
                            &AmeEvent::PointerUp {
                                button: crate::event::PointerButton::Primary,
                                x: *x,
                                y: *y,
                            },
                        );
                    }
                }
                crate::event::TouchPhase::Cancelled => {
                    self.handle_focus_lost();
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                }
            },
            AmeEvent::CloseRequested => {
                // Do not destroy the window underneath a live modal. A
                // dismissible modal receives its normal dismiss action first;
                // a non-dismissible one remains in control until the app
                // explicitly resolves it.
                if self.runtime.widgets.has_modal_overlay() {
                    if let Some(id) = self.runtime.widgets.active_overlay_dismiss_target() {
                        self.activate_overlay_dismiss(id);
                    }
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                    return;
                }
                #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
                if close_to_tray_enabled(self.app.close_to_tray(), self.runtime.tray_icon.is_some())
                {
                    if let Some(window) = &self.runtime.window {
                        window.set_visible(false);
                    }
                    return;
                }
                if self.app.on_close_requested() || self.app.exit_requested() {
                    self.request_close(event_loop);
                } else if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            AmeEvent::FileDropped { path, x, y } => {
                let target = (*x)
                    .zip(*y)
                    .and_then(|(x, y)| self.runtime.widgets.external_drop_target_at(x, y, path));
                self.runtime.widgets.clear_external_file_drag();
                if let Some((target, action, position)) = target {
                    self.notify_drop_action(target, action, path.clone(), position);
                }
            }
            AmeEvent::Resized { width, height } if *width > 0 && *height > 0 => {
                self.schedule_resize_redraw(event_loop);
            }
            AmeEvent::PointerDown {
                button: crate::event::PointerButton::Secondary,
                x,
                y,
            } => {
                self.runtime.widgets.focus_for_text_context_menu(*x, *y);
                self.runtime.widgets.open_context_menu_at(*x, *y);
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            AmeEvent::RedrawRequested => {
                if self.runtime.frame_index == 0
                    && !self.runtime.first_redraw_diagnostic_reported
                    && std::env::var_os("AME_UI_DIAGNOSTICS").is_some()
                {
                    eprintln!("Ame UI first redraw event received");
                    self.runtime.first_redraw_diagnostic_reported = true;
                }
                let frame_started = Instant::now();
                if let Some(interaction) = &mut self.runtime.pending_interaction {
                    interaction.redraw_started_at.get_or_insert(frame_started);
                }
                self.runtime.resize_redraw_due = None;
                self.runtime.last_resize_redraw = Some(Instant::now());
                if self
                    .runtime
                    .widgets
                    .advance_scroll_animations(Instant::now())
                {
                    self.runtime.widgets.invalidate_paint_cache();
                }
                self.runtime.widgets.advance_drag_autoscroll(Instant::now());
                let mut hover_changed_after_layout = false;
                let mut hover_actions_after_layout = Vec::new();
                if let (Some(surface), Some(engine)) =
                    (&mut self.runtime.surface, &mut self.runtime.engine)
                {
                    if let Some(size) = self.runtime.pending_surface_size.take()
                        && size.width > 0
                        && size.height > 0
                        && (surface.config.width != size.width
                            || surface.config.height != size.height)
                    {
                        self.context
                            .resize_surface(surface, size.width, size.height);
                    }
                    let mut scene = Scene::new();
                    let tree_build_started = Instant::now();
                    let canvas_only_frame = std::mem::take(&mut self.runtime.canvas_only_redraw)
                        && self.runtime.last_view_tree.is_some();
                    let scale_factor = self
                        .runtime
                        .window
                        .as_ref()
                        .map_or(1.0, |window| window.scale_factor());
                    let (width, height) =
                        logical_size(surface.config.width, surface.config.height, scale_factor);
                    let viewport = Viewport { width, height };
                    let mut shared_tree_storage = None;
                    let (tree_storage, is_shared_tree, built_actions) = if canvas_only_frame {
                        let Some(tree) = self.runtime.last_view_tree.as_ref() else {
                            return;
                        };
                        (Cow::Borrowed(tree.as_ref()), false, None)
                    } else {
                        if let Ok(ranges) = self
                            .runtime
                            .widgets
                            .requested_virtual_list_ranges(&mut self.runtime.view_state)
                        {
                            self.app.set_virtual_list_ranges(&ranges);
                        }
                        let shared_tree = match self.app.try_shared_view_tree_arc() {
                            Ok(tree) => tree,
                            Err(error) => {
                                render_failure_frame(
                                    &self.context,
                                    surface,
                                    engine,
                                    &format!("failed to build shared view tree: {error}"),
                                );
                                return;
                            }
                        };
                        if let Some(tree) = shared_tree {
                            shared_tree_storage = Some(tree);
                            let Some(tree) = shared_tree_storage.as_deref() else {
                                return;
                            };
                            (Cow::Borrowed(tree), true, Some(ActionRegistry::default()))
                        } else {
                            let build_result =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    self.app
                                        .view_with_state_and_viewport(
                                            &mut self.runtime.view_state,
                                            viewport,
                                        )
                                        .build()
                                }));
                            match build_result {
                                Ok(Ok(view)) => (Cow::Owned(view.tree), false, Some(view.actions)),
                                Ok(Err(error)) => {
                                    render_failure_frame(
                                        &self.context,
                                        surface,
                                        engine,
                                        &format!("invalid view tree: {error}"),
                                    );
                                    return;
                                }
                                Err(panic_payload) => {
                                    let message = if let Some(s) =
                                        panic_payload.downcast_ref::<&str>()
                                    {
                                        s.to_string()
                                    } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                                        s.clone()
                                    } else {
                                        "unknown panic in view()".to_string()
                                    };
                                    render_failure_frame(
                                        &self.context,
                                        surface,
                                        engine,
                                        &format!("panic in view(): {message}"),
                                    );
                                    return;
                                }
                            }
                        }
                    };
                    let tree = tree_storage.as_ref();
                    let tree_build_ms = tree_build_started.elapsed().as_secs_f64() * 1000.0;
                    let (same_tree, node_count) = if canvas_only_frame {
                        (true, self.runtime.last_node_count)
                    } else if shared_tree_storage
                        .as_ref()
                        .zip(self.runtime.last_view_tree.as_ref())
                        .is_some_and(|(current, previous)| Arc::ptr_eq(current, previous))
                    {
                        // The language runtime returns the same Arc until its
                        // state or virtual-list window changes, so avoid a
                        // full structural comparison on an unchanged frame.
                        (true, self.runtime.last_node_count)
                    } else if is_shared_tree {
                        match tree.compare_with_limits(self.runtime.last_view_tree.as_deref()) {
                            Ok(result) => result,
                            Err(error) => {
                                render_failure_frame(
                                    &self.context,
                                    surface,
                                    engine,
                                    &format!("invalid shared view tree: {error}"),
                                );
                                return;
                            }
                        }
                    } else {
                        (
                            self.runtime.last_view_tree.as_deref() == Some(tree),
                            tree.node_paths().count(),
                        )
                    };
                    if !canvas_only_frame
                        && is_shared_tree
                        && !same_tree
                        && let Err(error) = tree.validate()
                    {
                        render_failure_frame(
                            &self.context,
                            surface,
                            engine,
                            &format!("invalid shared view tree: {error}"),
                        );
                        return;
                    }
                    if !canvas_only_frame && !same_tree {
                        let active_paths = tree.node_paths().cloned().collect();
                        self.runtime.view_state.retain_paths(&active_paths);
                    }
                    if !canvas_only_frame && let Some(actions) = built_actions {
                        self.runtime.actions = actions;
                    }
                    let layout_direction = self.app.layout_direction();
                    let direction_changed =
                        self.runtime.last_layout_direction != Some(layout_direction);
                    self.runtime.widgets.set_layout_direction(layout_direction);
                    self.runtime
                        .widgets
                        .set_repaint_flash_enabled(self.app.show_repaint_flash_overlay());
                    self.runtime
                        .widgets
                        .set_reduced_motion(self.app.prefers_reduced_motion());
                    let reuse_layout = same_tree
                        && self.runtime.last_layout_scale_bits
                            == Some((scale_factor as f32).to_bits())
                        && !direction_changed
                        && !self.runtime.widgets.has_active_animations();
                    let theme = self.app.theme();
                    let inspect_layout = self.app.show_layout_inspector_overlay();
                    self.runtime
                        .widgets
                        .set_layout_inspector_enabled(inspect_layout);
                    self.runtime
                        .widgets
                        .set_viewport_insets(self.app.viewport_insets());
                    let mut logical_scene = vello::Scene::new();
                    let assets = self.app.asset_store();
                    let mut canvas_record_ms = 0.0;
                    let (draw_result, canvas_texture_draws, canvas_texture_bytes_referenced) = {
                        let device_handle = &self.context.devices[surface.dev_id];
                        let mut canvas_context =
                            CanvasContext::new(&device_handle.device, &device_handle.queue, engine);
                        let mut canvas_painter =
                            |canvas_id: &str,
                             scene: &mut vello::Scene,
                             bounds: crate::app::CanvasBounds| {
                                let started = Instant::now();
                                self.app.draw_canvas(
                                    canvas_id,
                                    scene,
                                    bounds,
                                    &mut canvas_context,
                                    viewport,
                                    tree,
                                );
                                canvas_record_ms += started.elapsed().as_secs_f64() * 1000.0;
                            };
                        let result = self.runtime.widgets.draw_with_assets_and_canvas(
                            &mut logical_scene,
                            tree,
                            viewport,
                            &mut self.runtime.view_state,
                            &theme,
                            scale_factor as f32,
                            reuse_layout,
                            &assets,
                            &self.state_context,
                            &mut canvas_painter,
                        );
                        let usage = canvas_context.texture_usage();
                        (result, usage.0, usage.1)
                    };
                    if let Err(error) = draw_result {
                        render_failure_frame(
                            &self.context,
                            surface,
                            engine,
                            &format!("widget layout failed: {error}"),
                        );
                        return;
                    }
                    // Scroll changes the hit geometry only after layout. Track
                    // the stationary pointer after that pass (and through
                    // momentum frames) so hover actions follow content moving
                    // beneath it instead of waiting for another mouse event.
                    let pending_hover_recheck =
                        std::mem::take(&mut self.runtime.pending_hover_recheck);
                    if (pending_hover_recheck || self.runtime.widgets.has_active_scroll_animation())
                        && let Some((x, y)) = self.runtime.pointer_position
                    {
                        let logical_x = x / scale_factor;
                        let logical_y = y / scale_factor;
                        if self.runtime.widgets.update_hover(logical_x, logical_y) {
                            hover_changed_after_layout = true;
                            hover_actions_after_layout = self.runtime.widgets.take_hover_actions();
                        }
                    }
                    if self.runtime.widgets.take_followup_redraw_request()
                        && let Some(window) = &self.runtime.window
                    {
                        window.request_redraw();
                    }
                    for key in self.runtime.widgets.take_asset_requests() {
                        self.app.on_event(&AmeEvent::AssetRequested {
                            asset_id: key.id,
                            revision: key.revision,
                        });
                    }
                    if let Some(window) = &self.runtime.window {
                        let focused = self.runtime.widgets.focused_text_editable()
                            || self.runtime.widgets.searchable_select_open();
                        window.set_ime_allowed(focused);
                        if focused {
                            // Keep the per-frame IME refresh consistent with
                            // focus changes; password fields must never advertise
                            // ordinary text input to the platform.
                            let purpose = if self.runtime.widgets.focused_text_password() {
                                winit::window::ImePurpose::Password
                            } else {
                                winit::window::ImePurpose::Normal
                            };
                            window.set_ime_purpose(purpose);
                            if let Some((x, y, line_height)) =
                                self.runtime.widgets.ime_cursor_geometry().or_else(|| {
                                    self.runtime.widgets.select_search_ime_cursor_geometry()
                                })
                            {
                                let scale = valid_scale_factor(window.scale_factor());
                                window.set_ime_cursor_area(
                                    PhysicalPosition::new(x * scale, y * scale),
                                    PhysicalSize::new(
                                        scale.max(1.0),
                                        (line_height * scale).max(1.0),
                                    ),
                                );
                            }
                        }
                    }
                    self.app.draw_with_state(
                        &mut logical_scene,
                        viewport,
                        tree,
                        &mut self.runtime.view_state,
                    );
                    #[cfg(feature = "accessibility")]
                    if self.runtime.accessibility_active {
                        let update = self.runtime.widgets.accessibility_tree_update(
                            tree,
                            &self.runtime.accessibility_window_title,
                        );
                        if let Some(adapter) = &mut self.runtime.accesskit_adapter {
                            adapter.update_if_active(|| update);
                        }
                    }
                    // A focused descendant may have disappeared while the
                    // tree was rebuilt. Deliver its deferred focus-exit action
                    // now instead of leaving it queued for a later input event.
                    for (target, action_id) in self.runtime.widgets.take_focus_actions() {
                        self.app.on_event(&AmeEvent::ActionInvoked {
                            target,
                            action_id,
                            value: None,
                        });
                    }
                    if self.app.show_frame_metrics_overlay() {
                        self.runtime.widgets.draw_frame_metrics_overlay(
                            &mut logical_scene,
                            viewport,
                            self.runtime.last_frame_metrics.unwrap_or_default(),
                            &theme,
                        );
                    }
                    if inspect_layout {
                        self.runtime.widgets.draw_layout_inspector_overlay(
                            &mut logical_scene,
                            viewport,
                            &theme,
                        );
                    }
                    scene.append(
                        &logical_scene,
                        Some(vello::kurbo::Affine::scale(scale_factor)),
                    );
                    let ui_record_ms = (frame_started.elapsed().as_secs_f64() * 1000.0
                        - tree_build_ms
                        - canvas_record_ms)
                        .max(0.0);
                    let gpu_started = Instant::now();
                    let background = if self
                        .runtime
                        .window_config
                        .as_ref()
                        .is_some_and(|config| config.transparent)
                    {
                        Color::from_rgba8(0, 0, 0, 0)
                    } else {
                        theme.background
                    };
                    let outcome = match engine.render(&self.context, surface, &scene, background) {
                        Ok(outcome) => outcome,
                        Err(error) => {
                            if matches!(error, RenderError::SurfaceLost) {
                                engine.recover_surface(&self.context, surface);
                                if let Some(interaction) = &mut self.runtime.pending_interaction {
                                    interaction.surface_retry_count =
                                        interaction.surface_retry_count.saturating_add(1);
                                }
                                self.runtime.surface_retry_due =
                                    Some(surface_retry_deadline(Instant::now()));
                                return;
                            }
                            render_failure_frame(
                                &self.context,
                                surface,
                                engine,
                                &format!("render failed: {error}"),
                            );
                            return;
                        }
                    };
                    match outcome {
                        RenderOutcome::Presented => self.runtime.surface_retry_due = None,
                        RenderOutcome::Retry => {
                            if self.runtime.frame_index == 0
                                && !self.runtime.first_surface_result_diagnostic_reported
                                && std::env::var_os("AME_UI_DIAGNOSTICS").is_some()
                            {
                                eprintln!("Ame UI first frame deferred for surface retry");
                                self.runtime.first_surface_result_diagnostic_reported = true;
                            }
                            if let Some(interaction) = &mut self.runtime.pending_interaction {
                                interaction.surface_retry_count =
                                    interaction.surface_retry_count.saturating_add(1);
                            }
                            self.runtime.surface_retry_due =
                                Some(surface_retry_deadline(Instant::now()));
                            return;
                        }
                        RenderOutcome::Occluded => {
                            if self.runtime.frame_index == 0
                                && !self.runtime.first_surface_result_diagnostic_reported
                                && std::env::var_os("AME_UI_DIAGNOSTICS").is_some()
                            {
                                eprintln!("Ame UI first frame surface is occluded");
                                self.runtime.first_surface_result_diagnostic_reported = true;
                            }
                            self.runtime.surface_retry_due = None;
                            return;
                        }
                    }
                    let gpu_submit_ms = gpu_started.elapsed().as_secs_f64() * 1000.0;
                    let presented_at = Instant::now();
                    let frame_interval_ms = self.runtime.last_presented_frame.map_or(0.0, |last| {
                        presented_at.duration_since(last).as_secs_f64() * 1000.0
                    });
                    self.runtime.last_presented_frame = Some(presented_at);
                    self.runtime.frame_index = self.runtime.frame_index.saturating_add(1);
                    let cache = self.runtime.widgets.cache_metrics();
                    let interaction = self.runtime.pending_interaction.take();
                    let input_dispatch_ms = interaction.as_ref().map(|item| item.dispatch_ms);
                    let input_pre_dispatch_ms =
                        interaction.as_ref().map(|item| item.pre_dispatch_ms);
                    let input_to_present_ms = interaction.as_ref().map(|item| {
                        presented_at.duration_since(item.started_at).as_secs_f64() * 1000.0
                    });
                    let redraw_started = interaction.as_ref().and_then(|item| {
                        item.redraw_started_at
                            .map(|redraw| (item.started_at, redraw))
                    });
                    let input_to_redraw_start_ms = redraw_started
                        .map(|(input, redraw)| redraw.duration_since(input).as_secs_f64() * 1000.0);
                    let redraw_to_present_return_ms = redraw_started.map(|(_, redraw)| {
                        presented_at.duration_since(redraw).as_secs_f64() * 1000.0
                    });
                    let metrics = FrameMetrics {
                        frame_index: self.runtime.frame_index,
                        frames_per_second: if frame_interval_ms > 0.0 {
                            1000.0 / frame_interval_ms
                        } else {
                            0.0
                        },
                        frame_interval_ms,
                        tree_build_ms,
                        ui_record_ms,
                        canvas_record_ms,
                        reused_view_tree: canvas_only_frame,
                        canvas_texture_draws,
                        canvas_texture_bytes_referenced,
                        gpu_submit_ms,
                        input_dispatch_ms,
                        input_pre_dispatch_ms,
                        input_release_count: interaction
                            .as_ref()
                            .map(|item| item.primary_release_count),
                        input_app_event_ms: interaction.as_ref().map(|item| item.app_event_ms),
                        input_widget_dispatch_ms: interaction
                            .as_ref()
                            .map(|item| item.widget_dispatch_ms),
                        input_to_present_ms,
                        input_to_redraw_start_ms,
                        redraw_to_present_return_ms,
                        surface_retry_count: interaction
                            .as_ref()
                            .map(|item| item.surface_retry_count),
                        node_count,
                        cache,
                        slow_frame: frame_interval_ms > 16.67
                            || tree_build_ms + ui_record_ms + canvas_record_ms + gpu_submit_ms
                                > 16.67,
                    };
                    self.app.on_frame_metrics(metrics);
                    if metrics.frame_index == 1 && std::env::var_os("AME_UI_DIAGNOSTICS").is_some()
                    {
                        eprintln!(
                            "Ame UI first frame: tree={:.1}ms ui={:.1}ms canvas={:.1}ms gpu_submit+present={:.1}ms nodes={}",
                            metrics.tree_build_ms,
                            metrics.ui_record_ms,
                            metrics.canvas_record_ms,
                            metrics.gpu_submit_ms,
                            metrics.node_count,
                        );
                    }
                    if let Some(latency_ms) = metrics.input_to_present_ms
                        && latency_ms >= 100.0
                        && std::env::var_os("AME_UI_DIAGNOSTICS").is_some()
                    {
                        let redraw_wait = metrics
                            .input_to_redraw_wait_ms()
                            .map_or_else(|| "n/a".to_owned(), |value| format!("{value:.1}ms"));
                        let present_overhead = metrics
                            .redraw_present_overhead_ms()
                            .map_or_else(|| "n/a".to_owned(), |value| format!("{value:.1}ms"));
                        eprintln!(
                            "Ame UI slow click response: releases={} total={latency_ms:.1}ms pre_dispatch={:.1}ms app_event={:.1}ms widget_dispatch={:.1}ms dispatch={:.1}ms frame={:.1}ms surface_retries={} redraw_wait={redraw_wait} present_overhead={present_overhead}",
                            metrics.input_release_count.unwrap_or_default(),
                            metrics.input_pre_dispatch_ms.unwrap_or_default(),
                            metrics.input_app_event_ms.unwrap_or_default(),
                            metrics.input_widget_dispatch_ms.unwrap_or_default(),
                            metrics.input_dispatch_ms.unwrap_or_default(),
                            metrics.tree_build_ms
                                + metrics.ui_record_ms
                                + metrics.canvas_record_ms
                                + metrics.gpu_submit_ms,
                            metrics.surface_retry_count.unwrap_or_default(),
                        );
                    }
                    let frame_work_ms = metrics.tree_build_ms
                        + metrics.ui_record_ms
                        + metrics.canvas_record_ms
                        + metrics.gpu_submit_ms;
                    if frame_work_ms > 16.67 && std::env::var_os("AME_UI_DIAGNOSTICS").is_some() {
                        eprintln!(
                            "Ame UI slow frame {}: interval={:.1}ms tree={:.1}ms ui={:.1}ms canvas={:.1}ms gpu_submit+present={:.1}ms nodes={}",
                            metrics.frame_index,
                            metrics.frame_interval_ms,
                            metrics.tree_build_ms,
                            metrics.ui_record_ms,
                            metrics.canvas_record_ms,
                            metrics.gpu_submit_ms,
                            metrics.node_count
                        );
                    }
                    self.runtime.last_frame_metrics = Some(metrics);
                    if interaction.is_some()
                        && self.app.show_frame_metrics_overlay()
                        && let Some(window) = &self.runtime.window
                    {
                        // The HUD is drawn from the previous presented frame's
                        // metrics, so paint once more to expose this click's
                        // newly measured end-to-end latency.
                        window.request_redraw();
                    }
                    if metrics.frame_index == 1
                        && self.app.show_frame_metrics_overlay()
                        && let Some(window) = &self.runtime.window
                    {
                        // One follow-up paint replaces the initial "waiting"
                        // HUD with the first completed frame's measurements.
                        self.runtime.last_presented_frame = None;
                        window.request_redraw();
                    }
                    if self.runtime.widgets.has_active_scroll_animation()
                        && let Some(window) = &self.runtime.window
                    {
                        window.request_redraw();
                    }
                    if let Some(tree) = shared_tree_storage {
                        self.runtime.last_view_tree = Some(tree);
                    } else if let Cow::Owned(tree) = tree_storage {
                        self.runtime.last_view_tree = Some(Arc::new(tree));
                    }
                    if !canvas_only_frame {
                        self.runtime.last_node_count = node_count;
                    }
                    self.runtime.last_layout_scale_bits = Some((scale_factor as f32).to_bits());
                    self.runtime.last_layout_direction = Some(layout_direction);
                }
                for (target, action_id) in hover_actions_after_layout {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: None,
                    });
                }
                if hover_changed_after_layout && let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            AmeEvent::PointerDown {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            } => {
                self.runtime.text_drag_origin = None;
                if !self.app.show_layout_inspector_overlay()
                    && !self.runtime.widgets.context_menu_open()
                    && !self.runtime.widgets.select_menu_contains(*x, *y)
                    && self.runtime.widgets.toggle_password_reveal_at(*x, *y)
                {
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                } else if !self.app.show_layout_inspector_overlay()
                    && !self.runtime.widgets.context_menu_open()
                    && !self.runtime.widgets.select_menu_contains(*x, *y)
                    && let Some((id, value)) = self.runtime.widgets.clear_text_field_at(*x, *y)
                {
                    self.notify_text_change(id, value);
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                }
                if self.app.show_layout_inspector_overlay()
                    && self
                        .runtime
                        .widgets
                        .select_inspector_at(*x as f32, *y as f32)
                {
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                } else if self.runtime.widgets.context_menu_open() {
                    self.runtime.widgets.cancel_pointer_drag();
                    self.runtime.widgets.cancel_button_press();
                } else if self.runtime.widgets.select_menu_contains(*x, *y) {
                    self.runtime.selecting_text = false;
                    self.runtime.widgets.cancel_pointer_drag();
                    self.runtime.widgets.cancel_button_press();
                } else {
                    self.runtime.widgets.release_focused_button();
                    let scroll_thumb_drag_started =
                        self.runtime.widgets.begin_scrollbar_pointer(*x, *y);
                    if !scroll_thumb_drag_started {
                        self.runtime.widgets.begin_overlay_dismiss(*x, *y);
                    }
                    let slider_drag_started = if !scroll_thumb_drag_started
                        && let Some((id, value)) = self.runtime.widgets.begin_slider_drag(*x, *y)
                    {
                        self.notify_slider_change(id, value);
                        true
                    } else {
                        false
                    };
                    let split_drag_started = if !scroll_thumb_drag_started
                        && !slider_drag_started
                        && let Some((id, ratio)) =
                            self.runtime.widgets.begin_split_pane_drag(*x, *y)
                    {
                        self.notify_split_pane_change(id, ratio);
                        true
                    } else {
                        false
                    };
                    let (date_picker_handled, date_picker_repaint) = if !scroll_thumb_drag_started
                        && !slider_drag_started
                        && !split_drag_started
                    {
                        match self.runtime.widgets.click_date_picker(*x, *y) {
                            DatePickOutcome::Picked { id, date } => {
                                self.notify_date_change(id, date);
                                (true, true)
                            }
                            DatePickOutcome::Navigate { identity, direction } => {
                                self.runtime.widgets.shift_displayed_month(&identity, direction);
                                (true, true)
                            }
                            DatePickOutcome::Repaint => (true, true),
                            DatePickOutcome::Missed => (false, false),
                        }
                    } else {
                        (false, false)
                    };
                    let table_column_drag_started = !scroll_thumb_drag_started
                        && !slider_drag_started
                        && !split_drag_started
                        && !date_picker_handled
                        && self.runtime.widgets.begin_table_column_drag(*x, *y);
                    let pointer_drag_armed = if !scroll_thumb_drag_started
                        && !slider_drag_started
                        && !split_drag_started
                        && !table_column_drag_started
                        && !date_picker_handled
                    {
                        self.runtime.widgets.begin_pointer_drag(*x, *y)
                    } else {
                        false
                    };
                    if self.runtime.widgets.widget_pointer_capture().is_some()
                        || slider_drag_started
                        || split_drag_started
                        || table_column_drag_started
                        || pointer_drag_armed
                    {
                        self.confine_pointer_for_drag();
                    }
                    if scroll_thumb_drag_started {
                        self.runtime.selecting_text = false;
                    } else if split_drag_started {
                    if date_picker_repaint
                        && let Some(window) = &self.runtime.window
                    {
                        window.request_redraw();
                    }
                        self.runtime.widgets.set_focus_at(*x, *y);
                        self.runtime.selecting_text = false;
                    } else {
                        let focus_changed = self.runtime.widgets.set_focus_at(*x, *y);
                        self.runtime.selecting_text = self.runtime.widgets.has_text_focus();
                        if self.runtime.widgets.focused_text_selectable() {
                            self.runtime.text_drag_origin = Some((*x, *y));
                            let click_count = self.track_text_click(*x, *y);
                            let selected = match click_count {
                                2 => self.runtime.widgets.select_word_at(*x, *y),
                                3 => self.runtime.widgets.select_line_at(*x, *y),
                                _ => false,
                            };
                            if selected && let Some(window) = &self.runtime.window {
                                window.request_redraw();
                            }
                        } else {
                            self.runtime.text_drag_origin = None;
                            self.runtime.last_text_click = None;
                        }
                        if let Some(window) = self.runtime.window.clone() {
                            self.sync_ime_cursor_area(&window);
                            if focus_changed {
                                window.request_redraw();
                            }
                        }
                        if self.runtime.widgets.begin_button_press(*x, *y).is_some()
                            && let Some(window) = &self.runtime.window
                        {
                            window.request_redraw();
                        }
                    }
                    self.notify_focus_actions();
                }
            }
            AmeEvent::PointerUp {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            } => {
                let scroll_thumb_was_dragging = self.runtime.widgets.end_scroll_thumb_drag();
                self.release_pointer_after_drag();
                self.runtime.text_drag_origin = None;
                let (context_menu_consumed, context_action) =
                    self.runtime.widgets.activate_context_menu_at(*x, *y);
                if context_menu_consumed {
                    if let Some((target, action_id)) = context_action
                        && !self.handle_text_context_action(&action_id)
                    {
                        self.app.on_event(&AmeEvent::ActionInvoked {
                            target,
                            action_id,
                            value: None,
                        });
                    }
                    self.runtime.widgets.cancel_button_press();
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                } else {
                    self.runtime.selecting_text = false;
                    if scroll_thumb_was_dragging {
                        self.runtime.widgets.cancel_button_press();
                    } else {
                        self.runtime.widgets.end_slider_drag();
                        self.runtime.widgets.end_split_pane_drag();
                        let (was_drag, drop_action) = self.runtime.widgets.end_pointer_drag(*x, *y);
                        if was_drag {
                            self.runtime.widgets.cancel_button_press();
                            if let Some((id, action, payload, position)) = drop_action {
                                self.notify_drop_action(id, action, payload, position);
                            }
                        } else if let Some((target, url)) =
                            self.runtime.widgets.markdown_link_at(*x, *y)
                        {
                            // Keep URL policy at the host boundary: a Markdown link may
                            // be handled in-app, opened externally, or rejected by policy.
                            self.app.on_event(&AmeEvent::ActionInvoked {
                                target,
                                action_id: crate::event::MARKDOWN_LINK_ACTION_ID.to_owned(),
                                value: Some(crate::event::ActionValue::Text(url)),
                            });
                            self.runtime.widgets.cancel_button_press();
                        } else {
                            let menu_hit = self.runtime.widgets.select_menu_contains(*x, *y);
                            let (select_changed, select_value) =
                                self.runtime.widgets.activate_select_at(*x, *y);
                            if let Some(window) = &self.runtime.window
                                && select_changed
                            {
                                self.runtime.widgets.invalidate_paint_cache();
                                window.request_redraw();
                            }
                            if let Some((id, value)) = select_value {
                                self.notify_select_change(id, value);
                            } else if menu_hit {
                                self.runtime.widgets.cancel_button_press();
                            } else if let Some((target, value)) =
                                self.runtime.widgets.selection_action_at(
                                    *x,
                                    *y,
                                    self.runtime.modifiers,
                                    crate::platform::DesktopPlatform::current(),
                                )
                                && let Some(action_id) = self
                                    .runtime
                                    .last_view_tree
                                    .as_ref()
                                    .and_then(|tree| tree.node(target))
                                    .and_then(|node| match &node.kind {
                                        crate::view::ViewKind::Button {
                                            action_id: Some(action_id),
                                            ..
                                        } => Some(action_id.clone()),
                                        crate::view::ViewKind::SelectionItem {
                                            action_id, ..
                                        }
                                        | crate::view::ViewKind::RadioButton {
                                            action_id, ..
                                        } => Some(action_id.clone()),
                                        _ => None,
                                    })
                            {
                                self.app.on_event(&AmeEvent::ActionInvoked {
                                    target,
                                    action_id,
                                    value: Some(value),
                                });
                                self.runtime.widgets.cancel_button_press();
                            } else if let Some(id) = self.runtime.widgets.end_button_press(*x, *y) {
                                self.activate_control(id, *x, *y);
                            } else if let Some(id) =
                                self.runtime.widgets.end_overlay_dismiss(*x, *y)
                            {
                                self.activate_overlay_dismiss(id);
                            }
                        }
                    }
                }
            }
            AmeEvent::TextInput(text) => {
                if self.runtime.widgets.append_select_search(text) {
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                } else if let Some((id, value)) = self.runtime.widgets.insert_text(text) {
                    self.notify_text_change(id, value);
                }
            }
            AmeEvent::ImeCommit(text) => {
                if text.is_empty() {
                    if !self.runtime.widgets.clear_select_search_preedit() {
                        self.runtime.widgets.cancel_preedit();
                    }
                    if let Some(window) = self.runtime.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self.runtime.widgets.append_select_search(text) {
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                } else if let Some((id, value)) = self.runtime.widgets.insert_text(text) {
                    self.notify_text_change(id, value);
                    if let Some(window) = self.runtime.window.clone() {
                        self.sync_ime_cursor_area(&window);
                    }
                }
            }
            AmeEvent::ImePreedit { text, cursor_range } => {
                if self.runtime.widgets.searchable_select_open() {
                    self.runtime.widgets.update_select_search_preedit(text);
                    if let Some(window) = self.runtime.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                } else if self
                    .runtime
                    .widgets
                    .update_preedit(text.clone(), *cursor_range)
                    && let Some(window) = self.runtime.window.clone()
                {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if key == "Named(Escape)" && !self.runtime.ime_composing => {
                let mut cancelled = self.runtime.widgets.cancel_keyboard_drag();
                cancelled |= self.runtime.widgets.end_scroll_thumb_drag();
                if let Some((id, value)) = self.runtime.widgets.cancel_slider_drag() {
                    self.notify_slider_change(id, value);
                    cancelled = true;
                }
                if let Some((id, ratio)) = self.runtime.widgets.cancel_split_pane_drag() {
                    self.notify_split_pane_change(id, ratio);
                    cancelled = true;
                }
                if self.runtime.text_drag_origin.is_some()
                    || (self.runtime.selecting_text && self.runtime.native_pointer_confined)
                {
                    self.runtime.text_drag_origin = None;
                    self.runtime.selecting_text = false;
                    cancelled = true;
                }
                cancelled |= self.runtime.widgets.cancel_pointer_drag();
                cancelled |= self.runtime.widgets.close_select_menu();
                cancelled |= if self.runtime.widgets.context_menu_open() {
                    if self.runtime.widgets.collapse_context_submenu() {
                        true
                    } else {
                        self.runtime.widgets.close_context_menu()
                    }
                } else {
                    false
                };
                cancelled |= self.runtime.widgets.clear_inspector_selection();
                if cancelled {
                    self.runtime.widgets.cancel_button_press();
                    self.release_pointer_after_drag();
                    self.runtime.widgets.invalidate_paint_cache();
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                } else if let Some(id) = self.runtime.widgets.active_overlay_dismiss_target() {
                    self.activate_overlay_dismiss(id);
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
            } if !self.runtime.ime_composing
                && !self.runtime.widgets.has_text_focus()
                && !self.runtime.widgets.context_menu_open()
                && modifiers.is_empty()
                && matches!(key.as_str(), "Named(PageUp)" | "Named(PageDown)") =>
            {
                let direction = if key == "Named(PageDown)" { 1 } else { -1 };
                let scale = self
                    .runtime
                    .window
                    .as_ref()
                    .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
                if let Some((x, y)) = self.runtime.pointer_position
                    && self
                        .runtime
                        .widgets
                        .page_scroll_at(x / scale, y / scale, direction)
                    && let Some(window) = &self.runtime.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
            } if !self.runtime.ime_composing
                && (key == "Named(ContextMenu)" || (key == "Named(F10)" && modifiers.shift)) =>
            {
                if self.runtime.widgets.open_context_menu_for_focused()
                    && let Some(window) = &self.runtime.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if self.runtime.widgets.context_menu_open()
                && (key == "Named(ArrowDown)" || key == "Named(ArrowUp)") =>
            {
                let direction = if key == "Named(ArrowDown)" { 1 } else { -1 };
                self.runtime.widgets.move_context_menu_selection(direction);
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if self.runtime.widgets.context_menu_open()
                && (key == "Named(ArrowRight)" || key == "Named(ArrowLeft)") =>
            {
                if key == "Named(ArrowRight)" {
                    self.runtime.widgets.open_selected_context_submenu();
                } else if !self.runtime.widgets.collapse_context_submenu() {
                    self.runtime.widgets.close_context_menu();
                }
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key, pressed: true, ..
            } if self.app.show_layout_inspector_overlay()
                && !self.runtime.ime_composing
                && !self.runtime.widgets.has_text_focus()
                && !self.runtime.widgets.context_menu_open()
                && (key == "Named(ArrowDown)" || key == "Named(ArrowUp)") =>
            {
                let direction = if key == "Named(ArrowDown)" { 1 } else { -1 };
                if self.runtime.widgets.move_inspector_selection(direction)
                    && let Some(window) = &self.runtime.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if self.runtime.widgets.context_menu_open()
                && (key == "Named(Enter)" || key == "Named(Space)") =>
            {
                if let Some((target, action_id)) =
                    self.runtime.widgets.activate_context_menu_selection()
                {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: None,
                    });
                }
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
            } if key == "Named(Tab)" => {
                self.runtime.widgets.release_focused_button();
                if !self.runtime.ime_composing
                    && !self.runtime.widgets.keyboard_drag_active()
                    && self.runtime.widgets.move_focus(modifiers.shift)
                {
                    self.notify_focus_actions();
                    self.runtime.selecting_text = false;
                    if let Some(window) = self.runtime.window.clone() {
                        self.sync_ime_cursor_area(&window);
                        window.request_redraw();
                    }
                }
            }
            AmeEvent::Key {
                key,
                pressed: false,
                ..
            } if key == "Named(Enter)" || key == "Named(Space)" => {
                if self.runtime.widgets.release_focused_button()
                    && let Some(window) = &self.runtime.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat,
                ..
            } if key == "Named(Space)" && !self.runtime.ime_composing => {
                // Route Space by editability: static selectable text cannot
                // accept inserted text and must not swallow the key.
                match space_key_route(
                    self.runtime.widgets.focused_text_editable(),
                    self.runtime.space_pan_active,
                ) {
                    SpaceKeyRoute::TextEditor => {
                        if let Some((id, value)) = self.runtime.widgets.insert_text(" ") {
                            self.notify_text_change(id, value);
                        }
                    }
                    SpaceKeyRoute::CanvasPan => {}
                    SpaceKeyRoute::FocusedControl => {
                        self.activate_focused_control_for_key(
                            key,
                            true,
                            *repeat,
                            self.runtime.ime_composing,
                        );
                    }
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } if key == "Named(Enter)"
                && !self.runtime.ime_composing
                && self.runtime.widgets.searchable_select_open() =>
            {
                if let Some((id, value)) = self.runtime.widgets.commit_select_search() {
                    self.notify_select_change(id, value);
                }
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed,
                repeat,
                modifiers,
            } if should_submit_enter(key, *pressed, *repeat, self.runtime.ime_composing) => {
                if let Some(id) = self.runtime.widgets.focused_text_field_id() {
                    if self.runtime.widgets.focused_text_area()
                        && !crate::platform::DesktopPlatform::current()
                            .is_primary_modifier(*modifiers)
                    {
                        if let Some((id, value)) = self.runtime.widgets.insert_text("\n") {
                            self.notify_text_change(id, value);
                        }
                    } else {
                        self.submit_text(id);
                    }
                } else {
                    self.activate_focused_control_for_key(
                        key,
                        *pressed,
                        *repeat,
                        self.runtime.ime_composing,
                    );
                }
            }
            AmeEvent::Key {
                key, pressed: true, ..
            } if key == "Named(Backspace)"
                && !self.runtime.ime_composing
                && self.runtime.widgets.searchable_select_open() =>
            {
                self.runtime.widgets.backspace_select_search();
                if let Some(window) = &self.runtime.window {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !self.runtime.ime_composing
                && !self.runtime.widgets.has_text_focus()
                && matches!(
                    key.as_str(),
                    "Named(ArrowLeft)"
                        | "Named(ArrowDown)"
                        | "Named(ArrowRight)"
                        | "Named(ArrowUp)"
                ) =>
            {
                let direction = if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowDown)") {
                    -1.0
                } else {
                    1.0
                };
                if self.runtime.widgets.keyboard_drag_active() {
                    let drop_direction = match key.as_str() {
                        "Named(ArrowUp)" => -1,
                        "Named(ArrowDown)" => 1,
                        _ => 0,
                    };
                    if self.runtime.widgets.move_keyboard_drag(drop_direction) {
                        self.runtime.widgets.invalidate_paint_cache();
                        if let Some(window) = &self.runtime.window {
                            window.request_redraw();
                        }
                    }
                } else if matches!(key.as_str(), "Named(ArrowLeft)" | "Named(ArrowRight)")
                    && let Some((target, action_id, row_key)) =
                        self.focused_tree_disclosure_action(key)
                {
                    // Tree rows are flattened for virtualization; reuse the
                    // disclosure button's existing action so the host remains
                    // the source of truth for expanded state.
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(crate::event::ActionValue::Text(row_key)),
                    });
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                } else if matches!(key.as_str(), "Named(ArrowUp)" | "Named(ArrowDown)")
                    && let Some((id, value)) = self.runtime.widgets.move_focused_selection(
                        direction as i32,
                        *modifiers,
                        crate::platform::DesktopPlatform::current(),
                    )
                {
                    if let Some(action_id) = self
                        .runtime
                        .last_view_tree
                        .as_ref()
                        .and_then(|tree| tree.node(id))
                        .and_then(|node| match &node.kind {
                            crate::view::ViewKind::SelectionItem { action_id, .. }
                            | crate::view::ViewKind::RadioButton { action_id, .. } => {
                                Some(action_id.clone())
                            }
                            crate::view::ViewKind::Button {
                                selection_group: Some(_),
                                action_id: Some(action_id),
                                ..
                            } => Some(action_id.clone()),
                            _ => None,
                        })
                    {
                        self.app.on_event(&AmeEvent::ActionInvoked {
                            target: id,
                            action_id,
                            value: Some(value),
                        });
                    }
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                } else if let Some((id, value)) =
                    self.runtime.widgets.move_focused_select(direction as i32)
                {
                    self.notify_select_change(id, value);
                } else if let Some((id, value)) = self
                    .runtime
                    .widgets
                    .adjust_focused_slider(direction, modifiers.shift)
                {
                    self.notify_slider_change(id, value);
                    if let Some(window) = &self.runtime.window {
                        window.request_redraw();
                    }
                } else if let Some((id, ratio)) = self
                    .runtime
                    .widgets
                    .adjust_focused_split_pane(direction, modifiers.shift)
                {
                    self.notify_split_pane_change(id, ratio);
                } else {
                    let (dx, dy) = match key.as_str() {
                        "Named(ArrowLeft)" => (-1, 0),
                        "Named(ArrowRight)" => (1, 0),
                        "Named(ArrowUp)" => (0, -1),
                        "Named(ArrowDown)" => (0, 1),
                        _ => unreachable!("the outer match accepts cardinal arrows only"),
                    };
                    if self.runtime.widgets.move_focus_direction(dx, dy)
                        && let Some(window) = &self.runtime.window
                    {
                        window.request_redraw();
                    }
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if !self.runtime.ime_composing
                    && let Some((id, value)) = self.runtime.widgets.edit_key(key, *modifiers)
                {
                    self.runtime.actions.invoke_text_change(id, value.clone());
                    self.app.on_event(&AmeEvent::TextFieldChanged(id, value));
                    if let Some(action) = self.runtime.last_view_tree.as_ref().and_then(|tree| {
                        event::action_invoked(
                            tree,
                            id,
                            event::ActionKind::TextChange,
                            self.runtime
                                .widgets
                                .focused_text_value()
                                .map(event::ActionValue::Text),
                        )
                    }) {
                        self.app.on_event(&action);
                    }
                }
            }
            AmeEvent::Focused(false) => {
                self.handle_focus_lost();
            }
            AmeEvent::Focused(true) => {
                if let Some(window) = self.runtime.window.clone() {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            _ => {}
        }
        // A selection-item action can mutate the app's bound state without
        // changing focus or hover. In that case no other path necessarily
        // requests a paint, so the new screen may wait for an unrelated wake
        // from the event loop. Always schedule the release frame after a
        // primary click so navigation and other action-backed controls appear
        // immediately.
        if matches!(
            event,
            AmeEvent::PointerUp {
                button: crate::event::PointerButton::Primary,
                ..
            }
        ) {
            if let Some(window) = &self.runtime.window {
                window.request_redraw();
            }
            let dispatch_ms = event_dispatch_started.elapsed().as_secs_f64() * 1000.0;
            if dispatch_ms >= 20.0 && std::env::var_os("AME_UI_DIAGNOSTICS").is_some() {
                eprintln!("Ame UI slow primary release dispatch: {dispatch_ms:.1}ms");
            }
        }
    }
}

#[cfg(test)]
mod pointer_capture_tests {
    use super::*;
    use crate::view::{SliderView, View};

    #[derive(Clone, Default)]
    struct CaptureTestApp(std::rc::Rc<std::cell::RefCell<Vec<f32>>>);

    impl App for CaptureTestApp {
        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::SliderChanged { value, .. } = event {
                self.0.borrow_mut().push(*value);
            }
        }
    }

    #[test]
    fn slider_capture_survives_cursor_exit_routes_motion_and_releases_on_pointer_up() {
        let context = StateContext::default();
        let values = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut app = AmeApplication::new_with_id(
            CaptureTestApp(values.clone()),
            context.clone(),
            context.view_state_store(),
            0,
        );
        let tree = View::Slider(SliderView::new(0.5, 0.0, 1.0))
            .build()
            .expect("slider tree builds")
            .tree;
        app.runtime
            .widgets
            .draw(
                &mut Scene::new(),
                &tree,
                Viewport {
                    width: 360,
                    height: 120,
                },
                &mut app.runtime.view_state,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("slider renders");
        let bounds = app
            .runtime
            .widgets
            .slider_bounds(tree.root.id)
            .expect("slider bounds exist");
        let x = f64::from(bounds[0] + bounds[2] * 0.5);
        let y = f64::from(bounds[1] + bounds[3] * 0.5);
        app.runtime.widgets.begin_slider_drag(x, y);
        app.runtime.native_pointer_confined = true;
        app.runtime.pointer_position = Some((x, y));

        app.handle_pointer_left();
        assert_eq!(
            app.runtime.widgets.widget_pointer_capture(),
            Some(crate::widgets::WidgetPointerCapture::Slider),
            "leaving the client area must not cancel the captured slider"
        );
        assert!(app.runtime.native_pointer_confined);
        assert_eq!(app.runtime.pointer_position, Some((x, y)));

        assert!(
            app.dispatch_widget_pointer_capture(&AmeEvent::PointerMoved {
                x: 100_000.0,
                y: -100_000.0,
            })
        );
        assert_eq!(values.borrow().last().copied(), Some(1.0));
        assert!(app.dispatch_widget_pointer_capture(&AmeEvent::PointerUp {
            button: crate::event::PointerButton::Primary,
            x: 100_000.0,
            y: -100_000.0,
        }));
        assert_eq!(app.runtime.widgets.widget_pointer_capture(), None);
        assert!(!app.runtime.native_pointer_confined);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpaceKeyRoute {
    TextEditor,
    CanvasPan,
    FocusedControl,
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn close_to_tray_enabled(close_to_tray: bool, tray_icon_installed: bool) -> bool {
    close_to_tray && tray_icon_installed
}

fn space_key_route(text_editable: bool, space_pan_active: bool) -> SpaceKeyRoute {
    if text_editable {
        SpaceKeyRoute::TextEditor
    } else if space_pan_active {
        SpaceKeyRoute::CanvasPan
    } else {
        SpaceKeyRoute::FocusedControl
    }
}

#[cfg(test)]
mod space_key_tests {
    use super::{SpaceKeyRoute, close_to_tray_enabled, space_key_route};

    #[test]
    fn static_text_does_not_consume_space_as_text_input_or_block_canvas_pan() {
        assert_eq!(space_key_route(false, true), SpaceKeyRoute::CanvasPan);
        assert_eq!(space_key_route(false, false), SpaceKeyRoute::FocusedControl);
    }

    #[test]
    fn editable_text_keeps_space_for_text_input() {
        assert_eq!(space_key_route(true, false), SpaceKeyRoute::TextEditor);
        assert_eq!(space_key_route(true, true), SpaceKeyRoute::TextEditor);
    }

    #[test]
    fn close_hides_to_tray_only_when_requested_and_installed() {
        assert!(close_to_tray_enabled(true, true));
        assert!(!close_to_tray_enabled(true, false));
        assert!(!close_to_tray_enabled(false, true));
    }
}
