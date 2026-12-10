use super::*;

impl<A: App> UiTestHarness<A> {
    /// Activate the focused button as if Enter had been pressed.
    pub fn press_enter(&mut self) -> Result<Option<ViewId>, UiTestError> {
        if let Some(id) = self.renderer.focused_text_field_id()
            && !self.renderer.focused_text_area()
        {
            let value = self.renderer.focused_text_value();
            self.actions
                .invoke_text_submit_with_value(id, value.clone());
            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                id,
                crate::event::ActionKind::TextSubmit,
                value.map(crate::event::ActionValue::Text),
            ) {
                self.app.on_event(&action);
            }
            self.rebuild()?;
            return Ok(Some(id));
        }
        let Some((id, [x, y, width, height])) = self.renderer.focused_button_bounds() else {
            return Ok(None);
        };
        if !self.renderer.press_focused_button() {
            return Ok(None);
        }
        self.renderer.release_focused_button();
        let x = f64::from(x + width * 0.5);
        let y = f64::from(y + height * 0.5);
        self.actions.invoke(id, crate::view::PressEvent { x, y });
        self.app
            .on_event(&crate::event::AmeEvent::ButtonClicked(id));
        let action_value = self.tree.node(id).and_then(|node| match &node.kind {
            crate::view::ViewKind::Button { action_value, .. } => {
                action_value.clone().map(crate::event::ActionValue::Text)
            }
            _ => None,
        });
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::ButtonPress,
            action_value,
        ) {
            self.app.on_event(&action);
        }
        self.rebuild()?;
        Ok(Some(id))
    }

    /// Rebuild the view tree from the app (`try_shared_view_tree_arc` or
    /// `view_with_state`) and re-run layout/paint (`REQ-656`).
    pub fn rebuild(&mut self) -> Result<(), UiTestError> {
        self.snapshot_cache = None;
        // Language-driven apps own their whole tree through the shared-view
        // contract; prefer it so headless measurement matches the native
        // window runtime exactly. The native window loop wraps the shared-arc
        // call in catch_unwind so a view panic shows a failure frame instead
        // of tearing the window down; mirror that here so headless measurement
        // also surfaces a deterministic error rather than an unwind.
        let shared = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.app.set_layout_viewport(self.viewport);
            self.app.try_shared_view_tree_arc()
        })) {
            Ok(Ok(tree)) => tree,
            Ok(Err(error)) => return Err(UiTestError::Layout(error)),
            Err(panic_payload) => {
                let message = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic in shared view tree".to_string()
                };
                return Err(UiTestError::Layout(format!(
                    "panic in shared view tree: {message}"
                )));
            }
        };
        if let Some(tree) = shared {
            // Unchanged Arcs are already validated; skip the O(nodes) walk.
            let unchanged = self
                .shared_tree
                .as_ref()
                .is_some_and(|previous| Arc::ptr_eq(previous, &tree));
            let started = crate::wasm_time::Instant::now();
            if !unchanged {
                tree.validate()
                    .map_err(|error| UiTestError::Layout(error.to_string()))?;
            }
            let validate_ms = started.elapsed().as_secs_f64() * 1000.0;
            let started = crate::wasm_time::Instant::now();
            self.shared_tree = Some(Arc::clone(&tree));
            self.tree = (*tree).clone();
            let clone_ms = started.elapsed().as_secs_f64() * 1000.0;
            let started = crate::wasm_time::Instant::now();
            let result = self.draw_current();
            let draw_ms = started.elapsed().as_secs_f64() * 1000.0;
            if std::env::var_os("AME_BENCH_STAGES").is_some() {
                eprintln!(
                    "stages: validate={validate_ms:.2} clone={clone_ms:.2} draw={draw_ms:.2}"
                );
            }
            return result;
        }
        // Mirror the same protection for the Rust-builder fallback path:
        // a view() panic should surface as a deterministic error, not an unwind.
        let built = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.app.view_with_state(&mut self.state).build()
        })) {
            Ok(Ok(tree)) => Ok(tree),
            Ok(Err(error)) => Err(error),
            Err(panic_payload) => {
                let message = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic in view build".to_string()
                };
                return Err(UiTestError::Build(
                    crate::view::ViewBuildError::InvalidTree(format!(
                        "panic in view build: {message}"
                    )),
                ));
            }
        }
        .map_err(UiTestError::Build)?;
        self.tree = built.tree;
        self.actions = built.actions;
        self.draw_current()
    }

    pub(crate) fn draw_current(&mut self) -> Result<(), UiTestError> {
        self.snapshot_cache = None;
        // Honour the host's declared accessibility adaptations in headless
        // measurement too, so `amec measure` and screenshot probes observe
        // the same reduced-motion behavior the native window runtime does.
        self.renderer
            .set_reduced_motion(self.app.accessibility_adaptation().reduced_motion);
        self.renderer
            .set_presence_enabled(self.app.accessibility_adaptation().exit_retention);
        // Mirror the desktop window pump: drain queued toast proposals before
        // paint so pending overlays are visible in headless captures too.
        for toast in self.app.drain_toasts() {
            self.renderer.show_global_toast(
                toast.message,
                toast.duration,
                toast.tone,
                toast.priority,
                toast.retry_action,
                toast.cancel_action,
            );
        }
        // REQ-456: the caret bar eases across frames while the logical caret
        // is already settled. Scene caching would otherwise replay the frame
        // before the move, so force a repaint until the glide lands.
        if self.renderer.caret_motion_is_active() || self.renderer.tab_indicator_motion_is_active()
        {
            self.renderer.invalidate_paint_cache();
        }
        let theme = self.visible_theme();
        struct HeadlessA11yCanvasDispatch<'a, A: App> {
            app: &'a A,
        }
        impl<A: App> crate::app::CanvasSlotDispatch for HeadlessA11yCanvasDispatch<'_, A> {
            fn draw(
                &mut self,
                _canvas_id: &str,
                _scene: &mut vello::Scene,
                _bounds: crate::app::CanvasBounds,
            ) {
            }
            fn scene_dirty(&self, _canvas_id: &str) -> bool {
                false
            }
            fn accessibility_items(
                &self,
                canvas_id: &str,
            ) -> Vec<crate::app::CanvasAccessibilityItem> {
                self.app.canvas_accessibility_items(canvas_id)
            }
        }
        let mut scene = vello::Scene::new();
        let mut dispatch = HeadlessA11yCanvasDispatch { app: &self.app };
        self.renderer
            .set_max_content_width(self.app.content_max_width());
        self.renderer
            .draw_with_assets_and_canvas(
                &mut scene,
                &self.tree,
                self.viewport,
                &mut self.state,
                &theme,
                1.0,
                false,
                &AssetStore::default(),
                &self.state_context,
                &mut dispatch,
            )
            .map_err(UiTestError::Layout)
    }

    pub(crate) fn notify_slider_change(&mut self, id: ViewId, value: f32) {
        self.actions.invoke_slider_change(id, value);
        self.app
            .on_event(&crate::event::AmeEvent::SliderChanged { target: id, value });
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::SliderChange,
            Some(crate::event::ActionValue::Number(f64::from(value))),
        ) {
            self.app.on_event(&action);
        }
    }

    pub(crate) fn debounce_ms_for_node(&self, id: ViewId) -> Option<u32> {
        self.tree.node(id).and_then(|node| match &node.kind {
            crate::view::ViewKind::TextField { debounce_ms, .. } => *debounce_ms,
            _ => None,
        })
    }

    pub fn debounced_text_change_count(&self) -> usize {
        self.text_change_debounces.len()
    }

    /// Fire any due (quiet-window-expired) debounced text changes. Used by
    /// hosts and tests to drive the debounce window deterministically.
    pub fn flush_debounced_text_changes(&mut self) -> usize {
        let now = self.animation_time;
        let due: Vec<ViewId> = self
            .text_change_debounces
            .iter()
            .filter(|(_, (due, _))| *due <= now)
            .map(|(id, _)| *id)
            .collect();
        self.dispatch_debounced_keys(due)
    }

    /// Advance the animation clock just enough to expire the soonest pending
    /// debounce and fire it. Returns the number of dispatched changes.
    pub fn flush_earliest_text_change_debounce(&mut self) -> usize {
        let due_order: Vec<(ViewId, Instant)> = self
            .text_change_debounces
            .iter()
            .map(|(id, (due, _))| (*id, *due))
            .collect();
        let Some(&(id, due)) = due_order.iter().min_by_key(|(_, due)| *due) else {
            return 0;
        };
        self.animation_time = due;
        self.dispatch_debounced_keys(vec![id])
    }

    pub(crate) fn dispatch_debounced_keys(&mut self, due: Vec<ViewId>) -> usize {
        let mut dispatched = 0;
        for id in due {
            let Some((_, value)) = self.text_change_debounces.remove(&id) else {
                continue;
            };
            self.actions.invoke_text_change(id, value.clone());
            self.app
                .on_event(&crate::event::AmeEvent::TextFieldChanged(id, value.clone()));

            if let Some(action) = crate::event::action_invoked(
                &self.tree,
                id,
                crate::event::ActionKind::TextChange,
                Some(crate::event::ActionValue::Text(value)),
            ) {
                self.app.on_event(&action);
            }
            dispatched += 1;
        }
        dispatched
    }

    pub(crate) fn notify_text_change(&mut self, id: ViewId, value: String) {
        self.actions.invoke_text_change(id, value.clone());
        if let Some(ms) = self.debounce_ms_for_node(id).filter(|ms| *ms > 0) {
            let due = self.animation_time + std::time::Duration::from_millis(u64::from(ms));
            self.text_change_debounces.insert(id, (due, value));
            return;
        }
        self.app
            .on_event(&crate::event::AmeEvent::TextFieldChanged(id, value.clone()));
        if let Some(action) = crate::event::action_invoked(
            &self.tree,
            id,
            crate::event::ActionKind::TextChange,
            Some(crate::event::ActionValue::Text(value)),
        ) {
            self.app.on_event(&action);
        }
    }
}
