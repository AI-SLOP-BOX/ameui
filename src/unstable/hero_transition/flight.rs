use super::types::{
    FLIGHT_Z, HeroColor, HeroId, HeroLayer, HeroOwner, HeroRect, HeroSnapshot, lerp_component,
    smoothstep,
};

/// Why a flight could not be created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeroError {
    /// The "source" snapshot was not tagged as source-owned.
    SourceNotSourceOwned,
    /// The "destination" snapshot was not tagged as destination-owned.
    DestinationNotDestinationOwned,
}

/// Where the flight currently lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlightPhase {
    /// Lifted into the flight layer; neither scene owns the element.
    Flying,
    /// Settled on the destination (forward handoff complete).
    Landed,
    /// Settled back on the source (cancel or reverse complete).
    Reverted,
}

/// One rendered frame of the transition, including where it is owned.
#[derive(Clone, Debug, PartialEq)]
pub struct HeroFrame {
    pub rect: HeroRect,
    pub radius: f32,
    pub color: HeroColor,
    /// The clip/branch the element is rendered under this frame.
    pub clip: HeroLayer,
    pub z: i32,
    /// The single owner of input and accessibility for this frame.
    pub owner: HeroOwner,
}

impl HeroFrame {
    /// Render a settled snapshot as a frame (its own clip, z and a11y owner).
    pub fn from_snapshot(snapshot: &HeroSnapshot) -> Self {
        Self {
            rect: snapshot.rect,
            radius: snapshot.radius,
            color: snapshot.color,
            clip: snapshot.clip,
            z: snapshot.z,
            owner: snapshot.a11y_owner,
        }
    }
}

/// State machine for one matched hero flight.
///
/// `progress` is `0` on the source geometry and `1` on the destination
/// geometry. Reversing mid-flight starts a new leg from the *current* progress
/// so the rect never jumps; `finish` settles onto the current leg's target.
#[derive(Clone, Debug)]
pub struct HeroFlight {
    id: HeroId,
    source: HeroSnapshot,
    destination: HeroSnapshot,
    phase: FlightPhase,
    progress: f32,
    duration_ms: u64,
    // Start / target of the active leg, in source(0)..destination(1) space.
    from: f32,
    to: f32,
    elapsed_ms: u64,
}

impl HeroFlight {
    /// Begin a matched-source/destination flight. The element is lifted into
    /// the flight layer immediately; [`Self::frame`] at this point is exactly
    /// the source snapshot (rect/radius/colour) but rendered on the flight
    /// layer, so there is no visual jump at start.
    pub fn begin(
        id: HeroId,
        source: HeroSnapshot,
        destination: HeroSnapshot,
        duration_ms: u64,
    ) -> Result<Self, HeroError> {
        if source.a11y_owner != HeroOwner::Source {
            return Err(HeroError::SourceNotSourceOwned);
        }
        if destination.a11y_owner != HeroOwner::Destination {
            return Err(HeroError::DestinationNotDestinationOwned);
        }
        Ok(Self {
            id,
            source,
            destination,
            phase: FlightPhase::Flying,
            progress: 0.0,
            duration_ms,
            from: 0.0,
            to: 1.0,
            elapsed_ms: 0,
        })
    }

    /// A flight with only one endpoint: no lift, no clip crossing. The element
    /// stays on the present side and the returned flight is already settled.
    pub fn one_sided(snapshot: HeroSnapshot) -> Self {
        let landed = snapshot.a11y_owner == HeroOwner::Destination;
        Self {
            id: HeroId::new(""),
            source: snapshot.clone(),
            destination: snapshot,
            phase: if landed {
                FlightPhase::Landed
            } else {
                FlightPhase::Reverted
            },
            progress: if landed { 1.0 } else { 0.0 },
            duration_ms: 0,
            from: if landed { 1.0 } else { 0.0 },
            to: if landed { 1.0 } else { 0.0 },
            elapsed_ms: 0,
        }
    }

    /// The shared id that matched the source and destination endpoints.
    pub fn id(&self) -> &HeroId {
        &self.id
    }

    pub fn phase(&self) -> FlightPhase {
        self.phase
    }

    pub fn progress(&self) -> f32 {
        self.progress
    }

    /// Side the active leg will land on.
    pub fn target(&self) -> HeroOwner {
        if self.to >= 1.0 {
            HeroOwner::Destination
        } else {
            HeroOwner::Source
        }
    }

    /// The frame to paint / hit-test / expose to accessibility right now.
    pub fn frame(&self) -> HeroFrame {
        if self.phase == FlightPhase::Flying {
            HeroFrame {
                rect: self.source.rect.lerp(self.destination.rect, self.progress),
                radius: lerp_component(self.source.radius, self.destination.radius, self.progress),
                color: self
                    .source
                    .color
                    .lerp(self.destination.color, self.progress),
                clip: HeroLayer::Flight,
                z: FLIGHT_Z,
                owner: HeroOwner::Flight,
            }
        } else {
            HeroFrame::from_snapshot(self.settled_snapshot())
        }
    }

    fn settled_snapshot(&self) -> &HeroSnapshot {
        if self.phase == FlightPhase::Landed {
            &self.destination
        } else {
            &self.source
        }
    }

    fn settle(&mut self) {
        self.phase = if self.to >= 1.0 {
            FlightPhase::Landed
        } else {
            FlightPhase::Reverted
        };
    }

    /// Advance the active leg by `dt_ms` and return the new frame. A settled
    /// leg pins progress exactly to its target, making the handoff exact.
    pub fn update(&mut self, dt_ms: u64) -> HeroFrame {
        if self.phase != FlightPhase::Flying {
            return self.frame();
        }
        self.elapsed_ms = self.elapsed_ms.saturating_add(dt_ms);
        let linear = if self.duration_ms == 0 || self.elapsed_ms >= self.duration_ms {
            1.0
        } else {
            (self.elapsed_ms as f64 / self.duration_ms as f64) as f32
        };
        self.progress = self.from + (self.to - self.from) * smoothstep(linear);
        if linear >= 1.0 {
            self.progress = self.to;
            self.settle();
        }
        self.frame()
    }

    /// Flip travel direction without moving the current rect. A forward flight
    /// now heads back to the source; a reversed one heads to the destination.
    /// No-op once the flight has settled.
    pub fn reverse(&mut self) {
        if self.phase != FlightPhase::Flying {
            return;
        }
        self.from = self.progress;
        self.to = 1.0 - self.to;
        self.elapsed_ms = 0;
    }

    /// Abort to the origin: ownership returns to the source side immediately
    /// and the frame is exactly the source snapshot on the source clip/z.
    pub fn cancel(&mut self) -> HeroFrame {
        self.progress = 0.0;
        self.from = 0.0;
        self.to = 0.0;
        self.elapsed_ms = 0;
        self.phase = FlightPhase::Reverted;
        self.frame()
    }

    /// Atomically complete onto the current leg's target. Forward finish hands
    /// off to the destination; finish after [`Self::reverse`] returns to the
    /// source. Idempotent once settled.
    pub fn finish(&mut self) -> HeroFrame {
        if self.phase == FlightPhase::Flying {
            self.progress = self.to;
            self.settle();
        }
        self.frame()
    }
}
