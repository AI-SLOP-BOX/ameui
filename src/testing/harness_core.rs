use super::*;
use crate::wasm_time::Instant;

impl<A: App> UiTestHarness<A> {
    /// Build and lay out an app at a logical viewport size without creating a
    /// native window or GPU surface.
    pub fn new(app: A, viewport: Viewport) -> Result<Self, UiTestError> {
        Self::new_with_scale_factor(app, viewport, 1.0)
    }

    /// Build the harness with an explicit device pixel ratio for HiDPI tests.
    pub fn new_with_scale_factor(
        app: A,
        viewport: Viewport,
        scale_factor: f32,
    ) -> Result<Self, UiTestError> {
        let animation_time = Instant::now();
        // The harness follows the same two paths the native window uses:
        // language-driven apps supply the shared cached tree through
        // `try_shared_view_tree_arc`; Rust apps build one through
        // `view_with_state`. It falls back to the Rust path, which is
        // what factories take before the first rebuild happens.
        let state_context = StateContext::default();
        let state = state_context.view_state_store();
        let placeholder = View::VStack(Vec::new())
            .build()
            .map_err(UiTestError::Build)?;
        let mut renderer = WidgetRenderer::new();
        for font in app.font_data() {
            renderer.load_font_data(font).map_err(UiTestError::Layout)?;
        }
        renderer.set_font_family(app.font_family());
        renderer.set_font_profile(app.font_profile());
        renderer.set_max_content_width(app.content_max_width());
        renderer.set_full_bleed(app.full_bleed_layout());
        renderer.set_animation_time_override(Some(animation_time));
        let mut harness = Self {
            app,
            viewport,
            scale_factor: scale_factor.max(0.1),
            content_max_width_override: None,
            shared_tree: None,
            renderer,
            state_context,
            state,
            tree: placeholder.tree,
            actions: placeholder.actions,
            animation_time,
            last_focused_text: None,
            hovered_canvas: None,
            window_focused: true,
            app_key_event_count: 0,
            text_change_debounces: std::collections::HashMap::new(),
            transparent_background: false,
            snapshot_cache: None,
            snapshot_cache_hits: 0,
            snapshot_renders: 0,
            gpu_pipeline: None,
        };
        harness.app.on_event(&crate::event::AmeEvent::Resized {
            width: viewport.width,
            height: viewport.height,
        });
        harness.rebuild()?;
        Ok(harness)
    }

    /// Current built tree, useful for finding stable test targets.
    pub fn tree(&self) -> &ViewTree {
        &self.tree
    }

    /// Read-only access to the renderer, for tests inspecting cached text rasters.
    #[doc(hidden)]
    pub fn invalidate_for_benchmark_frame(&mut self) {
        self.snapshot_cache = None;
        self.renderer.invalidate_paint_cache();
    }

    pub fn renderer(&self) -> &crate::widgets::WidgetRenderer {
        &self.renderer
    }

    /// Toggle vector-outline GPU glyph rendering (matching native window hosts)
    /// and invalidate cached paint/snapshot state so the next capture uses it.
    pub fn set_gpu_glyph_text(&mut self, enabled: bool) {
        if self.renderer.gpu_glyph_text_enabled() != enabled {
            self.renderer.set_gpu_glyph_text(enabled);
            self.renderer.invalidate_paint_cache();
            self.snapshot_cache = None;
        }
    }

    /// Whether vector-outline GPU glyph rendering is enabled on this harness.
    pub fn gpu_glyph_text_enabled(&self) -> bool {
        self.renderer.gpu_glyph_text_enabled()
    }

    /// Resolved `[left, top, right, bottom]` rect of the visible tooltip,
    /// after viewport edge flip/shift (REQ-446).
    pub fn painted_tooltip_rect(&self) -> Option<[f32; 4]> {
        self.renderer.painted_tooltip_rect()
    }

    /// View id of the control whose tooltip is currently visible.
    pub fn tooltip_shown_target(&self) -> Option<ViewId> {
        self.renderer.tooltip_shown_target()
    }

    /// Whether the shared tooltip warmup window is still open.
    pub fn tooltip_warmup_active(&self) -> bool {
        self.renderer.tooltip_warmup_active()
    }

    /// Pending tooltip deadline, when a hover is timing one.
    pub fn tooltip_deadline(&self) -> Option<Instant> {
        self.renderer.tooltip_deadline()
    }

    /// Cached-measurement count for tests that need to pin prewarm behavior.
    #[doc(hidden)]
    pub fn renderer_snapshot_text_measurement_count(&self) -> usize {
        self.renderer.text_measurement_cache_len()
    }

    /// Walk the current tree and run the renderer's measuring function on every
    /// Text/Caption/Title/SelectableText/Markdown span, warming the measurement
    /// cache so future layout passes skip the shaping cost for those spans.
    /// Returns the number of measurement entries newly inserted.
    pub fn prewarm_text_shaping(&mut self) -> usize {
        let before = self.renderer.text_measurement_cache_len();
        fn walk(renderer: &mut WidgetRenderer, node: &crate::view::ViewNode) {
            use crate::view::ViewKind as K;
            match &node.kind {
                K::Text(text) | K::SelectableText(text) | K::Title(text) | K::Caption(text) => {
                    let _ = renderer.measure_text(text, 16.0);
                }
                K::TextSized { text, size, .. } => {
                    let _ = renderer.measure_text(text, *size as f32);
                }
                K::TextWeighted { text, size, .. } => {
                    let _ = renderer.measure_text(text, *size as f32);
                }
                K::Markdown { spans } => {
                    for span in spans {
                        let _ = renderer.measure_text(&span.text, 14.0);
                    }
                }
                _ => {}
            }
            for child in &node.children {
                walk(renderer, child);
            }
        }
        walk(&mut self.renderer, &self.tree.root.clone());
        self.renderer.text_measurement_cache_len() - before
    }

    /// A node's local logical-pixel rectangle from the most recent layout.
    pub fn layout_bounds(&self, id: ViewId) -> Option<[f32; 4]> {
        self.renderer.layout_bounds(id)
    }

    /// Whether `id` is currently focusable in the latest rendered frame.
    pub fn is_focusable(&self, id: ViewId) -> bool {
        self.renderer.is_focusable(id)
    }

    /// Wall-clock stage timings (node walk, taffy layout, paint) of the most
    /// recent frame, for benchmark assertions that are robust to scheduler
    /// gaps between harness calls.
    pub fn last_frame_stages(&self) -> crate::widgets::FrameStages {
        self.renderer.last_frame_stages()
    }

    /// The shared-view Arc behind the current tree, when the app supplies one.
    #[doc(hidden)]
    pub fn tree_arc(&self) -> Option<Arc<ViewTree>> {
        self.shared_tree.clone()
    }

    /// Find the first built-in button with this visible label, falling back
    /// to an exact `action_id` match (`REQ-676`).
    pub fn find_button(&self, label_or_action: &str) -> Option<ViewId> {
        fn find_by_label(node: &crate::view::ViewNode, label: &str) -> Option<ViewId> {
            if matches!(&node.kind, crate::view::ViewKind::Button { label: value, .. } if value == label)
            {
                return Some(node.id);
            }
            node.children
                .iter()
                .find_map(|child| find_by_label(child, label))
        }
        find_by_label(&self.tree.root, label_or_action)
            .or_else(|| self.find_button_by_action(label_or_action))
    }

    /// Find the first built-in button with this exact `action_id` (`REQ-676`).
    pub fn find_button_by_action(&self, action_id: &str) -> Option<ViewId> {
        fn find(node: &crate::view::ViewNode, action_id: &str) -> Option<ViewId> {
            if matches!(
                &node.kind,
                crate::view::ViewKind::Button {
                    action_id: Some(value),
                    ..
                } if value == action_id
            ) {
                return Some(node.id);
            }
            node.children
                .iter()
                .find_map(|child| find(child, action_id))
        }
        find(&self.tree.root, action_id)
    }

    /// Read the application state after an interaction.
    pub fn app(&self) -> &A {
        &self.app
    }

    /// Mutate application-owned test inputs before rebuilding the view.
    /// Invalidates the cached snapshot so the next capture rebuilds and paints
    /// the updated state (`REQ-656`).
    pub fn app_mut(&mut self) -> &mut A {
        self.snapshot_cache = None;
        &mut self.app
    }

    /// Advance the headless animation clock and render the resulting frame.
    /// This also activates delayed tooltips when their hover delay has elapsed.
    pub fn advance_time_by(&mut self, elapsed: Duration) -> Result<bool, UiTestError> {
        let Some(now) = self.animation_time.checked_add(elapsed) else {
            return Ok(false);
        };
        let was_animating = self.renderer.has_active_animations();
        self.animation_time = now;
        self.renderer.set_animation_time_override(Some(now));
        let tooltip_appeared = self.renderer.activate_tooltip_if_due(now);
        let hover_exit = self.renderer.activate_hover_exits_if_due(now);
        let hover_actions = self.renderer.take_hover_actions();
        self.draw_current()?;
        for (target, action_id) in hover_actions {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
        Ok(
            was_animating
                || tooltip_appeared
                || hover_exit
                || self.renderer.has_active_animations(),
        )
    }

    /// Advances the harness animation clock deterministically, then rebuilds
    /// so tween-driven bounds and eased fractions reflect the new instant.
    /// Returns whether anything is still animating afterward.
    pub fn advance_animation_time(&mut self, elapsed: Duration) -> Result<(), UiTestError> {
        let Some(now) = self.animation_time.checked_add(elapsed) else {
            return Err(UiTestError::Layout("animation clock overflow".into()));
        };
        self.animation_time = now;
        self.renderer.set_animation_time_override(Some(now));
        let hover_exit = self.renderer.activate_hover_exits_if_due(now);
        let hover_actions = self.renderer.take_hover_actions();
        self.draw_current()?;
        for (target, action_id) in hover_actions {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target,
                action_id,
                value: None,
            });
        }
        let _ = hover_exit;
        Ok(())
    }

    /// Resets the animation clock to a deterministic zero instant.
    pub fn reset_animation_clock(&mut self) {
        self.animation_time = Instant::now();
        self.renderer
            .set_animation_time_override(Some(self.animation_time));
    }

    /// Rebuilds and repaints the current app view without any interaction.
    pub fn refresh(&mut self) -> Result<(), UiTestError> {
        self.rebuild()
    }

    /// Ask the app whether a native close request should end the event loop.
    /// This follows the same callback order as the desktop runtime and lets
    /// tests exercise unsaved-changes confirmation without opening a window.
    pub fn request_close(&mut self) -> Result<bool, UiTestError> {
        self.app.on_event(&crate::event::AmeEvent::CloseRequested);
        let should_close = self.app.on_close_requested() || self.app.exit_requested();
        if !should_close {
            self.rebuild()?;
        }
        Ok(should_close)
    }

    /// Change the logical test viewport and recalculate layout.
    pub fn resize(&mut self, viewport: Viewport) -> Result<(), UiTestError> {
        self.viewport = viewport;
        self.snapshot_cache = None;
        self.renderer.invalidate_paint_cache();
        self.app.on_event(&crate::event::AmeEvent::Resized {
            width: viewport.width,
            height: viewport.height,
        });
        self.rebuild()
    }

    /// Toggle edge-to-edge layout for headless measurement and interaction
    /// scenarios. Redraw immediately so subsequent bounds/snapshots reflect
    /// the selected chrome policy rather than a stale layout.
    pub fn set_full_bleed(&mut self, full_bleed: bool) -> Result<(), UiTestError> {
        self.renderer.set_full_bleed(full_bleed);
        self.draw_current()
    }

    /// Override the maximum logical content width for headless measurement
    /// (e.g. `Some(1240.0)` for the centered cap or `None` for unbounded full-width
    /// host parity). Redraw immediately so bounds reflect the selected width.
    pub fn set_content_max_width(&mut self, width: Option<f32>) -> Result<(), UiTestError> {
        self.content_max_width_override = Some(width);
        self.renderer.set_max_content_width(width);
        self.draw_current()
    }

    /// Active maximum logical content width after any headless override.
    pub fn content_max_width(&self) -> Option<f32> {
        self.content_max_width_override
            .unwrap_or_else(|| self.app.content_max_width())
    }

    /// Clicks a date-picker day cell (or a nav button) at logical coordinates
    /// and dispatches the resulting change through the standard pipeline.
    pub fn click_at(&mut self, x: f64, y: f64) -> Result<bool, UiTestError> {
        let clicked = self.click(x, y)?;
        Ok(clicked.is_some())
    }

    /// Drags inside a color picker's field or hue bar to the given point and
    /// dispatches the change through the same pipeline as the window runtime.
    pub fn drag_color_picker_to(
        &mut self,
        id: ViewId,
        x: f64,
        y: f64,
    ) -> Result<bool, UiTestError> {
        let Some(bounds) = self.renderer.color_picker_bounds(id) else {
            return Ok(false);
        };
        let mut changed = false;
        if let Some((target, color)) = self.renderer.begin_color_picker_drag(
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + 8.0),
        ) {
            self.notify_color_change(target, color);
            changed = true;
        }
        if let Some((target, color)) = self.renderer.update_color_picker_drag(x, y) {
            self.notify_color_change(target, color);
            changed = true;
        }
        let (final_changed, final_id, final_color) = self.renderer.end_color_picker_drag(x, y);
        if final_changed {
            self.notify_color_change(final_id, final_color.clone());
            changed = true;
        }
        self.actions.invoke_color_release(final_id, final_color);
        if changed {
            self.rebuild()?;
        }
        Ok(changed)
    }

    pub(crate) fn notify_date_change(&mut self, id: ViewId, date: String) {
        self.actions.invoke_date_change(id, date.clone());
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::DateChange,
            Some(crate::event::ActionValue::Text(date)),
        ) {
            self.app.on_event(&action);
        }
    }

    pub(crate) fn notify_stepper_change(&mut self, id: ViewId, value: f32) {
        self.actions.invoke_stepper_change(id, value);
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::StepperChange,
            Some(crate::event::ActionValue::Number(f64::from(value))),
        ) {
            self.app.on_event(&action);
        }
    }

    pub(crate) fn notify_pagination_change(&mut self, id: ViewId, page: i64) {
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::PaginationChange,
            Some(crate::event::ActionValue::Number(page as f64)),
        ) {
            self.app.on_event(&action);
        }
    }

    pub(crate) fn notify_color_change(&mut self, id: ViewId, color: String) {
        self.actions.invoke_color_change(id, color.clone());
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::ColorChange,
            Some(crate::event::ActionValue::Text(color)),
        ) {
            self.app.on_event(&action);
        }
    }

    /// Drags a `DragSource` view onto a logical drop point and dispatches the
    /// same typed `Drop` action the window runtime produces. Returns whether
    /// a drop target accepted the drag.
    pub fn drag_and_drop(
        &mut self,
        source: ViewId,
        target_x: f64,
        target_y: f64,
    ) -> Result<bool, UiTestError> {
        if !target_x.is_finite() || !target_y.is_finite() {
            return Err(UiTestError::Layout(
                "drop coordinates must be finite".into(),
            ));
        }
        let Some(source_bounds) = self.layout_metrics(source).map(|metrics| metrics.bounds) else {
            return Ok(false);
        };
        let source_x = f64::from(source_bounds[0] + source_bounds[2] * 0.5);
        let source_y = f64::from(source_bounds[1] + source_bounds[3] * 0.5);
        if !self.renderer.begin_pointer_drag(source_x, source_y) {
            return Ok(false);
        }
        self.app.on_event(&crate::event::AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x: source_x,
            y: source_y,
        });

        // Move past the native 5 px drag threshold before heading to the drop
        // point, matching the state transition used by the window event loop.
        let threshold_x = source_x + 6.0;
        self.renderer.update_hover(threshold_x, source_y);
        self.app.on_event(&crate::event::AmeEvent::PointerMoved {
            x: threshold_x,
            y: source_y,
        });
        let source_action = self.renderer.update_pointer_drag(threshold_x, source_y);
        if let Some((target, action_id, payload)) = source_action {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target,
                action_id,
                value: Some(crate::event::ActionValue::Text(payload)),
            });
        }

        self.renderer.update_hover(target_x, target_y);
        self.app.on_event(&crate::event::AmeEvent::PointerMoved {
            x: target_x,
            y: target_y,
        });
        self.renderer.update_pointer_drag(target_x, target_y);
        let (was_drag, drop_action, _released_payload) =
            self.renderer.end_pointer_drag(target_x, target_y);
        let accepted = if was_drag {
            if let Some((target, action_id, payload, position)) = drop_action {
                self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                    target,
                    action_id,
                    value: Some(crate::event::ActionValue::Drop { payload, position }),
                });
                true
            } else {
                false
            }
        } else {
            false
        };
        self.app.on_event(&crate::event::AmeEvent::PointerUp {
            button: crate::event::PointerButton::Primary,
            x: target_x,
            y: target_y,
        });
        self.rebuild()?;
        Ok(accepted)
    }

    /// Invoke an action by `action_id` (#132). Resolves the real target `ViewId`
    /// from the current tree when present (or `ViewId(0)` for menu-only actions
    /// with no widget node in the tree), delivers `AmeEvent::ActionInvoked`,
    /// and rebuilds the view tree.
    pub fn invoke_action(
        &mut self,
        action_id: &str,
        value: Option<crate::event::ActionValue>,
    ) -> Result<bool, UiTestError> {
        fn find_target(
            tree: &crate::view::ViewTree,
            node: &crate::view::ViewNode,
            action_id: &str,
        ) -> Option<ViewId> {
            let id = node.id;
            let matches = tree.button_action_id(id) == Some(action_id)
                || tree.overlay_dismiss_action_id(id) == Some(action_id)
                || tree.checkbox_action_id(id) == Some(action_id)
                || tree.stepper_action_id(id) == Some(action_id)
                || tree.timeline_action_id(id) == Some(action_id)
                || tree.pagination_action_id(id) == Some(action_id)
                || tree.date_action_id(id) == Some(action_id)
                || tree.color_action_id(id) == Some(action_id)
                || tree.slider_action_id(id) == Some(action_id)
                || tree.select_action_id(id) == Some(action_id)
                || tree.curve_editor_action_id(id) == Some(action_id)
                || tree.gradient_picker_action_id(id) == Some(action_id)
                || tree.font_picker_action_id(id) == Some(action_id)
                || tree.command_palette_action_id(id) == Some(action_id)
                || tree.split_pane_action_id(id) == Some(action_id)
                || tree.text_change_action_id(id) == Some(action_id)
                || tree.text_submit_action_id(id) == Some(action_id);
            if matches {
                return Some(id);
            }
            node.children
                .iter()
                .find_map(|child| find_target(tree, child, action_id))
        }
        let target = find_target(&self.tree, &self.tree.root, action_id).unwrap_or(ViewId(0));
        self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
            target,
            action_id: action_id.to_owned(),
            value,
        });
        self.rebuild()?;
        Ok(true)
    }

    /// Collect visible text strings from the current view tree in preorder (#132).
    pub fn texts(&self) -> Vec<String> {
        fn collect(node: &crate::view::ViewNode, out: &mut Vec<String>) {
            match &node.kind {
                crate::view::ViewKind::Text(text)
                | crate::view::ViewKind::SelectableText(text)
                | crate::view::ViewKind::Title(text)
                | crate::view::ViewKind::Caption(text)
                | crate::view::ViewKind::TextSized { text, .. }
                | crate::view::ViewKind::TextWeighted { text, .. } => {
                    if !text.is_empty() {
                        out.push(text.clone());
                    }
                }
                crate::view::ViewKind::Markdown { spans } => {
                    let joined: String = spans.iter().map(|span| span.text.as_str()).collect();
                    if !joined.is_empty() {
                        out.push(joined);
                    }
                }
                crate::view::ViewKind::Button { label, .. } if !label.is_empty() => {
                    out.push(label.clone());
                }
                _ => {}
            }
            for child in &node.children {
                collect(child, out);
            }
        }
        let mut out = Vec::new();
        collect(&self.tree.root, &mut out);
        out
    }

    /// Move keyboard focus forward or backward in widget tree order,
    /// honouring declared `.focus_scope(trap: true)` and modal focus traps.
    pub fn tab(&mut self, reverse: bool) -> bool {
        let scopes = crate::dsl_runtime_parity::focus_scopes(&self.tree);
        let moved = self.renderer.move_focus_with_scopes(reverse, &scopes);
        self.notify_text_focus_transitions();
        moved
    }

    /// Snapshot the renderer's current focus state for temporary probes.
    pub fn snapshot_focus_state(&self) -> crate::widgets::FocusStateSnapshot {
        self.renderer.snapshot_focus_state()
    }

    /// Restore a previously snapshotted focus state.
    pub fn restore_focus_state(
        &mut self,
        snapshot: crate::widgets::FocusStateSnapshot,
    ) -> Result<(), UiTestError> {
        self.renderer.restore_focus_state(snapshot);
        self.notify_text_focus_transitions();
        self.rebuild()
    }

    /// Active focus-trap scope (from a declared `.focus_scope(trap: true)`
    /// containing focus or an open modal/menu/palette), if any.
    pub fn active_focus_trap_scope(&self) -> Option<crate::view::NodePath> {
        let scopes = crate::dsl_runtime_parity::focus_scopes(&self.tree);
        self.renderer.focus_scope_for_navigation(&scopes)
    }
}
