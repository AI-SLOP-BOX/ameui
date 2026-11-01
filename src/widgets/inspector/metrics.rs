//! Rendering and text summaries for the frame-metrics overlay.

use super::*;

impl WidgetRenderer {
    pub(crate) fn draw_frame_metrics_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        metrics: crate::app::FrameMetrics,
        theme: &Theme,
    ) {
        let width = 360.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = 178.0_f32;
        let x = (viewport.width as f32 - width - 12.0).max(12.0);
        let y = 12.0;
        let outer = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(15, 19, 23, 238),
            None,
            &outer,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgba8(77, 88, 98, 245),
            None,
            &outer,
        );
        let title = if metrics.frame_index == 0 {
            "AME UI  ·  FRAME METRICS".to_owned()
        } else {
            format!(
                "AME UI  ·  {:.0} FPS  ·  {:.1} ms",
                metrics.frames_per_second, metrics.frame_interval_ms
            )
        };
        let timings = format!(
            "TREE {:.1}  UI {:.1}  CANVAS {:.1}  GPU CPU {:.1} ms",
            metrics.tree_build_ms,
            metrics.ui_record_ms,
            metrics.canvas_record_ms,
            metrics.gpu_submit_ms
        );
        let status = if metrics.frame_index == 0 {
            "Waiting for next frame".to_owned()
        } else {
            format!(
                "{} nodes  ·  {}",
                metrics.node_count,
                if metrics.slow_frame {
                    "SLOW FRAME"
                } else {
                    "OK"
                }
            )
        };
        let cache_payload = format!(
            "CACHE  TEXT {:.1}  ·  IMAGE {:.1}  ·  ASSET {:.1} MiB",
            metrics.cache.text_bytes as f64 / (1024.0 * 1024.0),
            metrics.cache.image_bytes as f64 / (1024.0 * 1024.0),
            metrics.cache.asset_bytes as f64 / (1024.0 * 1024.0)
        );
        let cache_entries = format!(
            "{} entries  ·  {} scenes  ·  {} text buffers",
            metrics.cache.entries, metrics.cache.scene_entries, metrics.cache.text_buffers
        );
        let canvas_usage = format!(
            "CANVAS  {} texture draws  ·  {:.2} MiB referenced  ·  {} tree",
            metrics.canvas_texture_draws,
            metrics.canvas_texture_bytes_referenced as f64 / (1024.0 * 1024.0),
            if metrics.reused_view_tree {
                "reused"
            } else {
                "built"
            }
        );
        let input_latency = Self::frame_metrics_input_lines(metrics);
        let text_x = x + 12.0;
        let text_width = (width - 24.0).max(1.0);
        let primary = Color::from_rgb8(238, 242, 246);
        let secondary = Color::from_rgb8(173, 183, 194);
        for (line, text, color) in [
            (y + 7.0, title, primary),
            (y + 25.0, timings, secondary),
            (
                y + 43.0,
                status,
                if metrics.slow_frame {
                    theme.accent
                } else {
                    secondary
                },
            ),
            (y + 62.0, canvas_usage, secondary),
            (y + 81.0, cache_payload, secondary),
            (y + 100.0, cache_entries, secondary),
            (
                y + 117.0,
                input_latency[0].clone(),
                if metrics.input_to_present_ms.is_some_and(|v| v >= 100.0) {
                    theme.accent
                } else {
                    secondary
                },
            ),
            (y + 135.0, input_latency[1].clone(), secondary),
            (y + 153.0, input_latency[2].clone(), secondary),
        ] {
            self.draw_text_with_scroll(
                scene,
                &text,
                text_x,
                line,
                text_width,
                16.0,
                11.0,
                color,
                Wrap::None,
                Scroll::default(),
            );
        }
    }

    pub(in crate::widgets) fn frame_metrics_input_lines(
        metrics: crate::app::FrameMetrics,
    ) -> [String; 3] {
        match (
            metrics.input_dispatch_ms,
            metrics.input_unaccounted_ms(),
            metrics.input_to_present_ms,
        ) {
            (Some(dispatch), Some(other), Some(total)) => {
                let pre_dispatch = metrics.input_pre_dispatch_ms.unwrap_or_default();
                let frame_work = metrics.tree_build_ms
                    + metrics.ui_record_ms
                    + metrics.canvas_record_ms
                    + metrics.gpu_submit_ms;
                [
                    format!(
                        "CLICK {}x {pre_dispatch:.0} pre · {:.0} app · {:.0} widgets ms",
                        metrics.input_release_count.unwrap_or_default(),
                        metrics.input_app_event_ms.unwrap_or_default(),
                        metrics.input_widget_dispatch_ms.unwrap_or(dispatch)
                    ),
                    format!(
                        "TOTAL {total:.0} · FRAME {frame_work:.0} ms · RETRY {}",
                        metrics.surface_retry_count.unwrap_or_default()
                    ),
                    match (
                        metrics.input_to_redraw_wait_ms(),
                        metrics.redraw_present_overhead_ms(),
                    ) {
                        (Some(queue), Some(present)) => {
                            format!("WAIT {queue:.0} · PRESENT {present:.0} ms")
                        }
                        _ => format!("UNACCOUNTED {other:.0} ms"),
                    },
                ]
            }
            _ => [
                "LAST CLICK  no click-triggered frame yet".to_owned(),
                String::new(),
                String::new(),
            ],
        }
    }
}
