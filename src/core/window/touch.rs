/// Derives platform-neutral two-finger gestures from Android touch points.
/// The first touch still drives the existing widget pointer path; these events
/// are an additional app-level stream for canvases and other custom surfaces.
#[cfg(target_os = "android")]
use crate::event::AmeEvent;

#[cfg(target_os = "android")]
#[derive(Default)]
pub(crate) struct AndroidTouchGestures {
    pub(crate) points: std::collections::BTreeMap<u64, (f64, f64)>,
    pub(crate) previous: Option<TouchGestureSample>,
}

#[cfg(target_os = "android")]
#[derive(Clone, Copy)]
pub(crate) struct TouchGestureSample {
    pub(crate) center_x: f64,
    pub(crate) center_y: f64,
    pub(crate) distance: f64,
    pub(crate) angle: f64,
}

#[cfg(target_os = "android")]
impl AndroidTouchGestures {
    pub(crate) fn update(
        &mut self,
        id: u64,
        phase: winit::event::TouchPhase,
        x: f64,
        y: f64,
    ) -> Vec<AmeEvent> {
        let gesture_was_active = self.previous.is_some();
        match phase {
            winit::event::TouchPhase::Started | winit::event::TouchPhase::Moved => {
                self.points.insert(id, (x, y));
            }
            winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                self.points.remove(&id);
            }
        }

        let mut points = self.points.values().copied();
        let Some((x1, y1)) = points.next() else {
            self.previous = None;
            return if gesture_was_active {
                Self::phase_events(match phase {
                    winit::event::TouchPhase::Cancelled => crate::event::TouchPhase::Cancelled,
                    _ => crate::event::TouchPhase::Ended,
                })
            } else {
                Vec::new()
            };
        };
        let Some((x2, y2)) = points.next() else {
            self.previous = None;
            return if gesture_was_active {
                Self::phase_events(match phase {
                    winit::event::TouchPhase::Cancelled => crate::event::TouchPhase::Cancelled,
                    _ => crate::event::TouchPhase::Ended,
                })
            } else {
                Vec::new()
            };
        };

        let dx = x2 - x1;
        let dy = y2 - y1;
        let current = TouchGestureSample {
            center_x: (x1 + x2) * 0.5,
            center_y: (y1 + y2) * 0.5,
            distance: dx.hypot(dy),
            angle: dy.atan2(dx),
        };
        let previous = self.previous.replace(current);
        let Some(previous) = previous else {
            return Self::phase_events(crate::event::TouchPhase::Started);
        };
        if previous.distance <= f64::EPSILON {
            return Vec::new();
        };
        if !current.distance.is_finite() || current.distance <= f64::EPSILON {
            return Vec::new();
        }

        let mut events = Vec::with_capacity(3);
        let pinch_delta = (current.distance / previous.distance) - 1.0;
        if pinch_delta.is_finite() && pinch_delta.abs() > f64::EPSILON {
            events.push(AmeEvent::Pinch {
                delta: pinch_delta,
                phase: crate::event::TouchPhase::Moved,
            });
        }
        let pan_x = current.center_x - previous.center_x;
        let pan_y = current.center_y - previous.center_y;
        if pan_x.is_finite() && pan_y.is_finite() && (pan_x != 0.0 || pan_y != 0.0) {
            events.push(AmeEvent::Pan {
                delta_x: pan_x,
                delta_y: pan_y,
                phase: crate::event::TouchPhase::Moved,
            });
        }
        let mut rotation = (current.angle - previous.angle).to_degrees();
        if rotation > 180.0 {
            rotation -= 360.0;
        } else if rotation < -180.0 {
            rotation += 360.0;
        }
        if rotation.is_finite() && rotation != 0.0 {
            events.push(AmeEvent::Rotate {
                delta_degrees: rotation as f32,
                phase: crate::event::TouchPhase::Moved,
            });
        }
        events
    }

    pub(crate) fn phase_events(phase: crate::event::TouchPhase) -> Vec<AmeEvent> {
        vec![
            AmeEvent::Pinch { delta: 0.0, phase },
            AmeEvent::Pan {
                delta_x: 0.0,
                delta_y: 0.0,
                phase,
            },
            AmeEvent::Rotate {
                delta_degrees: 0.0,
                phase,
            },
        ]
    }

    pub(crate) fn clear(&mut self) -> bool {
        let was_active = self.previous.take().is_some();
        self.points.clear();
        was_active
    }
}
