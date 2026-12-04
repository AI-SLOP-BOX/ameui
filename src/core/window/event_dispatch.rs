use super::*;

impl<A: App> AmeApplication<A> {
    pub(crate) fn handle_ame_event(&mut self, event_loop: &ActiveEventLoop, event: &AmeEvent) {
        let is_pointer = matches!(
            event,
            AmeEvent::PointerMoved { .. }
                | AmeEvent::PointerDown { .. }
                | AmeEvent::PointerUp { .. }
                | AmeEvent::StylusPointer { .. }
        );
        if !self.profile_pointer_dispatch || !is_pointer {
            self.handle_ame_event_inner(event_loop, event);
            self.notify_text_focus_transitions();
            return;
        }
        let started = Instant::now();
        self.handle_ame_event_inner(event_loop, event);
        self.notify_text_focus_transitions();
        self.pointer_dispatch_profile
            .record(started.elapsed().as_secs_f64() * 1000.0);
    }

    pub(crate) fn handle_ame_event_inner(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: &AmeEvent,
    ) {
        if matches!(event, AmeEvent::RedrawRequested) {
            self.pending_input_releases.note_redraw_started();
        }
        if !matches!(event, AmeEvent::RedrawRequested) {
            // Any intervening input/state event must rebuild the app view;
            // a pending canvas tick may not hide newly changed UI state.
            self.canvas_only_redraw = false;
        }
        // Pointer motion is frequent (especially while resizing or dragging).
        // Hover and selection changes publish their own StateChanged event, so
        // invalidating here would repaint even when the pointer crosses empty
        // space and none of the retained widgets changed.
        if !matches!(
            event,
            AmeEvent::RedrawRequested
                | AmeEvent::PointerMoved { .. }
                | AmeEvent::StylusPointer {
                    phase: crate::event::StylusPointerPhase::Moved,
                    ..
                }
                | AmeEvent::PointerLeft
        ) {
            self.widgets.invalidate_paint_cache();
        }
        if let AmeEvent::StylusPointer { x, y, .. } = event {
            self.pointer_position = Some((*x, *y));
        }
        if let AmeEvent::Key { key, pressed, .. } = event
            && key == "Named(Space)"
        {
            if !pressed {
                self.pointer_gestures.space_pan_active = false;
            } else {
                let pointer_over_canvas = self.pointer_position.is_some_and(|(x, y)| {
                    self.window.as_ref().is_some_and(|window| {
                        let scale = valid_scale_factor(window.scale_factor());
                        self.widgets.canvas_at(x / scale, y / scale).is_some()
                    })
                });
                self.pointer_gestures.space_pan_active =
                    pointer_over_canvas && !self.ime_composing && !self.widgets.has_text_focus();
            }
        }
        if let AmeEvent::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
            && !self.ime_composing
            && (self.feed_key_sequences(event)
                || (!self.widgets.focused_text_editable() && self.app.on_shortcut(key, *modifiers)))
        {
            if key == "Named(Space)" {
                // The host consumed Space as a shortcut (for example play/pause
                // in a DAW); the framework's space-pan must not also engage.
                self.pointer_gestures.space_pan_active = false;
            }
            if let Some(window) = &self.window {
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
        if self.dispatch_canvas_pointer(event) {
            return;
        }
        if let AmeEvent::StylusPointer {
            phase,
            x,
            y,
            button,
            ..
        } = event
        {
            // Pen input must remain a first-class pointer outside Canvas slots
            // too, so normal controls still receive clicks and hover updates.
            let pointer_event = match phase {
                crate::event::StylusPointerPhase::Moved => {
                    Some(AmeEvent::PointerMoved { x: *x, y: *y })
                }
                crate::event::StylusPointerPhase::Down => Some(AmeEvent::PointerDown {
                    button: button.unwrap_or(crate::event::PointerButton::Primary),
                    x: *x,
                    y: *y,
                }),
                crate::event::StylusPointerPhase::Up => Some(AmeEvent::PointerUp {
                    button: button.unwrap_or(crate::event::PointerButton::Primary),
                    x: *x,
                    y: *y,
                }),
                crate::event::StylusPointerPhase::Cancelled => None,
            };
            if let Some(pointer_event) = pointer_event {
                self.handle_ame_event(event_loop, &pointer_event);
            }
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
                ..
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
                    if self.canvas_pointer_capture.is_some() {
                        self.handle_ame_event(event_loop, &AmeEvent::PointerMoved { x: *x, y: *y });
                        return;
                    }
                    let touch_scroll = self.pointer_gestures.active_touch.as_mut().and_then(|active| {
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
                            self.text_selection.selecting_text = false;
                            self.widgets.cancel_button_press();
                            self.widgets.cancel_pointer_drag();
                            if let Some((id, value)) = self.widgets.end_slider_drag() {
                                self.notify_slider_release(id, value);
                            }
                            self.widgets.end_split_pane_drag();
                            self.widgets.end_table_column_drag();
                        }
                        if self
                            .widgets
                            .touch_scroll_at_with_axes(scroll_x, scroll_y, delta_x, delta_y)
                            && let Some(window) = &self.window
                        {
                            window.request_redraw();
                        }
                    } else {
                        self.handle_ame_event(event_loop, &AmeEvent::PointerMoved { x: *x, y: *y });
                    }
                }
                crate::event::TouchPhase::Ended => {
                    if self.canvas_pointer_capture.is_some()
                        || !self.pointer_gestures.active_touch.is_some_and(|active| {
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
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            },
            AmeEvent::CloseRequested => {
                #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
                if self.app.close_to_tray() && self.tray_icon.is_some() {
                    if let Some(window) = &self.window {
                        window.set_visible(false);
                    }
                    return;
                }
                if self.app.on_close_requested() || self.app.exit_requested() {
                    if let (Some(window), Some(cfg)) = (&self.window, &self.window_config) {
                        persist_window_geometry(window, cfg);
                    }
                    event_loop.exit();
                } else if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::BackRequested => {
                if self.app.on_back_requested() || self.app.exit_requested() {
                    event_loop.exit();
                } else if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::FileDropped { path, x, y } => {
                let target = (*x)
                    .zip(*y)
                    .and_then(|(x, y)| self.widgets.external_drop_target_at(x, y, path));
                self.widgets.clear_external_file_drag();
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
                self.widgets.open_context_menu_at(*x, *y);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::RedrawRequested => {
                if self.is_render_paused() { return; }
                let frame_started = Instant::now();
                self.resize_redraw_due = None;
                self.last_resize_redraw = Some(Instant::now());
                if self.widgets.advance_scroll_animations(Instant::now()) {
                    self.widgets.invalidate_paint_cache();
                }
                self.widgets.advance_drag_autoscroll(Instant::now());
                // Drain any host-owned toast proposals before paint so they
                // paint into this very frame's overlay (REQ-265). Also surface
                // them as events once, in priority order.
                for toast in self.app.drain_toasts() {
                    self.app.on_event(&AmeEvent::ToastProposed {
                        message: toast.message.clone(),
                        tone: toast.tone,
                        priority: toast.priority,
                        retry_action: toast.retry_action.clone(),
                        cancel_action: toast.cancel_action.clone(),
                    });
                    self.widgets.show_global_toast(
                        toast.message,
                        toast.duration,
                        toast.tone,
                        toast.priority,
                        toast.retry_action,
                        toast.cancel_action,
                    );
                }
                // `.ame`: `accessibility { exit_retention: true }` opts into
                // REQ-357 exit-presence ghosts for the whole app (Rust hosts
                // use WidgetRenderer::set_presence_enabled directly).
                self.widgets
                    .set_presence_enabled(self.app.accessibility_adaptation().exit_retention);
                self.widgets
                    .set_reduced_motion(self.app.accessibility_adaptation().reduced_motion);
                self.widgets
                    .set_layout_motion_interpolation(self.app.layout_motion_interpolation());
                self.widgets.set_high_contrast(
                    self.app.accessibility_adaptation().high_contrast
                        || crate::platform::detect_os_high_contrast(),
                );
                if let Some(window) = self.window.clone() {
                    self.sync_ime_cursor_area(&window);
                }
                if let (Some(surface), Some(engine)) = (&mut self.surface, &mut self.engine) {
                    if let Some(size) = self.pending_surface_size.take()
                        && size.width > 0
                        && size.height > 0
                        && (surface.config.width != size.width
                            || surface.config.height != size.height)
                    {
                        self.context
                            .resize_surface(surface, size.width, size.height);
                    }
                    let mut scene = Scene::new();
                    let scale_factor = self.window.as_ref().map_or(1.0, |window| window.scale_factor());
                    let (width, height) =
                        logical_size(surface.config.width, surface.config.height, scale_factor);
                    let viewport = Viewport { width, height };
                    let tree_build_started = Instant::now();
                    let canvas_only_frame = std::mem::take(&mut self.canvas_only_redraw)
                        && self.last_view_tree.is_some();
                    let mut shared_tree_storage = None;
                    let (tree_storage, is_shared_tree, built_actions) = if canvas_only_frame {
                        let Some(tree) = self.last_view_tree.as_ref() else {
                            return;
                        };
                        (Cow::Borrowed(tree.as_ref()), false, None)
                    } else {
                        if let Ok(ranges) = self
                            .widgets
                            .requested_virtual_list_ranges(&mut self.view_state)
                        {
                            self.app.set_virtual_list_ranges(&ranges);
                        }
                        let shared_tree =
                            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                self.app.set_layout_viewport(viewport);
                                self.app.try_shared_view_tree_arc()
                            })) {
                                Ok(Ok(tree)) => tree,
                                Ok(Err(error)) => {
                                    render_failure_frame(
                                        &self.context,
                                        surface,
                                        engine,
                                        &format!("failed to build shared view tree: {error}"),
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
                                        "unknown panic in shared view tree".to_string()
                                    };
                                    render_failure_frame(
                                        &self.context,
                                        surface,
                                        engine,
                                        &format!("panic in shared view tree: {message}"),
                                    );
                                    return;
                                }
                            };
                        if let Some(tree) = shared_tree {
                            // Foreign ViewTrees do not carry proof that every
                            // `State::get` read was captured by `track_view`.
                            self.view_dependencies_complete = false;
                            shared_tree_storage = Some(tree);
                            let Some(tree) = shared_tree_storage.as_deref() else {
                                return;
                            };
                            (Cow::Borrowed(tree), true, Some(ActionRegistry::default()))
                        } else {
                            let (build_result, dependencies_complete) =
                                crate::state::track_view_build(|| {
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        self.app.view_with_state(&mut self.view_state).build()
                                    }))
                                });
                            self.view_dependencies_complete = dependencies_complete;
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
                        (true, self.last_node_count)
                    } else if shared_tree_storage
                        .as_ref()
                        .zip(self.last_view_tree.as_ref())
                        .is_some_and(|(current, previous)| Arc::ptr_eq(current, previous))
                    {
                        // The language runtime returns the same Arc until its
                        // state or virtual-list window changes, so avoid a
                        // full structural comparison on an unchanged frame.
                        (true, self.last_node_count)
                    } else if is_shared_tree {
                        match tree.compare_with_limits(self.last_view_tree.as_deref()) {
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
                            self.last_view_tree.as_deref() == Some(tree),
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
                        self.view_state.retain_paths(&active_paths);
                    }
                    if !canvas_only_frame && let Some(actions) = built_actions {
                        self.actions = actions;
                    }
                    let reuse_layout = same_tree
                        && self.last_layout_scale_bits == Some((scale_factor as f32).to_bits())
                        && !self.widgets.has_active_animations();
                    // Accessibility adaptation: `.ame accessibility { focus_ring: false }`
                    // substitutes a fully transparent focus ring so paint sites keep their
                    // call shape while keyboard indications come from the host's own chrome.
                    let mut theme = self.app.theme();
                    if !self.app.accessibility_adaptation().focus_ring {
                        theme.focus_ring = vello::peniko::Color::TRANSPARENT;
                    }
                    // Host insets + OS safe area, re-evaluated per frame.
                    let host_insets = self.app.viewport_insets();
                    let safe = crate::platform::safe_area_insets();
                    let combined_insets = crate::view::EdgeInsets {
                        top: host_insets.top.saturating_add(safe.top),
                        right: host_insets.right.saturating_add(safe.right),
                        bottom: host_insets.bottom.saturating_add(safe.bottom),
                        left: host_insets.left.saturating_add(safe.left),
                    };
                    let inspect_layout = self.app.show_layout_inspector_overlay();
                    self.widgets.set_layout_inspector_enabled(inspect_layout);
                    self.widgets.set_viewport_insets(combined_insets);
                    // ZoomLod selects branches by the host/runtime zoom binding.
                    self.widgets.set_host_zoom_scale(self.app.zoom_scale());
                    let mut logical_scene = vello::Scene::new();
                    let assets = self.app.asset_store();
                    let mut canvas_record_ms = 0.0;
                    // Backdrop-blur capture (REQ-273): paint behind panels, blur, register.
                    let (
                        draw_result,
                        canvas_texture_draws,
                        canvas_texture_bytes_referenced,
                        canvas_scenes_reused,
                    ) = {
                        let device_handle = &self.context.devices[surface.dev_id];
                        if crate::widgets::tree_contains_backdrop_blur(tree) {
                            // Force a full capture paint: the cache fast path would replay the composite.
                            self.widgets.invalidate_paint_cache();
                            let mut scratch = vello::Scene::new();
                            self.widgets.set_backdrop_skip_pass(true);
                            let mut capture_record_ms = 0.0;
                            let capture_result = {
                                let mut canvas_context = CanvasContext::new(
                                    &device_handle.device,
                                    &device_handle.queue,
                                    engine,
                                    &theme,
                                    &self.app.font_data(),
                                );
                                let mut dispatch = RuntimeCanvasDispatch {
                                    app: &mut self.app,
                                    context: &mut canvas_context,
                                    viewport,
                                    tree,
                                    record_ms: &mut capture_record_ms,
                                };
                                self.widgets.draw_with_assets_and_canvas(
                                    &mut scratch,
                                    tree,
                                    viewport,
                                    &mut self.view_state,
                                    &theme,
                                    scale_factor as f32,
                                    false,
                                    &assets,
                                    &self.state_context,
                                    &mut dispatch,
                                )
                            };
                            self.widgets.set_backdrop_skip_pass(false);
                            let blur_bounds = self.widgets.take_backdrop_blur_bounds();
                            if capture_result.is_ok() && !blur_bounds.is_empty() {
                                let scale = scale_factor.max(1.0);
                                let mut physical = vello::Scene::new();
                                physical.append(&scratch, Some(vello::kurbo::Affine::scale(scale)));
                                // A patch-free capture collapses Vello's atlas and blanks text.
                                crate::widgets::backdrop_blur::preserve_image_atlas(&mut physical);
                                let physical_w = (viewport.width as f64 * scale).ceil().max(1.0) as u32;
                                let physical_h = (viewport.height as f64 * scale).ceil().max(1.0) as u32;
                                if let Ok(image) = crate::widgets::render_scene_offscreen(
                                    &device_handle.device,
                                    &device_handle.queue,
                                    engine,
                                    &physical,
                                    physical_w,
                                    physical_h,
                                    theme.background,
                                ) {
                                    let images = crate::widgets::backdrop_blur::blur_panel_regions(
                                        image.as_raw(),
                                        physical_w,
                                        physical_h,
                                        &blur_bounds,
                                        scale as f32,
                                    );
                                    self.widgets.set_backdrop_blur_images(images);
                                }
                            }
                            // The scratch capture is cached; force the composite to repaint the panels.
                            self.widgets.invalidate_paint_cache();
                        }
                        let mut canvas_context = CanvasContext::new(
                            &device_handle.device,
                            &device_handle.queue,
                            engine,
                            &theme,
                            &self.app.font_data(),
                        );
                        let mut dispatch = RuntimeCanvasDispatch {
                            app: &mut self.app,
                            context: &mut canvas_context,
                            viewport,
                            tree,
                            record_ms: &mut canvas_record_ms,
                        };
                        let result = self.widgets.draw_with_assets_and_canvas(
                            &mut logical_scene,
                            tree,
                            viewport,
                            &mut self.view_state,
                            &theme,
                            scale_factor as f32,
                            reuse_layout,
                            &assets,
                            &self.state_context,
                            &mut dispatch,
                        );
                        let usage = canvas_context.texture_usage();
                        (
                            result,
                            usage.0,
                            usage.1,
                            self.widgets.canvas_scene_reuse_count(),
                        )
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
                    if self.widgets.take_followup_redraw_request()
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                    for key in self.widgets.take_asset_requests() {
                        self.app.on_event(&AmeEvent::AssetRequested {
                            asset_id: key.id,
                            revision: key.revision,
                        });
                    }
                    self.app.draw_with_state(
                        &mut logical_scene,
                        viewport,
                        tree,
                        &mut self.view_state,
                    );
                    super::canvas_a11y::draw_focused_canvas_item_ring_for(
                        &self.widgets,
                        &self.app,
                        &mut logical_scene,
                        &theme,
                    );
                    if self.accessibility_active {
                        let mut canvas_items = std::collections::HashMap::new();
                        for (canvas_id, _) in self.widgets.canvas_slots() {
                            canvas_items.insert(
                                canvas_id.clone(),
                                self.app.canvas_accessibility_items(canvas_id),
                            );
                        }
                        let update = self.widgets.accessibility_tree_update(
                            tree,
                            &self.accessibility_window_title,
                            &canvas_items,
                        );
                        if let Some(adapter) = &mut self.accesskit_adapter {
                            adapter.update_if_active(|| update);
                        }
                    }
                    if self.app.show_frame_metrics_overlay() {
                        self.widgets.draw_frame_metrics_overlay(
                            &mut logical_scene,
                            viewport,
                            self.last_frame_metrics.unwrap_or_default(),
                            &theme,
                        );
                    }
                    if inspect_layout {
                        self.widgets.draw_layout_inspector_overlay(
                            &mut logical_scene,
                            viewport,
                            &theme,
                        );
                    }
                    if let Some(message) = self.app.development_error_overlay_message() {
                        self.widgets.draw_development_error_overlay(
                            &mut logical_scene,
                            viewport,
                            message,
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
                        .window_config
                        .as_ref()
                        .is_some_and(|config| config.transparent)
                    {
                        Color::from_rgba8(0, 0, 0, 0)
                    } else {
                        theme.background
                    };
                    let presented = match engine.render(&self.context, surface, &scene, background)
                    {
                        Ok(presented) => presented,
                        Err(error) => {
                            if matches!(error, RenderError::SurfaceLost) {
                                engine.recover_surface(&self.context, surface);
                                if let Some(window) = &self.window {
                                    window.request_redraw();
                                }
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
                    if !presented {
                        return;
                    }
                    let gpu_submit_ms = gpu_started.elapsed().as_secs_f64() * 1000.0;
                    let presented_at = Instant::now();
                    let frame_interval_ms = self.last_presented_frame.map_or(0.0, |last| {
                        presented_at.duration_since(last).as_secs_f64() * 1000.0
                    });
                    self.last_presented_frame = Some(presented_at);
                    self.frame_index = self.frame_index.saturating_add(1);
                    let cache = self.widgets.cache_metrics();
                    self.pending_input_releases.note_presented();
                    let metrics = FrameMetrics {
                        frame_index: self.frame_index,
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
                        canvas_scenes_reused,
                        canvas_texture_bytes_referenced,
                        gpu_submit_ms,
                        input_dispatch_ms: self.pending_input_releases.dispatch_ms,
                        input_pre_dispatch_ms: self.pending_input_releases.pre_dispatch_ms,
                        input_release_count: self.pending_input_releases.count,
                        input_app_event_ms: None,
                        input_widget_dispatch_ms: None,
                        input_to_present_ms: self.pending_input_releases.to_present_ms,
                        input_to_redraw_start_ms: self.pending_input_releases.to_redraw_start_ms,
                        redraw_to_present_return_ms: self
                            .pending_input_releases
                            .redraw_to_present_return_ms,
                        surface_retry_count: None,
                        node_count,
                        cache,
                        slow_frame: frame_interval_ms > 16.67
                            || tree_build_ms + ui_record_ms + canvas_record_ms + gpu_submit_ms
                                > 16.67,
                    };
                    self.app.on_frame_metrics(metrics);
                    self.last_frame_metrics = Some(metrics);
                    self.pending_input_releases.reset();
                    if metrics.frame_index == 1
                        && self.app.show_frame_metrics_overlay()
                        && let Some(window) = &self.window
                    {
                        // One follow-up paint replaces the initial "waiting"
                        // HUD with the first completed frame's measurements.
                        self.last_presented_frame = None;
                        window.request_redraw();
                    }
                    if self.widgets.has_active_scroll_animation()
                        && let Some(window) = &self.window
                    {
                        window.request_redraw();
                    }
                    if let Some(tree) = shared_tree_storage {
                        if !self
                            .last_view_tree
                            .as_ref()
                            .is_some_and(|previous| Arc::ptr_eq(previous, &tree))
                        {
                            self.tracked_view_state_ids = tree.dependency_ids();
                        }
                        self.last_view_tree = Some(tree);
                    } else if let Cow::Owned(tree) = tree_storage {
                        self.tracked_view_state_ids = tree.dependency_ids();
                        self.last_view_tree = Some(Arc::new(tree));
                    }
                    if let Some((direction, modifiers, platform)) =
                        self.widgets.take_pending_virtual_navigation()
                    {
                        if let Some((target, value)) = self
                            .widgets
                            .move_focused_selection(direction, modifiers, platform)
                        {
                            self.notify_selection_action(target, value);
                        } else if self.widgets.move_focus_direction(0, direction)
                            && let Some(window) = &self.window
                        {
                            window.request_redraw();
                        }
                    }
                    if !canvas_only_frame {
                        self.last_node_count = node_count;
                    }
                    self.last_layout_scale_bits = Some((scale_factor as f32).to_bits());
                    if let Some(window) = self.window.clone() {
                        self.sync_ime_cursor_area(&window);
                    }
                }
            }
            event => self.dispatch_ame_event_pointer(event_loop, event),
        }
    }
}
