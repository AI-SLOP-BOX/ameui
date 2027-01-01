use super::*;
use crate::wasm_time::Instant;

/// Timing and layout-stability summary for a continuous pointer drag/scrub
/// sequence (`Down -> N x Move -> Up`).
#[derive(Debug, Clone, PartialEq)]
pub struct DragStepTrace {
    pub steps: usize,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    pub mean_ms: f64,
    pub layout_jitter_count: usize,
    pub layout_overflow_steps: usize,
    pub gpu_p50_ms: Option<f64>,
    pub gpu_p95_ms: Option<f64>,
    pub timing_scope: Option<&'static str>,
    /// Per-step event+layout+paint timings in dispatch order, for benchmark aggregation.
    pub samples_ms: Vec<f64>,
    /// Pointer displacement (logical px) between consecutive move steps.
    pub per_step_delta_px: Vec<f64>,
    /// Largest entry in [`Self::per_step_delta_px`]; a continuity gate.
    pub max_step_delta_px: f64,
    /// Host-reported gesture target position (logical px) at the down event
    /// and after each move step; `None` when the host exposes no target channel.
    pub target_positions: Vec<Option<[f64; 2]>>,
    /// Largest step delta across the host-reported target positions, or `None`
    /// when the host reported no positions.
    pub max_target_step_delta_px: Option<f64>,
}

fn max_consecutive_target_delta(positions: &[Option<[f64; 2]>]) -> Option<f64> {
    let mut previous: Option<[f64; 2]> = None;
    let mut max_delta: Option<f64> = None;
    for position in positions {
        let Some(position) = position else {
            continue;
        };
        if let Some(prev) = previous {
            let delta = (position[0] - prev[0]).hypot(position[1] - prev[1]);
            max_delta = Some(max_delta.map_or(delta, |existing: f64| existing.max(delta)));
        }
        previous = Some(*position);
    }
    max_delta
}

fn percentile_ms(sorted: &[f64], quantile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * quantile).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

impl<A: App> UiTestHarness<A> {
    /// Dispatches a continuous pointer drag (`Down -> N x Move -> Up`),
    /// rebuilding and measuring each step's event + layout + paint latency.
    pub fn drag_pointer_timed(
        &mut self,
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
        steps: usize,
        measure_gpu: bool,
    ) -> Result<DragStepTrace, UiTestError> {
        self.drag_pointer_timed_with_modifiers(
            start_x,
            start_y,
            end_x,
            end_y,
            steps,
            measure_gpu,
            crate::event::KeyModifiers::default(),
        )
    }

    /// Like [`Self::drag_pointer_timed`], but holds the given modifier keys for
    /// the duration of the drag and restores them afterwards even on error.
    pub fn drag_pointer_timed_with_modifiers(
        &mut self,
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
        steps: usize,
        measure_gpu: bool,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<DragStepTrace, UiTestError> {
        self.drag_pointer_timed_with_modifier_schedule(
            start_x,
            start_y,
            end_x,
            end_y,
            steps,
            measure_gpu,
            modifiers,
            &[],
        )
    }

    /// Like [`Self::drag_pointer_timed_with_modifiers`], but lets modifier
    /// keys change mid-drag. Each schedule entry `(fraction, modifiers)` sets
    /// the full modifier state once the drag reaches `fraction` (0.0..=1.0).
    /// Apps receive `on_modifiers_changed` at the switch so they can
    /// re-anchor without the target jumping.
    #[allow(clippy::too_many_arguments)]
    pub fn drag_pointer_timed_with_modifier_schedule(
        &mut self,
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
        steps: usize,
        measure_gpu: bool,
        modifiers: crate::event::KeyModifiers,
        modifier_schedule: &[(f64, crate::event::KeyModifiers)],
    ) -> Result<DragStepTrace, UiTestError> {
        self.drag_pointer_timed_with_modifier_schedule_snapshots(
            start_x,
            start_y,
            end_x,
            end_y,
            steps,
            measure_gpu,
            modifiers,
            modifier_schedule,
            &[],
            false,
        )
    }

    /// Like [`Self::drag_pointer_timed_with_modifier_schedule`] but also saves
    /// a snapshot whenever the drag reaches one of `snapshot_schedule`'s
    /// fractions (`(fraction, output_path)`), so transient drag-only visuals
    /// can be QC'd.
    #[allow(clippy::too_many_arguments)]
    pub fn drag_pointer_timed_with_modifier_schedule_snapshots(
        &mut self,
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
        steps: usize,
        measure_gpu: bool,
        modifiers: crate::event::KeyModifiers,
        modifier_schedule: &[(f64, crate::event::KeyModifiers)],
        snapshot_schedule: &[(f64, std::path::PathBuf)],
        full_page: bool,
    ) -> Result<DragStepTrace, UiTestError> {
        for (at, _) in modifier_schedule {
            if !at.is_finite() || !(0.0..=1.0).contains(at) {
                return Err(UiTestError::Layout(
                    "drag modifier switch fraction must be between 0.0 and 1.0".into(),
                ));
            }
        }
        for (at, _) in snapshot_schedule {
            if !at.is_finite() || !(0.0..=1.0).contains(at) {
                return Err(UiTestError::Layout(
                    "drag snapshot fraction must be between 0.0 and 1.0".into(),
                ));
            }
        }
        let mut schedule: Vec<(f64, crate::event::KeyModifiers)> = modifier_schedule.to_vec();
        schedule.sort_by(|a, b| a.0.total_cmp(&b.0));
        let initial = modifiers_at_fraction(modifiers, &schedule, 0.0);
        self.renderer
            .set_drag_value_modifiers(initial.shift, initial.alt);
        let result = self.run_drag_pointer_timed(
            start_x,
            start_y,
            end_x,
            end_y,
            steps,
            measure_gpu,
            modifiers,
            &schedule,
            snapshot_schedule,
            full_page,
        );
        self.renderer.set_drag_value_modifiers(false, false);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn run_drag_pointer_timed(
        &mut self,
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
        steps: usize,
        measure_gpu: bool,
        base_mods: crate::event::KeyModifiers,
        modifier_schedule: &[(f64, crate::event::KeyModifiers)],
        snapshot_schedule: &[(f64, std::path::PathBuf)],
        full_page: bool,
    ) -> Result<DragStepTrace, UiTestError> {
        if ![start_x, start_y, end_x, end_y]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(UiTestError::Layout(
                "drag coordinates must be finite".into(),
            ));
        }
        let steps = steps.max(1);
        let button = crate::event::PointerButton::Primary;
        let mut mods = modifiers_at_fraction(base_mods, modifier_schedule, 0.0);
        let mut captured_canvas = self
            .renderer
            .canvas_at(start_x, start_y)
            .map(|(id, bounds)| (id.to_owned(), bounds));
        let slider_engaged;
        let mut timeline_engaged = false;

        if let Some((ref canvas_id, bounds)) = captured_canvas {
            let lx = start_x - f64::from(bounds.x);
            let ly = start_y - f64::from(bounds.y);
            let consumed = self.canvas_pointer(
                canvas_id,
                crate::app::CanvasPointerPhase::Down,
                lx,
                ly,
                mods,
            )?;
            if !consumed {
                captured_canvas = None;
            }
        }

        if captured_canvas.is_none() {
            self.app.on_event(&crate::event::AmeEvent::PointerDown {
                button,
                x: start_x,
                y: start_y,
            });
            slider_engaged = self.renderer.begin_slider_drag(start_x, start_y);
            if let Some((target, value)) = slider_engaged {
                self.notify_slider_change(target, value);
            }
            if slider_engaged.is_none()
                && let Some(crate::widgets::TimelinePressOutcome::Drag { id, scrub_time }) = self
                    .renderer
                    .begin_timeline_drag(&mut self.state, start_x, start_y)
            {
                timeline_engaged = true;
                if let Some(time) = scrub_time {
                    self.notify_timeline_scrub(id, time);
                }
            }
            self.rebuild()?;
        }

        if measure_gpu {
            let _ = self.render_frame_no_readback()?;
        }

        let mut step_times = Vec::with_capacity(steps);
        let mut gpu_times = Vec::with_capacity(if measure_gpu { steps } else { 0 });
        let mut jitter_count = 0usize;
        let mut overflow_steps = 0usize;
        let mut per_step_delta_px = Vec::with_capacity(steps);
        let mut prev_x = start_x;
        let mut prev_y = start_y;
        let mut target_positions = Vec::with_capacity(steps + 1);
        target_positions.push(self.app.gesture_target_position());
        let mut captured_snapshots = vec![false; snapshot_schedule.len()];

        for step in 1..=steps {
            let t = step as f64 / steps as f64;
            let xi = start_x + (end_x - start_x) * t;
            let yi = start_y + (end_y - start_y) * t;
            per_step_delta_px.push((xi - prev_x).hypot(yi - prev_y));
            prev_x = xi;
            prev_y = yi;
            let step_mods = modifiers_at_fraction(base_mods, modifier_schedule, t);
            if step_mods != mods {
                mods = step_mods;
                self.renderer.set_drag_value_modifiers(mods.shift, mods.alt);
                self.app.on_modifiers_changed(mods);
                self.renderer.invalidate_paint_cache();
            }

            let started = Instant::now();
            if let Some((ref canvas_id, bounds)) = captured_canvas {
                let lx = xi - f64::from(bounds.x);
                let ly = yi - f64::from(bounds.y);
                let _ = self.canvas_pointer(
                    canvas_id,
                    crate::app::CanvasPointerPhase::Moved,
                    lx,
                    ly,
                    mods,
                )?;
            } else {
                self.app
                    .on_event(&crate::event::AmeEvent::PointerMoved { x: xi, y: yi });
                if let Some((target, next)) = self.renderer.update_slider_drag(xi, yi) {
                    self.notify_slider_change(target, next);
                } else if timeline_engaged
                    && let Some(drag) = self.renderer.update_timeline_drag(&mut self.state, xi, yi)
                    && let Some(time) = drag.scrub_time
                {
                    self.notify_timeline_scrub(drag.id, time);
                }
                let _ = self.renderer.update_hover(xi, yi);
                self.rebuild()?;
            }
            target_positions.push(self.app.gesture_target_position());
            for (index, (at, path)) in snapshot_schedule.iter().enumerate() {
                if !captured_snapshots[index] && t + 1e-9 >= *at {
                    let image = if full_page {
                        self.capture_full_page_snapshot()?
                    } else {
                        self.capture_snapshot()?
                    };
                    crate::testing::save_snapshot_png(&image, path).map_err(UiTestError::Render)?;
                    captured_snapshots[index] = true;
                }
            }
            step_times.push(started.elapsed().as_secs_f64() * 1000.0);

            if !self.layout_overflows().is_empty() {
                overflow_steps += 1;
            }
            if measure_gpu {
                self.invalidate_for_benchmark_frame();
                let sample = self.render_frame_no_readback()?;
                gpu_times.push(sample.total_ms);
            }
        }

        if let Some((ref canvas_id, bounds)) = captured_canvas {
            let lx = end_x - f64::from(bounds.x);
            let ly = end_y - f64::from(bounds.y);
            let _ =
                self.canvas_pointer(canvas_id, crate::app::CanvasPointerPhase::Up, lx, ly, mods)?;
        } else {
            self.app.on_event(&crate::event::AmeEvent::PointerUp {
                button,
                x: end_x,
                y: end_y,
            });
            if let Some((target, committed)) = self.renderer.end_slider_drag() {
                self.actions.invoke_slider_release(target, committed);
            }
            if timeline_engaged
                && let Some((id, Some(final_time))) =
                    self.renderer.end_timeline_drag(&mut self.state)
            {
                self.notify_timeline_scrub(id, final_time);
            }
            self.rebuild()?;
        }

        // Post-drag settle jitter check: re-measure without input and verify bounds stay identical.
        let before_settle = self.measurement_report()?;
        self.draw_current()?;
        let after_settle = self.measurement_report()?;
        if before_settle.nodes.len() == after_settle.nodes.len() {
            for (a, b) in before_settle.nodes.iter().zip(after_settle.nodes.iter()) {
                if a.geometry != b.geometry {
                    jitter_count += 1;
                }
            }
        } else {
            jitter_count += 1;
        }

        let samples_ms = step_times.clone();
        step_times.sort_by(f64::total_cmp);
        let p50_ms = percentile_ms(&step_times, 0.50);
        let p95_ms = percentile_ms(&step_times, 0.95);
        let max_ms = step_times.last().copied().unwrap_or(0.0);
        let mean_ms = step_times.iter().sum::<f64>() / step_times.len() as f64;

        let (gpu_p50_ms, gpu_p95_ms) = if gpu_times.is_empty() {
            (None, None)
        } else {
            gpu_times.sort_by(f64::total_cmp);
            (
                Some(percentile_ms(&gpu_times, 0.50)),
                Some(percentile_ms(&gpu_times, 0.95)),
            )
        };

        Ok(DragStepTrace {
            steps,
            p50_ms,
            p95_ms,
            max_ms,
            mean_ms,
            layout_jitter_count: jitter_count,
            layout_overflow_steps: overflow_steps,
            gpu_p50_ms,
            gpu_p95_ms,
            timing_scope: measure_gpu
                .then_some("wgpu + Vello offscreen render (persistent pipeline, no readback)"),
            samples_ms,
            max_step_delta_px: per_step_delta_px.iter().copied().fold(0.0f64, f64::max),
            per_step_delta_px,
            max_target_step_delta_px: max_consecutive_target_delta(&target_positions),
            target_positions,
        })
    }
}

fn modifiers_at_fraction(
    base: crate::event::KeyModifiers,
    schedule: &[(f64, crate::event::KeyModifiers)],
    fraction: f64,
) -> crate::event::KeyModifiers {
    let mut modifiers = base;
    for (at, step_mods) in schedule {
        if *at <= fraction + 1e-9 {
            modifiers = *step_mods;
        }
    }
    modifiers
}

#[cfg(test)]
mod tests {
    use crate::app::{App, CanvasPointerPhase, Viewport};
    use crate::lang::{AmeRuntime, compile};
    use crate::testing::UiTestHarness;

    struct CanvasDragWrapper {
        inner: AmeRuntime,
        phases: Vec<(String, CanvasPointerPhase, f64, f64)>,
    }

    impl App for CanvasDragWrapper {
        fn view(&mut self) -> crate::view::View {
            App::view(&mut self.inner)
        }
        fn on_canvas_pointer_event(
            &mut self,
            canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            self.phases
                .push((canvas_id.to_owned(), event.phase, event.x, event.y));
            true
        }
        fn theme(&self) -> crate::theme::Theme {
            self.inner.theme()
        }
        fn asset_store(&self) -> crate::asset::AssetStore {
            self.inner.asset_store()
        }
        fn try_shared_view_tree_arc(
            &mut self,
        ) -> Result<Option<std::sync::Arc<crate::view::ViewTree>>, String> {
            self.inner.try_shared_view_tree_arc()
        }
    }

    #[test]
    fn drag_pointer_timed_captures_canvas_and_reports_no_jitter() {
        let src = r#"
app CanvasDrag {
  window { title: "Canvas" size: 200, 200 min_size: 100, 100 }
  view {
    Grow(1) { Canvas("draw") }
  }
}
"#;
        let runtime = compile("canvas_drag.ame", src).unwrap();
        let mut harness = UiTestHarness::new(
            CanvasDragWrapper {
                inner: runtime,
                phases: Vec::new(),
            },
            Viewport {
                width: 100,
                height: 100,
            },
        )
        .unwrap();

        harness.draw_current().unwrap();
        let bounds = harness.renderer.canvas_bounds("draw").unwrap();
        assert!(
            bounds.width > 0.0 && bounds.height > 0.0,
            "bounds={bounds:?}"
        );
        let start_x = f64::from(bounds.x + bounds.width * 0.5);
        let start_y = f64::from(bounds.y + bounds.height * 0.5);
        let end_x = f64::from(bounds.x + bounds.width) + 50.0;
        let end_y = f64::from(bounds.y + bounds.height) + 50.0;
        let trace = harness
            .drag_pointer_timed(start_x, start_y, end_x, end_y, 4, false)
            .unwrap();
        assert_eq!(trace.layout_jitter_count, 0);
        assert_eq!(trace.layout_overflow_steps, 0);
        assert!(trace.timing_scope.is_none());
        let phases = &harness.app().phases;
        assert_eq!(phases.len(), 6);
        assert_eq!(phases[0].1, CanvasPointerPhase::Down);
        assert_eq!(phases[4].1, CanvasPointerPhase::Moved);
        assert!(
            phases[4].2 > 100.0,
            "capture should continue outside canvas bounds, got {}",
            phases[4].2
        );
        assert_eq!(phases[5].1, CanvasPointerPhase::Up);
    }

    #[test]
    fn drag_modifier_schedule_switches_mid_drag_and_reports_step_deltas() {
        struct ModifierRecordingApp {
            inner: AmeRuntime,
            events: Vec<(CanvasPointerPhase, crate::event::KeyModifiers)>,
            switches: Vec<crate::event::KeyModifiers>,
        }
        impl App for ModifierRecordingApp {
            fn view(&mut self) -> crate::view::View {
                App::view(&mut self.inner)
            }
            fn on_canvas_pointer_event(
                &mut self,
                _canvas_id: &str,
                event: crate::app::CanvasPointerEvent,
            ) -> bool {
                self.events.push((event.phase, event.modifiers));
                true
            }
            fn on_modifiers_changed(&mut self, modifiers: crate::event::KeyModifiers) -> bool {
                self.switches.push(modifiers);
                false
            }
            fn theme(&self) -> crate::theme::Theme {
                self.inner.theme()
            }
            fn asset_store(&self) -> crate::asset::AssetStore {
                self.inner.asset_store()
            }
            fn try_shared_view_tree_arc(
                &mut self,
            ) -> Result<Option<std::sync::Arc<crate::view::ViewTree>>, String> {
                self.inner.try_shared_view_tree_arc()
            }
        }
        let src = r#"
app ModifierSchedule {
  window { title: "Canvas" size: 200, 200 min_size: 100, 100 }
  view {
    Grow(1) { Canvas("draw") }
  }
}
"#;
        let runtime = compile("modifier_schedule.ame", src).unwrap();
        let mut harness = UiTestHarness::new(
            ModifierRecordingApp {
                inner: runtime,
                events: Vec::new(),
                switches: Vec::new(),
            },
            Viewport {
                width: 100,
                height: 100,
            },
        )
        .unwrap();
        harness.draw_current().unwrap();
        let bounds = harness.renderer().canvas_bounds("draw").unwrap();
        let start_x = f64::from(bounds.x + bounds.width * 0.5);
        let start_y = f64::from(bounds.y + bounds.height * 0.5);
        let schedule = [(0.5, crate::event::KeyModifiers::shift())];
        let trace = harness
            .drag_pointer_timed_with_modifier_schedule(
                start_x,
                start_y,
                start_x + 40.0,
                start_y,
                4,
                false,
                crate::event::KeyModifiers::default(),
                &schedule,
            )
            .unwrap();
        assert_eq!(trace.per_step_delta_px, vec![10.0; 4]);
        assert!((trace.max_step_delta_px - 10.0).abs() < 1e-9);
        let events = &harness.app().events;
        assert_eq!(events.len(), 6);
        assert_eq!(events[0].1, crate::event::KeyModifiers::default());
        assert_eq!(events[1].1, crate::event::KeyModifiers::default());
        assert_eq!(events[2].1, crate::event::KeyModifiers::shift());
        assert_eq!(events[4].1, crate::event::KeyModifiers::shift());
        assert_eq!(events[5].1, crate::event::KeyModifiers::shift());
        assert_eq!(
            harness.app().switches,
            vec![crate::event::KeyModifiers::shift()]
        );
    }

    #[test]
    fn drag_pointer_timed_with_modifiers_applies_shift_fine_step() {
        struct RecordingApp {
            inner: crate::lang::AmeRuntime,
            values: Vec<f32>,
        }
        impl App for RecordingApp {
            fn view(&mut self) -> crate::view::View {
                App::view(&mut self.inner)
            }
            fn theme(&self) -> crate::theme::Theme {
                self.inner.theme()
            }
            fn asset_store(&self) -> crate::asset::AssetStore {
                self.inner.asset_store()
            }
            fn on_event(&mut self, event: &crate::event::AmeEvent) {
                if let crate::event::AmeEvent::SliderChanged { value, .. } = event {
                    self.values.push(*value);
                }
                self.inner.on_event(event);
            }
            fn try_shared_view_tree_arc(
                &mut self,
            ) -> Result<Option<std::sync::Arc<crate::view::ViewTree>>, String> {
                self.inner.try_shared_view_tree_arc()
            }
        }
        fn drag_center<A: App>(harness: &UiTestHarness<A>) -> (f64, f64) {
            fn find(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
                match &node.kind {
                    crate::view::ViewKind::TextField { scrub: Some(_), .. } => Some(node.id),
                    _ => node.children.iter().find_map(find),
                }
            }
            let id = find(&harness.tree().root).expect("drag value widget exists");
            let [x, y, width, height] = harness
                .renderer()
                .slider_paint_bounds(id)
                .expect("drag value paint bounds");
            (
                f64::from(x) + f64::from(width) * 0.5,
                f64::from(y) + f64::from(height) * 0.5,
            )
        }
        let src = r#"
app ModifierDrag {
  window { title: "Drag" size: 480, 320 min_size: 240, 160 }
  bind amount: Float = 1.0;
  action changed {}
  view {
    DragValue(amount, min: -10.0, max: 10.0, action: changed,
      compact: true, step: 0.5, fine_step: 0.05, default: 0.0, precision: 1)
  }
}
"#;
        let viewport = Viewport {
            width: 480,
            height: 320,
        };
        let runtime = compile("modifier_drag.ame", src).unwrap();
        let mut coarse = UiTestHarness::new(
            RecordingApp {
                inner: runtime,
                values: Vec::new(),
            },
            viewport,
        )
        .unwrap();
        let (start_x, start_y) = drag_center(&coarse);
        coarse
            .drag_pointer_timed(start_x, start_y, start_x + 16.0, start_y, 4, false)
            .unwrap();
        let coarse_value = *coarse.app().values.last().expect("coarse slider change");

        let runtime = compile("modifier_drag.ame", src).unwrap();
        let mut fine = UiTestHarness::new(
            RecordingApp {
                inner: runtime,
                values: Vec::new(),
            },
            viewport,
        )
        .unwrap();
        let (start_x, start_y) = drag_center(&fine);
        fine.drag_pointer_timed_with_modifiers(
            start_x,
            start_y,
            start_x + 16.0,
            start_y,
            4,
            false,
            crate::event::KeyModifiers {
                shift: true,
                ..Default::default()
            },
        )
        .unwrap();
        let fine_value = *fine.app().values.last().expect("fine slider change");
        assert!(
            coarse_value > fine_value && fine_value > 1.0,
            "coarse={coarse_value} fine={fine_value}"
        );
    }

    #[test]
    fn drag_pointer_timed_separates_static_overflow_from_layout_jitter() {
        let src = r#"
app OverflowApp {
  window { title: "Overflow" size: 100, 100 min_size: 50, 50 }
  view {
    HStack(spacing: 0) { Text("AlphaBetaGammaDeltaEpsilonZetaEtaThetaIotaKappaLambdaMuNuXiOmicronPiRhoSigmaTauUpsilonPhiChiPsiOmega").frame(width: 400, height: 40) }
  }
}
"#;
        let runtime = compile("overflow.ame", src).unwrap();
        let mut harness = UiTestHarness::new(
            runtime,
            Viewport {
                width: 100,
                height: 100,
            },
        )
        .unwrap();
        let trace = harness
            .drag_pointer_timed(10.0, 10.0, 50.0, 10.0, 3, false)
            .unwrap();
        assert_eq!(trace.layout_jitter_count, 0);
        assert_eq!(trace.layout_overflow_steps, 3);
    }
}
