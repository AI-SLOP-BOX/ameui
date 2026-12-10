use super::*;

impl<A: App> AmeApplication<A> {
    pub(super) fn handle_focus_and_gesture_event(&mut self, event: &AmeEvent) {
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
