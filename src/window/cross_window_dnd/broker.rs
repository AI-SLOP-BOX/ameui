//! In-process cross-window DnD broker: window registration, pointer→window
//! resolution, typed accept/reject negotiation, delivery and cancellation.

use super::*;
use std::time::{Duration, Instant};

/// Maximum idle time for an active drag before the broker expires it.
pub const DRAG_TTL: Duration = Duration::from_secs(60);

/// Desktop-space rectangle of a registered window (logical pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowGeometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl WindowGeometry {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Finite, non-empty rectangle whose far edge also stays finite.
    pub fn is_valid(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
            && (self.x + self.width).is_finite()
            && (self.y + self.height).is_finite()
    }

    /// Inclusive top-left / exclusive bottom-right hit test.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x.is_finite()
            && y.is_finite()
            && self.is_valid()
            && x >= self.x
            && y >= self.y
            && x < self.x + self.width
            && y < self.y + self.height
    }
}

/// A window registered with the broker.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredWindow {
    pub id: WindowId,
    pub accepts: Vec<PayloadType>,
    pub bounds: Option<WindowGeometry>,
}

impl RegisteredWindow {
    fn drop_target(&self) -> DropTarget {
        DropTarget::new(self.id, self.accepts.iter().cloned())
    }
}

/// Error returned by broker operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrokerError {
    UnknownWindow(WindowId),
    InvalidGeometry,
    InvalidPointer,
    DragAlreadyActive,
    NoActiveDrag,
}

impl std::fmt::Display for BrokerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownWindow(id) => write!(formatter, "window {} is not registered", id.0),
            Self::InvalidGeometry => {
                formatter.write_str("window geometry must be finite and non-empty")
            }
            Self::InvalidPointer => formatter.write_str("pointer coordinates must be finite"),
            Self::DragAlreadyActive => formatter.write_str("a cross-window drag is already active"),
            Self::NoActiveDrag => formatter.write_str("no cross-window drag is active"),
        }
    }
}

impl std::error::Error for BrokerError {}

/// Result of resolving the window under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerUpdate {
    pub target: Option<WindowId>,
    pub accepted: bool,
}

/// Result of releasing a drag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropResult {
    Delivered(Delivery),
    Cancelled,
    NoActiveDrag,
}

/// Host-side broker for Ame-to-Ame cross-window drags.
#[derive(Clone, Debug, Default)]
pub struct DndBroker {
    windows: Vec<RegisteredWindow>,
    session: Option<DndSession>,
    last_update: Option<PointerUpdate>,
    last_activity: Option<Instant>,
}

impl DndBroker {
    pub fn new() -> Self {
        Self::default()
    }

    fn is_expired_at(&self, now: Instant) -> bool {
        self.session.is_some()
            && self
                .last_activity
                .is_some_and(|activity| now.saturating_duration_since(activity) >= DRAG_TTL)
    }

    fn live_session(&self) -> Option<&DndSession> {
        if self.is_expired_at(Instant::now()) {
            None
        } else {
            self.session.as_ref()
        }
    }

    /// Expires an active drag that has been idle longer than [`DRAG_TTL`].
    pub fn expire_stale_drags(&mut self) -> bool {
        self.expire_stale_drags_at(Instant::now())
    }

    /// Expires an active drag that has been idle longer than [`DRAG_TTL`] as of
    /// `now`. Returns true when an active drag was expired.
    pub fn expire_stale_drags_at(&mut self, now: Instant) -> bool {
        if !self.is_expired_at(now) {
            return false;
        }
        let was_active = self.session.as_ref().is_some_and(DndSession::is_active);
        self.session = None;
        self.last_activity = None;
        if was_active {
            self.last_update = Some(PointerUpdate {
                target: None,
                accepted: false,
            });
        }
        was_active
    }

    /// Registers (or updates) a window. Registration order is hit-test order:
    /// the most recently registered window is checked first.
    pub fn register(
        &mut self,
        target: DropTarget,
        bounds: Option<WindowGeometry>,
    ) -> Result<(), BrokerError> {
        self.expire_stale_drags();
        if let Some(bounds) = bounds
            && !bounds.is_valid()
        {
            return Err(BrokerError::InvalidGeometry);
        }
        let registration = RegisteredWindow {
            id: target.window,
            accepts: target.accepts,
            bounds,
        };
        if let Some(existing) = self
            .windows
            .iter_mut()
            .find(|window| window.id == registration.id)
        {
            *existing = registration;
        } else {
            self.windows.push(registration);
        }
        Ok(())
    }

    /// Removes a window. An active drag whose source or hovered target is the
    /// removed window is cancelled.
    pub fn unregister(&mut self, window: WindowId) -> bool {
        self.expire_stale_drags();
        let before = self.windows.len();
        self.windows.retain(|registered| registered.id != window);
        let removed = self.windows.len() != before;
        if let Some(session) = &self.session
            && session.is_active()
            && (session.payload().source == window || session.hovered_window() == Some(window))
            && let Some(session) = self.session.as_mut()
        {
            session.cancel();
            self.last_update = Some(PointerUpdate {
                target: None,
                accepted: false,
            });
        }
        if self.session.as_ref().is_some_and(|s| !s.is_active()) {
            self.session = None;
            self.last_activity = None;
        }
        removed
    }

    pub fn windows(&self) -> &[RegisteredWindow] {
        &self.windows
    }

    pub fn window(&self, id: WindowId) -> Option<&RegisteredWindow> {
        self.windows.iter().find(|window| window.id == id)
    }

    /// Topmost registered window containing desktop point `(x, y)`.
    pub fn window_at(&self, x: f64, y: f64) -> Option<WindowId> {
        self.windows
            .iter()
            .rev()
            .find(|window| window.bounds.is_some_and(|bounds| bounds.contains(x, y)))
            .map(|window| window.id)
    }

    /// Starts a cross-window drag from a registered source window.
    pub fn begin(&mut self, payload: TypedPayload) -> Result<(), BrokerError> {
        self.expire_stale_drags();
        if self.session.as_ref().is_some_and(DndSession::is_active) {
            return Err(BrokerError::DragAlreadyActive);
        }
        if self.window(payload.source).is_none() {
            return Err(BrokerError::UnknownWindow(payload.source));
        }
        self.session = Some(DndSession::begin(payload, SourceState::default()));
        self.last_update = Some(PointerUpdate {
            target: None,
            accepted: false,
        });
        self.last_activity = Some(Instant::now());
        Ok(())
    }

    pub fn is_active(&self) -> bool {
        self.live_session().is_some_and(DndSession::is_active)
    }

    pub fn session(&self) -> Option<&DndSession> {
        self.live_session()
    }

    pub fn last_update(&self) -> Option<PointerUpdate> {
        if self.is_expired_at(Instant::now()) {
            None
        } else {
            self.last_update
        }
    }

    pub fn hovered_window(&self) -> Option<WindowId> {
        self.live_session().and_then(DndSession::hovered_window)
    }

    pub fn accepted(&self) -> bool {
        self.live_session().is_some_and(DndSession::accepts_hovered)
    }

    /// Resolves the window under desktop point `(x, y)` and re-runs accept
    /// negotiation for the current payload.
    pub fn pointer_moved(&mut self, x: f64, y: f64) -> Result<PointerUpdate, BrokerError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(BrokerError::InvalidPointer);
        }
        let target = self.window_at(x, y);
        self.hover_window(target)
    }

    /// Negotiates acceptance for an explicit target window (`None` = no target).
    pub fn hover_window(&mut self, window: Option<WindowId>) -> Result<PointerUpdate, BrokerError> {
        self.expire_stale_drags();
        if !self.is_active() {
            return Err(BrokerError::NoActiveDrag);
        }
        let target = match window {
            Some(id) => Some(
                self.window(id)
                    .ok_or(BrokerError::UnknownWindow(id))?
                    .drop_target(),
            ),
            None => None,
        };
        let session = self.session.as_mut().ok_or(BrokerError::NoActiveDrag)?;
        session.hover(target.as_ref());
        let update = PointerUpdate {
            target: session.hovered_window(),
            accepted: session.accepts_hovered(),
        };
        self.last_update = Some(update);
        self.last_activity = Some(Instant::now());
        Ok(update)
    }

    /// Releases the drag at desktop point `(x, y)`: resolves the target,
    /// negotiates and delivers only on acceptance, otherwise cancels.
    pub fn drop_at(&mut self, x: f64, y: f64) -> DropResult {
        if !x.is_finite() || !y.is_finite() {
            return if self.cancel() {
                DropResult::Cancelled
            } else {
                DropResult::NoActiveDrag
            };
        }
        if let Err(BrokerError::NoActiveDrag) = self.pointer_moved(x, y) {
            return DropResult::NoActiveDrag;
        }
        self.release()
    }

    /// Releases over the currently hovered target.
    pub fn release(&mut self) -> DropResult {
        self.expire_stale_drags();
        let Some(session) = self.session.as_mut() else {
            return DropResult::NoActiveDrag;
        };
        if !session.is_active() {
            return DropResult::NoActiveDrag;
        }
        let result = session
            .commit()
            .map_or(DropResult::Cancelled, DropResult::Delivered);
        self.last_update = Some(PointerUpdate {
            target: session.hovered_window(),
            accepted: session.accepts_hovered(),
        });
        self.session = None;
        self.last_activity = None;
        result
    }

    /// Cancels the active drag (Escape, focus loss, source window closed).
    pub fn cancel(&mut self) -> bool {
        self.expire_stale_drags();
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let cancelled = session.cancel();
        if cancelled {
            self.last_update = Some(PointerUpdate {
                target: None,
                accepted: false,
            });
        }
        self.last_activity = None;
        self.session = None;
        cancelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn register(broker: &mut DndBroker, id: u64, accepts: Vec<PayloadType>, rect: (f64, f64)) {
        broker
            .register(
                DropTarget::new(WindowId(id), accepts),
                Some(WindowGeometry::new(rect.0, rect.1, 300.0, 200.0)),
            )
            .unwrap();
    }

    #[test]
    fn resolves_target_by_pointer_geometry_and_negotiates_acceptance() {
        let mut broker = DndBroker::new();
        register(&mut broker, 1, vec![PayloadType::text()], (0.0, 0.0));
        register(&mut broker, 2, vec![PayloadType::text()], (400.0, 0.0));
        register(&mut broker, 3, vec![PayloadType::uri_list()], (800.0, 0.0));

        broker
            .begin(TypedPayload::text("hello", WindowId(1)))
            .unwrap();
        assert_eq!(
            broker.pointer_moved(50.0, 50.0).unwrap(),
            PointerUpdate {
                target: Some(WindowId(1)),
                accepted: false,
            },
            "the source window rejects its own payload"
        );
        assert_eq!(
            broker.pointer_moved(450.0, 50.0).unwrap(),
            PointerUpdate {
                target: Some(WindowId(2)),
                accepted: true,
            }
        );
        assert_eq!(
            broker.pointer_moved(850.0, 50.0).unwrap(),
            PointerUpdate {
                target: Some(WindowId(3)),
                accepted: false,
            }
        );
        assert_eq!(
            broker.pointer_moved(1200.0, 50.0).unwrap(),
            PointerUpdate {
                target: None,
                accepted: false,
            }
        );
    }

    #[test]
    fn drop_delivers_only_for_accepting_target_and_cancel_restores() {
        let mut broker = DndBroker::new();
        register(&mut broker, 1, vec![PayloadType::text()], (0.0, 0.0));
        register(&mut broker, 2, vec![PayloadType::text()], (400.0, 0.0));

        broker
            .begin(TypedPayload::text("payload", WindowId(1)))
            .unwrap();
        let delivered = broker.drop_at(420.0, 20.0);
        assert_eq!(
            delivered,
            DropResult::Delivered(Delivery {
                target: WindowId(2),
                payload: TypedPayload::text("payload", WindowId(1)),
            })
        );
        assert!(!broker.is_active());
        assert_eq!(broker.release(), DropResult::NoActiveDrag);

        broker
            .begin(TypedPayload::text("payload", WindowId(1)))
            .unwrap();
        broker.pointer_moved(420.0, 20.0).unwrap();
        assert!(broker.cancel());
        assert!(!broker.is_active());
        assert_eq!(broker.drop_at(420.0, 20.0), DropResult::NoActiveDrag);

        broker
            .begin(TypedPayload::new(PayloadType::new("x"), "v", WindowId(1)))
            .unwrap();
        assert_eq!(broker.drop_at(420.0, 20.0), DropResult::Cancelled);
        assert!(!broker.is_active());
    }

    #[test]
    fn unregister_mid_drag_cancels_and_validates_geometry() {
        let mut broker = DndBroker::new();
        register(&mut broker, 1, vec![PayloadType::text()], (0.0, 0.0));
        register(&mut broker, 2, vec![PayloadType::text()], (400.0, 0.0));
        broker.begin(TypedPayload::text("p", WindowId(1))).unwrap();
        broker.pointer_moved(420.0, 20.0).unwrap();
        assert_eq!(broker.hovered_window(), Some(WindowId(2)));
        assert!(broker.unregister(WindowId(2)));
        assert!(!broker.is_active(), "removing the hovered target cancels");

        assert_eq!(
            broker.register(
                DropTarget::new(WindowId(4), [PayloadType::text()]),
                Some(WindowGeometry::new(0.0, 0.0, f64::NAN, 10.0)),
            ),
            Err(BrokerError::InvalidGeometry)
        );
        assert_eq!(
            DndBroker::new().begin(TypedPayload::text("p", WindowId(9))),
            Err(BrokerError::UnknownWindow(WindowId(9)))
        );
    }

    #[test]
    fn stale_drag_expires_after_ttl_and_allows_a_new_drag() {
        let mut broker = DndBroker::new();
        register(&mut broker, 1, vec![PayloadType::text()], (0.0, 0.0));
        register(&mut broker, 2, vec![PayloadType::text()], (400.0, 0.0));
        broker
            .begin(TypedPayload::text("stale", WindowId(1)))
            .unwrap();
        broker.pointer_moved(420.0, 20.0).unwrap();
        assert_eq!(broker.hovered_window(), Some(WindowId(2)));

        let later = Instant::now() + DRAG_TTL + Duration::from_secs(1);
        assert!(broker.expire_stale_drags_at(later));
        assert!(!broker.is_active());
        assert_eq!(broker.hovered_window(), None);
        assert_eq!(
            broker.pointer_moved(420.0, 20.0),
            Err(BrokerError::NoActiveDrag)
        );

        broker
            .begin(TypedPayload::text("fresh", WindowId(1)))
            .unwrap();
        assert!(broker.is_active());
        let almost = Instant::now() + DRAG_TTL / 2;
        assert!(!broker.expire_stale_drags_at(almost));
        assert!(broker.is_active());
    }

    #[test]
    fn non_finite_geometry_and_pointer_are_rejected() {
        let mut broker = DndBroker::new();
        for (x, y, width, height) in [
            (f64::NAN, 0.0, 10.0, 10.0),
            (0.0, 0.0, f64::INFINITY, 10.0),
            (0.0, 0.0, 10.0, 0.0),
            (f64::MAX, 0.0, f64::MAX, 10.0),
        ] {
            assert_eq!(
                broker.register(
                    DropTarget::new(WindowId(1), [PayloadType::text()]),
                    Some(WindowGeometry::new(x, y, width, height)),
                ),
                Err(BrokerError::InvalidGeometry)
            );
        }

        register(&mut broker, 1, vec![PayloadType::text()], (0.0, 0.0));
        assert!(!WindowGeometry::new(0.0, 0.0, 10.0, 10.0).contains(f64::NAN, 1.0));
        assert_eq!(
            broker.pointer_moved(f64::NAN, 1.0),
            Err(BrokerError::InvalidPointer)
        );

        broker.begin(TypedPayload::text("p", WindowId(1))).unwrap();
        assert_eq!(broker.drop_at(f64::INFINITY, 1.0), DropResult::Cancelled);
        assert!(!broker.is_active());
    }
}
