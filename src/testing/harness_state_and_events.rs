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

    pub(crate) fn sync_view_tree(&mut self) -> Result<(), UiTestError> {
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
            // Unchanged Arcs are already validated and cloned into `self.tree`.
            let unchanged = self
                .shared_tree
                .as_ref()
                .is_some_and(|previous| Arc::ptr_eq(previous, &tree));
            if !unchanged {
                tree.validate()
                    .map_err(|error| UiTestError::Layout(error.to_string()))?;
                self.shared_tree = Some(Arc::clone(&tree));
                self.tree = (*tree).clone();
            }
            return Ok(());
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
        Ok(())
    }

    /// Rebuild the view tree from the app (`try_shared_view_tree_arc` or
    /// `view_with_state`) and re-run layout/paint (`REQ-656`).
    pub fn rebuild(&mut self) -> Result<(), UiTestError> {
        self.snapshot_cache = None;
        self.sync_view_tree()?;
        self.draw_current()
    }

    pub(crate) fn prepare_renderer_for_frame(&mut self) {
        self.renderer
            .set_text_direction(self.app.window_config().text_direction);
        // Honour the host's declared accessibility adaptations in headless
        // measurement too, so `amec measure` and screenshot probes observe
        // the same reduced-motion behavior the native window runtime does.
        self.renderer
            .set_reduced_motion(self.app.accessibility_adaptation().reduced_motion);
        self.renderer
            .set_presence_enabled(self.app.accessibility_adaptation().exit_retention);
        self.renderer
            .set_high_contrast(crate::system_appearance::effective_high_contrast(
                self.app.accessibility_adaptation().high_contrast,
            ));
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
        self.renderer
            .set_max_content_width(self.content_max_width());
    }

    pub(crate) fn draw_current(&mut self) -> Result<(), UiTestError> {
        self.snapshot_cache = None;
        self.prepare_renderer_for_frame();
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
            .set_max_content_width(self.content_max_width());
        let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        };
        self.renderer
            .draw_with_assets_and_canvas(
                &mut scene,
                &self.tree,
                self.viewport,
                &mut self.state,
                &theme,
                scale,
                false,
                &AssetStore::default(),
                &self.state_context,
                &mut dispatch,
            )
            .map_err(UiTestError::Layout)?;
        self.renderer.invalidate_headless_canvas_cache();
        Ok(())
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

    /// Poll `predicate` against the host app until it returns `true` or
    /// `timeout` elapses, rebuilding between polls so controls whose enabled
    /// or visible state depends on async host work refresh automatically.
    pub fn wait_until(
        &mut self,
        timeout: Duration,
        predicate: impl FnMut(&A) -> bool,
    ) -> Result<bool, UiTestError> {
        self.wait_until_with_poll(timeout, Duration::from_millis(10), predicate)
    }

    /// Variant of [`Self::wait_until`] with an explicit poll interval.
    pub fn wait_until_with_poll(
        &mut self,
        timeout: Duration,
        poll_interval: Duration,
        mut predicate: impl FnMut(&A) -> bool,
    ) -> Result<bool, UiTestError> {
        let start = Instant::now();
        let interval = poll_interval.max(Duration::from_millis(1));
        loop {
            if predicate(&self.app) {
                self.rebuild()?;
                return Ok(true);
            }
            if start.elapsed() >= timeout {
                return Ok(false);
            }
            let remaining = timeout.saturating_sub(start.elapsed());
            let sleep_for = interval.min(remaining);
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::sleep(sleep_for);
            #[cfg(target_arch = "wasm32")]
            let _ = sleep_for;
            self.rebuild()?;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::View;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct AsyncFlagApp {
        ready: Arc<AtomicBool>,
    }

    impl App for AsyncFlagApp {
        fn view(&mut self) -> View {
            let label = if self.ready.load(Ordering::Acquire) {
                "Ready"
            } else {
                "Working"
            };
            View::Text(label.to_owned())
        }
    }

    #[test]
    fn wait_until_returns_true_when_predicate_becomes_ready_and_rebuilds() {
        let ready = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&ready);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            flag.store(true, Ordering::Release);
        });
        let mut harness = UiTestHarness::new(
            AsyncFlagApp { ready },
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .expect("harness");
        assert!(
            harness
                .wait_until_with_poll(
                    Duration::from_millis(250),
                    Duration::from_millis(5),
                    |app| app.ready.load(Ordering::Acquire),
                )
                .expect("wait_until")
        );
        assert!(harness.texts().iter().any(|t| t == "Ready"));
    }

    #[test]
    fn wait_until_returns_false_on_timeout() {
        let ready = Arc::new(AtomicBool::new(false));
        let mut harness = UiTestHarness::new(
            AsyncFlagApp { ready },
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .expect("harness");
        assert!(
            !harness
                .wait_until_with_poll(Duration::from_millis(20), Duration::from_millis(5), |app| {
                    app.ready.load(Ordering::Acquire)
                },)
                .expect("wait_until timeout")
        );
    }

    #[test]
    fn headless_frame_applies_increased_contrast_preference() {
        let mut harness = UiTestHarness::from_view_factory(
            || View::Text("hi".to_owned()),
            Viewport {
                width: 200,
                height: 100,
            },
            1.0,
        )
        .expect("harness");
        crate::system_appearance::set_prefers_increased_contrast(true);
        let drawn = harness.draw_current();
        let high_contrast = harness.renderer.high_contrast();
        crate::system_appearance::set_prefers_increased_contrast(false);
        drawn.expect("draw");
        assert!(
            high_contrast,
            "a host reporting increased contrast must reach the renderer in headless frames too"
        );
    }
}
