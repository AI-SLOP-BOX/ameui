use super::*;

impl<A: App> AmeApplication<A> {
    pub(crate) fn handle_focus_and_gesture_event(&mut self, event: &AmeEvent) {
        match event {
            AmeEvent::Focused(false) => {
                // REQ-461: losing window focus invalidates any half-entered
                // two-stroke sequence, just like a timeout or scope change.
                self.key_sequences.reset();
                self.shortcut_sequences.reset();
                self.handle_focus_lost();
            }
            AmeEvent::Focused(true) => {
                // Modal-style apps (command palette) opt in to focusing the
                // search field on summon so winit opens the XIM/IME connection.
                if self.app.autofocus_first_field()
                    && self.widgets.focused_text_field_id().is_none()
                {
                    self.widgets.focus_first_editable_field();
                }
                if let Some(window) = self.window.clone() {
                    self.sync_ime_cursor_area(&window);
                    window.request_redraw();
                }
            }
            event @ (AmeEvent::Pinch { .. } | AmeEvent::Pan { .. } | AmeEvent::Rotate { .. }) => {
                let pre_dispatched = std::mem::take(&mut self.canvases_pre_dispatched_gesture);
                if !pre_dispatched && self.dispatch_canvas_gesture(event) {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return;
                }
                let position = self.logical_pointer_position();
                let consumed = position.is_some_and(|(x, y)| {
                    let Some(surface) = self.widgets.gesture_surface_at(x, y) else {
                        return false;
                    };
                    let mut delivered = false;
                    match event {
                        AmeEvent::Pinch { delta, .. } => {
                            if let Some(binding) = &surface.pinch_binding {
                                self.app.on_event(&AmeEvent::ActionInvoked {
                                    target: surface.id,
                                    action_id: format!(
                                        "{}{binding}",
                                        crate::lang::ACCUMULATE_BINDING_ACTION_PREFIX
                                    ),
                                    value: Some(crate::event::ActionValue::Number(*delta)),
                                });
                                delivered = true;
                            }
                        }
                        AmeEvent::Pan {
                            delta_x, delta_y, ..
                        } => {
                            for (binding, delta) in [
                                (&surface.pan_x_binding, *delta_x),
                                (&surface.pan_y_binding, *delta_y),
                            ] {
                                if let Some(binding) = binding {
                                    self.app.on_event(&AmeEvent::ActionInvoked {
                                        target: surface.id,
                                        action_id: format!(
                                            "{}{binding}",
                                            crate::lang::ACCUMULATE_BINDING_ACTION_PREFIX
                                        ),
                                        value: Some(crate::event::ActionValue::Number(delta)),
                                    });
                                    delivered = true;
                                }
                            }
                        }
                        _ => {}
                    }
                    delivered
                });
                if consumed {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                } else {
                    self.deliver_unconsumed_gesture(event);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod gesture_dispatch_tests {
    use super::*;
    use crate::app::CanvasGestureEvent;
    use crate::event::TouchPhase;
    use crate::view::{View, ViewTree};

    struct CanvasGestureTestApp {
        consume_canvas: bool,
        canvas_calls: usize,
        app_events: Vec<AmeEvent>,
        tree: ViewTree,
    }

    impl App for CanvasGestureTestApp {
        fn on_event(&mut self, event: &AmeEvent) {
            self.app_events.push(event.clone());
        }

        fn on_canvas_gesture(&mut self, _canvas_id: &str, _event: CanvasGestureEvent) -> bool {
            self.canvas_calls += 1;
            self.consume_canvas
        }

        fn shared_view_tree(&mut self) -> Option<ViewTree> {
            Some(self.tree.clone())
        }
    }

    fn make_gesture_app(consume_canvas: bool) -> AmeApplication<CanvasGestureTestApp> {
        let tree = View::Frame {
            width: Some(300),
            height: Some(200),
            animation: None,
            child: Box::new(View::Canvas("plot".to_owned())),
        }
        .build()
        .expect("canvas tree builds")
        .tree;
        let context = StateContext::default();
        let view_state = context.view_state_store();
        let mut app = AmeApplication::new(
            CanvasGestureTestApp {
                consume_canvas,
                canvas_calls: 0,
                app_events: Vec::new(),
                tree: tree.clone(),
            },
            context,
            view_state,
        );
        app.widgets
            .draw(
                &mut vello::Scene::new(),
                &tree,
                Viewport {
                    width: 300,
                    height: 200,
                },
                &mut app.view_state,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("draws canvas");
        app.last_view_tree = Some(std::sync::Arc::new(tree));
        app.pointer_position = Some((100.0, 100.0));
        app
    }

    #[test]
    fn consumed_canvas_gesture_does_not_fall_through_to_app() {
        let mut app = make_gesture_app(true);
        let gesture = AmeEvent::Pinch {
            delta: 0.25,
            phase: TouchPhase::Moved,
        };
        app.handle_focus_and_gesture_event(&gesture);
        assert_eq!(app.app.canvas_calls, 1);
        assert!(app.app.app_events.is_empty());
    }

    #[test]
    fn declined_canvas_gesture_falls_through_to_app_once() {
        let mut app = make_gesture_app(false);
        let gesture = AmeEvent::Pinch {
            delta: 0.25,
            phase: TouchPhase::Moved,
        };
        app.handle_focus_and_gesture_event(&gesture);
        assert_eq!(app.app.canvas_calls, 1);
        assert_eq!(app.app.app_events.len(), 1);
        assert!(matches!(app.app.app_events[0], AmeEvent::Pinch { .. }));
    }
}
