use super::*;

impl<A: App> UiTestHarness<A> {
    /// Physical scale factor currently applied to the logical test viewport.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// Offscreen snapshot reuse statistics: (cache_hits, gpu_renders).
    #[doc(hidden)]
    pub fn snapshot_cache_stats(&self) -> (u64, u64) {
        (self.snapshot_cache_hits, self.snapshot_renders)
    }

    /// Title from the host's window configuration, when the app reports one.
    /// Headless harnesses built from a component factory report `None`.
    pub fn window_title(&self) -> Option<String> {
        self.app.window_title()
    }

    /// Whether the notification center panel is currently open.
    pub fn notification_center_open(&self) -> bool {
        self.renderer.notification_center_is_open()
    }

    /// Current number of entries in the (paint-side) notification inbox.
    pub fn notification_history_len(&self) -> usize {
        self.renderer.notification_history_count()
    }

    /// Tone filter bitmask of the notification inbox chips (All = 0b1111).
    /// Test-only accessor for headless keyboard-focus assertions.
    pub fn notification_tone_filter_mask(&self) -> u8 {
        self.renderer.notification_tone_filter()
    }

    /// Focused tone chip index (0 = All), if any.
    pub fn notification_chip_focus(&self) -> Option<usize> {
        self.renderer.notification_chip_focus()
    }

    /// The focused panel item, if any (for headless keyboard-navigation tests).
    pub fn notification_panel_focus_item(
        &self,
    ) -> Option<crate::widgets::toast_overlay::NotificationFocusItem> {
        self.renderer.notification_panel_focus_item()
    }

    /// Theme to paint with — transparent focus ring when the host app opts out of
    /// the built-in ring (accessibility { focus_ring: false }).
    pub fn visible_theme(&self) -> crate::theme::Theme {
        let mut theme = self.app.theme();
        if !self.app.accessibility_adaptation().focus_ring {
            theme.focus_ring = vello::peniko::Color::TRANSPARENT;
        }
        theme
    }

    /// The focused built-in interactive node's identity, if any.
    pub fn focused_node_identity(&self) -> Option<crate::view::NodePath> {
        self.renderer.focused_identity_path().cloned()
    }

    /// Find the first built-in interactive node with this visible label.
    /// Interactive targets include buttons and badges with a label.
    pub fn find_interactive(&self, label: &str) -> Option<ViewId> {
        fn find(node: &crate::view::ViewNode, label: &str) -> Option<ViewId> {
            let matched = match &node.kind {
                crate::view::ViewKind::Button { label: value, .. }
                | crate::view::ViewKind::Checkbox { label: value, .. }
                | crate::view::ViewKind::Switch { label: value, .. }
                | crate::view::ViewKind::Accordion { header: value, .. }
                | crate::view::ViewKind::Badge { text: value, .. }
                | crate::view::ViewKind::SelectionItem { key: value, .. } => value == label,
                crate::view::ViewKind::TextField { placeholder, .. }
                | crate::view::ViewKind::TextArea { placeholder, .. } => placeholder == label,
                crate::view::ViewKind::Select {
                    selected, options, ..
                } => options
                    .iter()
                    .find(|option| &option.id == selected)
                    .is_some_and(|option| option.label == label),
                crate::view::ViewKind::CommandPalette { placeholder, .. } => {
                    crate::widgets::palette_label_matches(placeholder.as_deref(), label)
                }
                _ => false,
            };
            if matched
                || node.accessibility.as_ref().is_some_and(|props| {
                    props.name.as_deref() == Some(label)
                        || (props.name.is_none() && props.fallback_name.as_deref() == Some(label))
                })
            {
                return Some(node.id);
            }
            node.children.iter().find_map(|child| find(child, label))
        }
        find(&self.tree.root, label)
    }

    /// Find the first built-in text field (or text area) with this
    /// placeholder, if any.
    pub fn find_text_field(&self, placeholder: &str) -> Option<ViewId> {
        fn find(node: &crate::view::ViewNode, placeholder: &str) -> Option<ViewId> {
            match &node.kind {
                crate::view::ViewKind::TextField {
                    placeholder: value, ..
                }
                | crate::view::ViewKind::TextArea {
                    placeholder: value, ..
                } if value == placeholder => Some(node.id),
                crate::view::ViewKind::TextField { .. }
                | crate::view::ViewKind::TextArea { .. }
                | crate::view::ViewKind::Markdown { .. } => None,
                _ => node
                    .children
                    .iter()
                    .find_map(|child| find(child, placeholder)),
            }
        }
        find(&self.tree.root, placeholder)
    }

    /// Focus a text field identified by its placeholder and type text.
    pub fn type_text_in_field(
        &mut self,
        placeholder: &str,
        text: &str,
    ) -> Result<bool, UiTestError> {
        if let Some(id) = self.find_text_field(placeholder) {
            let Some([x, y, width, height]) = self.renderer.text_field_bounds(id) else {
                return Ok(false);
            };
            self.click(f64::from(x + width * 0.5), f64::from(y + height * 0.5))?;
            return self.type_text(text);
        }
        // REQ-404: a CommandPalette's search row is its own view state, not a
        // TextField node. Expose it as a `--type` target by matching the
        // palette placeholder, focusing the palette, then routing through
        // the normal type path (which already handles palette queries).
        fn find_palette(
            node: &crate::view::ViewNode,
            placeholder: &str,
        ) -> Option<crate::view::ViewId> {
            if let crate::view::ViewKind::CommandPalette {
                placeholder: Some(value),
                ..
            } = &node.kind
                && value == placeholder
            {
                return Some(node.id);
            }
            node.children
                .iter()
                .find_map(|child| find_palette(child, placeholder))
        }
        let palette = find_palette(&self.tree.root, placeholder);
        let Some(id) = palette else {
            return Ok(false);
        };
        let Some([x, y, width, height]) = self.renderer.layout_bounds(id) else {
            return Ok(false);
        };
        let _ = self.renderer.palette_pointer_down(
            &mut self.state,
            f64::from(x + width * 0.5),
            f64::from(y + height * 0.5),
        );
        self.type_text(text)
    }

    /// Focus a text field or command palette identified by its `ViewId` and type text.
    pub fn type_text_in_target(&mut self, id: ViewId, text: &str) -> Result<bool, UiTestError> {
        if let Some([x, y, width, height]) = self.renderer.text_field_bounds(id) {
            self.click(f64::from(x + width * 0.5), f64::from(y + height * 0.5))?;
            return self.type_text(text);
        }
        if let Some((x, y)) = self.renderer.palette_query_center(id) {
            let _ = self.renderer.palette_pointer_down(&mut self.state, x, y);
            return self.type_text(text);
        }
        if let Some([x, y, width, height]) = self.renderer.layout_bounds(id) {
            let outcome = self.renderer.palette_pointer_down(
                &mut self.state,
                f64::from(x + width * 0.5),
                f64::from(y + height * 0.5),
            );
            if matches!(
                outcome,
                crate::widgets::PalettePointerOutcome::Focused(_)
                    | crate::widgets::PalettePointerOutcome::Activated(_, _)
            ) {
                return self.type_text(text);
            }
        }
        Ok(false)
    }

    /// Focus a target identified by its `ViewId` and press a key with modifiers.
    pub fn press_text_key_in_target(
        &mut self,
        id: ViewId,
        key: &str,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<bool, UiTestError> {
        if let Some([x, y, width, height]) = self.renderer.text_field_bounds(id) {
            self.click(f64::from(x + width * 0.5), f64::from(y + height * 0.5))?;
            return self.press_key(key, modifiers);
        }
        if let Some((cx, cy)) = self.renderer.accessibility_node_center(id) {
            self.click(cx, cy)?;
            return self.press_key(key, modifiers);
        }
        Ok(false)
    }

    /// Focus a text field identified by its placeholder and press a key with modifiers.
    pub fn press_text_key_in_field(
        &mut self,
        placeholder: &str,
        key: &str,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<bool, UiTestError> {
        if placeholder == "*" || placeholder == "focused" {
            return self.press_key(key, modifiers);
        }
        if let Some(id) = self.find_text_field(placeholder)
            && let Some([x, y, width, height]) = self.renderer.text_field_bounds(id)
        {
            self.click(f64::from(x + width * 0.5), f64::from(y + height * 0.5))?;
            return self.press_key(key, modifiers);
        }
        if let Some(id) = self.find_interactive(placeholder)
            && let Some((cx, cy)) = self.renderer.accessibility_node_center(id)
        {
            self.click(cx, cy)?;
            return self.press_key(key, modifiers);
        }
        Ok(false)
    }

    /// Tab through the focus order and rebuild the view afterward.
    pub fn tab_and_rebuild(&mut self, reverse: bool) -> Result<bool, UiTestError> {
        let moved = self.tab(reverse);
        if moved {
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
        }
        Ok(moved)
    }

    /// Re-render the headless view at a new logical-to-physical scale,
    /// delivering `AmeEvent::ScaleFactorChanged` and `App::on_scale_factor_changed` (#128).
    pub fn set_scale_factor(&mut self, scale_factor: f32) -> Result<(), UiTestError> {
        let clamped = scale_factor.max(0.1);
        self.scale_factor = clamped;
        let scale_f64 = f64::from(clamped);
        self.app
            .on_event(&crate::event::AmeEvent::ScaleFactorChanged {
                window_key: None,
                scale_factor: scale_f64,
            });
        let _ = self.app.on_scale_factor_changed(None, scale_f64);
        self.refresh()
    }

    /// Dispatch a synthetic window focus change to the app and rebuild.
    /// Native IME placement happens only in the real window runtime; the
    /// harness re-evaluates focus state and rebuilds so hosts can assert
    /// their focus-loss behavior without a window. Returns whether the
    /// tracked focus state actually changed.
    pub fn set_window_focused(&mut self, focused: bool) -> Result<bool, UiTestError> {
        let changed = self.window_focused != focused;
        self.window_focused = focused;
        self.app.on_event(&crate::event::AmeEvent::Focused(focused));
        self.rebuild()?;
        Ok(changed)
    }

    /// Returns whether the synthetic window currently holds focus.
    pub fn window_focused(&self) -> bool {
        self.window_focused
    }

    /// Resolves the title bar style for the current theme and window focus state (#737).
    pub fn title_bar_style(&self) -> crate::theme::TitleBarStyle {
        self.app.theme().title_bar_style(self.window_focused)
    }

    /// Dispatch a two-finger pinch at a logical position using the same
    /// `Canvas` -> `GestureSurface` -> app fallback ordering as production.
    ///
    /// Emits `0.0` delta on `Started`/`Ended` and `delta` only on `Moved`.
    /// Returns the number of phases actually consumed by a `Canvas` handler or
    /// `GestureSurface` pinch binding (`0` when unhandled).
    pub fn pinch_gesture_at(&mut self, x: f64, y: f64, delta: f64) -> Result<usize, UiTestError> {
        if !x.is_finite() || !y.is_finite() || !delta.is_finite() {
            return Ok(0);
        }
        let mut consumed = 0usize;
        for phase in [
            crate::event::TouchPhase::Started,
            crate::event::TouchPhase::Moved,
            crate::event::TouchPhase::Ended,
        ] {
            let phase_delta = if matches!(phase, crate::event::TouchPhase::Moved) {
                delta
            } else {
                0.0
            };
            if let Some((canvas_id, bounds)) = self.renderer.canvas_at(x, y) {
                let gesture_event = crate::app::CanvasGestureEvent {
                    x: x - f64::from(bounds.x),
                    y: y - f64::from(bounds.y),
                    gesture: crate::app::CanvasGestureKind::Pinch {
                        delta: phase_delta,
                        phase,
                    },
                    modifiers: crate::event::KeyModifiers::default(),
                };
                if self.app.on_canvas_gesture(canvas_id, gesture_event) {
                    consumed += 1;
                    continue;
                }
            }
            if let Some(surface) = self.renderer.gesture_surface_at(x, y)
                && let Some(binding) = &surface.pinch_binding
            {
                self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                    target: surface.id,
                    action_id: format!(
                        "{}{binding}",
                        crate::lang::ACCUMULATE_BINDING_ACTION_PREFIX
                    ),
                    value: Some(crate::event::ActionValue::Number(phase_delta)),
                });
                consumed += 1;
                continue;
            }
            self.app.on_event(&crate::event::AmeEvent::Pinch {
                delta: phase_delta,
                phase,
            });
        }
        self.rebuild()?;
        Ok(consumed)
    }

    /// Dispatch a synthetic operating-system file drop at a logical point.
    /// Returns whether a drop target claimed the drop and dispatched an action.
    pub fn drop_file(&mut self, path: &str, x: f64, y: f64) -> Result<bool, UiTestError> {
        if !x.is_finite() || !y.is_finite() {
            return Ok(false);
        }
        let dropped = self.renderer.external_drop_target_at(x, y, path).is_some();
        let target = self.renderer.external_drop_target_at(x, y, path);
        self.renderer.clear_external_file_drag();
        if let Some((target_id, action_id, position)) = target {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target: target_id,
                action_id,
                value: Some(crate::event::ActionValue::Drop {
                    payload: path.to_owned(),
                    position,
                }),
            });
        }
        self.rebuild()?;
        Ok(dropped)
    }

    /// Bounds of the first text field placeholder match, in logical pixels.
    pub fn text_field_bounds(&self, id: ViewId) -> Option<[f64; 4]> {
        self.renderer.text_field_bounds(id).map(|bounds| {
            [
                f64::from(bounds[0]),
                f64::from(bounds[1]),
                f64::from(bounds[2]),
                f64::from(bounds[3]),
            ]
        })
    }

    /// REQ-456: x of the caret bar painted for a text field in the most recent
    /// frame, sampled at the harness's current animation clock.
    #[doc(hidden)]
    pub fn painted_caret_x(&self, id: ViewId) -> Option<f32> {
        self.renderer.painted_caret_x(id)
    }

    /// REQ-445: rectangle of the tab indicator painted for the tab row that
    /// contains `id`, sampled at the harness's current animation clock.
    /// Returns `None` when that button is not part of a painted tab row.
    #[doc(hidden)]
    pub fn painted_tab_indicator(&self, id: ViewId) -> Option<[f32; 4]> {
        self.renderer.painted_tab_indicator(id)
    }

    /// REQ-440: effective painted corner radius of a card in the most recent
    /// frame, used to pin concentric child radii through the real paint path.
    #[doc(hidden)]
    pub fn painted_card_radius(&self, id: ViewId) -> Option<f32> {
        self.renderer.painted_card_radius(id)
    }

    /// Cursor icon visible at a logical point, using the same rules the window runtime uses.
    /// Named regions registered by `.cursor("name")` resolve to `custom:<name>`.
    pub fn cursor_icon_at(&mut self, x: f64, y: f64) -> &'static str {
        if let Some(name) =
            crate::widgets::named_cursor_at(&self.renderer.cursor_bounds, x as f32, y as f32)
        {
            return intern_custom_cursor(&name);
        }
        match self.renderer.cursor_icon_at(x, y) {
            winit::window::CursorIcon::EwResize => "ew-resize",
            winit::window::CursorIcon::NsResize => "ns-resize",
            winit::window::CursorIcon::Text => "text",
            winit::window::CursorIcon::Pointer => "pointer",
            winit::window::CursorIcon::Grabbing => "grabbing",
            _ => "default",
        }
    }

    /// Whether an IME input session is allowed by the current focus state.
    /// Headless harnesses derive this from editable text focus.
    pub fn ime_allowed(&mut self) -> bool {
        let text = self.renderer.focused_text_editable();
        let palette = self.renderer.palette_focused();
        let select = self.renderer.searchable_select_open();
        crate::widgets::ime_allowed_for_focus(text, false, palette, select)
    }

    /// IME purpose expected by the focused field, when one is focused.
    /// `null` when no editable field owns focus.
    pub fn ime_purpose(&mut self) -> Option<String> {
        if !self.ime_allowed() {
            return None;
        }
        let purpose = crate::core::window::controls::ime_purpose_for_input_hint(
            self.renderer.focused_text_editable(),
            self.renderer.focused_field_input_hint(),
        );
        Some(match purpose {
            winit::window::ImePurpose::Password => "password".to_owned(),
            _ => "normal".to_owned(),
        })
    }

    /// IME anchor rectangle in the current scale's physical pixels,
    /// matching the native `set_ime_cursor_area` contract.
    pub fn ime_cursor_area_physical(&mut self) -> Option<[f64; 4]> {
        let [x, y, w, h] = self.ime_cursor_area()?;
        let scale = f64::from(self.scale_factor);
        Some([
            x * scale,
            y * scale,
            (w * scale).max(1.0),
            (h * scale).max(1.0),
        ])
    }

    /// Render the current app offscreen and also snapshot the full
    /// offscreen surface size. Returns the same image as `capture_snapshot`.
    /// Semantics match native `set_ime_cursor_area`: no clip translation is
    /// applied, the surface covers the current viewport only.
    pub fn capture_full_page_snapshot(&mut self) -> Result<image::RgbaImage, UiTestError> {
        self.capture_snapshot()
    }

    /// Serialize one named host-owned binding to JSON for `amec measure --assert-state`.
    pub fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        self.app.state_json(name)
    }

    /// Set the primary horizontal scroll view's absolute logical offset and rebuild.
    pub fn set_primary_scroll_x(
        &mut self,
        offset: f32,
    ) -> Result<Option<(f32, f32, f32)>, UiTestError> {
        let requested = self.renderer.request_primary_horizontal_scroll(offset);
        self.rebuild()?;
        Ok(requested)
    }

    /// Set the primary vertical scroll view's absolute logical offset and rebuild.
    pub fn set_primary_scroll_y(
        &mut self,
        offset: f32,
    ) -> Result<Option<(f32, f32, f32)>, UiTestError> {
        let requested = self.renderer.request_primary_vertical_scroll(offset);
        self.rebuild()?;
        Ok(requested)
    }

    /// Drag the primary vertical scroll view past its top/bottom boundary by
    /// `raw` logical pixels. Returns the visual (rubber-banded) displacement.
    pub fn overscroll_primary_scroll_y(&mut self, raw: f32) -> Result<Option<f32>, UiTestError> {
        let displacement = self.renderer.request_primary_vertical_overscroll(raw);
        self.rebuild()?;
        Ok(displacement)
    }

    /// Release an active overscroll drag through the production release path.
    pub fn release_primary_scroll_overscroll(&mut self) -> Result<bool, UiTestError> {
        let released = self.renderer.end_touch_scroll();
        self.rebuild()?;
        Ok(released)
    }

    /// Configure snapping for the primary vertical scroll view. Returns the
    /// point nearest the current offset, or `None` when none is in range.
    pub fn configure_primary_scroll_snap(
        &mut self,
        points: &[f32],
        threshold: f32,
    ) -> Result<Option<f32>, UiTestError> {
        let target = self
            .renderer
            .configure_primary_scroll_snap(points, threshold);
        self.rebuild()?;
        Ok(target)
    }

    /// Configure snapping for the primary horizontal scroll view (e.g. a card
    /// carousel). Returns the point nearest the current offset, or `None` when
    /// none is in range.
    pub fn configure_primary_horizontal_scroll_snap(
        &mut self,
        points: &[f32],
        threshold: f32,
    ) -> Result<Option<f32>, UiTestError> {
        let target = self
            .renderer
            .configure_primary_horizontal_scroll_snap(points, threshold);
        self.rebuild()?;
        Ok(target)
    }

    /// Current `(logical offset, visual overscroll)` of the primary vertical
    /// scroll view.
    pub fn primary_scroll_y_state(&self) -> Option<(f32, f32)> {
        self.renderer
            .primary_vertical_scroll_motion()
            .map(|motion| (motion.offset, motion.overscroll))
    }

    /// Current `(logical offset, visual overscroll)` of the primary horizontal
    /// scroll view.
    pub fn primary_scroll_x_state(&self) -> Option<(f32, f32)> {
        self.renderer
            .primary_horizontal_scroll_motion()
            .map(|motion| (motion.offset, motion.overscroll))
    }

    /// Current `(logical offset, max_offset)` of the innermost vertical scroll
    /// region covering `(x, y)`.
    pub fn scroll_offset_at(&self, x: f64, y: f64) -> Option<(f32, f32)> {
        self.renderer.scroll_offset_at(x, y)
    }

    /// Return painted metadata for every scroll container in the current frame.
    pub fn scroll_containers(&self) -> Vec<crate::widgets::ScrollContainerSnapshot> {
        self.renderer.scroll_containers()
    }

    /// Set a specific scroll container's offset by `NodePath` and rebuild.
    pub fn set_scroll_offset(
        &mut self,
        identity: &crate::view::NodePath,
        offset: f32,
    ) -> Result<Option<(f32, f32)>, UiTestError> {
        let updated = self.renderer.set_scroll_offset(identity, offset);
        if updated.is_some() {
            self.rebuild()?;
        }
        Ok(updated)
    }

    /// Advance scroll physics by `elapsed` on the harness animation clock, in
    /// deterministic 16ms frames like the native window pump.
    pub fn advance_scroll_physics(&mut self, elapsed: Duration) -> Result<bool, UiTestError> {
        let mut remaining_ms = elapsed.as_millis();
        let mut changed = false;
        while remaining_ms > 0 {
            let step_ms = remaining_ms.min(16) as u64;
            remaining_ms -= u128::from(step_ms);
            let now = self
                .animation_time
                .checked_add(Duration::from_millis(step_ms))
                .ok_or_else(|| UiTestError::Layout("animation clock overflow".into()))?;
            self.animation_time = now;
            self.renderer.set_animation_time_override(Some(now));
            changed |= self.renderer.advance_scroll_animations(now);
            self.draw_current()?;
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod window_focus_title_bar_tests {

    #[test]
    fn title_bar_style_reflects_window_focus_state() {
        let focused = crate::theme::Theme::dark().title_bar_style(true);
        let unfocused = crate::theme::Theme::dark().title_bar_style(false);
        assert!(focused.is_focused);
        assert!(!unfocused.is_focused);
        assert_ne!(focused.background, unfocused.background);
        assert_ne!(focused.foreground, unfocused.foreground);
    }
}

#[cfg(test)]
mod pinch_gesture_tests {
    use super::*;
    use crate::app::{CanvasGestureEvent, CanvasGestureKind};
    use crate::event::{ActionValue, AmeEvent, TouchPhase};

    enum PinchScene {
        Empty,
        Canvas,
        GestureSurface,
    }

    struct PinchTestApp {
        scene: PinchScene,
        consume_canvas: bool,
        canvas_events: Vec<(String, CanvasGestureEvent)>,
        app_events: Vec<AmeEvent>,
    }

    impl App for PinchTestApp {
        fn view(&mut self) -> View {
            match self.scene {
                PinchScene::Empty => View::VStack(Vec::new()),
                PinchScene::Canvas => View::Canvas("stage".into()).frame(Some(120), Some(80)),
                PinchScene::GestureSurface => View::gesture_surface(
                    Some("zoom".into()),
                    None,
                    None,
                    View::Text("zoom".into()).frame(Some(120), Some(80)),
                ),
            }
        }

        fn on_event(&mut self, event: &AmeEvent) {
            self.app_events.push(event.clone());
        }

        fn on_canvas_gesture(&mut self, canvas_id: &str, event: CanvasGestureEvent) -> bool {
            self.canvas_events.push((canvas_id.to_owned(), event));
            self.consume_canvas
        }
    }

    #[test]
    fn pinch_empty_app_reports_zero_consumed_and_uses_phase_deltas() {
        let app = PinchTestApp {
            scene: PinchScene::Empty,
            consume_canvas: false,
            canvas_events: Vec::new(),
            app_events: Vec::new(),
        };
        let mut harness = UiTestHarness::new(
            app,
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .unwrap();
        let consumed = harness.pinch_gesture_at(100.0, 100.0, 0.25).unwrap();
        assert_eq!(consumed, 0);
        let phases: Vec<(TouchPhase, f64)> = harness
            .app()
            .app_events
            .iter()
            .filter_map(|e| match e {
                AmeEvent::Pinch { delta, phase } => Some((*phase, *delta)),
                _ => None,
            })
            .collect();
        assert_eq!(
            phases,
            vec![
                (TouchPhase::Started, 0.0),
                (TouchPhase::Moved, 0.25),
                (TouchPhase::Ended, 0.0),
            ]
        );
    }

    #[test]
    fn pinch_hits_canvas_and_respects_consumption() {
        for consume_canvas in [true, false] {
            let app = PinchTestApp {
                scene: PinchScene::Canvas,
                consume_canvas,
                canvas_events: Vec::new(),
                app_events: Vec::new(),
            };
            let mut harness = UiTestHarness::new(
                app,
                Viewport {
                    width: 320,
                    height: 240,
                },
            )
            .unwrap();
            let consumed = harness.pinch_gesture_at(40.0, 30.0, 0.5).unwrap();
            assert_eq!(consumed, if consume_canvas { 3 } else { 0 });
            assert_eq!(harness.app().canvas_events.len(), 3);
            let deltas: Vec<f64> = harness
                .app()
                .canvas_events
                .iter()
                .filter_map(|(_, ev)| match ev.gesture {
                    CanvasGestureKind::Pinch { delta, .. } => Some(delta),
                    _ => None,
                })
                .collect();
            assert_eq!(deltas, vec![0.0, 0.5, 0.0]);
            let fallback_count = harness
                .app()
                .app_events
                .iter()
                .filter(|e| matches!(e, AmeEvent::Pinch { .. }))
                .count();
            assert_eq!(fallback_count, if consume_canvas { 0 } else { 3 });

            let outside_consumed = harness.pinch_gesture_at(250.0, 200.0, 0.5).unwrap();
            assert_eq!(outside_consumed, 0);
            assert_eq!(harness.app().canvas_events.len(), 3);
        }
    }

    #[test]
    fn pinch_hits_gesture_surface_and_emits_accumulate_action() {
        let app = PinchTestApp {
            scene: PinchScene::GestureSurface,
            consume_canvas: false,
            canvas_events: Vec::new(),
            app_events: Vec::new(),
        };
        let mut harness = UiTestHarness::new(
            app,
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .unwrap();
        let consumed = harness.pinch_gesture_at(40.0, 30.0, 0.2).unwrap();
        assert_eq!(consumed, 3);
        let values: Vec<f64> = harness
            .app()
            .app_events
            .iter()
            .filter_map(|e| match e {
                AmeEvent::ActionInvoked {
                    action_id,
                    value: Some(ActionValue::Number(v)),
                    ..
                } if action_id
                    == &format!("{}zoom", crate::lang::ACCUMULATE_BINDING_ACTION_PREFIX) =>
                {
                    Some(*v)
                }
                _ => None,
            })
            .collect();
        assert_eq!(values, vec![0.0, 0.2, 0.0]);
    }
}

static CURSOR_CACHE_LEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Interns a custom cursor name into a bounded static cache so repeated
/// `cursor_icon_at` queries return a stable `&'static str` without leaking a
/// fresh `String` every time.
fn intern_custom_cursor(name: &str) -> &'static str {
    const MAX_NAMED: usize = 64;
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<(String, &'static str)>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let mut entries = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((_, interned)) = entries.iter().find(|(key, _)| key == name) {
        return interned;
    }
    let interned: &'static str = Box::leak(format!("custom:{name}").into_boxed_str());
    if entries.len() >= MAX_NAMED {
        entries.remove(0);
    }
    entries.push((name.to_owned(), interned));
    interned
}

#[cfg(test)]
mod custom_cursor_cache_tests {
    use super::{CURSOR_CACHE_LEN, intern_custom_cursor};

    #[test]
    fn interned_cursor_names_are_stable_and_bounded() {
        let first = intern_custom_cursor("pointer");
        let second = intern_custom_cursor("pointer");
        assert_eq!(first, "custom:pointer");
        assert!(std::ptr::eq(first, second));

        for index in 0..200 {
            let name = format!("cursor-{index}");
            assert_eq!(intern_custom_cursor(&name), format!("custom:{name}"));
        }
        let cache_len = super::CURSOR_CACHE_LEN.load(std::sync::atomic::Ordering::Relaxed);
        assert!(cache_len <= 64, "cursor cache grew to {cache_len}");
    }
}
