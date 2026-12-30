use super::*;
use crate::core::engine::RenderError;

impl MultiWindowHost {
    pub(crate) fn render_secondary<A: App>(
        &mut self,
        key: &str,
        context: &mut RenderContext,
        engine: &mut Engine,
        app: &mut A,
        state_context: &StateContext,
        _view_state: &mut ViewStateStore,
    ) {
        let Some(state) = self.secondary.get_mut(key) else {
            return;
        };
        if state.occluded {
            return;
        }
        if engine.is_device_lost() {
            match self
                .gpu_recovery
                .record_loss(crate::platform::GpuLossKind::DeviceLost)
            {
                crate::platform::GpuRecoveryAction::RecreateDevice
                | crate::platform::GpuRecoveryAction::ReconfigureSurface => {
                    let device = &context.devices[state.surface.dev_id].device;
                    if let Err(err) = engine.recreate_renderer(device) {
                        eprintln!(
                            "Ame UI: failed to recreate secondary renderer after device loss: {err}"
                        );
                    }
                    engine.recover_surface(context, &mut state.surface);
                    state.widgets.invalidate_paint_cache();
                    state.window.request_redraw();
                }
                crate::platform::GpuRecoveryAction::NotifyFallback => {
                    eprintln!(
                        "Ame UI: secondary GPU device lost {} consecutive times; pausing automatic recovery",
                        self.gpu_recovery.consecutive_device_losses()
                    );
                }
            }
            return;
        }
        if let Some(size) = state.pending_surface_size.take()
            && size.width > 0
            && size.height > 0
            && (state.surface.config.width != size.width
                || state.surface.config.height != size.height)
        {
            context.resize_surface(&mut state.surface, size.width, size.height);
        }
        if state.surface.config.width == 0 || state.surface.config.height == 0 {
            return;
        }
        let scale_factor = valid_scale_factor(state.window.scale_factor());
        let scale_bits = (scale_factor as f32).to_bits();
        if state
            .last_layout_scale_bits
            .is_some_and(|prev| prev != scale_bits)
        {
            state.widgets.invalidate_paint_cache();
        }
        state.last_layout_scale_bits = Some(scale_bits);
        let (width, height) = logical_size(
            state.surface.config.width,
            state.surface.config.height,
            scale_factor,
        );
        let viewport = Viewport { width, height };
        app.set_layout_viewport(viewport);
        let adaptation = app.accessibility_adaptation();
        state
            .widgets
            .set_presence_enabled(adaptation.exit_retention);
        state.widgets.set_reduced_motion(
            adaptation.reduced_motion || crate::system_appearance::prefers_reduced_motion(),
        );
        state
            .widgets
            .set_text_direction(app.window_config().text_direction);
        state
            .widgets
            .set_layout_motion_interpolation(app.layout_motion_interpolation());
        state.widgets.set_high_contrast(
            adaptation.high_contrast || crate::platform::detect_os_high_contrast(),
        );
        state
            .widgets
            .set_layout_inspector_enabled(app.show_layout_inspector_overlay());
        state
            .widgets
            .set_viewport_insets(crate::platform::runtime_viewport_insets_for_window(
                u64::from(state.window.id()),
                app.viewport_insets(),
            ));
        let theme = app.theme();
        state.widgets.set_design_tokens(app.design_token_set());
        let config = app.window_config_for(key);
        if state.applied_title.as_deref() != Some(config.title.as_str()) {
            state.window.set_title(&config.title);
            state.applied_title = Some(config.title.clone());
        }
        let mut window_view_state = state
            .view_state
            .take()
            .unwrap_or_else(|| state_context.view_state_store());
        let built = match app
            .window_view_with_state(key, &mut window_view_state)
            .build()
        {
            Ok(built) => built,
            Err(error) => {
                state.view_state = Some(window_view_state);
                render_failure_frame(context, &mut state.surface, engine, &error.to_string());
                return;
            }
        };
        state.actions = built.actions;
        let mut logical_scene = Scene::new();
        let assets = app.asset_store();
        let render_result = super::secondary_canvas::render_with_canvas(
            state,
            super::secondary_canvas::SecondaryCanvasRenderCtx {
                context,
                engine,
                app,
                view_state: &mut window_view_state,
                state_context,
                tree: &built.tree,
                viewport,
                theme: &theme,
                scale_factor,
                assets: &assets,
            },
            &mut logical_scene,
        );
        if let Err(error) = render_result {
            state.view_state = Some(window_view_state);
            render_failure_frame(context, &mut state.surface, engine, &error);
            return;
        }
        if app.show_layout_inspector_overlay() {
            state
                .widgets
                .draw_layout_inspector_overlay(&mut logical_scene, viewport, &theme);
        }
        if let Some(message) = app.development_error_overlay_message() {
            state
                .widgets
                .draw_development_error_overlay(&mut logical_scene, viewport, message);
        }
        if state.accessibility_active
            && let Some(adapter) = state.accesskit_adapter.as_mut()
        {
            let canvas_items = super::secondary_canvas::collect_a11y_items(&state.widgets, app);
            let update = state.widgets.accessibility_tree_update_with_state(
                &built.tree,
                &config.title,
                &canvas_items,
                Some(&window_view_state),
            );
            adapter.update_if_active(|| update);
        }
        state.last_view_tree = Some(Arc::new(built.tree));
        super::events::sync_secondary_ime_cursor_area(state, app);
        let mut physical_scene = Scene::new();
        physical_scene.append(&logical_scene, Some(Affine::scale(scale_factor)));
        if engine.take_device_lost() {
            match self
                .gpu_recovery
                .record_loss(crate::platform::GpuLossKind::DeviceLost)
            {
                crate::platform::GpuRecoveryAction::RecreateDevice
                | crate::platform::GpuRecoveryAction::ReconfigureSurface => {
                    let device = &context.devices[state.surface.dev_id].device;
                    if let Err(err) = engine.recreate_renderer(device) {
                        eprintln!(
                            "Ame UI: failed to recreate secondary renderer after device loss: {err}"
                        );
                    }
                    engine.recover_surface(context, &mut state.surface);
                    state.widgets.invalidate_paint_cache();
                    state.window.request_redraw();
                }
                crate::platform::GpuRecoveryAction::NotifyFallback => {
                    eprintln!(
                        "Ame UI: secondary GPU device lost {} consecutive times; pausing automatic recovery",
                        self.gpu_recovery.consecutive_device_losses()
                    );
                }
            }
        } else {
            match engine.render(
                context,
                &mut state.surface,
                &physical_scene,
                theme.background,
            ) {
                Ok(true) => {
                    self.gpu_recovery.record_present_ok();
                }
                Ok(false) => {
                    if !state.occluded {
                        let live = state.window.inner_size();
                        if live.width > 0
                            && live.height > 0
                            && (live.width != state.surface.config.width
                                || live.height != state.surface.config.height)
                        {
                            state.pending_surface_size = Some(live);
                        }
                        state.window.request_redraw();
                    }
                }
                Err(RenderError::SurfaceLost) => {
                    match self
                        .gpu_recovery
                        .record_loss(crate::platform::GpuLossKind::SurfaceLost)
                    {
                        crate::platform::GpuRecoveryAction::ReconfigureSurface
                        | crate::platform::GpuRecoveryAction::RecreateDevice => {
                            engine.recover_surface(context, &mut state.surface);
                            state.window.request_redraw();
                        }
                        crate::platform::GpuRecoveryAction::NotifyFallback => {
                            eprintln!(
                                "Ame UI: secondary GPU surface lost {} consecutive times; pausing automatic recovery",
                                self.gpu_recovery.consecutive_surface_losses()
                            );
                        }
                    }
                }
                Err(_) => {}
            }
        }
        if state.widgets.take_followup_redraw_request() {
            state.window.request_redraw();
        }
        state.view_state = Some(window_view_state);
    }
}
