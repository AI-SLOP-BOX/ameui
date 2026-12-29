#[cfg(test)]
use super::event_dispatch::detach_scale_override;
use super::*;
use crate::core::engine::RenderError;

impl<A: App> AmeApplication<A> {
    pub(crate) fn resolve_primary_view_tree(
        &mut self,
        viewport: Viewport,
    ) -> Result<(Arc<crate::view::ViewTree>, ActionRegistry), String> {
        self.app.set_layout_viewport(viewport);
        if let Some(tree) = self
            .app
            .try_drain_leaf_fast_path(self.widgets.retained_tree_mut())
        {
            return Ok((tree, ActionRegistry::default()));
        }
        let shared = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.app.try_shared_view_tree_arc()
        })) {
            Ok(Ok(tree)) => tree,
            Ok(Err(error)) => return Err(error),
            Err(panic_payload) => {
                let message = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic in shared view tree".to_string()
                };
                return Err(format!("panic in shared view tree: {message}"));
            }
        };
        if let Some(tree) = shared {
            let unchanged = self
                .last_view_tree
                .as_ref()
                .is_some_and(|previous| Arc::ptr_eq(previous, &tree));
            if !unchanged {
                tree.validate().map_err(|error| error.to_string())?;
            }
            return Ok((tree, ActionRegistry::default()));
        }
        let root_view = self.app.view_with_state(&mut self.view_state);
        let root_view = self.maybe_wrap_with_in_window_menu_bar(root_view);
        let built = root_view.build().map_err(|error| error.to_string())?;
        Ok((Arc::new(built.tree), built.actions))
    }
    pub(crate) fn detach_hook_scale_factor(&self) -> f64 {
        #[cfg(test)]
        if let Some(scale) = detach_scale_override::SCALE.with(|cell| cell.get()) {
            return scale;
        }
        self.window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()))
    }

    pub(crate) fn detach_hook_desktop_origin(&self) -> (i32, i32) {
        #[cfg(test)]
        if let Some(origin) = detach_scale_override::ORIGIN.with(|cell| cell.get()) {
            return origin;
        }
        self.window
            .as_ref()
            .and_then(|window| {
                window
                    .inner_position()
                    .or_else(|_| window.outer_position())
                    .ok()
            })
            .map_or((0, 0), |pos| (pos.x, pos.y))
    }

    pub(crate) fn render_primary_window(&mut self, event_loop: Option<&ActiveEventLoop>) {
        if self.tray_standby {
            return;
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        if let Some(size) = self.pending_surface_size.take()
            && size.width > 0
            && size.height > 0
            && let Some(surface) = self.surface.as_mut()
            && (surface.config.width != size.width || surface.config.height != size.height)
        {
            self.context
                .resize_surface(surface, size.width, size.height);
        }
        let scale_factor = valid_scale_factor(window.scale_factor());
        let scale_bits = (scale_factor as f32).to_bits();
        if self
            .last_layout_scale_bits
            .is_some_and(|prev| prev != scale_bits)
        {
            self.widgets.invalidate_paint_cache();
        }
        self.last_layout_scale_bits = Some(scale_bits);
        let Some((surf_w, surf_h)) = self
            .surface
            .as_ref()
            .map(|s| (s.config.width, s.config.height))
        else {
            return;
        };
        if surf_w == 0 || surf_h == 0 {
            return;
        }
        let (width, height) = logical_size(surf_w, surf_h, scale_factor);
        let viewport = Viewport { width, height };
        let adaptation = self.app.accessibility_adaptation();
        self.widgets.set_presence_enabled(adaptation.exit_retention);
        self.widgets.set_reduced_motion(
            adaptation.reduced_motion || crate::system_appearance::prefers_reduced_motion(),
        );
        self.widgets
            .set_text_direction(self.app.window_config().text_direction);
        self.widgets
            .set_layout_motion_interpolation(self.app.layout_motion_interpolation());
        self.widgets.set_high_contrast(
            adaptation.high_contrast || crate::platform::detect_os_high_contrast(),
        );
        self.widgets
            .set_layout_inspector_enabled(self.app.show_layout_inspector_overlay());
        let insets = crate::platform::combine_viewport_insets(
            self.app.viewport_insets(),
            crate::platform::safe_area_insets(),
        );
        self.widgets.set_viewport_insets(insets);
        let frame_start = Instant::now();
        if self.pending_input_releases.started.is_some() {
            self.pending_input_releases.note_redraw_started();
        }
        let theme = self.app.theme();
        let tree_start = Instant::now();
        let (tree, actions) = match self.resolve_primary_view_tree(viewport) {
            Ok(resolved) => resolved,
            Err(error) => {
                if let (Some(surface), Some(engine)) = (self.surface.as_mut(), self.engine.as_mut())
                {
                    render_failure_frame(&self.context, surface, engine, &error);
                }
                return;
            }
        };
        let tree_build_ms = tree_start.elapsed().as_secs_f64() * 1000.0;
        let node_count = count_view_nodes(&tree.root);
        let assets = self.app.asset_store();
        let tree_has_blur =
            tree_contains_backdrop_blur(&tree.root) || tree_contains_liquid_glass(&tree.root);
        if tree_has_blur
            && let (Some(surface), Some(engine)) = (self.surface.as_ref(), self.engine.as_mut())
        {
            let device = &self.context.devices[surface.dev_id].device;
            let queue = &self.context.devices[surface.dev_id].queue;
            Self::capture_backdrop_blur(super::controls::BackdropBlurCaptureCtx {
                widgets: &mut self.widgets,
                app: &mut self.app,
                view_state: &mut self.view_state,
                state_context: &self.state_context,
                device,
                queue,
                engine,
                tree: &tree,
                viewport,
                theme: &theme,
                scale_factor,
                assets: &assets,
            });
        }
        let mut logical_scene = Scene::new();
        let ui_start = Instant::now();
        let mut canvas_record_ms = 0.0;
        let (draw_result, (canvas_texture_draws, canvas_texture_bytes_referenced)) = {
            let Some(surface) = self.surface.as_ref() else {
                return;
            };
            let Some(engine) = self.engine.as_mut() else {
                return;
            };
            let device = &self.context.devices[surface.dev_id].device;
            let queue = &self.context.devices[surface.dev_id].queue;
            let font_data = self.app.font_data();
            let mut canvas_context = CanvasContext::new(device, queue, engine, &theme, &font_data);
            let mut dispatch = RuntimeCanvasDispatch {
                app: &mut self.app,
                context: &mut canvas_context,
                viewport,
                tree: &tree,
                record_ms: &mut canvas_record_ms,
            };
            let result = self.widgets.draw_with_assets_and_canvas(
                &mut logical_scene,
                &tree,
                viewport,
                &mut self.view_state,
                &theme,
                scale_factor as f32,
                false,
                &assets,
                &self.state_context,
                &mut dispatch,
            );
            (result, canvas_context.texture_usage())
        };
        let ui_record_ms = (ui_start.elapsed().as_secs_f64() * 1000.0 - canvas_record_ms).max(0.0);
        if let Err(error) = draw_result {
            if let (Some(surface), Some(engine)) = (self.surface.as_mut(), self.engine.as_mut()) {
                render_failure_frame(&self.context, surface, engine, &error);
            }
            return;
        }

        let live_native_surfaces = self.widgets.native_surface_bounds();
        for (surface_id, bounds) in &live_native_surfaces {
            self.app.on_native_surface_layout(surface_id, *bounds);
        }
        let live_ids: std::collections::HashSet<&str> = live_native_surfaces
            .iter()
            .map(|(surface_id, _)| surface_id.as_str())
            .collect();
        for previous in self.last_native_surfaces.drain() {
            if !live_ids.contains(previous.as_str()) {
                self.app.on_native_surface_removed(&previous);
            }
        }
        self.last_native_surfaces = live_native_surfaces
            .into_iter()
            .map(|(surface_id, _)| surface_id)
            .collect();
        super::canvas_a11y::draw_focused_canvas_item_ring_for(
            &self.widgets,
            &self.app,
            &mut logical_scene,
            &theme,
        );
        if self.app.show_layout_inspector_overlay() {
            self.widgets
                .draw_layout_inspector_overlay(&mut logical_scene, viewport, &theme);
        }
        if self.app.show_frame_metrics_overlay()
            && let Some(metrics) = self.last_frame_metrics
        {
            self.widgets
                .draw_frame_metrics_overlay(&mut logical_scene, viewport, metrics, &theme);
        }
        if let Some(message) = self.app.development_error_overlay_message() {
            self.widgets
                .draw_development_error_overlay(&mut logical_scene, viewport, message);
        }
        if self.accessibility_active
            && let Some(adapter) = self.accesskit_adapter.as_mut()
        {
            let title = self.accessibility_window_title.clone();
            let update = self.widgets.accessibility_tree_update_with_state(
                &tree,
                &title,
                &HashMap::new(),
                Some(&self.view_state),
            );
            adapter.update_if_active(|| update);
        }
        self.actions = actions;
        self.last_view_tree = Some(tree);
        self.sync_ime_cursor_area(&window);
        self.sync_window_title();

        let mut physical_scene = Scene::new();
        physical_scene.append(&logical_scene, Some(Affine::scale(scale_factor)));
        let gpu_start = Instant::now();
        let mut presented_ok = false;
        if let (Some(surface), Some(engine)) = (self.surface.as_mut(), self.engine.as_mut()) {
            #[cfg(target_os = "linux")]
            let use_sw_present = std::env::var_os("AME_SOFTWARE_PRESENT").is_some();
            #[cfg(not(target_os = "linux"))]
            let use_sw_present = false;
            if use_sw_present {
                #[cfg(target_os = "linux")]
                {
                    let device = &self.context.devices[surface.dev_id].device;
                    let queue = &self.context.devices[surface.dev_id].queue;
                    match software_present_x11(SoftwarePresentX11Ctx {
                        window: &window,
                        device,
                        queue,
                        engine,
                        scene: &physical_scene,
                        width: surf_w,
                        height: surf_h,
                        background: theme.background,
                    }) {
                        Ok(()) => presented_ok = true,
                        Err(err) => {
                            eprintln!("AME_SOFTWARE_PRESENT failed: {err}");
                            if let Some(smoke) = self.smoke.as_mut() {
                                smoke.fail(format!("software present failed: {err}"));
                            }
                        }
                    }
                }
            } else {
                if engine.take_device_lost() {
                    match self
                        .gpu_recovery
                        .record_loss(crate::platform::GpuLossKind::DeviceLost)
                    {
                        crate::platform::GpuRecoveryAction::RecreateDevice => {
                            let width = surface.config.width.max(1);
                            let height = surface.config.height.max(1);
                            let present_mode = surface.config.present_mode;
                            let mut new_context = RenderContext::new();
                            match pollster::block_on(new_context.create_surface(
                                window.clone(),
                                width,
                                height,
                                present_mode,
                            )) {
                                Ok(new_surface) => {
                                    let device_handle = &new_context.devices[new_surface.dev_id];
                                    let device = &device_handle.device;
                                    let queue = &device_handle.queue;
                                    match engine.recreate_renderer_for_adapter(
                                        device,
                                        device_handle.adapter(),
                                    ) {
                                        Ok(()) => {
                                            self.widgets.set_gpu_text_decoration(Some(
                                                std::sync::Arc::new(
                                                    crate::core::text_decoration_gpu::GpuDecorationHook::new(
                                                        device,
                                                        queue,
                                                    ),
                                                ),
                                            ));
                                            self.widgets
                                                .set_gpu_shader_hook(Some(std::sync::Arc::new(
                                                crate::core::shader_effect_gpu::GpuShaderHook::new(
                                                    device, queue,
                                                ),
                                            )));
                                            crate::app::notify_gpu_ready(
                                                &mut self.app,
                                                device,
                                                queue,
                                            );
                                            self.multi_window
                                                .recreate_secondary_surfaces(&mut new_context);
                                            self.context = new_context;
                                            *surface = new_surface;
                                            let _gen =
                                                self.gpu_recovery.advance_device_generation();
                                            window.request_redraw();
                                        }
                                        Err(err) => eprintln!(
                                            "Ame UI: failed to recreate renderer on new device: {err}"
                                        ),
                                    }
                                }
                                Err(err) => eprintln!(
                                    "Ame UI: failed to acquire replacement GPU device/surface: {err}"
                                ),
                            }
                        }
                        crate::platform::GpuRecoveryAction::ReconfigureSurface => {
                            engine.recover_surface(&self.context, surface);
                            window.request_redraw();
                        }
                        crate::platform::GpuRecoveryAction::NotifyFallback => {
                            eprintln!(
                                "Ame UI: GPU device lost {} consecutive times; pausing automatic recovery",
                                self.gpu_recovery.consecutive_device_losses()
                            );
                        }
                    }
                } else {
                    match engine.render(&self.context, surface, &physical_scene, theme.background) {
                        Ok(true) => {
                            self.gpu_recovery.record_present_ok();
                            presented_ok = true;
                        }
                        Ok(false) => {
                            if !self.window_occluded {
                                let live = window.inner_size();
                                if live.width > 0
                                    && live.height > 0
                                    && (live.width != surface.config.width
                                        || live.height != surface.config.height)
                                {
                                    self.pending_surface_size = Some(live);
                                }
                                window.request_redraw();
                            }
                        }
                        Err(RenderError::SurfaceLost) => {
                            match self
                                .gpu_recovery
                                .record_loss(crate::platform::GpuLossKind::SurfaceLost)
                            {
                                crate::platform::GpuRecoveryAction::ReconfigureSurface
                                | crate::platform::GpuRecoveryAction::RecreateDevice => {
                                    engine.recover_surface(&self.context, surface);
                                    window.request_redraw();
                                }
                                crate::platform::GpuRecoveryAction::NotifyFallback => {
                                    eprintln!(
                                        "Ame UI: GPU surface lost {} consecutive times; pausing automatic recovery",
                                        self.gpu_recovery.consecutive_surface_losses()
                                    );
                                }
                            }
                        }
                        Err(_) => {}
                    }
                }
            }
        }
        let gpu_submit_ms = gpu_start.elapsed().as_secs_f64() * 1000.0;
        if self.pending_input_releases.started.is_some() {
            self.pending_input_releases.note_presented();
        }
        let now = Instant::now();
        let frame_interval_ms = self
            .last_presented_frame
            .map_or(0.0, |prev| now.duration_since(prev).as_secs_f64() * 1000.0);
        let frames_per_second = if frame_interval_ms > 0.0 {
            1000.0 / frame_interval_ms
        } else {
            0.0
        };
        self.last_presented_frame = Some(now);
        self.frame_index = self.frame_index.saturating_add(1);
        self.last_node_count = node_count;
        let total_ms = frame_start.elapsed().as_secs_f64() * 1000.0;
        self.widgets.record_frame_time_ms(total_ms as f32);
        let metrics = FrameMetrics {
            frame_index: self.frame_index,
            frames_per_second,
            frame_interval_ms,
            tree_build_ms,
            ui_record_ms,
            canvas_record_ms,
            canvas_texture_draws,
            canvas_texture_bytes_referenced,
            node_count,
            cache: self.widgets.cache_metrics(),
            gpu_submit_ms,
            input_dispatch_ms: self.pending_input_releases.dispatch_ms,
            input_pre_dispatch_ms: self.pending_input_releases.pre_dispatch_ms,
            input_release_count: self.pending_input_releases.count,
            input_app_event_ms: self.pending_input_releases.app_event_ms,
            input_widget_dispatch_ms: self.pending_input_releases.widget_dispatch_ms,
            input_to_present_ms: self.pending_input_releases.to_present_ms,
            input_to_redraw_start_ms: self.pending_input_releases.to_redraw_start_ms,
            redraw_to_present_return_ms: self.pending_input_releases.redraw_to_present_return_ms,
            slow_frame: total_ms > 16.6,
            ..Default::default()
        };
        self.pending_input_releases.reset();
        self.last_frame_metrics = Some(metrics);
        self.app.on_frame_metrics(metrics);
        if presented_ok && self.smoke.is_some() {
            self.on_smoke_frame_presented(event_loop);
        }
        if self.widgets.take_followup_redraw_request() {
            window.request_redraw();
        }
        self.check_surface_stalled();
        if self.app.exit_requested() {
            if let Some(window) = &self.window {
                persist_window_geometry(window, &self.app.window_config());
            }
            if let Some(event_loop) = event_loop {
                event_loop.exit();
            }
        }
    }

    pub(crate) fn enter_tray_standby(&mut self) {
        self.tray_standby = true;
        self.canvas_redraw_due = None;
        self.canvas_only_redraw = false;
        self.slider_undo_coalescer.cancel_all();
        self.widgets.clear_standby_resources();
        self.last_view_tree = None;
        if let Some(window) = &self.window {
            window.set_visible(false);
        }
        // Drop the wgpu surface and Vello engine so tray-resident standby
        // releases GPU/VRAM resources while keeping the hidden window handle.
        self.surface = None;
        self.engine = None;
    }

    pub(crate) fn ensure_primary_gpu_resources(&mut self) -> Result<(), String> {
        if self.surface.is_some() && self.engine.is_some() {
            return Ok(());
        }
        let Some(window) = self.window.clone() else {
            return Ok(());
        };
        let size = window.inner_size();
        let present_mode = self
            .window_config
            .as_ref()
            .map_or(WindowConfig::default().present_mode, |c| c.present_mode);
        if self.surface.is_none() {
            let surface = pollster::block_on(self.context.create_surface(
                window,
                size.width.max(1),
                size.height.max(1),
                present_mode.to_wgpu(),
            ))
            .map_err(|error| format!("failed to recreate wgpu surface: {error}"))?;
            self.surface = Some(surface);
        }
        let mut recreated_engine = false;
        if self.engine.is_none()
            && let Some(surface) = &self.surface
        {
            let device_handle = &self.context.devices[surface.dev_id];
            let engine = Engine::for_adapter(&device_handle.device, device_handle.adapter())
                .map_err(|error| format!("failed to reinitialize Vello: {error}"))?;
            self.engine = Some(engine);
            recreated_engine = true;
        }
        if recreated_engine && let Some(surface) = &self.surface {
            let device = &self.context.devices[surface.dev_id].device;
            let queue = &self.context.devices[surface.dev_id].queue;
            crate::app::notify_gpu_ready(&mut self.app, device, queue);
        }
        self.widgets.invalidate_paint_cache();
        Ok(())
    }

    pub(crate) fn wake_from_tray_standby(&mut self) {
        self.tray_standby = false;
        if let Err(error) = self.ensure_primary_gpu_resources() {
            eprintln!("Ame UI could not restore GPU resources from standby: {error}");
        }
        if let Some(window) = &self.window {
            if let Some(config) = &self.window_config {
                if let crate::app::WindowPlacement::AtPhysical { x, y } = config.placement {
                    window.set_outer_position(PhysicalPosition::new(x, y));
                } else if let Some(monitor) = window
                    .current_monitor()
                    .or_else(|| window.primary_monitor())
                {
                    let origin = monitor.position();
                    let area = monitor.size();
                    let outer = window.outer_size();
                    let scale = valid_scale_factor(window.scale_factor());
                    if let Some((x, y)) = super::application::wake_placement_position(
                        config.placement,
                        super::application::WakePlacementBounds {
                            work_area_x: origin.x,
                            work_area_y: origin.y,
                            work_area_w: area.width,
                            work_area_h: area.height,
                            window_w: outer.width,
                            window_h: outer.height,
                            scale_factor: scale,
                        },
                    ) {
                        window.set_outer_position(PhysicalPosition::new(x, y));
                    }
                }
            }
            let nonactivating = self.window_config.as_ref().is_some_and(|c| c.nonactivating);
            window.set_visible(true);
            if !nonactivating {
                window.focus_window();
            }
            window.request_redraw();
        }
    }

    pub(crate) fn handle_primary_close_requested(&mut self, event_loop: Option<&ActiveEventLoop>) {
        #[cfg(all(
            feature = "tray",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        ))]
        let has_tray = self.tray_icon.is_some();
        #[cfg(not(all(
            feature = "tray",
            any(target_os = "macos", target_os = "windows", target_os = "linux")
        )))]
        let has_tray = false;

        if has_tray && self.app.close_to_tray() {
            self.enter_tray_standby();
            return;
        }
        if self.app.on_close_requested() || self.app.exit_requested() {
            if let (Some(window), Some(config)) = (&self.window, &self.window_config) {
                persist_window_geometry(window, config);
            }
            if let Some(event_loop) = event_loop {
                event_loop.exit();
            }
        } else if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn pre_dispatch_primary_input(&mut self, event: &AmeEvent) -> bool {
        match event {
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
            } => {
                if self.feed_key_sequences(event) {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return true;
                }
                if !self.ime_composing
                    && !self.widgets.focused_text_editable()
                    && self.app.on_shortcut(key, *modifiers)
                {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return true;
                }
                if self.widgets.focused_text_editable() && self.handle_clipboard_event(event) {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return true;
                }
                if self.dispatch_canvas_key(event) {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return true;
                }
                false
            }
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: true,
                modifiers,
            } => {
                if !self.ime_composing
                    && !self.widgets.focused_text_editable()
                    && self.app.on_shortcut_repeat(key, *modifiers)
                {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return true;
                }
                self.dispatch_canvas_key(event)
            }
            AmeEvent::Key {
                key,
                pressed: false,
                modifiers,
                ..
            } => {
                if !self.ime_composing
                    && !self.widgets.focused_text_editable()
                    && self.app.on_shortcut_release(key, *modifiers)
                {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return true;
                }
                self.dispatch_canvas_key(event)
            }
            AmeEvent::PointerDown { .. }
            | AmeEvent::PointerUp { .. }
            | AmeEvent::StylusPointer { .. } => self.dispatch_canvas_pointer(event),
            AmeEvent::Pinch { .. } | AmeEvent::Pan { .. } | AmeEvent::Rotate { .. } => {
                let consumed = self.dispatch_canvas_gesture(event);
                if !consumed {
                    self.canvases_pre_dispatched_gesture = true;
                }
                consumed
            }
            _ => false,
        }
    }
}

fn tree_contains_backdrop_blur(node: &crate::view::ViewNode) -> bool {
    matches!(node.kind, crate::view::ViewKind::BackdropBlur { .. })
        || node.children.iter().any(tree_contains_backdrop_blur)
}

fn tree_contains_liquid_glass(node: &crate::view::ViewNode) -> bool {
    matches!(
        node.kind,
        crate::view::ViewKind::PaintEffect {
            spec: crate::view::PaintEffectSpec::LiquidGlass { .. }
        }
    ) || node.children.iter().any(tree_contains_liquid_glass)
}

fn count_view_nodes(node: &crate::view::ViewNode) -> usize {
    1 + node.children.iter().map(count_view_nodes).sum::<usize>()
}

#[cfg(target_os = "linux")]
struct SoftwarePresentX11Ctx<'a> {
    window: &'a Window,
    device: &'a vello::wgpu::Device,
    queue: &'a vello::wgpu::Queue,
    engine: &'a mut crate::core::engine::Engine,
    scene: &'a Scene,
    width: u32,
    height: u32,
    background: vello::peniko::Color,
}

#[cfg(target_os = "linux")]
fn software_present_x11(ctx: SoftwarePresentX11Ctx<'_>) -> Result<(), String> {
    let SoftwarePresentX11Ctx {
        window,
        device,
        queue,
        engine,
        scene,
        width,
        height,
        background,
    } = ctx;
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};

    let crate::app::PlatformWindowHandle::X11Window(win_id) =
        crate::app::PlatformWindowHandle::from_winit_window(window)
    else {
        return Ok(());
    };
    let win_id = u32::try_from(win_id).map_err(|e| e.to_string())?;
    let img =
        crate::render_scene_offscreen(device, queue, engine, scene, width, height, background)?;
    let (conn, _screen_num) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let geom = conn
        .get_geometry(win_id)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?;
    let depth = geom.depth;
    let gc = conn.generate_id().map_err(|e| e.to_string())?;
    conn.create_gc(gc, win_id, &Default::default())
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| format!("create_gc: {e}"))?;

    let raw = img.as_raw();
    let strip_rows = 64u32;
    let mut y = 0u32;
    while y < height {
        let rows = strip_rows.min(height - y);
        let start = (y * width * 4) as usize;
        let end = ((y + rows) * width * 4) as usize;
        let mut bgra = Vec::with_capacity(end - start);
        for px in raw[start..end].as_chunks::<4>().0 {
            bgra.push(px[2]);
            bgra.push(px[1]);
            bgra.push(px[0]);
            bgra.push(255);
        }
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            win_id,
            gc,
            width as u16,
            rows as u16,
            0,
            y as i16,
            0,
            depth,
            &bgra,
        )
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| format!("put_image: {e}"))?;
        y += rows;
    }
    conn.free_gc(gc).map_err(|e| e.to_string())?;
    conn.flush().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tray_standby_tests {
    use super::*;

    struct DummyApp;
    impl App for DummyApp {}

    #[test]
    fn tray_standby_clears_caches_and_wakes_cleanly() {
        let state_context = StateContext::default();
        let view_state = state_context.view_state_store();
        let mut app = AmeApplication::new(DummyApp, state_context, view_state);
        app.canvas_redraw_due = Some(Instant::now());
        app.canvas_only_redraw = true;
        let built = crate::view::View::Text("standby".to_string())
            .build()
            .unwrap();
        app.last_view_tree = Some(Arc::new(built.tree));

        app.enter_tray_standby();
        assert!(app.tray_standby);
        assert!(app.last_view_tree.is_none());
        assert!(app.surface.is_none());
        assert!(app.engine.is_none());
        assert!(app.canvas_redraw_due.is_none());
        assert!(!app.canvas_only_redraw);

        app.wake_from_tray_standby();
        assert!(!app.tray_standby);
    }
}
