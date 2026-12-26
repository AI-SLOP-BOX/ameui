/// Derives platform-neutral two-finger gestures from multi-touch points.
/// The first touch still drives the existing widget pointer path; these events
/// are an additional app-level stream for canvases and other custom surfaces.
use crate::event::AmeEvent;

#[cfg_attr(
    not(any(target_os = "android", target_os = "ios", test)),
    allow(dead_code)
)]
#[derive(Default)]
pub(crate) struct TwoFingerTouchGestures {
    pub(crate) points: std::collections::BTreeMap<u64, (f64, f64)>,
    pub(crate) previous: Option<TouchGestureSample>,
}

#[allow(dead_code)]
pub(crate) type AndroidTouchGestures = TwoFingerTouchGestures;

#[cfg_attr(
    not(any(target_os = "android", target_os = "ios", test)),
    allow(dead_code)
)]
#[derive(Clone, Copy)]
pub(crate) struct TouchGestureSample {
    pub(crate) ids: (u64, u64),
    pub(crate) center_x: f64,
    pub(crate) center_y: f64,
    pub(crate) distance: f64,
    pub(crate) angle: f64,
}

#[cfg_attr(
    not(any(target_os = "android", target_os = "ios", test)),
    allow(dead_code)
)]
impl TwoFingerTouchGestures {
    pub(crate) fn update(
        &mut self,
        id: u64,
        phase: winit::event::TouchPhase,
        x: f64,
        y: f64,
    ) -> Vec<AmeEvent> {
        let gesture_was_active = self.previous.is_some();
        match phase {
            winit::event::TouchPhase::Started => {
                self.points.insert(id, (x, y));
            }
            winit::event::TouchPhase::Moved => {
                if let Some(point) = self.points.get_mut(&id) {
                    *point = (x, y);
                } else {
                    return Vec::new();
                }
            }
            winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                self.points.remove(&id);
            }
        }

        let (id1, x1, y1, id2, x2, y2) = if let Some((prev_a, prev_b)) =
            self.previous.map(|p| p.ids)
            && let (Some(&(ax, ay)), Some(&(bx, by))) =
                (self.points.get(&prev_a), self.points.get(&prev_b))
        {
            (prev_a, ax, ay, prev_b, bx, by)
        } else {
            let mut points = self.points.iter().map(|(&pid, &(px, py))| (pid, px, py));
            let Some((id1, x1, y1)) = points.next() else {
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
            let Some((id2, x2, y2)) = points.next() else {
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
            (id1, x1, y1, id2, x2, y2)
        };

        let dx = x2 - x1;
        let dy = y2 - y1;
        let current = TouchGestureSample {
            ids: (id1, id2),
            center_x: (x1 + x2) * 0.5,
            center_y: (y1 + y2) * 0.5,
            distance: dx.hypot(dy),
            angle: dy.atan2(dx),
        };
        let previous = self.previous.replace(current);
        let Some(previous) = previous else {
            return Self::phase_events(crate::event::TouchPhase::Started);
        };
        if previous.ids != current.ids {
            // Pair changed (e.g. participating finger lifted while a third
            // remained). Reseed the baseline without emitting phantom deltas.
            return Vec::new();
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::TouchPhase as AmeTouchPhase;
    use winit::event::TouchPhase as WinitTouchPhase;

    #[test]
    fn single_finger_does_not_emit_two_finger_gestures() {
        let mut tracker = TwoFingerTouchGestures::default();
        assert!(
            tracker
                .update(1, WinitTouchPhase::Started, 10.0, 20.0)
                .is_empty()
        );
        assert!(
            tracker
                .update(1, WinitTouchPhase::Moved, 30.0, 40.0)
                .is_empty()
        );
        assert!(
            tracker
                .update(1, WinitTouchPhase::Ended, 30.0, 40.0)
                .is_empty()
        );
    }

    #[test]
    fn two_finger_pinch_pan_rotate_and_end_transitions() {
        let mut tracker = TwoFingerTouchGestures::default();
        assert!(
            tracker
                .update(1, WinitTouchPhase::Started, 0.0, 0.0)
                .is_empty()
        );

        let started = tracker.update(2, WinitTouchPhase::Started, 100.0, 0.0);
        assert_eq!(started.len(), 3);
        assert!(matches!(
            started[0],
            AmeEvent::Pinch {
                phase: AmeTouchPhase::Started,
                ..
            }
        ));
        assert!(matches!(
            started[1],
            AmeEvent::Pan {
                phase: AmeTouchPhase::Started,
                ..
            }
        ));
        assert!(matches!(
            started[2],
            AmeEvent::Rotate {
                phase: AmeTouchPhase::Started,
                ..
            }
        ));

        // Spread finger 2 from (100, 0) to (200, 0): distance 100 -> 200 (+100% pinch), center (50, 0) -> (100, 0) (+50 pan x)
        let moved = tracker.update(2, WinitTouchPhase::Moved, 200.0, 0.0);
        assert!(moved.iter().any(|e| matches!(e, AmeEvent::Pinch { delta, phase: AmeTouchPhase::Moved } if (*delta - 1.0).abs() < 1e-6)));
        assert!(moved.iter().any(|e| matches!(e, AmeEvent::Pan { delta_x, delta_y, phase: AmeTouchPhase::Moved } if (*delta_x - 50.0).abs() < 1e-6 && delta_y.abs() < 1e-6)));

        // Rotate finger 2 around (0, 0) from (200, 0) to (0, 200): +90 deg
        let rotated = tracker.update(2, WinitTouchPhase::Moved, 0.0, 200.0);
        assert!(rotated.iter().any(|e| matches!(e, AmeEvent::Rotate { delta_degrees, phase: AmeTouchPhase::Moved } if (*delta_degrees - 90.0).abs() < 1e-3)));

        // Lifting finger 2 ends the two-finger gesture
        let ended = tracker.update(2, WinitTouchPhase::Ended, 0.0, 200.0);
        assert_eq!(ended.len(), 3);
        assert!(matches!(
            ended[0],
            AmeEvent::Pinch {
                phase: AmeTouchPhase::Ended,
                ..
            }
        ));
    }

    #[test]
    fn cancelling_or_clearing_active_gesture_resets_state() {
        let mut tracker = TwoFingerTouchGestures::default();
        tracker.update(1, WinitTouchPhase::Started, 0.0, 0.0);
        tracker.update(2, WinitTouchPhase::Started, 50.0, 0.0);

        let cancelled = tracker.update(2, WinitTouchPhase::Cancelled, 50.0, 0.0);
        assert_eq!(cancelled.len(), 3);
        assert!(matches!(
            cancelled[0],
            AmeEvent::Pinch {
                phase: AmeTouchPhase::Cancelled,
                ..
            }
        ));

        tracker.update(2, WinitTouchPhase::Started, 50.0, 0.0);
        assert!(tracker.clear());
        assert!(!tracker.clear());
        assert!(tracker.points.is_empty());
    }

    #[test]
    fn third_finger_and_pair_replacement_do_not_emit_phantom_deltas() {
        let mut tracker = TwoFingerTouchGestures::default();
        tracker.update(1, WinitTouchPhase::Started, 0.0, 0.0);
        tracker.update(2, WinitTouchPhase::Started, 100.0, 0.0);

        // Third finger with higher ID does not disturb active pair (1, 2).
        assert!(
            tracker
                .update(3, WinitTouchPhase::Started, 1000.0, 0.0)
                .is_empty()
        );
        // Third finger with lower ID also leaves active pair (1, 2) stable.
        assert!(
            tracker
                .update(0, WinitTouchPhase::Started, -500.0, 0.0)
                .is_empty()
        );
        // Lifting nonparticipating finger emits no movement.
        assert!(
            tracker
                .update(0, WinitTouchPhase::Ended, -500.0, 0.0)
                .is_empty()
        );
        // Lifting participating finger reseeds to (2, 3) with zero phantom delta.
        assert!(
            tracker
                .update(1, WinitTouchPhase::Ended, 0.0, 0.0)
                .is_empty()
        );
        // Same holds for Cancelled.
        tracker.update(4, WinitTouchPhase::Started, 2000.0, 0.0);
        assert!(
            tracker
                .update(2, WinitTouchPhase::Cancelled, 100.0, 0.0)
                .is_empty()
        );
        // Subsequent legitimate move uses the reseeded (3, 4) baseline (1000..2000).
        let moved = tracker.update(4, WinitTouchPhase::Moved, 3000.0, 0.0);
        assert!(moved.iter().any(|e| matches!(
            e,
            AmeEvent::Pinch { delta, phase: AmeTouchPhase::Moved } if (*delta - 1.0).abs() < 1e-6
        )));
        assert!(moved.iter().any(|e| matches!(
            e,
            AmeEvent::Pan { delta_x, delta_y, phase: AmeTouchPhase::Moved }
                if (*delta_x - 500.0).abs() < 1e-6 && delta_y.abs() < 1e-6
        )));
    }

    #[test]
    fn stale_moved_after_clear_end_or_cancel_does_not_resurrect_finger() {
        let mut tracker = TwoFingerTouchGestures::default();

        // After clear()
        tracker.update(1, WinitTouchPhase::Started, 0.0, 0.0);
        tracker.clear();
        assert!(
            tracker
                .update(1, WinitTouchPhase::Moved, 10.0, 0.0)
                .is_empty()
        );
        assert!(tracker.points.is_empty());
        assert!(
            tracker
                .update(2, WinitTouchPhase::Started, 100.0, 0.0)
                .is_empty()
        );
        assert_eq!(tracker.points.len(), 1);

        // After Ended
        tracker.update(2, WinitTouchPhase::Ended, 100.0, 0.0);
        assert!(
            tracker
                .update(2, WinitTouchPhase::Moved, 120.0, 0.0)
                .is_empty()
        );
        assert!(tracker.points.is_empty());

        // After Cancelled
        tracker.update(3, WinitTouchPhase::Started, 0.0, 0.0);
        tracker.update(3, WinitTouchPhase::Cancelled, 0.0, 0.0);
        assert!(
            tracker
                .update(3, WinitTouchPhase::Moved, 20.0, 0.0)
                .is_empty()
        );
        assert!(tracker.points.is_empty());

        // Legitimate ID reuse via Started works normally.
        assert!(
            tracker
                .update(1, WinitTouchPhase::Started, 0.0, 0.0)
                .is_empty()
        );
        let started = tracker.update(2, WinitTouchPhase::Started, 100.0, 0.0);
        assert_eq!(started.len(), 3);
        assert_eq!(tracker.points.len(), 2);
    }
}
