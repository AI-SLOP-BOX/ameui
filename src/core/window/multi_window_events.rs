use super::*;
use crate::app::PRIMARY_WINDOW_KEY;

pub(crate) fn sync_secondary_ime_cursor_area<A: App + ?Sized>(state: &mut SecondaryWindowState, app: &A) {
    let text_focused = state.widgets.focused_text_editable();
    let canvas_focused = !text_focused && super::secondary_canvas::ime_active(state, app);
    let focused = text_focused
        || canvas_focused
        || state.widgets.searchable_select_open()
        || state.widgets.palette_focused();
    if state.last_ime_allowed != Some(focused) {
        state.window.set_ime_allowed(focused);
        state.last_ime_allowed = Some(focused);
        state.last_ime_cursor_area = None;
    }
    if !focused {
        state.last_ime_cursor_area = None;
        return;
    }
    let purpose = if state.widgets.focused_field_is_password() {
        winit::window::ImePurpose::Password
    } else {
        winit::window::ImePurpose::Normal
    };
    state.window.set_ime_purpose(purpose);
    let scale = valid_scale_factor(state.window.scale_factor());
    let area = if text_focused {
        state
            .widgets
            .ime_cursor_geometry()
            .map(|(x, y, w, h)| (x * scale, y * scale, (w * scale).max(1.0), (h * scale).max(1.0)))
    } else if canvas_focused {
        super::secondary_canvas::ime_cursor_area(state, app, scale)
    } else {
        let geom = if state.widgets.palette_focused() {
            state.widgets.palette_ime_cursor_geometry()
        } else {
            state.widgets.select_ime_cursor_geometry()
        };
        geom.map(|(x, y, w, h)| {
            (f64::from(x) * scale, f64::from(y) * scale, f64::from(w) * scale, f64::from(h) * scale)
        })
    };
    if let Some((x, y, w, h)) = area
        && state.last_ime_cursor_area != Some((x, y, w, h))
    {
        state.window.set_ime_cursor_area(
            PhysicalPosition::new(x, y),
            PhysicalSize::new(w.max(1.0), h.max(1.0)),
        );
        state.last_ime_cursor_area = Some((x, y, w, h));
    }
}



pub(crate) fn notify_secondary_text_change<A: App + ?Sized>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    id: crate::view::ViewId,
    value: String,
) {
    state.actions.invoke_text_change(id, value.clone());
    app.on_event(&AmeEvent::TextFieldChanged(id, value.clone()));
    if let Some(tree) = state.last_view_tree.as_ref()
        && let Some(action) = event::action_invoked(
            tree,
            id,
            event::ActionKind::TextChange,
            Some(event::ActionValue::Text(value)),
        )
    {
        app.on_event(&action);
    }
    state.widgets.invalidate_paint_cache();
    sync_secondary_ime_cursor_area(state, app);
    state.window.request_redraw();
}

impl MultiWindowHost {
    pub(crate) fn handle_accessibility_event<A: App>(
        &mut self,
        event: AccessKitEvent,
        app: &mut A,
    ) -> bool {
        let Some(key) = self.winit_to_key.get(&event.window_id).cloned() else {
            return false;
        };
        if key == PRIMARY_WINDOW_KEY {
            return false;
        }
        let Some(state) = self.secondary.get_mut(&key) else {
            return false;
        };
        match event.window_event {
            AccessKitWindowEvent::InitialTreeRequested => {
                state.accessibility_active = true;
                state.widgets.set_accessibility_enabled(true);
                state.window.request_redraw();
            }
            AccessKitWindowEvent::AccessibilityDeactivated => {
                state.accessibility_active = false;
                state.widgets.set_accessibility_enabled(false);
            }
            AccessKitWindowEvent::ActionRequested(request) => {
                if super::secondary_canvas::handle_a11y_action(state, app, &request) {
                    return true;
                }
                let Some(raw_id) = request.target.0.checked_sub(1) else {
                    return true;
                };
                let target_id = crate::view::ViewId(raw_id);
                match request.action {
                    accesskit::Action::Focus => {
                        if state.widgets.focus_accessibility_node(target_id) {
                            super::secondary_interactions::notify_secondary_text_focus_transitions(state);
                            sync_secondary_ime_cursor_area(state, app);
                            state.window.request_redraw();
                        }
                    }
                    accesskit::Action::Click => {
                        if let Some((cx, cy)) = state.widgets.accessibility_node_center(target_id) {
                            state.widgets.set_focus_at(cx, cy);
                            let _ = state.widgets.begin_button_press(cx, cy);
                            if let Some(clicked_id) = state.widgets.end_button_press(cx, cy) {
                                state
                                    .actions
                                    .invoke(clicked_id, PressEvent { x: cx, y: cy });
                                app.on_event(&AmeEvent::ButtonClicked(clicked_id));
                            }
                            sync_secondary_ime_cursor_area(state, app);
                            state.window.request_redraw();
                        }
                    }
                    accesskit::Action::SetValue => {
                        if let Some(accesskit::ActionData::Value(val)) = request.data
                            && state.widgets.focus_accessibility_node(target_id)
                        {
                            let is_macos = crate::platform::DesktopPlatform::current()
                                == crate::platform::DesktopPlatform::MacOs;
                            let _ = state.widgets.edit_key(
                                "a",
                                KeyModifiers {
                                    control: !is_macos,
                                    super_key: is_macos,
                                    ..KeyModifiers::default()
                                },
                            );
                            if val.is_empty() {
                                if let Some((id, next)) = state.widgets.delete_selection() {
                                    notify_secondary_text_change(state, app, id, next);
                                }
                            } else if let Some((id, next)) = state.widgets.insert_text(&val) {
                                notify_secondary_text_change(state, app, id, next);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn handle_secondary_window_event<A: App>(
        &mut self,
        winit_id: WindowId,
        event: WindowEvent,
        context: &mut RenderContext,
        engine: Option<&mut Engine>,
        primary_window: Option<&Arc<Window>>,
        app: &mut A,
        state_context: &StateContext,
        view_state: &mut ViewStateStore,
    ) -> bool {
        let Some(key) = self.winit_to_key.get(&winit_id).cloned() else {
            return false;
        };
        if key == PRIMARY_WINDOW_KEY || !self.secondary.contains_key(&key) {
            return false;
        }
        if let Some(state) = self.secondary.get_mut(&key)
            && let Some(adapter) = state.accesskit_adapter.as_mut()
        {
            adapter.process_event(&state.window, &event);
        }
        match &event {
            WindowEvent::CloseRequested => {
                if app.on_window_close_requested(&key) {
                    self.close_by_key(&key, primary_window);
                }
                return true;
            }
            WindowEvent::Focused(focused) => {
                self.handle_focus_changed(winit_id, *focused, primary_window);
                if let Some(state) = self.secondary.get_mut(&key) {
                    if !focused {
                        state.modifiers = KeyModifiers::default();
                        state.selecting_text = false;
                        state.ime_enabled = false;
                        state.ime_composing = false;
                        state.last_ime_allowed = Some(false);
                        state.last_ime_cursor_area = None;
                        state.window.set_ime_allowed(false);
                        state.widgets.cancel_preedit();
                        state.widgets.clear_hover();
                        state.widgets.cancel_button_press();
                        state.widgets.end_slider_drag();
                        state.widgets.end_split_pane_drag();
                        state.widgets.end_curve_drag();
                        state.widgets.end_gradient_drag();
                        state.widgets.end_timeline_drag(view_state);
                        state.widgets.end_table_column_drag();
                        state.widgets.end_scrollbar_drag();
                        state.last_text_click = None;
                        state.widgets.cancel_pointer_drag();
                        super::secondary_canvas::cancel_capture(state, app);
                        super::secondary_canvas::clear_hover(state, app);
                    } else {
                        sync_secondary_ime_cursor_area(state, app);
                    }
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::Resized(size) => {
                if let Some(state) = self.secondary.get_mut(&key)
                    && size.width > 0
                    && size.height > 0
                {
                    state.pending_surface_size = Some(*size);
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    let size = state.window.inner_size();
                    state.pending_surface_size =
                        Some(PhysicalSize::new(size.width.max(1), size.height.max(1)));
                    state.last_ime_cursor_area = None;
                    state.widgets.invalidate_paint_cache();
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::ThemeChanged(theme) => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    app.on_event(&AmeEvent::SystemThemeChanged {
                        dark: matches!(theme, winit::window::Theme::Dark),
                    });
                    state.widgets.invalidate_paint_cache();
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    let s = modifiers.state();
                    state.modifiers = KeyModifiers {
                        shift: s.shift_key(),
                        control: s.control_key(),
                        alt: s.alt_key(),
                        super_key: s.super_key(),
                    };
                    if app.on_modifiers_changed(state.modifiers) {
                        state.window.request_redraw();
                    }
                }
                return true;
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    state.pointer_position = Some((position.x, position.y));
                    let scale = valid_scale_factor(state.window.scale_factor());
                    let (lx, ly) = (position.x / scale, position.y / scale);
                    let mut dirty = super::secondary_canvas::dispatch_pointer(
                        state,
                        app,
                        crate::app::CanvasPointerPhase::Moved,
                        lx,
                        ly,
                        None,
                    );
                    dirty |= super::secondary_interactions::handle_secondary_move(
                        state, app, view_state, lx, ly,
                    );
                    let cursor = super::secondary_canvas::cursor_for_pointer(state, app, lx, ly);
                    state.window.set_cursor(cursor);
                    if dirty {
                        state.widgets.invalidate_paint_cache();
                        state.window.request_redraw();
                    }
                }
                return true;
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    state.pointer_position = None;
                    super::secondary_canvas::clear_hover(state, app);
                    state.widgets.clear_hover();
                    state.widgets.clear_hover_immediately();
                    state.window.set_cursor(winit::window::Cursor::Icon(
                        winit::window::CursorIcon::Default,
                    ));
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::MouseWheel { .. } => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    let scale = valid_scale_factor(state.window.scale_factor());
                    let precise = matches!(
                        event,
                        WindowEvent::MouseWheel {
                            delta: winit::event::MouseScrollDelta::PixelDelta(_),
                            ..
                        }
                    );
                    if let Some(physical) = event::translate_with_modifiers(
                        &event,
                        state.pointer_position,
                        false,
                        state.modifiers,
                    ) && let AmeEvent::Scroll { delta_x, delta_y } =
                        to_logical_event(&physical, &event, scale)
                        && let Some((px, py)) = state.pointer_position
                    {
                        let (lx, ly) = (px / scale, py / scale);
                        let dx = if delta_x == 0.0 && state.modifiers.shift {
                            delta_y
                        } else {
                            delta_x
                        };
                        let zoom_mod = state.modifiers.control
                            || state.modifiers.super_key
                            || state.modifiers.alt;
                        let (tl_consumed, tl_nav) = state.widgets.scroll_timeline_at(
                            view_state, lx, ly, dx, delta_y, zoom_mod,
                        );
                        if let Some((id, zoom, offset)) = tl_nav {
                            state.actions.invoke_timeline_zoom(id, zoom);
                            state.actions.invoke_timeline_pan(id, offset);
                            state.actions.invoke_timeline_navigation(id, zoom, offset);
                            if let Some(tree) = state.last_view_tree.as_ref()
                                && let Some(action) = event::timeline_action_invoked(
                                    tree,
                                    id,
                                    event::TimelineInput::Navigate { zoom, offset },
                                )
                            {
                                app.on_event(&action);
                            }
                        }
                        let scrolled = super::secondary_canvas::dispatch_scroll(
                            state, app, lx, ly, dx, delta_y,
                        )
                            || tl_consumed
                            || state.widgets.scroll_select_menu_at(lx, ly, delta_y)
                            || state
                                .widgets
                                .scroll_at_with_axes(lx, ly, dx, delta_y, precise);
                        if scrolled {
                            state.widgets.invalidate_paint_cache();
                            state.window.request_redraw();
                        }
                    }
                }
                return true;
            }
            WindowEvent::MouseInput {
                state: button_state,
                button,
                ..
            } => {
                let button = match button {
                    winit::event::MouseButton::Left => crate::event::PointerButton::Primary,
                    winit::event::MouseButton::Right => crate::event::PointerButton::Secondary,
                    winit::event::MouseButton::Middle => crate::event::PointerButton::Middle,
                    _ => return true,
                };
                if let Some(state) = self.secondary.get_mut(&key)
                    && let Some((px, py)) = state.pointer_position
                {
                    let scale = valid_scale_factor(state.window.scale_factor());
                    let (lx, ly) = (px / scale, py / scale);
                    match (button, button_state) {
                        (crate::event::PointerButton::Secondary, winit::event::ElementState::Pressed) => {
                            if !super::secondary_canvas::dispatch_pointer(
                                state,
                                app,
                                crate::app::CanvasPointerPhase::Down,
                                lx,
                                ly,
                                Some(crate::event::PointerButton::Secondary),
                            ) {
                                let opened = if let Some((cid, cb)) = state.widgets.canvas_at(lx, ly).map(|(id, b)| (id.to_owned(), b)) {
                                    let items = app.on_canvas_context_menu(&cid, lx - f64::from(cb.x), ly - f64::from(cb.y));
                                    !items.is_empty() && state.widgets.open_dynamic_context_menu_at(crate::view::ViewId(0), lx, ly, items)
                                } else {
                                    false
                                };
                                if !opened {
                                    state.widgets.open_context_menu_at(lx, ly);
                                }
                                state.widgets.invalidate_paint_cache();
                            }
                        }
                        (crate::event::PointerButton::Primary, winit::event::ElementState::Pressed) => {
                            if !super::secondary_canvas::dispatch_pointer(
                                state,
                                app,
                                crate::app::CanvasPointerPhase::Down,
                                lx,
                                ly,
                                Some(crate::event::PointerButton::Primary),
                            ) {
                                super::secondary_interactions::handle_secondary_press(
                                    state, app, view_state, lx, ly,
                                );
                                sync_secondary_ime_cursor_area(state, app);
                                state.widgets.invalidate_paint_cache();
                            }
                        }
                        (crate::event::PointerButton::Primary, winit::event::ElementState::Released) => {
                            state.widgets.end_scrollbar_drag();
                            if !super::secondary_canvas::dispatch_pointer(
                                state,
                                app,
                                crate::app::CanvasPointerPhase::Up,
                                lx,
                                ly,
                                Some(crate::event::PointerButton::Primary),
                            ) {
                                super::secondary_interactions::handle_secondary_release(
                                    state, app, view_state, lx, ly,
                                );
                                sync_secondary_ime_cursor_area(state, app);
                                state.widgets.invalidate_paint_cache();
                            }
                        }
                        (btn, winit::event::ElementState::Pressed) => {
                            let _ = super::secondary_canvas::dispatch_pointer(
                                state,
                                app,
                                crate::app::CanvasPointerPhase::Down,
                                lx,
                                ly,
                                Some(btn),
                            );
                        }
                        (btn, winit::event::ElementState::Released) => {
                            let _ = super::secondary_canvas::dispatch_pointer(
                                state,
                                app,
                                crate::app::CanvasPointerPhase::Up,
                                lx,
                                ly,
                                Some(btn),
                            );
                        }
                    }
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::PinchGesture { .. }
            | WindowEvent::PanGesture { .. }
            | WindowEvent::RotationGesture { .. } => {
                if let Some(state) = self.secondary.get_mut(&key)
                    && let Some(physical) = event::translate_with_modifiers(
                        &event,
                        state.pointer_position,
                        false,
                        state.modifiers,
                    )
                {
                    let scale = valid_scale_factor(state.window.scale_factor());
                    let logical = to_logical_event(&physical, &event, scale);
                    super::secondary_canvas::dispatch_gesture(state, app, &logical);
                }
                return true;
            }
            WindowEvent::Ime(ime) => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    if !super::secondary_canvas::dispatch_ime(state, app, ime) {
                        route_secondary_ime_event(state, app, view_state, ime);
                    }
                    state.ime_composing = next_ime_composition_state(state.ime_composing, ime);
                    sync_secondary_ime_cursor_area(state, app);
                    state.widgets.invalidate_paint_cache();
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::KeyboardInput { .. } => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    let scale = valid_scale_factor(state.window.scale_factor());
                    let capture_keys = state.ime_composing || app.captures_keyboard_input();
                    if let Some(physical) = event::translate_with_modifiers(
                        &event,
                        state.pointer_position,
                        capture_keys,
                        state.modifiers,
                    ) {
                        let logical = to_logical_event(&physical, &event, scale);
                        app.on_event(&logical);
                        match &logical {
                            AmeEvent::TextInput(text) => {
                                if state.widgets.context_menu_open() {
                                    state.widgets.jump_context_menu_by_prefix(text);
                                } else if !state.ime_composing
                                    && super::secondary_interactions::handle_secondary_palette_text(
                                        state, view_state, text,
                                    )
                                {
                                } else if !state.ime_composing
                                    && let Some((id, value)) = state.widgets.insert_text(text)
                                {
                                    notify_secondary_text_change(state, app, id, value);
                                }
                            }
                            AmeEvent::Key {
                                key: key_name,
                                pressed: true,
                                repeat,
                                modifiers,
                            } if !state.ime_composing => {
                                if super::secondary_canvas::dispatch_key(
                                    state, app, key_name, true, *repeat, *modifiers,
                                ) {
                                    sync_secondary_ime_cursor_area(state, app);
                                    state.window.request_redraw();
                                } else if super::secondary_canvas::handle_secondary_clipboard_shortcut(
                                    state,
                                    app,
                                    key_name,
                                    *modifiers,
                                ) {
                                    state.window.request_redraw();
                                } else if !state.widgets.focused_text_editable()
                                    && app.has_global_shortcuts()
                                    && if *repeat {
                                        app.on_shortcut_repeat(key_name, *modifiers)
                                    } else {
                                        app.on_shortcut(key_name, *modifiers)
                                    }
                                {
                                    state.window.request_redraw();
                                } else if state.widgets.context_menu_open() {
                                    match key_name.as_str() {
                                        "Named(Escape)" => { state.widgets.close_context_menu(); }
                                        "Named(ArrowDown)" => { state.widgets.move_context_menu_selection(1); }
                                        "Named(ArrowUp)" => { state.widgets.move_context_menu_selection(-1); }
                                        "Named(Home)" => { state.widgets.move_context_menu_edge(true); }
                                        "Named(End)" => { state.widgets.move_context_menu_edge(false); }
                                        "Named(Enter)" | "Named(Space)" => {
                                            if let Some((target, action_id)) = state.widgets.activate_context_menu_selection() {
                                                app.on_event(&AmeEvent::ActionInvoked { target, action_id, value: None });
                                            }
                                        }
                                        _ => {}
                                    }
                                } else if super::secondary_interactions::handle_secondary_palette_key(
                                    state, app, view_state, key_name, *repeat,
                                ) {
                                } else if key_name == "Named(Tab)" {
                                    let scopes = super::secondary_canvas::secondary_focus_scopes(state);
                                    state.widgets.move_focus_with_scopes(modifiers.shift, &scopes);
                                    super::secondary_interactions::notify_secondary_text_focus_transitions(state);
                                } else if key_name == "Named(Escape)" {
                                    let cancelled = state.widgets.close_context_menu()
                                        || state.widgets.close_select_menu()
                                        || state.widgets.cancel_pointer_drag();
                                    if !cancelled
                                        && let Some(id) = state.widgets.active_overlay_dismiss_target()
                                        && let Some(tree) = state.last_view_tree.as_ref()
                                        && let Some(action) = event::action_invoked(
                                            tree,
                                            id,
                                            event::ActionKind::OverlayDismiss,
                                            None,
                                        )
                                    {
                                        app.on_event(&action);
                                    }
                                } else if key_name == "Named(Space)" {
                                    if state.widgets.has_text_focus() {
                                        if let Some((id, value)) = state.widgets.insert_text(" ") {
                                            notify_secondary_text_change(state, app, id, value);
                                        }
                                    } else if !super::multi_window_host::handle_secondary_select_activate(state, app) {
                                        state.widgets.press_focused_button();
                                    }
                                } else if should_submit_enter(
                                    key_name,
                                    true,
                                    *repeat,
                                    state.ime_composing,
                                ) {
                                    if let Some(id) = state.widgets.focused_text_field_id() {
                                        if state.widgets.focused_text_area()
                                            && !crate::platform::DesktopPlatform::current()
                                                .is_primary_modifier(*modifiers)
                                        {
                                            if let Some((id, value)) =
                                                state.widgets.insert_text("\n")
                                            {
                                                notify_secondary_text_change(state, app, id, value);
                                            }
                                        } else {
                                            state.actions.invoke_text_submit(id);
                                            if let Some(tree) = state.last_view_tree.as_ref()
                                                && let Some(action) = event::action_invoked(
                                                    tree,
                                                    id,
                                                    event::ActionKind::TextSubmit,
                                                    state
                                                        .widgets
                                                        .focused_text_value()
                                                        .map(event::ActionValue::Text),
                                                )
                                            {
                                                app.on_event(&action);
                                            }
                                        }
                                    } else if super::multi_window_host::handle_secondary_select_activate(state, app)
                                        || state.widgets.press_focused_button()
                                    {
                                        state.window.request_redraw();
                                    }
                                } else if !state.widgets.has_text_focus()
                                    && super::secondary_canvas::handle_secondary_arrow_key(state, app, key_name, *modifiers)
                                {
                                } else if let Some((id, value)) =
                                    state.widgets.edit_key(key_name, *modifiers)
                                {
                                    notify_secondary_text_change(state, app, id, value);
                                }
                                sync_secondary_ime_cursor_area(state, app);
                                state.widgets.invalidate_paint_cache();
                                state.window.request_redraw();
                            }
                            AmeEvent::Key {
                                key: key_name,
                                pressed: false,
                                repeat,
                                modifiers,
                            } => {
                                if super::secondary_canvas::dispatch_key(
                                    state, app, key_name, false, *repeat, *modifiers,
                                ) {
                                    state.window.request_redraw();
                                } else if !state.ime_composing
                                    && app.has_global_shortcuts()
                                    && app.on_shortcut_release(key_name, *modifiers)
                                {
                                    state.window.request_redraw();
                                } else if key_name == "Named(Enter)" || key_name == "Named(Space)" {
                                    state.widgets.release_focused_button();
                                    state.window.request_redraw();
                                }
                            }
                            _ => {}
                        }
                    }
                }
                return true;
            }
            WindowEvent::DroppedFile(path) => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    state.widgets.clear_external_file_drag();
                    let scale = valid_scale_factor(state.window.scale_factor());
                    let logical_pos = state.pointer_position.map(|(x, y)| (x / scale, y / scale));
                    app.on_event(&AmeEvent::FileDropped {
                        path: path.to_string_lossy().into_owned(),
                        x: logical_pos.map(|p| p.0),
                        y: logical_pos.map(|p| p.1),
                    });
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::RedrawRequested => {
                if let Some(engine) = engine {
                    self.render_secondary(&key, context, engine, app, state_context, view_state);
                }
                return true;
            }
            _ => {}
        }
        true
    }

    pub(crate) fn render_secondary<A: App>(
        &mut self,
        key: &str,
        context: &mut RenderContext,
        engine: &mut Engine,
        app: &mut A,
        state_context: &StateContext,
        view_state: &mut ViewStateStore,
    ) {
        let Some(state) = self.secondary.get_mut(key) else {
            return;
        };
        if let Some(size) = state.pending_surface_size.take()
            && size.width > 0
            && size.height > 0
            && (state.surface.config.width != size.width
                || state.surface.config.height != size.height)
        {
            context.resize_surface(&mut state.surface, size.width, size.height);
        }
        let scale_factor = valid_scale_factor(state.window.scale_factor());
        let (width, height) = logical_size(
            state.surface.config.width,
            state.surface.config.height,
            scale_factor,
        );
        let viewport = Viewport { width, height };
        let adaptation = app.accessibility_adaptation();
        state.widgets.set_presence_enabled(adaptation.exit_retention);
        state.widgets.set_reduced_motion(adaptation.reduced_motion);
        state.widgets.set_layout_motion_interpolation(app.layout_motion_interpolation());
        state.widgets.set_high_contrast(adaptation.high_contrast || crate::platform::detect_os_high_contrast());
        let theme = app.theme();
        let config = app.window_config_for(key);
        if state.applied_title.as_deref() != Some(config.title.as_str()) {
            state.window.set_title(&config.title);
            state.applied_title = Some(config.title.clone());
        }
        let Ok(built) = app.window_view_with_state(key, view_state).build() else {
            return;
        };
        let _same_tree = state.last_view_tree.as_deref() == Some(&built.tree)
            && state.last_layout_scale_bits == Some((scale_factor as f32).to_bits());
        state.actions = built.actions;
        let mut logical_scene = Scene::new();
        let assets = app.asset_store();
        if super::secondary_canvas::render_with_canvas(
            state,
            context,
            engine,
            app,
            view_state,
            state_context,
            &built.tree,
            viewport,
            &theme,
            scale_factor,
            &assets,
            &mut logical_scene,
        )
        .is_err()
        {
            return;
        }
        if state.accessibility_active
            && let Some(adapter) = state.accesskit_adapter.as_mut()
        {
            let canvas_items = super::secondary_canvas::collect_a11y_items(&state.widgets, app);
            let update = state.widgets.accessibility_tree_update(
                &built.tree,
                &config.title,
                &canvas_items,
            );
            adapter.update_if_active(|| update);
        }
        state.last_view_tree = Some(Arc::new(built.tree));
        state.last_layout_scale_bits = Some((scale_factor as f32).to_bits());
        sync_secondary_ime_cursor_area(state, app);
        let mut physical_scene = Scene::new();
        physical_scene.append(&logical_scene, Some(Affine::scale(scale_factor)));
        if let Err(RenderError::SurfaceLost) =
            engine.render(context, &mut state.surface, &physical_scene, theme.background)
        {
            engine.recover_surface(context, &mut state.surface);
            state.window.request_redraw();
        }
    }
}
