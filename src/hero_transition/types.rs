use std::collections::HashMap;

/// Shared identity linking a source node to its destination node. Two scenes
/// are matched only when they register the exact same id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

    /// Converts this rectangle into [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        let x0 = f64::from(self.x);
        let y0 = f64::from(self.y);
        vello::kurbo::Rect::new(x0, y0, x0 + f64::from(self.w), y0 + f64::from(self.h))
    }

    /// Creates a [`HeroRect`] from [`vello::kurbo::Rect`].
    pub fn from_kurbo(rect: vello::kurbo::Rect) -> Self {
        Self::new(
            rect.x0 as f32,
            rect.y0 as f32,
            rect.width() as f32,
            rect.height() as f32,
        )
    }
}

impl From<HeroRect> for vello::kurbo::Rect {
    fn from(rect: HeroRect) -> Self {
        rect.to_kurbo()
    }
}

impl From<vello::kurbo::Rect> for HeroRect {
    fn from(rect: vello::kurbo::Rect) -> Self {
        Self::from_kurbo(rect)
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

    /// Converts this color into [`vello::peniko::Color`] after finite-safe clamping.
    pub fn to_peniko(self) -> vello::peniko::Color {
        vello::peniko::Color::from_rgba8(
            (unit(self.r) * 255.0).round() as u8,
            (unit(self.g) * 255.0).round() as u8,
            (unit(self.b) * 255.0).round() as u8,
            (unit(self.a) * 255.0).round() as u8,
        )
    }

    /// Creates a [`HeroColor`] from [`vello::peniko::Color`].
    pub fn from_peniko(color: vello::peniko::Color) -> Self {
        let c = color.to_rgba8();
        Self::new(
            f32::from(c.r) / 255.0,
            f32::from(c.g) / 255.0,
            f32::from(c.b) / 255.0,
            f32::from(c.a) / 255.0,
        )
    }
}

impl From<HeroColor> for vello::peniko::Color {
    fn from(color: HeroColor) -> Self {
        color.to_peniko()
    }
}

impl From<vello::peniko::Color> for HeroColor {
    fn from(color: vello::peniko::Color) -> Self {
        Self::from_peniko(color)
    }
}

/// Clamp a fraction into `0..=1`, mapping NaN to `0.0`.
pub(super) fn unit(t: f32) -> f32 {
    if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) }
}

/// Finite-safe weighted lerp. A non-finite operand fails closed to `0.0`.
pub(super) fn lerp_component(a: f32, b: f32, t: f32) -> f32 {
    if a.is_finite() && b.is_finite() {
        a * (1.0 - t) + b * t
    } else {
        0.0
    }
}

/// Eased `0..=1` progress: monotonic smoothstep with exact endpoints.
pub(super) fn smoothstep(t: f32) -> f32 {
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
#[derive(Clone, Debug, Default)]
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

    /// Every `(id, snapshot)` pair, for deterministic snapshot diffing.
    pub fn iter(&self) -> impl Iterator<Item = (&HeroId, &HeroSnapshot)> {
        self.entries.iter()
    }

    /// True when no shared element was registered. The auto-driver uses this
    /// to stay byte-for-byte inert on unmarked trees.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Copy the scene with every snapshot's a11y/input owner overridden. The
    /// renderer keeps one source-tagged snapshot per frame and retags the next
    /// frame as destination before matching, so a single measurer serves both
    /// endpoints.
    pub fn with_owner(&self, owner: HeroOwner) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .map(|(id, snapshot)| (id.clone(), snapshot.clone().with_owner(owner)))
                .collect(),
        }
    }
}

/// Result of matching two scenes by shared id. One-sided ids are reported
/// explicitly so the host can decide to keep them in place (see
/// [`super::HeroFlight::one_sided`]) rather than fabricating a flight.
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
    out.paired.sort_by(|a, b| a.0.cmp(&b.0));
    out.source_only.sort_by(|a, b| a.0.cmp(&b.0));
    out.destination_only.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
