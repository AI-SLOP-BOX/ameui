//! Host-`Canvas` audit parity (`run_amec_audit`), inertia/modifier canvas input
//! probes, and playback frame-drop diagnostics (`#348`).

use super::*;

/// Thresholds and optional baseline for [`UiTestHarness::run_amec_audit`].
#[derive(Debug, Clone)]
pub struct AmecAuditOptions {
    /// WCAG contrast ratio floor passed to [`audit_text_contrast`].
    pub min_contrast_ratio: f64,
    /// Optional baseline image (same dimensions) for pixel-diff checking.
    pub baseline: Option<image::RgbaImage>,
    /// Per-channel delta tolerance when comparing against `baseline`.
    pub diff_channel_threshold: u8,
    /// Maximum allowed changed-pixel fraction (`0.0..=1.0`) when `baseline` is set.
    pub max_changed_ratio: Option<f64>,
}

impl Default for AmecAuditOptions {
    fn default() -> Self {
        Self {
            min_contrast_ratio: 4.5,
            baseline: None,
            diff_channel_threshold: 2,
            max_changed_ratio: None,
        }
    }
}

/// Consolidated headless audit report comparable to `amec measure`, including
/// custom host `App::draw_canvas` output rendered into the snapshot.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AmecAuditReport {
    pub viewport: [u32; 2],
    pub scale_factor: f32,
    pub overflow_count: usize,
    pub paint_clip_count: usize,
    pub missing_glyphs: u64,
    pub contrast: ContrastAuditReport,
    pub a11y: A11yAuditReport,
    pub diff_changed_pixels: Option<u64>,
    pub diff_changed_ratio: Option<f64>,
    pub passed: bool,
}

/// Parameters for [`UiTestHarness::canvas_inertia_scroll`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InertiaScrollParams {
    pub x: f64,
    pub y: f64,
    pub initial_delta_x: f64,
    pub initial_delta_y: f64,
    pub decay: f64,
    pub frames: usize,
    pub modifiers: crate::event::KeyModifiers,
}

/// Summary returned by [`UiTestHarness::canvas_inertia_scroll`].
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct InertiaScrollReport {
    pub steps: usize,
    pub consumed_steps: usize,
    pub total_delta_x: f64,
    pub total_delta_y: f64,
}

/// Summary returned by [`UiTestHarness::probe_playback_frames`].
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct PlaybackProbeReport {
    pub frames: u32,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    pub dropped_frames: u32,
    pub render_failures: u32,
    pub changed_frames: u32,
    pub budget_ms: f64,
}

impl PlaybackProbeReport {
    /// True when no frame failed to render, dropped past `budget_ms`, or blew p95.
    pub fn meets_budget(&self) -> bool {
        self.render_failures == 0 && self.dropped_frames == 0 && self.p95_ms <= self.budget_ms
    }
}

fn percentile_sorted(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (fraction * sorted.len() as f64).ceil().max(1.0) as usize;
    sorted[rank.min(sorted.len()) - 1]
}

fn images_differ(a: &image::RgbaImage, b: &image::RgbaImage) -> bool {
    a.dimensions() != b.dimensions() || a.as_raw() != b.as_raw()
}

impl<A: App> UiTestHarness<A> {
    /// Capture a full snapshot (including host `App::draw_canvas` rendering) and
    /// run `amec measure`-equivalent overflow, clip, glyph, contrast, a11y, and
    /// optional pixel-diff audits in one call.
    pub fn run_amec_audit(
        &mut self,
        options: &AmecAuditOptions,
    ) -> Result<AmecAuditReport, UiTestError> {
        let image = self.capture_snapshot()?;
        let report = self.measurement_report()?;
        let overflow_count = report.overflows.len();
        let paint_clip_count = report.paint_clips.len();
        let missing_glyphs = report
            .text_rasters
            .iter()
            .fold(0u64, |acc, r| acc.saturating_add(r.missing_glyphs));
        let occluded = occluded_overlay_node_ids(self.tree(), &report);
        let contrast = audit_text_contrast_with_occluded(
            &image,
            &report,
            options.min_contrast_ratio,
            &occluded,
        );
        let a11y = self.audit_accessibility();

        let (diff_changed_pixels, diff_changed_ratio, diff_ok) =
            if let Some(baseline) = &options.baseline {
                if baseline.dimensions() != image.dimensions() {
                    return Err(UiTestError::Assertion(format!(
                        "baseline dimensions {:?} do not match snapshot {:?}",
                        baseline.dimensions(),
                        image.dimensions()
                    )));
                }
                let diff = compare_snapshots(baseline, &image, options.diff_channel_threshold)
                    .map_err(UiTestError::Assertion)?;
                let ok = options
                    .max_changed_ratio
                    .is_none_or(|max_ratio| diff.changed_ratio <= max_ratio);
                (Some(diff.changed_pixels), Some(diff.changed_ratio), ok)
            } else {
                (None, None, true)
            };

        let passed = overflow_count == 0
            && missing_glyphs == 0
            && contrast.low_contrast_count == 0
            && a11y.unlabeled_interactive_count == 0
            && diff_ok;

        Ok(AmecAuditReport {
            viewport: [self.viewport.width, self.viewport.height],
            scale_factor: self.scale_factor,
            overflow_count,
            paint_clip_count,
            missing_glyphs,
            contrast,
            a11y,
            diff_changed_pixels,
            diff_changed_ratio,
            passed,
        })
    }

    /// Inject a pointer drag on `canvas_id` with explicit keyboard modifiers
    /// (e.g. `Shift`/`Alt` constrained or duplicated drags).
    pub fn canvas_drag_with_modifiers(
        &mut self,
        canvas_id: &str,
        from: (f64, f64),
        to: (f64, f64),
        steps: usize,
        modifiers: crate::event::KeyModifiers,
    ) -> Result<bool, UiTestError> {
        use crate::app::CanvasPointerPhase as Phase;
        let mut any_consumed = self.canvas_pointer_with_delta(
            canvas_id,
            Phase::Down,
            [from.0, from.1],
            modifiers,
            [0.0, 0.0],
        )?;
        let n = steps.max(1);
        let mut prev = from;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let mx = from.0 + (to.0 - from.0) * t;
            let my = from.1 + (to.1 - from.1) * t;
            any_consumed |= self.canvas_pointer_with_delta(
                canvas_id,
                Phase::Moved,
                [mx, my],
                modifiers,
                [mx - prev.0, my - prev.1],
            )?;
            prev = (mx, my);
        }
        any_consumed |= self.canvas_pointer_with_delta(
            canvas_id,
            Phase::Up,
            [to.0, to.1],
            modifiers,
            [0.0, 0.0],
        )?;
        Ok(any_consumed)
    }

    /// Inject a decaying inertia wheel-scroll sequence into `canvas_id`.
    pub fn canvas_inertia_scroll(
        &mut self,
        canvas_id: &str,
        params: InertiaScrollParams,
    ) -> Result<InertiaScrollReport, UiTestError> {
        let clamped_decay = if params.decay.is_finite() {
            params.decay.clamp(0.0, 1.0)
        } else {
            0.85
        };
        let mut dx = if params.initial_delta_x.is_finite() {
            params.initial_delta_x
        } else {
            0.0
        };
        let mut dy = if params.initial_delta_y.is_finite() {
            params.initial_delta_y
        } else {
            0.0
        };
        let mut consumed_steps = 0usize;
        let mut total_delta_x = 0.0f64;
        let mut total_delta_y = 0.0f64;
        let count = params.frames.max(1);
        for _ in 0..count {
            let consumed =
                self.canvas_scroll(canvas_id, params.x, params.y, dx, dy, params.modifiers)?;
            if consumed {
                consumed_steps += 1;
            }
            total_delta_x += dx;
            total_delta_y += dy;
            dx *= clamped_decay;
            dy *= clamped_decay;
        }
        Ok(InertiaScrollReport {
            steps: count,
            consumed_steps,
            total_delta_x,
            total_delta_y,
        })
    }

    /// Advance playback time across `duration` in `step` increments, rendering
    /// each frame offscreen to measure frame-time distribution, dropped frames,
    /// and how many consecutive frames visually changed.
    pub fn probe_playback_frames(
        &mut self,
        duration: Duration,
        step: Duration,
        budget_ms: f64,
    ) -> PlaybackProbeReport {
        let step_ms = step.as_secs_f64().max(0.001) * 1000.0;
        let total_ms = duration.as_secs_f64().max(0.0) * 1000.0;
        let frame_count = ((total_ms / step_ms).ceil() as usize).clamp(1, 240);
        let effective_budget = if budget_ms.is_finite() && budget_ms > 0.0 {
            budget_ms
        } else {
            1000.0 / 60.0
        };

        let mut samples_ms = Vec::with_capacity(frame_count);
        let mut dropped_frames = 0u32;
        let mut render_failures = 0u32;
        let mut changed_frames = 0u32;
        let mut prev_image = self.capture_snapshot().ok();

        for _ in 0..frame_count {
            let started = Instant::now();
            if self.advance_time_by(step).is_err() {
                render_failures = render_failures.saturating_add(1);
            }
            self.snapshot_cache = None;
            self.renderer.invalidate_paint_cache();
            match self.capture_snapshot() {
                Ok(img) => {
                    if prev_image
                        .as_ref()
                        .is_some_and(|prev| images_differ(prev, &img))
                    {
                        changed_frames = changed_frames.saturating_add(1);
                    }
                    prev_image = Some(img);
                }
                Err(_) => {
                    render_failures = render_failures.saturating_add(1);
                }
            }
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed_ms > effective_budget {
                dropped_frames = dropped_frames.saturating_add(1);
            }
            samples_ms.push(elapsed_ms);
        }
        samples_ms.sort_by(f64::total_cmp);

        PlaybackProbeReport {
            frames: samples_ms.len() as u32,
            p50_ms: percentile_sorted(&samples_ms, 0.50),
            p95_ms: percentile_sorted(&samples_ms, 0.95),
            max_ms: samples_ms.last().copied().unwrap_or(0.0),
            dropped_frames,
            render_failures,
            changed_frames,
            budget_ms: effective_budget,
        }
    }

    /// Dispatch a primary-button pointer down event at logical coordinates `(x, y)` and redraw.
    pub fn pointer_down(&mut self, x: f64, y: f64) -> Result<(), UiTestError> {
        if !x.is_finite() || !y.is_finite() {
            return Ok(());
        }
        let pressed = self.renderer.begin_button_press(x, y).is_some();
        self.app.on_event(&crate::event::AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        });
        if pressed {
            self.renderer.invalidate_paint_cache();
        }
        self.rebuild()?;
        Ok(())
    }

    /// Dispatch a primary-button pointer up event at logical coordinates `(x, y)` and redraw.
    pub fn pointer_up(&mut self, x: f64, y: f64) -> Result<(), UiTestError> {
        if !x.is_finite() || !y.is_finite() {
            return Ok(());
        }
        let released =
            self.renderer.end_button_press(x, y).is_some() | self.renderer.cancel_button_press();
        self.app.on_event(&crate::event::AmeEvent::PointerUp {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        });
        if released {
            self.renderer.invalidate_paint_cache();
        }
        self.rebuild()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_amec_audit_emits_inertia_and_playback_probes() {
        struct ProbeApp {
            scroll_events: usize,
            drag_modifiers_seen: bool,
        }
        impl crate::app::App for ProbeApp {
            fn view(&mut self) -> View {
                View::VStack(vec![
                    View::Text("Audit Title".into()),
                    View::Canvas("stage".into()).frame(Some(320), Some(160)),
                ])
            }
            fn on_canvas_pointer_event_with_bounds(
                &mut self,
                canvas_id: &str,
                event: crate::app::CanvasPointerEvent,
                _bounds: crate::app::CanvasBounds,
            ) -> bool {
                if canvas_id == "stage" {
                    if event.modifiers.shift {
                        self.drag_modifiers_seen = true;
                    }
                    return true;
                }
                false
            }
            fn on_canvas_scroll_with_bounds(
                &mut self,
                canvas_id: &str,
                _event: crate::app::CanvasScrollEvent,
                _bounds: crate::app::CanvasBounds,
            ) -> bool {
                if canvas_id == "stage" {
                    self.scroll_events += 1;
                    return true;
                }
                false
            }
        }

        let mut harness = UiTestHarness::new_with_scale_factor(
            ProbeApp {
                scroll_events: 0,
                drag_modifiers_seen: false,
            },
            Viewport {
                width: 640,
                height: 400,
            },
            2.0,
        )
        .unwrap();

        let audit = harness
            .run_amec_audit(&AmecAuditOptions::default())
            .unwrap();
        assert_eq!(audit.viewport, [640, 400]);
        assert_eq!(audit.scale_factor, 2.0);
        assert_eq!(audit.overflow_count, 0);
        assert_eq!(audit.missing_glyphs, 0);

        let shift_mods = crate::event::KeyModifiers {
            shift: true,
            ..Default::default()
        };
        assert!(
            harness
                .canvas_drag_with_modifiers("stage", (10.0, 10.0), (90.0, 40.0), 4, shift_mods)
                .unwrap()
        );
        assert!(harness.app().drag_modifiers_seen);

        let inertia = harness
            .canvas_inertia_scroll(
                "stage",
                InertiaScrollParams {
                    x: 40.0,
                    y: 40.0,
                    initial_delta_x: 0.0,
                    initial_delta_y: 20.0,
                    decay: 0.5,
                    frames: 4,
                    modifiers: shift_mods,
                },
            )
            .unwrap();
        assert_eq!(inertia.steps, 4);
        assert_eq!(inertia.consumed_steps, 4);
        assert!((inertia.total_delta_y - 37.5).abs() < 1e-6);

        let playback = harness.probe_playback_frames(
            Duration::from_millis(50),
            Duration::from_millis(17),
            1000.0,
        );
        assert_eq!(playback.frames, 3);
        assert_eq!(playback.render_failures, 0);
    }
}
