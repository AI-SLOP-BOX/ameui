use super::*;

pub(crate) type CanvasHoverTarget<'a> = (
    &'a str,
    crate::app::CanvasBounds,
    f64,
    f64,
    crate::app::CanvasPointerKind,
    Option<u64>,
);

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

    pub(crate) fn update_canvas_hover(&mut self, next: Option<CanvasHoverTarget<'_>>) {
        let next_id = next.as_ref().map(|(id, ..)| *id);
        if self.hovered_canvas.as_deref() == next_id {
            return;
        }
        if let Some(prev_id) = self.hovered_canvas.take() {
            let (local_x, local_y) = match self.logical_pointer_position() {
                Some((lx, ly)) => self.widgets.canvas_local_point(&prev_id, lx, ly),
                None => (0.0, 0.0),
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
        if let Some(target) = next {
            let (new_id, _bounds, x, y, kind, pointer_id) = target;
            let (local_x, local_y) = self.widgets.canvas_local_point(new_id, x, y);
            self.hovered_canvas = Some(new_id.to_owned());
            self.emit_canvas_hover_phase(
                new_id,
                crate::app::CanvasPointerPhase::Enter,
                kind,
                pointer_id,
                local_x,
                local_y,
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
