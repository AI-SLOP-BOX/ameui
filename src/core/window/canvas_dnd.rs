#[cfg(test)]
use super::*;
#[cfg(test)]
use crate::cross_window_dnd::TypedPayload;

#[cfg(test)]
impl<A: App> AmeApplication<A> {
    /// Attempts to start a typed DnD payload from whichever canvas slot contains
    /// window-local logical `(x, y)`.
    pub(crate) fn try_begin_canvas_drag(&mut self, x: f64, y: f64) -> Option<TypedPayload> {
        let canvas_id = self.widgets.canvas_at(x, y)?.0.to_owned();
        let (lx, ly) = self.widgets.canvas_local_point(&canvas_id, x, y);
        self.app.begin_canvas_drag(&canvas_id, lx, ly)
    }

    /// Queries whether the canvas slot at window-local `(x, y)` accepts `payload`.
    pub(crate) fn accepts_canvas_drop_at(
        &mut self,
        x: f64,
        y: f64,
        payload: &TypedPayload,
    ) -> bool {
        let Some((canvas_id, _)) = self.widgets.canvas_at(x, y) else {
            return false;
        };
        let canvas_id = canvas_id.to_owned();
        let (lx, ly) = self.widgets.canvas_local_point(&canvas_id, x, y);
        self.app.accepts_canvas_payload(&canvas_id, lx, ly, payload)
    }

    /// Delivers a dropped `TypedPayload` to the canvas slot at window-local `(x, y)`
    /// when `accepts_canvas_payload` returns `true`.
    pub(crate) fn try_drop_on_canvas(&mut self, x: f64, y: f64, payload: TypedPayload) -> bool {
        let Some((canvas_id, _)) = self.widgets.canvas_at(x, y) else {
            return false;
        };
        let canvas_id = canvas_id.to_owned();
        let (lx, ly) = self.widgets.canvas_local_point(&canvas_id, x, y);
        if !self
            .app
            .accepts_canvas_payload(&canvas_id, lx, ly, &payload)
        {
            return false;
        }
        let handled = self.app.on_canvas_drop(&canvas_id, lx, ly, payload);
        if handled && let Some(window) = &self.window {
            window.request_redraw();
        }
        handled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cross_window_dnd::{PayloadType, WindowId};
    use crate::view::View;

    struct CanvasDndTestApp {
        dropped: Vec<(String, f64, f64, String)>,
    }

    impl App for CanvasDndTestApp {
        fn view(&mut self) -> View {
            View::canvas("arrange")
        }

        fn begin_canvas_drag(&mut self, canvas_id: &str, x: f64, y: f64) -> Option<TypedPayload> {
            (canvas_id == "arrange" && x >= 0.0 && y >= 0.0)
                .then(|| TypedPayload::new(PayloadType::new("clip"), "clip-42", WindowId(1)))
        }

        fn accepts_canvas_payload(
            &self,
            canvas_id: &str,
            _x: f64,
            _y: f64,
            payload: &TypedPayload,
        ) -> bool {
            canvas_id == "arrange" && payload.kind == PayloadType::new("clip")
        }

        fn on_canvas_drop(
            &mut self,
            canvas_id: &str,
            x: f64,
            y: f64,
            payload: TypedPayload,
        ) -> bool {
            self.dropped
                .push((canvas_id.to_owned(), x, y, payload.data));
            true
        }
    }

    #[test]
    fn canvas_dnd_begins_drag_validates_target_and_delivers_drop() {
        let state_context = StateContext::default();
        let view_state = state_context.view_state_store();
        let mut app = AmeApplication::new(
            CanvasDndTestApp {
                dropped: Vec::new(),
            },
            state_context,
            view_state,
        );
        let built = app.app.view().build().expect("view builds");
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                Viewport {
                    width: 400,
                    height: 200,
                },
                &mut app.view_state,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("canvas draws");

        let bounds = app.widgets.canvas_bounds("arrange").expect("arrange slot");
        let px = f64::from(bounds.x) + 25.0;
        let py = f64::from(bounds.y) + 15.0;

        let payload = app
            .try_begin_canvas_drag(px, py)
            .expect("canvas starts typed drag");
        assert_eq!(payload.data, "clip-42");

        let rejected = TypedPayload::text("wrong", WindowId(2));
        assert!(!app.accepts_canvas_drop_at(px, py, &rejected));
        assert!(!app.try_drop_on_canvas(px, py, rejected));

        assert!(app.accepts_canvas_drop_at(px, py, &payload));
        assert!(app.try_drop_on_canvas(px, py, payload));
        assert_eq!(
            app.app.dropped,
            vec![("arrange".to_owned(), 25.0, 15.0, "clip-42".to_owned())]
        );
    }

    #[test]
    fn canvas_dnd_respects_the_canvas_paint_transform() {
        let state_context = StateContext::default();
        let view_state = state_context.view_state_store();
        let mut app = AmeApplication::new(
            CanvasDndTestApp {
                dropped: Vec::new(),
            },
            state_context,
            view_state,
        );
        let built = app.app.view().build().expect("view builds");
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &built.tree,
                Viewport {
                    width: 400,
                    height: 200,
                },
                &mut app.view_state,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("canvas draws");

        let bounds = app.widgets.canvas_bounds("arrange").expect("arrange slot");
        app.widgets.canvas_paint_transforms.clear();
        app.widgets
            .canvas_paint_transforms
            .push(vello::kurbo::Affine::translate((100.0, 50.0)));
        let px = f64::from(bounds.x) + 100.0 + 25.0;
        let py = f64::from(bounds.y) + 50.0 + 15.0;

        let payload = app
            .try_begin_canvas_drag(px, py)
            .expect("canvas starts typed drag");
        assert_eq!(payload.data, "clip-42");
        assert!(app.accepts_canvas_drop_at(px, py, &payload));
        assert!(app.try_drop_on_canvas(px, py, payload));
        assert_eq!(
            app.app.dropped,
            vec![("arrange".to_owned(), 25.0, 15.0, "clip-42".to_owned())],
            "canvas DnD coordinates must be inverse-mapped through the canvas paint transform"
        );
    }
}
