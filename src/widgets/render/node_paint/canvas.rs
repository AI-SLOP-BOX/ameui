use super::*;

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_canvas_node(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        canvas_id: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        canvas_painter: &mut dyn FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) {
        let (clip_x, clip_y, clip_width, clip_height) = self.active_clips.iter().fold(
            (x, y, width, height),
            |(left, top, width, height), clip| {
                let right = (left + width).min(clip.x + clip.width);
                let bottom = (top + height).min(clip.y + clip.height);
                let next_left = left.max(clip.x);
                let next_top = top.max(clip.y);
                (
                    next_left,
                    next_top,
                    (right - next_left).max(0.0),
                    (bottom - next_top).max(0.0),
                )
            },
        );
        if clip_width <= 0.0 || clip_height <= 0.0 {
            return;
        }

        let canvas_bounds = crate::app::CanvasBounds {
            x,
            y,
            width,
            height,
            clip_x,
            clip_y,
            clip_width,
            clip_height,
            scale_factor: self.scale_factor,
        };
        if self.should_record_interaction_metadata() {
            self.canvas_bounds
                .push((canvas_id.to_owned(), canvas_bounds, node.identity.clone()));
        }
        let clip_rect = Rect::new(
            f64::from(clip_x),
            f64::from(clip_y),
            f64::from(clip_x + clip_width),
            f64::from(clip_y + clip_height),
        );
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
        let painter_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            canvas_painter(canvas_id, scene, canvas_bounds);
        }));
        // Always balance the scene layer before handling a host callback panic;
        // otherwise every later widget would inherit this canvas clip.
        scene.pop_layer();
        if painter_result.is_err() {
            // Keep the rest of the frame usable and make the failed custom
            // painter visible instead of silently dropping its failure.
            scene.stroke(
                &vello::kurbo::Stroke::new(2.0),
                Affine::IDENTITY,
                Color::from_rgb8(220, 64, 64),
                None,
                &clip_rect,
            );
        }
    }
}
