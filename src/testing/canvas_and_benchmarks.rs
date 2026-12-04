//! REQ-546 / REQ-547: headless full-frame PNG output, interaction frame-time
//! benchmarks, and focus/IME geometry assertions that do not need a window.

use super::*;
use std::path::Path;

/// Percentile of a sorted sample slice using nearest-rank selection.
fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (fraction * sorted.len() as f64).ceil().max(1.0) as usize;
    sorted[rank.min(sorted.len()) - 1]
}

impl<A: App> UiTestHarness<A> {
    /// Render the composed UI + `App::draw_canvas` frame and save it as PNG.
    ///
    /// This is the headless counterpart of a real screenshot: the same
    /// offscreen path as `capture_snapshot`, with the resulting image written
    /// to `path` through the shared PNG helper so visual-regression tooling
    /// can compare it byte-for-byte.
    pub fn render_frame_png(&mut self, path: &Path) -> Result<(), UiTestError> {
        let image = self.capture_snapshot()?;
        snapshot::save_snapshot_png(&image, path).map_err(UiTestError::Render)
    }

    /// Run synthetic interactions back-to-back and report real frame times.
    ///
    /// Every step dispatches the same app/renderer events the native runtime
    /// would deliver, then forces a fresh full-frame offscreen render and
    /// readback. No caching is allowed to hide a repaint: the benchmark is
    /// meant to answer "does dragging stay within the 60 fps budget?" without
    /// asking a human to watch a window.
    pub fn run_interaction_benchmark(
        &mut self,
        steps: &[HarnessStep],
    ) -> InteractionPerfReport {
        let budget_ms = 1000.0 / 60.0;
        let mut samples = Vec::with_capacity(steps.len());
        let mut render_failures = 0u32;
        for step in steps {
            let started = Instant::now();
            let dispatch = match *step {
                HarnessStep::PointerMove { x, y } => self.move_pointer(x, y).map(|_| ()),
                HarnessStep::Click { x, y } => self.click_at(x, y).map(|_| ()),
                HarnessStep::Drag {
                    source,
                    to,
                    steps: count,
                } => self.benchmark_drag(source, to, count),
                HarnessStep::Advance { by } => self.advance_time_by(by).map(|_| ()),
                HarnessStep::Resize { width, height } => self.resize(crate::app::Viewport {
                    width,
                    height,
                }),
            };
            // A failed dispatch must be recorded, not silently treated as a
            // zero-cost frame.
            if dispatch.is_err() {
                render_failures = render_failures.saturating_add(1);
            }
            self.renderer.invalidate_paint_cache();
            self.snapshot_cache = None;
            if self.capture_snapshot().is_err() {
                render_failures = render_failures.saturating_add(1);
            }
            samples.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let dropped_frames = samples
            .iter()
            .filter(|ms| **ms > budget_ms)
            .count() as u32;
        let max_ms = samples.last().copied().unwrap_or(0.0);
        InteractionPerfReport {
            frames: samples.len() as u32,
            p50_ms: percentile(&samples, 0.50),
            p95_ms: percentile(&samples, 0.95),
            max_ms,
            dropped_frames,
            render_failures,
            budget_ms,
        }
    }

    /// A press, interpolated pointer/drop updates, and a release on one source.
    fn benchmark_drag(
        &mut self,
        source: ViewId,
        to: (f64, f64),
        count: u32,
    ) -> Result<(), UiTestError> {
        let bounds = self
            .layout_metrics(source)
            .map(|metrics| metrics.bounds)
            .ok_or_else(|| UiTestError::Layout("benchmark drag source has no bounds".into()))?;
        let from = (
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + bounds[3] * 0.5),
        );
        self.app.on_event(&crate::event::AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x: from.0,
            y: from.1,
        });
        if !self.renderer.begin_pointer_drag(from.0, from.1) {
            self.app.on_event(&crate::event::AmeEvent::PointerUp {
                button: crate::event::PointerButton::Primary,
                x: from.0,
                y: from.1,
            });
            return Ok(());
        }
        let count = count.max(1);
        for index in 1..=count {
            let t = index as f64 / count as f64;
            let x = from.0 + (to.0 - from.0) * t;
            let y = from.1 + (to.1 - from.1) * t;
            self.app
                .on_event(&crate::event::AmeEvent::PointerMoved { x, y });
            if let Some((target, action_id, payload)) = self.renderer.update_pointer_drag(x, y) {
                self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                    target,
                    action_id,
                    value: Some(crate::event::ActionValue::Text(payload)),
                });
            }
        }
        let (_was_drag, drop, _payload) = self.renderer.end_pointer_drag(to.0, to.1);
        if let Some((target, action_id, payload, position)) = drop {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target,
                action_id,
                value: Some(crate::event::ActionValue::Drop { payload, position }),
            });
        }
        self.app.on_event(&crate::event::AmeEvent::PointerUp {
            button: crate::event::PointerButton::Primary,
            x: to.0,
            y: to.1,
        });
        Ok(())
    }

    /// Click a selection row with explicit modifiers, returning the emitted
    /// `ActionValue::Selection`. This is the headless counterpart of the
    /// native Shift/Cmd range/toggle dispatch, so multi-select can be pinned
    /// without an OS pointer or a real window.
    pub fn click_with_modifiers(
        &mut self,
        x: f64,
        y: f64,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<Option<(ViewId, crate::event::ActionValue)>, UiTestError> {
        let button = crate::event::PointerButton::Primary;
        self.app
            .on_event(&crate::event::AmeEvent::PointerDown { button, x, y });
        let emitted = self.renderer.selection_action_at(
            x,
            y,
            modifiers,
            crate::platform::DesktopPlatform::current(),
        );
        if let Some((target, value)) = emitted.clone() {
            let action_id = self.tree.node(target).and_then(|node| match &node.kind {
                crate::view::ViewKind::Button {
                    action_id: Some(id),
                    ..
                }
                | crate::view::ViewKind::SelectionItem { action_id: id, .. } => Some(id.clone()),
                _ => None,
            });
            if let Some(action_id) = action_id {
                self.app
                    .on_event(&crate::event::AmeEvent::ActionInvoked {
                        target,
                        action_id,
                        value: Some(value),
                    });
            }
            self.renderer.invalidate_paint_cache();
            self.rebuild()?;
        }
        self.app
            .on_event(&crate::event::AmeEvent::PointerUp { button, x, y });
        Ok(emitted)
    }

    /// Deliver a burst of canvas motion as one frame-coalesced `Moved` event.
    /// Earlier points travel in `coalesced_samples`; the last one is the
    /// delivered coordinate, matching the native 8 ms window.
    pub fn canvas_moved_batch(
        &mut self,
        canvas_id: &str,
        points: &[(f64, f64)],
    ) -> Result<bool, UiTestError> {
        if points.is_empty() {
            return Ok(false);
        }
        let samples: Vec<crate::app::CanvasPointerSample> = points[..points.len() - 1]
            .iter()
            .map(|(x, y)| crate::app::CanvasPointerSample {
                x: *x,
                y: *y,
                pressure: None,
                tilt: None,
            })
            .collect();
        let (x, y) = points[points.len() - 1];
        let event = crate::app::CanvasPointerEvent {
            phase: crate::app::CanvasPointerPhase::Moved,
            kind: crate::app::CanvasPointerKind::Mouse,
            pointer_id: None,
            x,
            y,
            button: None,
            modifiers: crate::event::KeyModifiers::default(),
            pressure: None,
            tilt: None,
            coalesced_samples: samples,
            click_count: 1,
            space_pressed: false,
            delta_x: 0.0,
            delta_y: 0.0,
            locked: false,
        };
        let consumed = self.app.on_canvas_pointer_event(canvas_id, event);
        if consumed {
            self.renderer.invalidate_paint_cache();
        }
        Ok(consumed)
    }

    /// Deliver two primary clicks to a canvas, with platform-independent
    /// `click_count` 1 then 2. Returns whether the host consumed each Down.
    /// The count is explicit rather than inferred from wall-clock timing, so
    /// headless tests never depend on the OS double-click interval.
    pub fn double_click_canvas(
        &mut self,
        canvas_id: &str,
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    ) -> Result<[bool; 2], UiTestError> {
        let make = |phase, count| crate::app::CanvasPointerEvent {
            phase,
            kind: crate::app::CanvasPointerKind::Mouse,
            pointer_id: None,
            x,
            y,
            button: Some(crate::event::PointerButton::Primary),
            modifiers: crate::event::KeyModifiers::default(),
            pressure: None,
            tilt: None,
            coalesced_samples: Vec::new(),
            click_count: count,
            space_pressed: false,
            delta_x: dx,
            delta_y: dy,
            locked: false,
        };
        use crate::app::CanvasPointerPhase as Phase;
        let first = self.app.on_canvas_pointer_event(canvas_id, make(Phase::Down, 1));
        self.app
            .on_canvas_pointer_event(canvas_id, make(Phase::Up, 1));
        let second = self.app.on_canvas_pointer_event(canvas_id, make(Phase::Down, 2));
        self.app
            .on_canvas_pointer_event(canvas_id, make(Phase::Up, 2));
        self.renderer.invalidate_paint_cache();
        Ok([first, second])
    }

    /// How many key events this harness has delivered to `App::on_event`.
    pub fn app_key_event_count(&self) -> u64 {
        self.app_key_event_count
    }

    /// Deliver one raw relative-motion sample to a canvas under a locked
    /// pointer grab, mirroring the native `DeviceEvent::MouseMotion` path.
    /// Returns whether the host consumed the event.
    pub fn canvas_pointer_lock_delta(&mut self, canvas_id: &str, dx: f64, dy: f64) -> bool {
        let event = crate::app::CanvasPointerEvent {
            phase: crate::app::CanvasPointerPhase::Moved,
            kind: crate::app::CanvasPointerKind::Mouse,
            pointer_id: None,
            x: 0.0,
            y: 0.0,
            button: None,
            modifiers: crate::event::KeyModifiers::default(),
            pressure: None,
            tilt: None,
            coalesced_samples: Vec::new(),
            click_count: 1,
            space_pressed: false,
            delta_x: dx,
            delta_y: dy,
            locked: true,
        };
        let consumed = self.app.on_canvas_pointer_event(canvas_id, event);
        if consumed {
            self.renderer.invalidate_paint_cache();
        }
        consumed
    }

    /// Drive a compact `DragValue` scrub box by a relative pixel travel,
    /// mirroring the native pointer-down/move/up sequence. `shift` selects the
    /// declared `fine_step` and `alt` arms the reset-to-default decision.
    /// Returns the value committed by the gesture, if any.
    pub fn scrub_drag_value(
        &mut self,
        id: ViewId,
        dx_px: f64,
        shift: bool,
        alt: bool,
    ) -> Result<Option<f32>, UiTestError> {
        let Some([x, y, width, height]) = self.renderer.slider_paint_bounds(id) else {
            return Ok(None);
        };
        let start_x = f64::from(x) + f64::from(width) * 0.5;
        let center_y = f64::from(y) + f64::from(height) * 0.5;
        self.renderer.set_drag_value_modifiers(shift, alt);
        self.app.on_event(&crate::event::AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x: start_x,
            y: center_y,
        });
        let engaged = self.renderer.begin_slider_drag(start_x, center_y).is_some();
        let mut value = None;
        if engaged {
            if let Some((target, next)) =
                self.renderer.update_slider_drag(start_x + dx_px, center_y)
            {
                self.notify_slider_change(target, next);
                value = Some(next);
            }
            if let Some((target, committed)) = self.renderer.end_slider_drag() {
                self.actions.invoke_slider_release(target, committed);
                value = Some(committed);
            }
        }
        self.renderer.set_drag_value_modifiers(false, false);
        if value.is_some() {
            self.rebuild()?;
        }
        Ok(value)
    }

    /// Whether a compact `DragValue` box opened its inline numeric editor.
    pub fn compact_drag_value_focused(&self, id: ViewId) -> bool {
        self.renderer
            .focused_compact_drag_value_id()
            .is_some_and(|focused| focused == id)
    }

    /// Resize the viewport and change the device pixel ratio in one rebuild,
    /// matching a DPI change or a window resize on the native host.
    pub fn resize_and_scale(
        &mut self,
        width: u32,
        height: u32,
        scale_factor: f32,
    ) -> Result<(), UiTestError> {
        self.scale_factor = scale_factor.max(0.1);
        self.snapshot_cache = None;
        self.renderer.invalidate_paint_cache();
        self.resize(crate::app::Viewport { width, height })
    }

    /// The node id owning the current unified focus, if any.
    pub fn focused_widget_id(&self) -> Option<ViewId> {
        let path = self.renderer.focused_identity_path()?;
        fn find(node: &crate::view::ViewNode, path: &crate::view::NodePath) -> Option<ViewId> {
            (&node.identity == path)
                .then_some(node.id)
                .or_else(|| node.children.iter().find_map(|child| find(child, path)))
        }
        find(&self.tree.root, path)
    }

    /// Logical-pixel IME caret area for the focused field, matching the
    /// `canvas_ime_cursor_area` contract (no clip translation, one-pixel
    /// caret, 24 px line height). `ime_cursor_area_physical` is the scaled
    /// counterpart used by `set_ime_cursor_area`.
    pub fn ime_cursor_area(&mut self) -> Option<[f64; 4]> {
        if let Some((x, y, w, h)) = self.renderer.select_ime_cursor_geometry() {
            return Some([f64::from(x), f64::from(y), f64::from(w), f64::from(h)]);
        }
        if let Some((x, y, w, h)) = self.renderer.palette_ime_cursor_geometry() {
            return Some([f64::from(x), f64::from(y), f64::from(w), f64::from(h)]);
        }
        if let Some((x, y, w, h)) = self.renderer.ime_cursor_geometry() {
            return Some([x, y, w, h]);
        }
        None
    }

    /// Whether the current logical IME caret area lies inside both the
    /// viewport and the given logical rectangle (typically a `Canvas` bounds).
    pub fn ime_cursor_area_within(&mut self, rect: [f64; 4]) -> bool {
        let Some([x, y, width, height]) = self.ime_cursor_area() else {
            return false;
        };
        let viewport_ok = x >= 0.0
            && y >= 0.0
            && x + width <= f64::from(self.viewport.width)
            && y + height <= f64::from(self.viewport.height);
        let rect_ok = x >= rect[0]
            && y >= rect[1]
            && x + width <= rect[0] + rect[2]
            && y + height <= rect[1] + rect[3];
        viewport_ok && rect_ok
    }

    fn resolve_canvas_bounds(
        &mut self,
        canvas_id: &str,
    ) -> Result<crate::app::CanvasBounds, UiTestError> {
        if let Some(bounds) = self.renderer.canvas_bounds(canvas_id) {
            return Ok(bounds);
        }
        self.rebuild()?;
        self.renderer
            .canvas_bounds(canvas_id)
            .ok_or_else(|| UiTestError::Layout(format!("canvas `{canvas_id}` not found")))
    }

    /// Inject a synthetic pointer event into `canvas_id` at canvas-local
    /// logical coordinates `(x, y)`, supplying the canvas's current
    /// `CanvasBounds` via `App::on_canvas_pointer_event_with_bounds` and
    /// rebuilding the view tree when consumed.
    pub fn canvas_pointer(
        &mut self,
        canvas_id: &str,
        phase: crate::app::CanvasPointerPhase,
        x: f64,
        y: f64,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<bool, UiTestError> {
        let bounds = self.resolve_canvas_bounds(canvas_id)?;
        let button = match phase {
            crate::app::CanvasPointerPhase::Down | crate::app::CanvasPointerPhase::Up => {
                Some(crate::event::PointerButton::Primary)
            }
            _ => None,
        };
        let event = crate::app::CanvasPointerEvent {
            phase,
            kind: crate::app::CanvasPointerKind::Mouse,
            pointer_id: None,
            x,
            y,
            button,
            modifiers,
            pressure: None,
            tilt: None,
            coalesced_samples: Vec::new(),
            click_count: 1,
            space_pressed: false,
            delta_x: 0.0,
            delta_y: 0.0,
            locked: false,
        };
        let mut consumed = self
            .app
            .on_canvas_pointer_event_with_bounds(canvas_id, event, bounds);
        if !consumed
            && phase == crate::app::CanvasPointerPhase::Up
            && button == Some(crate::event::PointerButton::Primary)
            && let Some(action_id) = crate::app::canvas_button_action_at(
                &self.app.canvas_accessibility_items(canvas_id),
                x,
                y,
            )
        {
            self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                target: ViewId(0),
                action_id,
                value: None,
            });
            consumed = true;
        }
        if consumed {
            self.rebuild()?;
            self.renderer.invalidate_paint_cache();
        }
        Ok(consumed)
    }

    /// Inject a synthetic scroll-wheel event into `canvas_id` at canvas-local
    /// logical coordinates `(x, y)`, supplying the canvas's current
    /// `CanvasBounds` via `App::on_canvas_scroll_with_bounds` and rebuilding the
    /// view tree when consumed.
    pub fn canvas_scroll(
        &mut self,
        canvas_id: &str,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<bool, UiTestError> {
        let bounds = self.resolve_canvas_bounds(canvas_id)?;
        let event = crate::app::CanvasScrollEvent {
            x,
            y,
            delta_x,
            delta_y,
            modifiers,
        };
        let consumed = self
            .app
            .on_canvas_scroll_with_bounds(canvas_id, event, bounds);
        if consumed {
            self.rebuild()?;
            self.renderer.invalidate_paint_cache();
        }
        Ok(consumed)
    }

    /// Inject a full pointer drag sequence (`Down` at `from` -> `steps`
    /// interpolated `Moved` events -> `Up` at `to`) into `canvas_id`.
    /// Returns whether the initial `Down` (or any drag phase) was consumed.
    pub fn canvas_drag(
        &mut self,
        canvas_id: &str,
        from: (f64, f64),
        to: (f64, f64),
        steps: usize,
    ) -> Result<bool, UiTestError> {
        use crate::app::CanvasPointerPhase as Phase;
        let mods = crate::event::KeyModifiers::default();
        let mut any_consumed = self.canvas_pointer(canvas_id, Phase::Down, from.0, from.1, mods)?;
        let n = steps.max(1);
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let mx = from.0 + (to.0 - from.0) * t;
            let my = from.1 + (to.1 - from.1) * t;
            any_consumed |= self.canvas_pointer(canvas_id, Phase::Moved, mx, my, mods)?;
        }
        any_consumed |= self.canvas_pointer(canvas_id, Phase::Up, to.0, to.1, mods)?;
        Ok(any_consumed)
    }
}

#[cfg(test)]
mod benchmark_tests {
    use super::*;

    #[test]
    fn percentile_nearest_rank_handles_empty_and_single_samples() {
        assert_eq!(percentile(&[], 0.5), 0.0);
        assert_eq!(percentile(&[7.0], 0.95), 7.0);
        let samples = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(percentile(&samples, 0.5), 2.0);
        assert_eq!(percentile(&samples, 0.95), 4.0);
    }

    #[test]
    fn req674_canvas_pointer_scroll_drag_and_req675_bounds() {
        struct CanvasHarnessApp {
            value: f64,
            scroll_sum: f64,
            last_bounds: Option<crate::app::CanvasBounds>,
            phases: Vec<crate::app::CanvasPointerPhase>,
        }
        impl crate::app::App for CanvasHarnessApp {
            fn view(&mut self) -> View {
                View::VStack(vec![
                    View::Text(format!("val={:.1}", self.value)),
                    View::Canvas("eq".to_owned()).frame(Some(200), Some(120)),
                ])
                .padding(16)
            }
            fn on_canvas_pointer_event_with_bounds(
                &mut self,
                canvas_id: &str,
                event: crate::app::CanvasPointerEvent,
                bounds: crate::app::CanvasBounds,
            ) -> bool {
                if canvas_id != "eq" {
                    return false;
                }
                self.last_bounds = Some(bounds);
                self.phases.push(event.phase);
                self.value = event.x;
                true
            }
            fn on_canvas_scroll_with_bounds(
                &mut self,
                canvas_id: &str,
                event: crate::app::CanvasScrollEvent,
                bounds: crate::app::CanvasBounds,
            ) -> bool {
                if canvas_id != "eq" {
                    return false;
                }
                self.last_bounds = Some(bounds);
                self.scroll_sum += event.delta_y;
                true
            }
        }
        let app = CanvasHarnessApp {
            value: 0.0,
            scroll_sum: 0.0,
            last_bounds: None,
            phases: Vec::new(),
        };
        let mut harness = UiTestHarness::new(
            app,
            crate::app::Viewport {
                width: 320,
                height: 240,
            },
        )
        .expect("harness builds");
        let dragged = harness
            .canvas_drag("eq", (10.0, 20.0), (90.0, 50.0), 4)
            .expect("canvas_drag succeeds");
        assert!(dragged);
        assert_eq!(harness.app().phases.len(), 6); // Down + 4 Moved + Up
        assert_eq!(harness.app().value, 90.0);
        let bounds = harness
            .app()
            .last_bounds
            .expect("bounds delivered via with_bounds");
        assert!(bounds.width >= 199.0 && bounds.height >= 119.0);
        let scrolled = harness
            .canvas_scroll("eq", 30.0, 40.0, 0.0, -12.0, crate::event::KeyModifiers::default())
            .expect("canvas_scroll succeeds");
        assert!(scrolled);
        assert_eq!(harness.app().scroll_sum, -12.0);
    }

    #[test]
    fn req673_canvas_a11y_button_dispatches_action_invoked() {
        struct DeclarativeCanvasApp {
            invoked: Vec<String>,
        }
        impl crate::app::App for DeclarativeCanvasApp {
            fn view(&mut self) -> View {
                View::Canvas("mixer".to_owned()).frame(Some(200), Some(100))
            }
            fn canvas_accessibility_items(
                &self,
                canvas_id: &str,
            ) -> Vec<crate::app::CanvasAccessibilityItem> {
                if canvas_id != "mixer" {
                    return Vec::new();
                }
                vec![crate::app::CanvasAccessibilityItem::button(
                    "Mute",
                    "mixer.mute.7",
                    10.0,
                    12.0,
                    48.0,
                    24.0,
                )]
            }
            fn on_event(&mut self, event: &crate::event::AmeEvent) {
                if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
                    self.invoked.push(action_id.clone());
                }
            }
        }
        let mut harness = UiTestHarness::new(
            DeclarativeCanvasApp {
                invoked: Vec::new(),
            },
            crate::app::Viewport {
                width: 240,
                height: 140,
            },
        )
        .expect("harness builds");
        let mods = crate::event::KeyModifiers::default();
        // Click outside the declared button: no action dispatched.
        harness
            .canvas_pointer("mixer", crate::app::CanvasPointerPhase::Down, 120.0, 20.0, mods)
            .unwrap();
        harness
            .canvas_pointer("mixer", crate::app::CanvasPointerPhase::Up, 120.0, 20.0, mods)
            .unwrap();
        assert!(harness.app().invoked.is_empty());

        // Click inside the declared button: ActionInvoked("mixer.mute.7") dispatched.
        harness
            .canvas_pointer("mixer", crate::app::CanvasPointerPhase::Down, 25.0, 20.0, mods)
            .unwrap();
        let fired = harness
            .canvas_pointer("mixer", crate::app::CanvasPointerPhase::Up, 25.0, 20.0, mods)
            .unwrap();
        assert!(fired);
        assert_eq!(harness.app().invoked, vec!["mixer.mute.7"]);
    }
}
