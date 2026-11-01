use std::collections::HashMap;

use crate::event::{AmeEvent, TouchPhase};

/// Derives one platform-neutral gesture from Android touch points. The first
/// touch still drives the widget pointer path until a second touch claims the
/// arena; after that, scrolling and canvas gestures cannot both consume moves.
#[cfg(target_os = "android")]
#[derive(Default)]
pub(super) struct AndroidTouchGestures {
    pub(super) points: HashMap<u64, (f64, f64)>,
    previous: Option<TouchGestureSample>,
    origin: Option<TouchGestureSample>,
    winner: Option<TouchGestureKind>,
}

#[cfg(target_os = "android")]
#[derive(Clone, Copy)]
struct TouchGestureSample {
    center_x: f64,
    center_y: f64,
    distance: f64,
    angle: f64,
}

#[cfg(target_os = "android")]
#[derive(Clone, Copy)]
enum TouchGestureKind {
    Pinch,
    Pan,
    Rotate,
}

#[cfg(target_os = "android")]
impl AndroidTouchGestures {
    pub(super) fn update(
        &mut self,
        id: u64,
        phase: winit::event::TouchPhase,
        x: f64,
        y: f64,
    ) -> Vec<AmeEvent> {
        match phase {
            winit::event::TouchPhase::Started | winit::event::TouchPhase::Moved => {
                self.points.insert(id, (x, y));
            }
            winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                self.points.remove(&id);
            }
        }

        let mut points = self
            .points
            .iter()
            .map(|(id, point)| (*id, *point))
            .collect::<Vec<_>>();
        points.sort_unstable_by_key(|(id, _)| *id);
        if points.len() < 2 {
            self.previous = None;
            self.origin = None;
            let end_phase = if phase == winit::event::TouchPhase::Cancelled {
                TouchPhase::Cancelled
            } else {
                TouchPhase::Ended
            };
            return self
                .winner
                .take()
                .map(|winner| vec![gesture_event(winner, end_phase, 0.0, 0.0, 0.0)])
                .unwrap_or_default();
        }

        let (_, (x1, y1)) = points[0];
        let (_, (x2, y2)) = points[1];
        let dx = x2 - x1;
        let dy = y2 - y1;
        let current = TouchGestureSample {
            center_x: (x1 + x2) * 0.5,
            center_y: (y1 + y2) * 0.5,
            distance: dx.hypot(dy),
            angle: dy.atan2(dx),
        };
        let previous = self.previous.replace(current);
        let origin = *self.origin.get_or_insert(current);
        let Some(previous) = previous else {
            return Vec::new();
        };
        if !current.distance.is_finite()
            || !previous.distance.is_finite()
            || !origin.distance.is_finite()
            || current.distance <= f64::EPSILON
            || previous.distance <= f64::EPSILON
            || origin.distance <= f64::EPSILON
        {
            return Vec::new();
        }

        let Some(winner) = self.winner else {
            let pan_x = current.center_x - origin.center_x;
            let pan_y = current.center_y - origin.center_y;
            let pinch = current.distance / origin.distance - 1.0;
            let rotation = normalized_angle(current.angle - origin.angle).to_degrees();
            // Pan wins exact ties so a diagonal two-finger scroll does not
            // accidentally zoom or rotate when the motions are ambiguous.
            let candidates = [
                (TouchGestureKind::Rotate, rotation.abs() / 3.0),
                (TouchGestureKind::Pinch, pinch.abs() / 0.025),
                (TouchGestureKind::Pan, pan_x.hypot(pan_y) / 8.0),
            ];
            let Some((winner, strength)) = candidates
                .into_iter()
                .filter(|(_, strength)| strength.is_finite())
                .max_by(|left, right| left.1.total_cmp(&right.1))
            else {
                return Vec::new();
            };
            if strength < 1.0 {
                return Vec::new();
            }
            self.winner = Some(winner);
            // Preserve the movement accumulated while the recognizer waited
            // for a clear winner instead of making the gesture jump on claim.
            let (delta, delta_x, delta_y) = match winner {
                TouchGestureKind::Pinch => (pinch, 0.0, 0.0),
                TouchGestureKind::Pan => (0.0, pan_x, pan_y),
                TouchGestureKind::Rotate => (rotation, 0.0, 0.0),
            };
            return vec![
                gesture_event(winner, TouchPhase::Started, 0.0, 0.0, 0.0),
                gesture_event(winner, TouchPhase::Moved, delta, delta_x, delta_y),
            ];
        };

        let pinch = current.distance / previous.distance - 1.0;
        let pan_x = current.center_x - previous.center_x;
        let pan_y = current.center_y - previous.center_y;
        let rotation = normalized_angle(current.angle - previous.angle).to_degrees();
        let (delta, delta_x, delta_y) = match winner {
            TouchGestureKind::Pinch => (pinch, 0.0, 0.0),
            TouchGestureKind::Pan => (0.0, pan_x, pan_y),
            TouchGestureKind::Rotate => (rotation, 0.0, 0.0),
        };
        if !delta.is_finite() || !delta_x.is_finite() || !delta_y.is_finite() {
            return Vec::new();
        }
        if delta == 0.0 && delta_x == 0.0 && delta_y == 0.0 {
            return Vec::new();
        }
        vec![gesture_event(
            winner,
            TouchPhase::Moved,
            delta,
            delta_x,
            delta_y,
        )]
    }

    pub(super) fn clear(&mut self) -> Option<AmeEvent> {
        let cancelled = self
            .winner
            .take()
            .map(|winner| gesture_event(winner, TouchPhase::Cancelled, 0.0, 0.0, 0.0));
        self.previous = None;
        self.origin = None;
        self.points.clear();
        cancelled
    }
}

#[cfg(target_os = "android")]
fn normalized_angle(mut radians: f64) -> f64 {
    if radians > std::f64::consts::PI {
        radians -= std::f64::consts::TAU;
    } else if radians < -std::f64::consts::PI {
        radians += std::f64::consts::TAU;
    }
    radians
}

#[cfg(target_os = "android")]
fn gesture_event(
    kind: TouchGestureKind,
    phase: TouchPhase,
    delta: f64,
    delta_x: f64,
    delta_y: f64,
) -> AmeEvent {
    match kind {
        TouchGestureKind::Pinch => AmeEvent::Pinch { delta, phase },
        TouchGestureKind::Pan => AmeEvent::Pan {
            delta_x,
            delta_y,
            phase,
        },
        TouchGestureKind::Rotate => AmeEvent::Rotate {
            delta_degrees: delta as f32,
            phase,
        },
    }
}
