//! REQ-363 — Hero / matched-element transition: pure, deterministic core.
//!
//! A source node clipped in one branch and a destination in a *different*
//! branch/overlay are matched by a shared [`HeroId`]. The matched subtree is
//! lifted once into a temporary flight layer, its rect / radius / colour are
//! interpolated across clip and z-order, and at completion it is atomically
//! handed off to the destination (or reverted to the source on cancel/reverse).
//! Scene, input and a11y ownership are folded into one [`HeroOwner`], so there
//! are never two owners (or zero) once a flight settles.
//!
//! `std`-only: no clock, view tree, renderer, DOM or OS access. Hosts feed
//! measured [`HeroSnapshot`]s in and read [`HeroFrame`]s out. The `.ame`
//! `shared_element(...)` marker lowers transparently today; wiring the flight
//! layer to paint / hit-test / a11y is pending.
//!
//! Pins: `progress = 0/1` is exactly source/destination; interior frames are the
//! smoothstep lerp of rect, radius and colour; while flying the frame is on
//! [`HeroLayer::Flight`] above [`FLIGHT_Z`], settling onto the destination's or
//! source's clip/z; reverse is seamless yet flips the landing side (cancel /
//! reverse returns ownership to the correct side).

use std::collections::HashMap;

/// Shared identity linking a source node to its destination node. Two scenes
/// are matched only when they register the exact same id.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HeroId(String);

impl HeroId {
    /// Build a hero id from any string-like key.
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }
}

/// Axis-aligned measured rectangle of a hero element, in scene coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeroRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl HeroRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite()
    }

    /// Component-wise interpolation. Endpoints are exact and out-of-range or
    /// non-finite inputs fail closed instead of extrapolating or leaking NaNs.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = unit(t);
        if t <= 0.0 {
            return self;
        }
        if t >= 1.0 {
            return other;
        }
        Self {
            x: lerp_component(self.x, other.x, t),
            y: lerp_component(self.y, other.y, t),
            w: lerp_component(self.w, other.w, t),
            h: lerp_component(self.h, other.h, t),
        }
    }
}

/// Straight (non-premultiplied) RGBA colour, each channel in `0..=1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeroColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl HeroColor {
    pub const TRANSPARENT: Self = Self::new(0.0, 0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0, 1.0);

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Component-wise interpolation with the same finite-safe rules as
    /// [`HeroRect::lerp`].
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = unit(t);
        if t <= 0.0 {
            return self;
        }
        if t >= 1.0 {
            return other;
        }
        Self {
            r: lerp_component(self.r, other.r, t),
            g: lerp_component(self.g, other.g, t),
            b: lerp_component(self.b, other.b, t),
            a: lerp_component(self.a, other.a, t),
        }
    }
}

/// Clamp a fraction into `0..=1`, mapping NaN to `0.0`.
fn unit(t: f32) -> f32 {
    if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) }
}

/// Finite-safe weighted lerp. A non-finite operand fails closed to `0.0`.
fn lerp_component(a: f32, b: f32, t: f32) -> f32 {
    if a.is_finite() && b.is_finite() {
        a * (1.0 - t) + b * t
    } else {
        0.0
    }
}

/// Eased `0..=1` progress: monotonic smoothstep with exact endpoints.
fn smoothstep(t: f32) -> f32 {
    let t = unit(t);
    t * t * (3.0 - 2.0 * t)
}

/// Where an element is rendered. A scene clip/branch is identified by `Scene`;
/// [`Flight`] is the dedicated temporary layer that is above every scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeroLayer {
    /// A scene branch, clip or overlay identified by `id`.
    Scene(u64),
    /// The temporary flight layer. The lifted subtree is not clipped by either
    /// endpoint's ancestor clip and is painted above every scene z-order.
    Flight,
}

/// z-order of the temporary flight layer. Scene snapshots should use a value
/// strictly below this so the flight is guaranteed to be on top.
pub const FLIGHT_Z: i32 = i32::MAX;

/// The single owner of a hero element. Scene, pointer/focus input and
/// accessibility ownership are folded together: during a flight the element is
/// owned by neither scene, and at settle exactly one side owns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeroOwner {
    /// The source scene (its clip, z-order and a11y node).
    Source,
    /// The temporary flight layer — no scene owns input or a11y.
    Flight,
    /// The destination scene (its clip, z-order and a11y node).
    Destination,
}

/// The measured state of one endpoint of a matched pair.
#[derive(Clone, Debug, PartialEq)]
pub struct HeroSnapshot {
    pub rect: HeroRect,
    /// Uniform corner radius, interpolated alongside the box.
    pub radius: f32,
    pub color: HeroColor,
    /// The branch/clip the node currently lives in.
    pub clip: HeroLayer,
    /// z-order within that branch.
    pub z: i32,
    /// Which side currently owns the node's accessibility/input identity.
    pub a11y_owner: HeroOwner,
}

impl HeroSnapshot {
    /// Capture the source endpoint. Its a11y/input owner is the source side.
    pub fn source(rect: HeroRect, radius: f32, color: HeroColor, clip: HeroLayer, z: i32) -> Self {
        Self {
            rect,
            radius,
            color,
            clip,
            z,
            a11y_owner: HeroOwner::Source,
        }
    }

    /// Capture the destination endpoint. Its a11y/input owner is the
    /// destination side.
    pub fn destination(
        rect: HeroRect,
        radius: f32,
        color: HeroColor,
        clip: HeroLayer,
        z: i32,
    ) -> Self {
        Self {
            rect,
            radius,
            color,
            clip,
            z,
            a11y_owner: HeroOwner::Destination,
        }
    }

    /// Override the a11y/input owner (useful for hosts and for conflict tests).
    pub fn with_owner(mut self, owner: HeroOwner) -> Self {
        self.a11y_owner = owner;
        self
    }
}

/// One scene's hero snapshots keyed by shared id.
///
/// A shared id is unique within a scene: inserting it twice is a conflict and
/// returns the displaced snapshot so the host can report / resolve it. A valid
/// matched pair uses the *same* id once in the source scene and once in the
/// destination scene.
#[derive(Debug, Default)]
pub struct HeroScene {
    entries: HashMap<HeroId, HeroSnapshot>,
}

impl HeroScene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `snapshot` for `id`. Returns the displaced snapshot when `id`
    /// was already present (the conflict), otherwise `None`.
    pub fn insert(&mut self, id: HeroId, snapshot: HeroSnapshot) -> Option<HeroSnapshot> {
        self.entries.insert(id, snapshot)
    }

    pub fn get(&self, id: &HeroId) -> Option<&HeroSnapshot> {
        self.entries.get(id)
    }
}

/// Result of matching two scenes by shared id. One-sided ids are reported
/// explicitly so the host can decide to keep them in place (see
/// [`HeroFlight::one_sided`]) rather than fabricating a flight.
#[derive(Debug, Default, PartialEq)]
pub struct HeroMatches {
    /// `(id, source, destination)` triples that share an id.
    pub paired: Vec<(HeroId, HeroSnapshot, HeroSnapshot)>,
    /// Ids present only in the source scene.
    pub source_only: Vec<(HeroId, HeroSnapshot)>,
    /// Ids present only in the destination scene.
    pub destination_only: Vec<(HeroId, HeroSnapshot)>,
}

/// Pair source/destination snapshots by shared id. Nested clip/opacity and
/// multi-window coordinate spaces are the host's responsibility to fold into a
/// single measured [`HeroSnapshot`] before matching; the pair produced here is
/// guaranteed to be renderable as one flight.
pub fn match_heroes(source: &HeroScene, destination: &HeroScene) -> HeroMatches {
    let mut out = HeroMatches::default();
    for (id, src) in &source.entries {
        match destination.entries.get(id) {
            Some(dst) => out.paired.push((id.clone(), src.clone(), dst.clone())),
            None => out.source_only.push((id.clone(), src.clone())),
        }
    }
    for (id, dst) in &destination.entries {
        if !source.entries.contains_key(id) {
            out.destination_only.push((id.clone(), dst.clone()));
        }
    }
    out
}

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

#[cfg(test)]
#[path = "hero_transition_tests.rs"]
mod hero_transition_tests;
