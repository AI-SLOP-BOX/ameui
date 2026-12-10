use super::*;

impl<A: App> AmeApplication<A> {
    pub(crate) fn current_logical_window_size(&self) -> (f32, f32) {
        self.window.as_ref().map_or_else(
            || {
                self.window_config
                    .as_ref()
                    .map_or((0.0, 0.0), |c| (c.width as f32, c.height as f32))
            },
            |w| {
                let (lw, lh) = logical_size(
                    w.inner_size().width,
                    w.inner_size().height,
                    valid_scale_factor(w.scale_factor()),
                );
                (lw as f32, lh as f32)
            },
        )
    }

    pub(crate) fn logical_pointer_position(&self) -> Option<(f64, f64)> {
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |window| valid_scale_factor(window.scale_factor()));
        self.pointer_position
            .map(|(x, y)| (x / scale, y / scale))
            .or(self.pointer_gestures.last_touch_position)
    }

    #[allow(clippy::type_complexity)]
    pub(crate) fn update_canvas_hover(
        &mut self,
        next: Option<(
            &str,
            crate::app::CanvasBounds,
            f64,
            f64,
            crate::app::CanvasPointerKind,
            Option<u64>,
        )>,
    ) {
        let next_id = next.as_ref().map(|(id, ..)| *id);
        if self.hovered_canvas.as_deref() == next_id {
            return;
        }
        if let Some(prev_id) = self.hovered_canvas.take() {
            let (local_x, local_y) = match (
                self.logical_pointer_position(),
                self.widgets.canvas_bounds(&prev_id),
            ) {
                (Some((lx, ly)), Some(bounds)) => {
                    (lx - f64::from(bounds.x), ly - f64::from(bounds.y))
                }
                _ => (0.0, 0.0),
            };
            self.emit_canvas_hover_phase(
                &prev_id,
                crate::app::CanvasPointerPhase::Leave,
                crate::app::CanvasPointerKind::Mouse,
                None,
                local_x,
                local_y,
            );
        }
        if let Some((new_id, bounds, x, y, kind, pointer_id)) = next {
            self.hovered_canvas = Some(new_id.to_owned());
            self.emit_canvas_hover_phase(
                new_id,
                crate::app::CanvasPointerPhase::Enter,
                kind,
                pointer_id,
                x - f64::from(bounds.x),
                y - f64::from(bounds.y),
            );
        }
    }

    fn emit_canvas_hover_phase(
        &mut self,
        canvas_id: &str,
        phase: crate::app::CanvasPointerPhase,
        kind: crate::app::CanvasPointerKind,
        pointer_id: Option<u64>,
        x: f64,
        y: f64,
    ) {
        let bounds = self.canvas_bounds_or_zero(canvas_id);
        self.app.on_canvas_pointer_event_with_bounds(
            canvas_id,
            crate::app::CanvasPointerEvent {
                phase,
                kind,
                pointer_id,
                x,
                y,
                button: None,
                modifiers: self.modifiers,
                pressure: None,
                tilt: None,
                coalesced_samples: Vec::new(),
                click_count: 1,
                space_pressed: self.pointer_gestures.space_pan_active,
                delta_x: 0.0,
                delta_y: 0.0,
                locked: false,
            },
            bounds,
        );
    }
}
