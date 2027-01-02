use super::*;
use crate::app::PRIMARY_WINDOW_KEY;

#[path = "secondary_keyboard.rs"]
mod secondary_keyboard;
pub(crate) use secondary_keyboard::{notify_secondary_text_change, sync_secondary_ime_cursor_area};

pub(crate) struct SecondaryWindowEventCtx<'a, A: App> {
    pub(crate) context: &'a mut RenderContext,
    pub(crate) engine: Option<&'a mut Engine>,
    pub(crate) primary_window: Option<&'a Arc<Window>>,
    pub(crate) app: &'a mut A,
    pub(crate) state_context: &'a StateContext,
}

fn take_secondary_view_state(
    state: &mut SecondaryWindowState,
    state_context: &StateContext,
) -> ViewStateStore {
    state
        .view_state
        .take()
        .unwrap_or_else(|| state_context.view_state_store())
}

/// Resolved AccessKit target inside a secondary window's view tree.
///
/// Secondary windows share the primary renderer's stable semantic NodeIds
/// (a hash of the node's logical `NodePath`) and its synthetic-but-high-bit
/// namespaces for options, palette rows and password reveal buttons, so the
/// raw NodeId is never a `ViewId`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SecondaryA11yTarget {
    View(crate::view::ViewId),
    SelectOption {
        view_id: crate::view::ViewId,
        option_index: usize,
    },
    PaletteQuery {
        view_id: crate::view::ViewId,
    },
    PaletteCommand {
        view_id: crate::view::ViewId,
        row_index: usize,
    },
    PasswordReveal(crate::view::ViewId),
}

pub(super) fn resolve_secondary_a11y_target(
    tree: &crate::view::ViewTree,
    node_id: accesskit::NodeId,
) -> Option<SecondaryA11yTarget> {
    if node_id.0 & (1_u64 << 63) != 0 {
        use crate::widgets::accessibility::{
            SyntheticAccessibilityTarget, decode_synthetic_accessibility_target,
        };
        if let Some(target) = decode_synthetic_accessibility_target(node_id) {
            return Some(match target {
                SyntheticAccessibilityTarget::SelectOption {
                    view_id,
                    option_index,
                } => SecondaryA11yTarget::SelectOption {
                    view_id,
                    option_index,
                },
                SyntheticAccessibilityTarget::PaletteQuery { view_id } => {
                    SecondaryA11yTarget::PaletteQuery { view_id }
                }
                SyntheticAccessibilityTarget::PaletteCommand { view_id, row_index } => {
                    SecondaryA11yTarget::PaletteCommand { view_id, row_index }
                }
            });
        }
        let raw_id = (node_id.0 & !(1_u64 << 63)).checked_sub(1)?;
        return Some(SecondaryA11yTarget::PasswordReveal(crate::view::ViewId(
            raw_id,
        )));
    }
    super::actions::find_view_by_stable_a11y_id(&tree.root, node_id)
        .map(|node| SecondaryA11yTarget::View(node.id))
}

fn handle_secondary_a11y_action<A: App>(
    state: &mut SecondaryWindowState,
    app: &mut A,
    target: SecondaryA11yTarget,
    request: accesskit::ActionRequest,
) {
    use accesskit::Action;
    match target {
        SecondaryA11yTarget::View(target_id) => match request.action {
            Action::Focus => {
                if state.widgets.focus_accessibility_node(target_id) {
                    super::secondary_interactions::notify_secondary_text_focus_transitions(state);
                    sync_secondary_ime_cursor_area(state, app);
                    state.window.request_redraw();
                }
            }
            Action::Click => {
                if let Some((cx, cy)) = state.widgets.accessibility_node_center(target_id) {
                    if let Some((id, value)) = state.widgets.commit_preedit() {
                        state.ime_composing = false;
                        notify_secondary_text_change(state, app, id, value);
                    }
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
            Action::SetValue => {
                if let Some(accesskit::ActionData::Value(val)) = request.data
                    && state.widgets.focus_accessibility_node(target_id)
                {
                    state.ime_composing = false;
                    if let Some((id, next)) =
                        state.widgets.replace_focused_text(&val.into_string())
                    {
                        notify_secondary_text_change(state, app, id, next);
                    }
                    let _ = state.widgets.select_search_clear_preedit();
                    let _ = state.widgets.palette_clear_preedit();
                    state.widgets.cancel_preedit();
                    state.widgets.reset_caret_blink();
                    state.window.request_redraw();
                }
            }
            _ => {}
        },
        SecondaryA11yTarget::SelectOption {
            view_id,
            option_index,
        } => match request.action {
            Action::Click => {
                if let Some((id, value)) = state.widgets.commit_select_option(view_id, option_index)
                {
                    state.actions.invoke_select_change(id, value.clone());
                    super::secondary_interactions::emit_action(
                        state,
                        app,
                        id,
                        event::ActionKind::SelectChange,
                        Some(event::ActionValue::Text(value)),
                    );
                    state.window.request_redraw();
                }
            }
            Action::Focus => {
                if state.widgets.focus_accessibility_node(view_id) {
                    super::secondary_interactions::notify_secondary_text_focus_transitions(state);
                    sync_secondary_ime_cursor_area(state, app);
                    state.window.request_redraw();
                }
            }
            _ => {}
        },
        SecondaryA11yTarget::PaletteQuery { view_id } => match request.action {
            Action::Focus => {
                if state.widgets.focus_palette_by_id(view_id) {
                    state.widgets.reset_caret_blink();
                    state.window.request_redraw();
                }
            }
            Action::SetValue => {
                if let Some(accesskit::ActionData::Value(text)) = request.data
                    && let Some(view_state) = state.view_state.as_mut()
                    && state
                        .widgets
                        .palette_set_query(view_state, view_id, &text.to_string())
                {
                    if let Some((id, query)) = state.widgets.focused_palette_query(view_state) {
                        state.actions.invoke_palette_query(id, query);
                    }
                    state.window.request_redraw();
                }
            }
            _ => {}
        },
        SecondaryA11yTarget::PaletteCommand { view_id, row_index } => match request.action {
            Action::Click => {
                if let Some(view_state) = state.view_state.as_mut()
                    && let Some((id, command_id)) =
                        state.widgets.palette_activate_row(view_state, view_id, row_index)
                {
                    state
                        .actions
                        .invoke_palette_selection(id, command_id.clone());
                    super::secondary_interactions::emit_action(
                        state,
                        app,
                        id,
                        event::ActionKind::CommandSelect,
                        Some(event::ActionValue::Text(command_id)),
                    );
                    state.window.request_redraw();
                }
            }
            Action::Focus => {
                if state.widgets.focus_palette_by_id(view_id) {
                    state.window.request_redraw();
                }
            }
            _ => {}
        },
        SecondaryA11yTarget::PasswordReveal(view_id) => {
            if request.action == Action::Click && state.widgets.toggle_password_reveal_for(view_id) {
                state.window.request_redraw();
            }
        }
    }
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
                let Some(tree) = state.last_view_tree.clone() else {
                    return true;
                };
                let Some(target) = resolve_secondary_a11y_target(&tree, request.target_node) else {
                    return true;
                };
                handle_secondary_a11y_action(state, app, target, request);
            }
        }
        true
    }

    pub(crate) fn handle_secondary_window_event<A: App>(
        &mut self,
        winit_id: WindowId,
        event: WindowEvent,
        ctx: SecondaryWindowEventCtx<'_, A>,
    ) -> bool {
        let SecondaryWindowEventCtx {
            context,
            engine,
            primary_window,
            app,
            state_context,
        } = ctx;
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
        if matches!(event, WindowEvent::Resized(_) | WindowEvent::Moved(_))
            && let Some(state) = self.secondary.get(&key)
        {
            let window = Arc::clone(&state.window);
            self.refresh_cross_window_bounds(&window);
        }
        match &event {
            WindowEvent::CloseRequested => {
                if !self.key_is_blocked(&key) && app.on_window_close_requested(&key) {
                    self.close_by_key(&key, primary_window);
                }
                return true;
            }
            WindowEvent::Destroyed => {
                self.close_by_key(&key, primary_window);
                return true;
            }
            WindowEvent::Focused(focused) => {
                self.handle_focus_changed(winit_id, *focused, primary_window);
                if let Some(state) = self.secondary.get_mut(&key) {
                    if !focused {
                        if state.outbound_pointer_capture.on_focus_lost()
                            && state.widgets.pointer_drag_active()
                        {
                            state.widgets.cancel_pointer_drag();
                        }
                        let had_modifiers = state.modifiers != KeyModifiers::default();
                        state.modifiers = KeyModifiers::default();
                        if had_modifiers {
                            let _ = app.on_modifiers_changed(state.modifiers);
                        }
                        state.selecting_text = false;
                        state.ime_enabled = false;
                        state.ime_composing = false;
                        state.last_ime_commit_at = None;
                        state.last_ime_allowed = Some(false);
                        state.last_ime_purpose = None;
                        state.last_ime_cursor_area = None;
                        crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                            .on_pointer_activity();
                        state.window.set_ime_allowed(false);
                        let _ = state.widgets.select_search_clear_preedit();
                        let _ = state.widgets.palette_clear_preedit();
                        state.widgets.cancel_preedit();
                        state.widgets.clear_hover();
                        state.widgets.clear_hover_immediately();
                        state.widgets.release_focused_button();
                        state.widgets.cancel_button_press();
                        if let Some((id, value)) = state.widgets.end_slider_drag() {
                            super::secondary_interactions::secondary_slider_release(state, id, value);
                        }
                        state.widgets.end_split_pane_drag();
                        state.widgets.end_curve_drag();
                        state.widgets.end_gradient_drag();
                        let vs = state
                            .view_state
                            .get_or_insert_with(|| state_context.view_state_store());
                        state.widgets.end_timeline_drag(vs);
                        state.widgets.end_table_column_drag();
                        state.widgets.end_scrollbar_drag();
                        state.widgets.end_rating_drag();
                        state.last_text_click = None;
                        state.widgets.cancel_keyboard_drag();
                        state.widgets.cancel_timeline_drag();
                        super::secondary_interactions::cancel_secondary_color_coalescer(state);
                        state.widgets.cancel_color_picker_drag();
                        state.widgets.cancel_pointer_drag();
                        state.widgets.invalidate_paint_cache();
                        super::secondary_canvas::cancel_capture(state, app);
                        super::secondary_canvas::clear_hover(state, app);
                    } else {
                        if state.widgets.has_text_focus()
                            || state.widgets.palette_focused()
                            || state.widgets.searchable_select_open()
                        {
                            state.widgets.reset_caret_blink();
                        }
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
                    state.last_ime_cursor_area = None;
                    if let Some(ratio) = app.window_config_for(&key).aspect_ratio {
                        let lock = crate::platform::AspectRatioLock::new(Some(ratio as f32));
                        let _ =
                            crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                                .apply_aspect_ratio_lock(lock);
                    }
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::Moved(_) => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                        .sync_refresh_rate();
                    state.last_ime_cursor_area = None;
                    sync_secondary_ime_cursor_area(state, app);
                }
                return true;
            }
            WindowEvent::Occluded(occluded) => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    state.occluded = *occluded;
                    if !*occluded {
                        state.window.request_redraw();
                    }
                }
                return true;
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                        .sync_refresh_rate();
                    let size = state.window.inner_size();
                    if size.width > 0 && size.height > 0 {
                        state.pending_surface_size = Some(size);
                    }
                    state.last_ime_cursor_area = None;
                    state.widgets.invalidate_paint_cache();
                    state.window.request_redraw();
                    app.on_event(&AmeEvent::ScaleFactorChanged {
                        window_key: Some(key.clone()),
                        scale_factor: *scale_factor,
                    });
                    let _ = app.on_scale_factor_changed(Some(&key), *scale_factor);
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
                    dirty |= state.widgets.move_external_file_drag(lx, ly);
                    let mut vs = take_secondary_view_state(state, state_context);
                    dirty |= super::secondary_interactions::handle_secondary_move(
                        state, app, &mut vs, lx, ly,
                    );
                    state.view_state = Some(vs);
                    let cursor = super::secondary_canvas::cursor_for_pointer(state, app, lx, ly);
                    crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                        .on_pointer_activity();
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
                    if state.outbound_pointer_capture.is_active() {
                        return true;
                    }
                    super::secondary_canvas::clear_hover(state, app);
                    state.widgets.clear_hover();
                    state.widgets.clear_hover_immediately();
                    let _ = state.widgets.clear_inspector_pointer();
                    state.widgets.cancel_button_press();
                    if let Some((id, value)) = state.widgets.end_slider_drag() {
                        super::secondary_interactions::secondary_slider_release(state, id, value);
                    }
                    state.widgets.end_split_pane_drag();
                    state.widgets.end_table_column_drag();
                    state.widgets.end_scrollbar_drag();
                    state.widgets.end_curve_drag();
                    state.widgets.end_gradient_drag();
                    state.widgets.end_rating_drag();
                    state.widgets.cancel_keyboard_drag();
                    state.widgets.cancel_timeline_drag();
                    super::secondary_interactions::cancel_secondary_color_coalescer(state);
                    state.widgets.cancel_color_picker_drag();
                    state.widgets.cancel_pointer_drag();
                    super::secondary_canvas::cancel_capture(state, app);
                    crate::platform::winit_adapter::WinitWindowAdapter::new(&state.window)
                        .on_pointer_activity();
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
                        let (dx, dy) = if delta_x == 0.0 && state.modifiers.shift {
                            (delta_y, 0.0)
                        } else {
                            (delta_x, delta_y)
                        };
                        let zoom_mod = state.modifiers.control
                            || state.modifiers.super_key
                            || state.modifiers.alt;
                        let tl_view_state = state
                            .view_state
                            .get_or_insert_with(|| state_context.view_state_store());
                        let (tl_consumed, tl_nav) = state
                            .widgets
                            .scroll_timeline_at(tl_view_state, lx, ly, dx, dy, zoom_mod);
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
                        let inspector_scrolled = app.show_layout_inspector_overlay()
                            && state
                                .widgets
                                .scroll_inspector_at(lx as f32, ly as f32, delta_y);
                        let scrolled =
                            super::secondary_canvas::dispatch_scroll(state, app, lx, ly, dx, dy)
                                || tl_consumed
                                || inspector_scrolled
                                || state.widgets.scroll_select_menu_at(lx, ly, delta_y)
                                || state.widgets.scroll_at_with_axes(lx, ly, dx, dy, precise);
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
                    && let Some((px, py)) = match button_state {
                        winit::event::ElementState::Pressed => state.pointer_position,
                        winit::event::ElementState::Released => {
                            Some(state.pointer_position.unwrap_or((0.0, 0.0)))
                        }
                    }
                {
                    let scale = valid_scale_factor(state.window.scale_factor());
                    let (lx, ly) = (px / scale, py / scale);
                    match (button, button_state) {
                        (
                            crate::event::PointerButton::Secondary,
                            winit::event::ElementState::Pressed,
                        ) => {
                            if !super::secondary_canvas::dispatch_pointer(
                                state,
                                app,
                                crate::app::CanvasPointerPhase::Down,
                                lx,
                                ly,
                                Some(crate::event::PointerButton::Secondary),
                            ) {
                                let opened = if let Some(cid) =
                                    state.widgets.canvas_at(lx, ly).map(|(id, _)| id.to_owned())
                                {
                                    let (local_x, local_y) =
                                        state.widgets.canvas_local_point(&cid, lx, ly);
                                    let items = app.on_canvas_context_menu(&cid, local_x, local_y);
                                    !items.is_empty()
                                        && state.widgets.open_dynamic_context_menu_at(
                                            crate::view::ViewId(0),
                                            lx,
                                            ly,
                                            items,
                                        )
                                } else {
                                    false
                                };
                                if !opened {
                                    state.widgets.open_context_menu_at(lx, ly);
                                }
                                state.widgets.invalidate_paint_cache();
                            }
                        }
                        (
                            crate::event::PointerButton::Primary,
                            winit::event::ElementState::Pressed,
                        ) => {
                            if !super::secondary_canvas::dispatch_pointer(
                                state,
                                app,
                                crate::app::CanvasPointerPhase::Down,
                                lx,
                                ly,
                                Some(crate::event::PointerButton::Primary),
                            ) {
                                let mut vs = take_secondary_view_state(state, state_context);
                                super::secondary_interactions::handle_secondary_press(
                                    state, app, &mut vs, lx, ly,
                                );
                                state.view_state = Some(vs);
                                sync_secondary_ime_cursor_area(state, app);
                                state.widgets.invalidate_paint_cache();
                            }
                        }
                        (
                            crate::event::PointerButton::Primary,
                            winit::event::ElementState::Released,
                        ) => {
                            state.widgets.end_scrollbar_drag();
                            if !super::secondary_canvas::dispatch_pointer(
                                state,
                                app,
                                crate::app::CanvasPointerPhase::Up,
                                lx,
                                ly,
                                Some(crate::event::PointerButton::Primary),
                            ) {
                                let mut vs = take_secondary_view_state(state, state_context);
                                super::secondary_interactions::handle_secondary_release(
                                    state, app, &mut vs, lx, ly,
                                );
                                state.view_state = Some(vs);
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
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::Ime(ime) => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    let mut vs = take_secondary_view_state(state, state_context);
                    secondary_keyboard::handle_secondary_ime(state, app, &mut vs, ime);
                    state.view_state = Some(vs);
                }
                return true;
            }
            WindowEvent::KeyboardInput { .. } => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    let mut vs = take_secondary_view_state(state, state_context);
                    secondary_keyboard::handle_secondary_keyboard_input(
                        state, app, &mut vs, &event,
                    );
                    state.view_state = Some(vs);
                }
                return true;
            }
            WindowEvent::HoveredFile(path) => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    let scale = valid_scale_factor(state.window.scale_factor());
                    let logical_pos = state.pointer_position.map(|(x, y)| (x / scale, y / scale));
                    let path_str = path.to_string_lossy().into_owned();
                    app.on_event(&AmeEvent::FileDragEntered {
                        path: path_str.clone(),
                        x: logical_pos.map(|p| p.0),
                        y: logical_pos.map(|p| p.1),
                    });
                    if let Some((x, y)) = logical_pos {
                        state.widgets.update_external_file_drag(path_str, x, y);
                    }
                    state.widgets.invalidate_paint_cache();
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::HoveredFileCancelled => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    state.widgets.clear_external_file_drag();
                    app.on_event(&AmeEvent::FileDragExited);
                    state.widgets.invalidate_paint_cache();
                    state.window.request_redraw();
                }
                return true;
            }
            WindowEvent::DroppedFile(path) => {
                if let Some(state) = self.secondary.get_mut(&key) {
                    state.widgets.cancel_pointer_drag();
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
                    self.render_secondary(
                        &key,
                        context,
                        engine,
                        primary_window,
                        app,
                        state_context,
                    );
                }
                return true;
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod secondary_a11y_target_tests {
    use super::*;

    fn find_button<'a>(
        node: &'a crate::view::ViewNode,
        label: &str,
    ) -> Option<&'a crate::view::ViewNode> {
        if let crate::view::ViewKind::Button {
            label: button_label, ..
        } = &node.kind
            && button_label == label
        {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| find_button(child, label))
    }

    #[test]
    fn secondary_a11y_targets_resolve_stable_view_ids_not_raw_node_ids() {
        let tree = crate::view::View::VStack(vec![
            crate::view::View::Button(crate::view::ButtonView::new("Save").action_id("save")),
            crate::view::View::Button(crate::view::ButtonView::new("Open").action_id("open")),
        ])
        .build()
        .expect("tree builds")
        .tree;
        let save = find_button(&tree.root, "Save").expect("save button");
        let node_id = crate::widgets::accessibility::stable_accesskit_id(&save.identity);
        assert_eq!(
            resolve_secondary_a11y_target(&tree, node_id),
            Some(SecondaryA11yTarget::View(save.id)),
            "a screen-reader action on the button's semantic NodeId must reach the view"
        );
        assert_ne!(
            node_id.0.checked_sub(1),
            Some(save.id.0),
            "the semantic NodeId is a hash, not ViewId + 1"
        );
    }

    #[test]
    fn secondary_a11y_targets_decode_synthetic_namespaces() {
        let tree = crate::view::View::Text("x".to_owned())
            .build()
            .expect("tree builds")
            .tree;
        let view_id = crate::view::ViewId(7);
        assert_eq!(
            resolve_secondary_a11y_target(
                &tree,
                crate::widgets::accessibility::select_option_accesskit_id(view_id, 2)
            ),
            Some(SecondaryA11yTarget::SelectOption {
                view_id,
                option_index: 2,
            })
        );
        assert_eq!(
            resolve_secondary_a11y_target(
                &tree,
                crate::widgets::accessibility::palette_query_accesskit_id(view_id)
            ),
            Some(SecondaryA11yTarget::PaletteQuery { view_id })
        );
        assert_eq!(
            resolve_secondary_a11y_target(
                &tree,
                crate::widgets::accessibility::palette_command_accesskit_id(view_id, 3)
            ),
            Some(SecondaryA11yTarget::PaletteCommand {
                view_id,
                row_index: 3,
            })
        );
        assert_eq!(
            resolve_secondary_a11y_target(
                &tree,
                crate::widgets::accessibility::password_reveal_accesskit_id(view_id)
            ),
            Some(SecondaryA11yTarget::PasswordReveal(view_id))
        );
    }
}
