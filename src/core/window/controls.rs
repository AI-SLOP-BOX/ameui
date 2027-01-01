use super::super::engine::Engine;
use super::*;
use crate::theme::Theme;
use vello::wgpu;

impl<A: App> AmeApplication<A> {
    pub(crate) fn handle_context_menu_key(&mut self, key: &str) -> bool {
        match key {
            "Named(ArrowDown)" => self.widgets.move_context_menu_selection(1),
            "Named(ArrowUp)" => self.widgets.move_context_menu_selection(-1),
            "Named(ArrowRight)" => self.widgets.enter_context_menu_submenu(),
            "Named(ArrowLeft)" => self.widgets.pop_context_menu_submenu(),
            "Named(PageDown)" => {
                let mut moved = false;
                for _ in 0..8 {
                    moved |= self.widgets.move_context_menu_selection(1);
                }
                moved
            }
            "Named(PageUp)" => {
                let mut moved = false;
                for _ in 0..8 {
                    moved |= self.widgets.move_context_menu_selection(-1);
                }
                moved
            }
            "Named(Home)" => self.widgets.move_context_menu_edge(true),
            "Named(End)" => self.widgets.move_context_menu_edge(false),
            "Named(Enter)" | "Named(Space)" => {
                if let Some((target, action_id)) = self.widgets.activate_context_menu_selection() {
                    self.dispatch_context_menu_action(target, action_id, None);
                }
                true
            }
            _ => false,
        }
    }

    pub(crate) fn activate_control(&mut self, id: crate::view::ViewId, x: f64, y: f64) {
        let kind = self
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(id))
            .map(|node| node.kind.clone());
        match kind {
            Some(crate::view::ViewKind::Button { disabled: true, .. }) => {}
            Some(crate::view::ViewKind::AccessibleHitArea { action_id: _ }) => {
                // REQ-380: HitArea is a paintless but click-ready ghost —
                // route it through the same Button action dispatch path so
                // real windows activate it (headless press already worked).
                self.actions.invoke(id, PressEvent { x, y });
                self.app.on_event(&AmeEvent::ButtonClicked(id));
                if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
                    event::action_invoked(tree, id, event::ActionKind::ButtonPress, None)
                }) {
                    self.app.on_event(&action);
                }
            }
            Some(crate::view::ViewKind::Checkbox { disabled: true, .. }) => {}
            Some(crate::view::ViewKind::Button {
                selection_group: Some(_),
                action_id: Some(action_id),
                ..
            }) => {
                if let Some((target, value)) = self.widgets.selection_action_for(
                    id,
                    self.modifiers,
                    crate::platform::DesktopPlatform::current(),
                ) {
                    self.app.on_event(&AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(value),
                    });
                }
            }
            Some(crate::view::ViewKind::Button { .. }) => {
                let action_value = self
                    .last_view_tree
                    .as_ref()
                    .and_then(|tree| tree.node(id))
                    .and_then(|node| {
                        if let crate::view::ViewKind::Button { action_value, .. } = &node.kind {
                            action_value.clone().map(event::ActionValue::Text)
                        } else {
                            None
                        }
                    });
                let handling = self.actions.press_handling(id);
                if handling != crate::view::ButtonPressHandling::ActionOnly {
                    self.actions.invoke(id, PressEvent { x, y });
                }
                if handling != crate::view::ButtonPressHandling::LocalOnly {
                    self.app.on_event(&AmeEvent::ButtonClicked(id));
                    if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
                        event::action_invoked(
                            tree,
                            id,
                            event::ActionKind::ButtonPress,
                            action_value,
                        )
                    }) {
                        self.app.on_event(&action);
                    }
                }
            }
            Some(crate::view::ViewKind::Switch { disabled: true, .. }) => {}
            Some(crate::view::ViewKind::Switch { checked, .. }) => {
                let next = !checked;
                self.actions.invoke_checkbox_change(id, next);
                self.app.on_event(&AmeEvent::CheckboxChanged {
                    target: id,
                    checked: next,
                });
                if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
                    event::action_invoked(
                        tree,
                        id,
                        event::ActionKind::CheckboxChange,
                        Some(event::ActionValue::Checked(next)),
                    )
                }) {
                    self.app.on_event(&action);
                }
            }
            Some(crate::view::ViewKind::Checkbox {
                checked,
                indeterminate,
                ..
            }) => {
                let next = if indeterminate { true } else { !checked };
                self.actions.invoke_checkbox_change(id, next);
                self.app.on_event(&AmeEvent::CheckboxChanged {
                    target: id,
                    checked: next,
                });
                if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
                    event::action_invoked(
                        tree,
                        id,
                        event::ActionKind::CheckboxChange,
                        Some(event::ActionValue::Checked(next)),
                    )
                }) {
                    self.app.on_event(&action);
                }
            }
            _ => {}
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn activate_overlay_dismiss(&mut self, id: crate::view::ViewId) {
        if let Some(action) = self.last_view_tree.as_ref().and_then(|tree| {
            event::action_invoked(tree, id, event::ActionKind::OverlayDismiss, None)
        }) {
            self.app.on_event(&action);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn activate_focused_control_for_key(
        &mut self,
        key: &str,
        pressed: bool,
        repeat: bool,
        ime_composing: bool,
    ) -> bool {
        if !pressed || repeat || ime_composing {
            return false;
        }
        if !matches!(key, "Named(Enter)" | "Named(Space)") {
            return false;
        }
        if self.widgets.keyboard_drag_active() {
            if let Some((target, action, payload, position)) = self.widgets.finish_keyboard_drag() {
                self.notify_drop_action(target, action, payload, position);
            }
            self.widgets.invalidate_paint_cache();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            return true;
        }
        if let Some((id, action, payload)) = self.widgets.begin_keyboard_drag() {
            self.notify_named_action(id, action, payload);
            self.widgets.invalidate_paint_cache();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            return true;
        }
        let Some(id) = self.widgets.focused_button_id() else {
            return false;
        };
        let Some(kind) = self
            .last_view_tree
            .as_ref()
            .and_then(|tree| tree.node(id))
            .map(|node| &node.kind)
        else {
            return false;
        };
        if matches!(kind, crate::view::ViewKind::SelectionItem { .. })
            && matches!(key, "Named(Enter)" | "Named(Space)")
        {
            let row_key = match kind {
                crate::view::ViewKind::SelectionItem { key, .. } => key,
                _ => unreachable!(),
            };
            self.notify_selection_action(id, crate::event::ActionValue::Text(row_key.clone()));
            return true;
        }
        let is_activatable = matches!(
            kind,
            crate::view::ViewKind::Button { .. }
                | crate::view::ViewKind::Checkbox { .. }
                | crate::view::ViewKind::Switch { .. }
                | crate::view::ViewKind::AccessibleHitArea { .. }
        );
        if matches!(kind, crate::view::ViewKind::Select { .. })
            && matches!(key, "Named(Enter)" | "Named(Space)")
        {
            if self.widgets.focused_select_menu_open() {
                if let Some((target_id, value)) = self.widgets.commit_open_select() {
                    self.notify_select_change(target_id, value);
                }
                self.widgets.invalidate_paint_cache();
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
                return true;
            }
            let toggled = self.widgets.toggle_focused_select();
            if toggled {
                self.widgets.invalidate_paint_cache();
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            return toggled;
        }
        let should_activate = match key {
            "Named(Enter)" | "Named(Space)" => is_activatable,
            _ => false,
        };
        if should_activate {
            self.widgets.press_focused_button();
            self.activate_control(id, 0.0, 0.0);
        }
        should_activate
    }

    pub(crate) fn canvas_ime_active(&self) -> bool {
        let Some(canvas_id) = &self.canvas_pointer_focus else {
            return false;
        };
        if self.widgets.canvas_bounds(canvas_id).is_none() {
            return false;
        }
        self.app.canvas_ime_cursor_area(canvas_id).is_some()
    }

    /// Syncs IME allowed/purpose/cursor-area with the current focus. Reads
    /// the focus of all IME-capable widgets (TextField, TextArea, Canvas,
    /// CommandPalette, SearchableSelect) and only calls the OS when the
    /// allowed state or the geometry actually changed (REQ-393).
    pub(crate) fn sync_ime_cursor_area(&mut self, window: &Window) {
        let text_focused = self.widgets.focused_text_editable();
        let canvas_focused = !text_focused && self.canvas_ime_active();
        let select_focused =
            !text_focused && !canvas_focused && self.widgets.searchable_select_open();
        let palette_focused =
            !text_focused && !canvas_focused && !select_focused && self.widgets.palette_focused();
        let focused = text_focused || canvas_focused || palette_focused || select_focused;
        if self.last_ime_allowed != Some(focused) {
            let source = if text_focused {
                "text"
            } else if canvas_focused {
                "canvas"
            } else if palette_focused {
                "palette"
            } else if select_focused {
                "select"
            } else {
                "none"
            };
            if std::env::var_os("AME_DEBUG_KEYS").is_some() {
                eprintln!(
                    "AME_IME_ALLOW: {focused} text={text_focused} canvas={canvas_focused} palette={palette_focused} select={select_focused}"
                );
            }
            super::event_handler::trace_ime_allowed(focused, source);
            window.set_ime_allowed(focused);
            crate::platform::report_platform_ime_allowed(focused);
            self.last_ime_allowed = Some(focused);
            // A focus change may invalidate the cursor area; force a re-push.
            self.last_ime_cursor_area = None;
            self.last_ime_purpose = None;
        }
        if !focused {
            self.ime_composing = false;
            let _ = self.widgets.select_search_clear_preedit();
            let _ = self.widgets.palette_clear_preedit();
            self.widgets.cancel_preedit();
            self.last_ime_cursor_area = None;
            self.last_ime_purpose = None;
            return;
        }
        let purpose =
            ime_purpose_for_input_hint(text_focused, self.widgets.focused_field_input_hint());
        if self.last_ime_purpose != Some(purpose) {
            window.set_ime_purpose(purpose);
            self.last_ime_purpose = Some(purpose);
        }
        let scale = valid_scale_factor(window.scale_factor());
        let area: Option<(f64, f64, f64, f64)> = if text_focused {
            self.widgets.ime_cursor_geometry().map(|(x, y, w, h)| {
                (
                    x * scale,
                    y * scale,
                    (w * scale).max(1.0),
                    (h * scale).max(1.0),
                )
            })
        } else if canvas_focused {
            self.canvas_pointer_focus.as_ref().and_then(|canvas_id| {
                self.widgets.canvas_bounds(canvas_id).and_then(|bounds| {
                    self.app
                        .canvas_ime_cursor_area(canvas_id)
                        .map(|(lx, ly, lw, lh)| {
                            (
                                (f64::from(bounds.x) + lx) * scale,
                                (f64::from(bounds.y) + ly) * scale,
                                (lw * scale).max(1.0),
                                (lh * scale).max(1.0),
                            )
                        })
                })
            })
        } else if palette_focused {
            self.widgets
                .palette_ime_cursor_geometry()
                .map(|(x, y, w, h)| {
                    (
                        f64::from(x) * scale,
                        f64::from(y) * scale,
                        (f64::from(w) * scale).max(1.0),
                        (f64::from(h) * scale).max(1.0),
                    )
                })
        } else {
            self.widgets
                .select_ime_cursor_geometry()
                .map(|(x, y, w, h)| {
                    (
                        f64::from(x) * scale,
                        f64::from(y) * scale,
                        (f64::from(w) * scale).max(1.0),
                        (f64::from(h) * scale).max(1.0),
                    )
                })
        };
        if let Some((x, y, width, height)) = area {
            let os_height = height + 4.0 * scale;
            if self.last_ime_cursor_area != Some((x, y, width, os_height)) {
                super::event_handler::trace_ime_cursor_area(x, y, width, os_height);
                crate::platform::report_platform_ime_cursor_area(
                    x as f32,
                    y as f32,
                    width as f32,
                    os_height as f32,
                );
                window.set_ime_cursor_area(
                    PhysicalPosition::new(x, y),
                    PhysicalSize::new(width, os_height),
                );
                self.last_ime_cursor_area = Some((x, y, width, os_height));
            }
        }
    }
}

impl<A: App> AmeApplication<A> {
    pub(crate) fn schedule_resize_redraw(&mut self, event_loop: &ActiveEventLoop) {
        // Coalesce live-resize events so expensive layout and GPU work stays
        // bounded while the pointer is moving along the window edge.
        let now = Instant::now();
        let next_frame = next_resize_redraw(self.last_resize_redraw, now);
        if next_frame <= now {
            self.resize_redraw_due = None;
            self.last_resize_redraw = Some(now);
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        } else {
            self.resize_redraw_due = Some(next_frame);
            set_wait_until(event_loop, next_frame);
        }
    }
}

pub(crate) struct BackdropBlurCaptureCtx<'a, A: App> {
    pub(crate) widgets: &'a mut WidgetRenderer,
    pub(crate) app: &'a mut A,
    pub(crate) view_state: &'a mut ViewStateStore,
    pub(crate) state_context: &'a crate::state::StateContext,
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) engine: &'a mut Engine,
    pub(crate) tree: &'a crate::view::ViewTree,
    pub(crate) viewport: Viewport,
    pub(crate) theme: &'a Theme,
    pub(crate) scale_factor: f64,
    pub(crate) assets: &'a crate::asset::AssetStore,
}

impl<A: App> AmeApplication<A> {
    pub(crate) fn capture_backdrop_blur(ctx: BackdropBlurCaptureCtx<'_, A>) {
        let BackdropBlurCaptureCtx {
            widgets,
            app,
            view_state,
            state_context,
            device,
            queue,
            engine,
            tree,
            viewport,
            theme,
            scale_factor,
            assets,
        } = ctx;
        widgets.invalidate_paint_cache();
        let mut scratch = vello::Scene::new();
        // Layers queued for the main frame must not be consumed (and lost) by
        // the auxiliary offscreen capture render below.
        let saved_hdr_layers = engine.take_pending_hdr_layers();
        widgets.set_backdrop_skip_pass(true);
        let mut capture_record_ms = 0.0;
        let capture_result = {
            let mut canvas_context =
                CanvasContext::new(device, queue, engine, theme, &app.font_data());
            let mut dispatch = RuntimeCanvasDispatch {
                app,
                context: &mut canvas_context,
                viewport,
                tree,
                record_ms: &mut capture_record_ms,
            };
            widgets.draw_with_assets_and_canvas(
                &mut scratch,
                tree,
                viewport,
                view_state,
                theme,
                scale_factor as f32,
                false,
                assets,
                state_context,
                &mut dispatch,
            )
        };
        widgets.set_backdrop_skip_pass(false);
        let capture_layers = engine.take_pending_hdr_layers();
        let blur_bounds = widgets.take_backdrop_blur_bounds();
        let glass_bounds = widgets.collect_liquid_glass_bounds(tree);
        if capture_result.is_ok() && (!blur_bounds.is_empty() || !glass_bounds.is_empty()) {
            let scale = valid_scale_factor(scale_factor);
            let mut physical = vello::Scene::new();
            physical.append(&scratch, Some(vello::kurbo::Affine::scale(scale)));
            crate::widgets::backdrop_blur::preserve_image_atlas(&mut physical);
            let physical_w = (viewport.width as f64 * scale).ceil().max(1.0) as u32;
            let physical_h = (viewport.height as f64 * scale).ceil().max(1.0) as u32;
            let mut capture_all = saved_hdr_layers.clone();
            capture_all.extend(capture_layers);
            engine.restore_pending_hdr_layers(capture_all);
            let captured = crate::widgets::render_scene_offscreen(
                device,
                queue,
                engine,
                &physical,
                physical_w,
                physical_h,
                theme.background,
            );
            engine.restore_pending_hdr_layers(saved_hdr_layers.clone());
            if let Ok(image) = captured {
                if !blur_bounds.is_empty() {
                    let images = crate::widgets::backdrop_blur::blur_panel_regions(
                        image.as_raw(),
                        physical_w,
                        physical_h,
                        &blur_bounds,
                        scale as f32,
                    );
                    widgets.set_backdrop_blur_images(images);
                }
                if !glass_bounds.is_empty() {
                    let backdrops = crate::widgets::effect_dispatch::crop_liquid_glass_backdrops(
                        image.as_raw(),
                        physical_w,
                        physical_h,
                        &glass_bounds,
                        scale as f32,
                    );
                    widgets.set_liquid_glass_backdrops(backdrops);
                }
            }
        }
        engine.restore_pending_hdr_layers(saved_hdr_layers);
        widgets.invalidate_paint_cache();
    }

    pub(crate) fn handle_accessibility_step(
        &mut self,
        id: crate::view::ViewId,
        kind: crate::view::ViewKind,
        increment: bool,
    ) {
        let dir = if increment { 1.0_f32 } else { -1.0_f32 };
        let step_i = if increment { 1 } else { -1 };
        match kind {
            crate::view::ViewKind::Slider {
                value,
                min,
                max,
                disabled,
                ..
            } if !disabled => {
                if value.is_finite() && min.is_finite() && max.is_finite() {
                    let (lo, hi) = (min.min(max), min.max(max));
                    let tenth = (hi / 100.0 - lo / 100.0).abs();
                    let step = if tenth.is_finite() && tenth > 0.0 {
                        tenth
                    } else {
                        f32::EPSILON
                    };
                    let next = (value + dir * step).clamp(lo, hi);
                    if next.is_finite() && next != value {
                        self.notify_slider_change(id, next);
                        self.notify_slider_release(id, next);
                    }
                }
            }
            crate::view::ViewKind::Knob {
                value,
                step,
                min,
                max,
                disabled,
                ..
            } if !disabled => {
                if value.is_finite() && min.is_finite() && max.is_finite() {
                    let (lo, hi) = (min.min(max), min.max(max));
                    let step = if step.is_finite() && step > 0.0 {
                        step
                    } else {
                        let tenth = (hi / 100.0 - lo / 100.0).abs();
                        if tenth.is_finite() && tenth > 0.0 {
                            tenth
                        } else {
                            f64::EPSILON
                        }
                    };
                    let next = (value + dir as f64 * step).clamp(lo, hi);
                    let next_f32 = next.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
                    if next != value && next_f32.is_finite() {
                        self.notify_slider_change(id, next_f32);
                        self.notify_slider_release(id, next_f32);
                    }
                }
            }
            crate::view::ViewKind::Timeline {
                playhead,
                duration,
                disabled,
                ..
            } if !disabled => {
                let duration = duration.max(0.0);
                if playhead.is_finite() && duration.is_finite() && duration > 0.0 {
                    let step = (duration / 100.0).max(f64::EPSILON);
                    let next = (playhead + dir as f64 * step).clamp(0.0, duration);
                    if next != playhead {
                        self.notify_timeline_scrub(id, next);
                    }
                }
            }
            crate::view::ViewKind::SplitPane { ratio, .. } => {
                if ratio.is_finite() {
                    let next = (ratio + dir * 0.01).clamp(0.05, 0.95);
                    if next != ratio {
                        self.notify_split_pane_change(id, next);
                    }
                }
            }
            crate::view::ViewKind::ColorPicker { color, .. } => {
                if let Some(next) =
                    crate::widgets::WidgetRenderer::step_color_picker_color(&color, increment)
                {
                    self.notify_color_change(id, next.clone());
                    self.notify_color_release(id, next);
                }
            }
            crate::view::ViewKind::Stepper {
                value,
                step,
                min,
                max,
                disabled,
                ..
            } if !disabled => {
                if value.is_finite() && step.is_finite() && min.is_finite() && max.is_finite() {
                    let (lo, hi) = (min.min(max), min.max(max));
                    let next = (value + dir * step).clamp(lo, hi);
                    self.notify_stepper_change(id, next);
                }
            }
            crate::view::ViewKind::Pagination {
                page, total_pages, ..
            } => {
                let next = (page + step_i as i64).clamp(1, total_pages.max(1));
                if next != page {
                    self.notify_pagination_change(id, next);
                }
            }
            crate::view::ViewKind::FontPicker { selected, .. } => {
                let families = self.widgets.font_picker_families_list();
                if !families.is_empty() {
                    let cur = families.iter().position(|f| f == &selected).unwrap_or(0);
                    let next = (cur as i32 + step_i).clamp(0, families.len() as i32 - 1) as usize;
                    self.notify_font_change(id, families[next].clone());
                }
            }
            crate::view::ViewKind::GradientPicker { .. } => {
                if let Some((target, css)) =
                    self.widgets.adjust_gradient_picker_at(id, step_i, false)
                {
                    self.notify_gradient_change(target, css);
                }
            }
            crate::view::ViewKind::CurveEditor { .. } => {
                if let Some((target, json)) =
                    self.widgets.adjust_curve_editor_at(id, 0, -step_i, false)
                {
                    self.notify_curve_change(target, json);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn ime_purpose_for_input_hint(
    text_focused: bool,
    hint: crate::platform::InputHint,
) -> winit::window::ImePurpose {
    if text_focused {
        hint.ime_purpose()
    } else {
        winit::window::ImePurpose::Normal
    }
}

#[allow(dead_code)]
pub(crate) fn ime_purpose_for_focus(
    text_focused: bool,
    is_password: bool,
) -> winit::window::ImePurpose {
    let hint = if is_password {
        crate::platform::InputHint::Password
    } else {
        crate::platform::InputHint::Normal
    };
    ime_purpose_for_input_hint(text_focused, hint)
}

#[cfg(test)]
mod slider_like_accessibility_step_tests {
    use super::*;

    struct EventLog(Vec<AmeEvent>);

    impl App for EventLog {
        fn on_event(&mut self, event: &AmeEvent) {
            self.0.push(event.clone());
        }
    }

    fn app() -> AmeApplication<EventLog> {
        let context = StateContext::default();
        AmeApplication::new(
            EventLog(Vec::new()),
            context.clone(),
            context.view_state_store(),
        )
    }

    #[test]
    fn accessibility_increment_steps_knob_by_its_declared_step() {
        let mut app = app();
        let id = crate::view::ViewId(9);
        let kind = crate::view::ViewKind::Knob {
            value: 25.0,
            min: 0.0,
            max: 100.0,
            step: 5.0,
            default: 25.0,
            name: "Gain".to_owned(),
            disabled: false,
            action_id: Some("changed".to_owned()),
        };
        app.handle_accessibility_step(id, kind, true);
        assert!(app.app.0.iter().any(|event| matches!(
            event,
            AmeEvent::SliderChanged { target, value }
                if *target == id && (*value - 30.0).abs() < 1e-4
        )));
    }

    #[test]
    fn accessibility_increment_on_disabled_knob_is_ignored() {
        let mut app = app();
        let id = crate::view::ViewId(10);
        let kind = crate::view::ViewKind::Knob {
            value: 25.0,
            min: 0.0,
            max: 100.0,
            step: 5.0,
            default: 25.0,
            name: "Gain".to_owned(),
            disabled: true,
            action_id: None,
        };
        app.handle_accessibility_step(id, kind, true);
        assert!(app.app.0.is_empty());
    }

    #[test]
    fn accessibility_slider_step_avoids_range_overflow_and_non_finite_values() {
        let mut range_app = app();
        let id = crate::view::ViewId(12);
        let kind = crate::view::ViewKind::Slider {
            value: 0.0,
            min: -f32::MAX,
            max: f32::MAX,
            disabled: false,
            action_id: Some("changed".to_owned()),
            thumb_color: None,
            active_color: None,
            track_color: None,
            track_thickness: None,
            height: None,
        };
        range_app.handle_accessibility_step(id, kind, true);
        let stepped = range_app.app.0.iter().find_map(|event| match event {
            AmeEvent::SliderChanged { target, value } if *target == id => Some(*value),
            _ => None,
        });
        let stepped = stepped.expect("slider change event");
        assert!(stepped.is_finite());
        assert!(stepped > 0.0 && stepped < f32::MAX);

        let mut nan_app = app();
        let nan = crate::view::ViewKind::Slider {
            value: f32::NAN,
            min: 0.0,
            max: 1.0,
            disabled: false,
            action_id: None,
            thumb_color: None,
            active_color: None,
            track_color: None,
            track_thickness: None,
            height: None,
        };
        nan_app.handle_accessibility_step(id, nan, true);
        assert!(nan_app.app.0.is_empty());
    }

    #[test]
    fn accessibility_decrement_nudges_split_pane_ratio() {
        let mut app = app();
        let id = crate::view::ViewId(11);
        let kind = crate::view::ViewKind::SplitPane {
            axis: crate::view::StackAxis::Horizontal,
            ratio: 0.5,
            animation: None,
            action_id: Some("resize".to_owned()),
        };
        app.handle_accessibility_step(id, kind, false);
        assert!(app.app.0.iter().any(|event| matches!(
            event,
            AmeEvent::SplitPaneChanged { target, ratio }
                if *target == id && (*ratio - 0.49).abs() < 1e-4
        )));
    }

    #[test]
    fn accessibility_gradient_step_moves_selected_stop_and_keeps_order() {
        let mut app = app();
        let tree = crate::view::View::GradientPicker(
            crate::view::GradientPickerView::new([
                crate::view::GradientStop::new(0.0, "#111111"),
                crate::view::GradientStop::new(3.0, "#222222"),
            ])
            .action_id("gp"),
        )
        .build()
        .expect("gradient picker builds")
        .tree;
        let id = tree.root.id;
        let kind = tree.root.kind.clone();
        let context = crate::app::StateContext::default();
        let mut states = context.view_state_store();
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 400,
                    height: 120,
                },
                &mut states,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("gradient picker draws");
        app.last_view_tree = Some(std::sync::Arc::new(tree));
        app.handle_accessibility_step(id, kind, true);
        let css = app
            .app
            .0
            .iter()
            .find_map(|event| match event {
                AmeEvent::ActionInvoked {
                    value: Some(crate::event::ActionValue::Text(text)),
                    ..
                } => Some(text.clone()),
                _ => None,
            })
            .expect("gradient change event");
        assert_eq!(css, "linear-gradient(90deg, 3% #222222, 5% #111111)");
    }

    #[test]
    fn accessibility_curve_step_keeps_endpoints_pinned() {
        let mut app = app();
        let tree = crate::view::View::CurveEditor(
            crate::view::CurveEditorView::new([
                crate::view::CurvePoint::new(0.0, 0.0),
                crate::view::CurvePoint::new(0.5, 0.5),
                crate::view::CurvePoint::new(1.0, 1.0),
            ])
            .action_id("curve"),
        )
        .build()
        .expect("curve editor builds")
        .tree;
        let id = tree.root.id;
        let kind = tree.root.kind.clone();
        let context = crate::app::StateContext::default();
        let mut states = context.view_state_store();
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 320,
                    height: 240,
                },
                &mut states,
                &crate::theme::Theme::light(),
                1.0,
            )
            .expect("curve editor draws");
        app.last_view_tree = Some(std::sync::Arc::new(tree));
        app.handle_accessibility_step(id, kind, true);
        let json = app
            .app
            .0
            .iter()
            .find_map(|event| match event {
                AmeEvent::ActionInvoked {
                    value: Some(crate::event::ActionValue::Text(text)),
                    ..
                } => Some(text.clone()),
                _ => None,
            })
            .expect("curve change event");
        let parsed = crate::view::parse_curve_json(&json).expect("emitted curve JSON must parse");
        assert_eq!(parsed[0].x, 0.0);
        assert_eq!(parsed[parsed.len() - 1].x, 1.0);
    }
}
