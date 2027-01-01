//! Unified multi-gesture recognizer for a single interactive surface.
//!
//! Arbitrates tap, opt-in double-tap, long-press (with movement-slop
//! cancellation), and axis-locked horizontal/vertical drag (with optional
//! start-region guard and cancel rollback). Zero OS timers: hosts feed pointer
//! events and monotonic timestamps (`now_ms`) into `tick`.

/// Axis chosen once pointer movement exceeds the drag slop threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GestureAxis {
    Horizontal,
    Vertical,
}

/// Optional start-region guard applied to pointer-down coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StartRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl StartRegion {
    #[must_use]
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height
    }
}

/// Configuration for [`MultiGestureRecognizer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MultiGestureConfig {
    /// Movement threshold (in logical pixels) before a press cancels long-press
    /// or locks into a drag axis.
    pub drag_slop_px: f32,
    /// Hold duration required to trigger long-press.
    pub long_press_ms: u64,
    /// Disambiguation window for double-tap. `0` disables double-tap so single
    /// taps fire immediately with zero latency.
    pub double_tap_window_ms: u64,
    /// Optional start region allowing vertical swipe/dismiss (e.g. top half).
    pub vertical_start_region: Option<StartRegion>,
    /// Optional start region allowing horizontal scrub/swipe.
    pub horizontal_start_region: Option<StartRegion>,
}

impl Default for MultiGestureConfig {
    fn default() -> Self {
        Self {
            drag_slop_px: 8.0,
            long_press_ms: 450,
            double_tap_window_ms: 0,
            vertical_start_region: None,
            horizontal_start_region: None,
        }
    }
}

/// Emitted gesture events.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MultiGestureEvent {
    Tap { x: f32, y: f32 },
    DoubleTap { x: f32, y: f32 },
    LongPressStart { x: f32, y: f32 },
    LongPressEnd { x: f32, y: f32 },
    DragStart { axis: GestureAxis, x: f32, y: f32 },
    DragUpdate { axis: GestureAxis, dx: f32, dy: f32 },
    DragEnd { axis: GestureAxis, dx: f32, dy: f32 },
    DragCancel { axis: GestureAxis },
}

/// Maps a horizontal drag delta over a surface width to a time scrub delta.
///
/// Returns `0.0` if `surface_width` is non-positive or non-finite.
#[must_use]
pub fn normalized_scrub_delta(dx: f32, surface_width: f32, duration_secs: f32) -> f32 {
    if !dx.is_finite()
        || !surface_width.is_finite()
        || !duration_secs.is_finite()
        || surface_width <= 0.0
    {
        return 0.0;
    }
    (dx / surface_width) * duration_secs
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ActiveState {
    Idle,
    Pressed {
        start_x: f32,
        start_y: f32,
        last_x: f32,
        last_y: f32,
        down_ms: u64,
    },
    LongPressing {
        x: f32,
        y: f32,
    },
    Dragging {
        axis: GestureAxis,
        start_x: f32,
        start_y: f32,
        last_x: f32,
        last_y: f32,
    },
    /// Movement exceeded slop, but the attempted axis was disallowed by its
    /// start-region predicate; ignore movement until pointer up/cancel.
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PendingTap {
    x: f32,
    y: f32,
    up_ms: u64,
}

/// Pure multi-gesture arbitration state machine.
#[derive(Debug, Clone, PartialEq)]
pub struct MultiGestureRecognizer {
    config: MultiGestureConfig,
    state: ActiveState,
    pending_tap: Option<PendingTap>,
}

impl Default for MultiGestureRecognizer {
    fn default() -> Self {
        Self::new(MultiGestureConfig::default())
    }
}

impl MultiGestureRecognizer {
    #[must_use]
    pub fn new(config: MultiGestureConfig) -> Self {
        Self {
            config,
            state: ActiveState::Idle,
            pending_tap: None,
        }
    }

    #[must_use]
    pub fn config(&self) -> MultiGestureConfig {
        self.config
    }

    pub fn pointer_down(&mut self, x: f32, y: f32, now_ms: u64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if !matches!(self.state, ActiveState::Idle | ActiveState::Rejected) {
            return;
        }
        self.state = ActiveState::Pressed {
            start_x: x,
            start_y: y,
            last_x: x,
            last_y: y,
            down_ms: now_ms,
        };
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) -> Option<MultiGestureEvent> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        match self.state {
            ActiveState::Idle | ActiveState::Rejected | ActiveState::LongPressing { .. } => None,
            ActiveState::Pressed {
                start_x, start_y, ..
            } => {
                let dx = x - start_x;
                let dy = y - start_y;
                if dx.hypot(dy) < self.config.drag_slop_px {
                    self.state = ActiveState::Pressed {
                        start_x,
                        start_y,
                        last_x: x,
                        last_y: y,
                        down_ms: match self.state {
                            ActiveState::Pressed { down_ms, .. } => down_ms,
                            _ => 0,
                        },
                    };
                    return None;
                }
                let axis = if dx.abs() >= dy.abs() {
                    GestureAxis::Horizontal
                } else {
                    GestureAxis::Vertical
                };
                let region = match axis {
                    GestureAxis::Horizontal => self.config.horizontal_start_region,
                    GestureAxis::Vertical => self.config.vertical_start_region,
                };
                if let Some(r) = region
                    && !r.contains(start_x, start_y)
                {
                    self.pending_tap = None;
                    self.state = ActiveState::Rejected;
                    return None;
                }
                self.state = ActiveState::Dragging {
                    axis,
                    start_x,
                    start_y,
                    last_x: x,
                    last_y: y,
                };
                Some(MultiGestureEvent::DragStart {
                    axis,
                    x: start_x,
                    y: start_y,
                })
            }
            ActiveState::Dragging {
                axis,
                start_x,
                start_y,
                ..
            } => {
                self.state = ActiveState::Dragging {
                    axis,
                    start_x,
                    start_y,
                    last_x: x,
                    last_y: y,
                };
                let (dx, dy) = match axis {
                    GestureAxis::Horizontal => (x - start_x, 0.0),
                    GestureAxis::Vertical => (0.0, y - start_y),
                };
                Some(MultiGestureEvent::DragUpdate { axis, dx, dy })
            }
        }
    }

    pub fn pointer_up(&mut self, x: f32, y: f32, now_ms: u64) -> Option<MultiGestureEvent> {
        if !x.is_finite() || !y.is_finite() {
            return self.cancel();
        }
        let prev = self.state;
        self.state = ActiveState::Idle;
        match prev {
            ActiveState::Idle | ActiveState::Rejected => None,
            ActiveState::LongPressing { x: lx, y: ly } => {
                Some(MultiGestureEvent::LongPressEnd { x: lx, y: ly })
            }
            ActiveState::Dragging {
                axis,
                start_x,
                start_y,
                ..
            } => {
                let (dx, dy) = match axis {
                    GestureAxis::Horizontal => (x - start_x, 0.0),
                    GestureAxis::Vertical => (0.0, y - start_y),
                };
                Some(MultiGestureEvent::DragEnd { axis, dx, dy })
            }
            ActiveState::Pressed {
                start_x, start_y, ..
            } => {
                if (x - start_x).hypot(y - start_y) >= self.config.drag_slop_px {
                    self.pending_tap = None;
                    return None;
                }
                if self.config.double_tap_window_ms == 0 {
                    self.pending_tap = None;
                    return Some(MultiGestureEvent::Tap { x, y });
                }
                if let Some(first) = self.pending_tap {
                    if now_ms.saturating_sub(first.up_ms) <= self.config.double_tap_window_ms
                        && (x - first.x).hypot(y - first.y) <= self.config.drag_slop_px
                    {
                        self.pending_tap = None;
                        return Some(MultiGestureEvent::DoubleTap { x, y });
                    }
                    self.pending_tap = Some(PendingTap {
                        x,
                        y,
                        up_ms: now_ms,
                    });
                    return Some(MultiGestureEvent::Tap {
                        x: first.x,
                        y: first.y,
                    });
                }
                self.pending_tap = Some(PendingTap {
                    x,
                    y,
                    up_ms: now_ms,
                });
                None
            }
        }
    }

    /// Advances timers for long-press activation and delayed single-tap flush.
    pub fn tick(&mut self, now_ms: u64) -> Option<MultiGestureEvent> {
        if let ActiveState::Pressed {
            last_x,
            last_y,
            down_ms,
            ..
        } = self.state
            && now_ms.saturating_sub(down_ms) >= self.config.long_press_ms
        {
            self.pending_tap = None;
            self.state = ActiveState::LongPressing {
                x: last_x,
                y: last_y,
            };
            return Some(MultiGestureEvent::LongPressStart {
                x: last_x,
                y: last_y,
            });
        }
        if let Some(first) = self.pending_tap
            && now_ms.saturating_sub(first.up_ms) > self.config.double_tap_window_ms
        {
            self.pending_tap = None;
            return Some(MultiGestureEvent::Tap {
                x: first.x,
                y: first.y,
            });
        }
        None
    }

    /// Cancels any active gesture cleanly, emitting rollback events if needed.
    pub fn cancel(&mut self) -> Option<MultiGestureEvent> {
        let prev = self.state;
        self.state = ActiveState::Idle;
        self.pending_tap = None;
        match prev {
            ActiveState::Dragging { axis, .. } => Some(MultiGestureEvent::DragCancel { axis }),
            ActiveState::LongPressing { x, y } => Some(MultiGestureEvent::LongPressEnd { x, y }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_window_emits_single_tap_immediately() {
        let mut r = MultiGestureRecognizer::default();
        r.pointer_down(10.0, 20.0, 0);
        assert_eq!(
            r.pointer_up(10.0, 20.0, 50),
            Some(MultiGestureEvent::Tap { x: 10.0, y: 20.0 })
        );
    }

    #[test]
    fn double_tap_disambiguates_from_delayed_single_tap() {
        let mut r = MultiGestureRecognizer::new(MultiGestureConfig {
            double_tap_window_ms: 250,
            ..Default::default()
        });
        r.pointer_down(5.0, 5.0, 0);
        assert_eq!(r.pointer_up(5.0, 5.0, 40), None);
        assert_eq!(r.tick(200), None);
        r.pointer_down(6.0, 5.0, 180);
        assert_eq!(
            r.pointer_up(6.0, 5.0, 210),
            Some(MultiGestureEvent::DoubleTap { x: 6.0, y: 5.0 })
        );

        r.pointer_down(1.0, 2.0, 1_000);
        assert_eq!(r.pointer_up(1.0, 2.0, 1_030), None);
        assert_eq!(
            r.tick(1_281),
            Some(MultiGestureEvent::Tap { x: 1.0, y: 2.0 })
        );
    }

    #[test]
    fn vertical_start_region_guards_bottom_controls_and_cancel_rolls_back() {
        let mut r = MultiGestureRecognizer::new(MultiGestureConfig {
            vertical_start_region: Some(StartRegion {
                x: 0.0,
                y: 0.0,
                width: 400.0,
                height: 200.0,
            }),
            ..Default::default()
        });

        r.pointer_down(100.0, 300.0, 0);
        assert_eq!(r.pointer_move(100.0, 340.0), None);
        assert_eq!(r.pointer_up(100.0, 340.0, 100), None);

        r.pointer_down(100.0, 100.0, 200);
        assert_eq!(
            r.pointer_move(102.0, 130.0),
            Some(MultiGestureEvent::DragStart {
                axis: GestureAxis::Vertical,
                x: 100.0,
                y: 100.0,
            })
        );
        assert_eq!(
            r.pointer_move(150.0, 160.0),
            Some(MultiGestureEvent::DragUpdate {
                axis: GestureAxis::Vertical,
                dx: 0.0,
                dy: 60.0,
            })
        );
        assert_eq!(
            r.cancel(),
            Some(MultiGestureEvent::DragCancel {
                axis: GestureAxis::Vertical,
            })
        );
    }

    #[test]
    fn long_press_and_scrub_helper() {
        let mut r = MultiGestureRecognizer::default();
        r.pointer_down(12.0, 24.0, 100);
        assert_eq!(r.tick(549), None);
        assert_eq!(
            r.tick(550),
            Some(MultiGestureEvent::LongPressStart { x: 12.0, y: 24.0 })
        );
        assert_eq!(
            r.pointer_up(12.0, 24.0, 700),
            Some(MultiGestureEvent::LongPressEnd { x: 12.0, y: 24.0 })
        );

        assert!((normalized_scrub_delta(100.0, 400.0, 120.0) - 30.0).abs() < 1e-4);
        assert_eq!(normalized_scrub_delta(50.0, 0.0, 120.0), 0.0);
    }

    #[test]
    fn expired_pending_tap_flushes_when_second_press_spans_deadline() {
        let mut r = MultiGestureRecognizer::new(MultiGestureConfig {
            double_tap_window_ms: 250,
            ..Default::default()
        });
        r.pointer_down(5.0, 5.0, 0);
        assert_eq!(r.pointer_up(5.0, 5.0, 10), None);
        r.pointer_down(6.0, 5.0, 100);
        let mut events = Vec::new();
        if let Some(e) = r.tick(261) {
            events.push(e);
        }
        if let Some(e) = r.pointer_up(6.0, 5.0, 300) {
            events.push(e);
        }
        if let Some(e) = r.tick(551) {
            events.push(e);
        }
        assert_eq!(
            events,
            vec![
                MultiGestureEvent::Tap { x: 5.0, y: 5.0 },
                MultiGestureEvent::Tap { x: 6.0, y: 5.0 },
            ]
        );
    }

    #[test]
    fn non_finite_down_is_ignored_and_non_finite_up_cancels_active_gesture() {
        let mut r = MultiGestureRecognizer::default();
        r.pointer_down(f32::NAN, 10.0, 0);
        assert_eq!(r.tick(1_000), None);
        assert_eq!(r.pointer_up(f32::NAN, 10.0, 1_001), None);

        r.pointer_down(0.0, 0.0, 2_000);
        assert_eq!(
            r.pointer_move(20.0, 0.0),
            Some(MultiGestureEvent::DragStart {
                axis: GestureAxis::Horizontal,
                x: 0.0,
                y: 0.0,
            })
        );
        assert_eq!(
            r.pointer_up(f32::INFINITY, 0.0, 2_100),
            Some(MultiGestureEvent::DragCancel {
                axis: GestureAxis::Horizontal,
            })
        );
        assert_eq!(r.pointer_up(20.0, 0.0, 2_200), None);
    }

    #[test]
    fn expired_pending_tap_flushes_on_late_pointer_up_without_tick() {
        let mut r = MultiGestureRecognizer::new(MultiGestureConfig {
            double_tap_window_ms: 250,
            ..Default::default()
        });
        r.pointer_down(5.0, 5.0, 0);
        assert_eq!(r.pointer_up(5.0, 5.0, 10), None);
        r.pointer_down(6.0, 5.0, 100);
        assert_eq!(
            r.pointer_up(6.0, 5.0, 300),
            Some(MultiGestureEvent::Tap { x: 5.0, y: 5.0 })
        );
        assert_eq!(r.tick(551), Some(MultiGestureEvent::Tap { x: 6.0, y: 5.0 }));
        assert_eq!(r.tick(800), None);
    }
}

#[cfg(test)]
mod displacement_tests {
    use super::*;

    #[test]
    fn rejects_far_release_and_far_double_tap() {
        let mut r = MultiGestureRecognizer::default();
        r.pointer_down(0.0, 0.0, 0);
        assert!(!matches!(
            r.pointer_up(100.0, 0.0, 100),
            Some(MultiGestureEvent::Tap { .. })
        ));

        let mut r2 = MultiGestureRecognizer::new(MultiGestureConfig {
            double_tap_window_ms: 250,
            ..Default::default()
        });
        r2.pointer_down(0.0, 0.0, 0);
        assert_eq!(r2.pointer_up(0.0, 0.0, 10), None);
        r2.pointer_down(100.0, 0.0, 50);
        assert!(!matches!(
            r2.pointer_up(100.0, 0.0, 60),
            Some(MultiGestureEvent::DoubleTap { .. })
        ));
    }
}

#[cfg(test)]
mod pending_tap_drag_tests {
    use super::*;

    #[test]
    fn expired_pending_tap_survives_later_drag_start_until_tick() {
        let mut r = MultiGestureRecognizer::new(MultiGestureConfig {
            double_tap_window_ms: 250,
            ..Default::default()
        });
        r.pointer_down(0.0, 0.0, 0);
        assert_eq!(r.pointer_up(0.0, 0.0, 10), None);
        r.pointer_down(50.0, 50.0, 300);
        let drag = r.pointer_move(80.0, 50.0);
        assert!(matches!(drag, Some(MultiGestureEvent::DragStart { .. })));
        let _ = r.pointer_up(80.0, 50.0, 320);
        assert!(matches!(
            r.tick(320),
            Some(MultiGestureEvent::Tap { x: 0.0, y: 0.0 })
        ));
    }
}
