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
//! `std`-only: no clock, renderer, DOM or OS access. Hosts feed measured
//! [`HeroSnapshot`]s in and read [`HeroFrame`]s out. `.ame`
//! `shared_element(...)` now lowers to a reserved cursor marker carrying the
//! stable id; [`hero_scene_from_tree`] registers those markers into this pure
//! model. The renderer auto-drives the bridge each frame through
//! [`driver_decides_flights`]; [`paint_flight_frames`] is the final draw pass.
//!
//! Pins: `progress = 0/1` is exactly source/destination; interior frames are the
//! smoothstep lerp of rect, radius and colour; while flying the frame is on
//! [`HeroLayer::Flight`] above [`FLIGHT_Z`], settling onto the destination's or
//! source's clip/z; reverse is seamless yet flips the landing side (cancel /
//! reverse returns ownership to the correct side).

mod bridge;
mod flight;
mod types;

#[cfg(test)]
mod bridge_tests;

#[cfg(test)]
#[path = "hero_transition_tests.rs"]
mod hero_transition_tests;

#[cfg(test)]
use types::smoothstep;

pub use bridge::{
    driver_decides_flights, hero_flights, hero_frames, hero_matches_between_trees,
    hero_scene_from_node, hero_scene_from_tree, paint_flight_frames,
};
pub use flight::{FlightPhase, HeroError, HeroFlight, HeroFrame};
pub use types::{
    FLIGHT_Z, HeroColor, HeroId, HeroLayer, HeroMatches, HeroOwner, HeroRect, HeroScene,
    HeroSnapshot, match_heroes,
};
