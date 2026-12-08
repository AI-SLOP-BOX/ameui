use super::super::*;

impl WidgetRenderer {
    pub(crate) fn draw_frame_metrics_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        metrics: crate::app::FrameMetrics,
        theme: &Theme,
    ) {
        let width = 360.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = 130.0_f32;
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
        let border = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgba8(77, 88, 98, 245),
            None,
            &border,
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
            let mut status = format!(
                "{} nodes  ·  {}",
                metrics.node_count,
                if metrics.slow_frame {
                    "SLOW FRAME"
                } else {
                    "OK"
                }
            );
            if let Some(count) = metrics.input_release_count
                && let Some(dispatch) = metrics.input_dispatch_ms
            {
                let wait = metrics.input_to_redraw_wait_ms().unwrap_or(0.0);
                status.push_str(&format!(
                    "  ·  input {count}× {dispatch:.2}ms dispatch · {wait:.2}ms wait"
                ));
            }
            status
        };
        let cache_payload = format!(
            "CACHE  TEXT {:.1}  ·  IMAGE {:.1}  ·  ASSET {:.1} MiB",
            metrics.cache.text_bytes as f64 / (1024.0 * 1024.0),
            metrics.cache.image_bytes as f64 / (1024.0 * 1024.0),
            metrics.cache.asset_bytes as f64 / (1024.0 * 1024.0),
        );
        let cache_entries = format!(
            "{} entries  ·  {} scenes  ·  {} text buffers",
            metrics.cache.entries, metrics.cache.scene_entries, metrics.cache.text_buffers
        );
        let canvas_usage = format!(
            "CANVAS  {} texture draws  ·  {:.2} MiB referenced  ·  {} scene reused  ·  {} tree",
            metrics.canvas_texture_draws,
            metrics.canvas_texture_bytes_referenced as f64 / (1024.0 * 1024.0),
            metrics.canvas_scenes_reused,
            if metrics.reused_view_tree {
                "reused"
            } else {
                "built"
            }
        );
        let text_x = x + 12.0;
        let text_width = (width - 24.0).max(1.0);
        let primary_text = Color::from_rgb8(238, 242, 246);
        let secondary_text = Color::from_rgb8(173, 183, 194);
        for (line, text, color) in [
            (y + 7.0, title, primary_text),
            (y + 25.0, timings, secondary_text),
            (
                y + 43.0,
                status,
                if metrics.slow_frame {
                    theme.accent
                } else {
                    secondary_text
                },
            ),
            (y + 62.0, canvas_usage, secondary_text),
            (y + 81.0, cache_payload, secondary_text),
            (y + 100.0, cache_entries, secondary_text),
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

    pub(crate) fn draw_development_error_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        message: &str,
    ) {
        if message.is_empty() || viewport.width < 40 || viewport.height < 40 {
            return;
        }

        // Keep compiler diagnostics bounded so generated errors cannot trigger
        // unbounded text shaping in the preview renderer.
        let mut visible_message = message.chars().take(1200).collect::<String>();
        if message.chars().count() > 1200 {
            visible_message.push('…');
        }
        let width = 620.0_f32.min(viewport.width.saturating_sub(24) as f32);
        let height = 132.0_f32.min(viewport.height.saturating_sub(24) as f32);
        let x = 12.0;
        let y = (viewport.height as f32 - height - 12.0).max(12.0);
        let panel = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(49, 20, 23, 246),
            None,
            &panel,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgb8(226, 83, 89),
            None,
            &panel,
        );
        self.draw_text_with_scroll(
            scene,
            "PREVIEW RELOAD FAILED · showing last valid UI",
            x + 12.0,
            y + 9.0,
            width - 24.0,
            20.0,
            13.0,
            Color::from_rgb8(255, 202, 203),
            Wrap::None,
            Scroll::default(),
        );
        let text_clip = Rect::new(
            f64::from(x + 8.0),
            f64::from(y + 32.0),
            f64::from(x + width - 8.0),
            f64::from(y + height - 8.0),
        );
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &text_clip);
        self.draw_text_with_scroll(
            scene,
            &visible_message,
            x + 12.0,
            y + 34.0,
            width - 24.0,
            height - 44.0,
            12.0,
            Color::from_rgb8(245, 237, 237),
            Wrap::WordOrGlyph,
            Scroll::default(),
        );
        scene.pop_layer();
    }
}
