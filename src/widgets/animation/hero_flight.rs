//! Renderer-side paint bridge for the pure REQ-363 hero model.
//!
//! `hero_transition::match_heroes` + `HeroFlight` decide *which* matched pair
//! flies and what its interpolated frame is; this module turns those frames
//! into real Vello fills on the flight layer. It deliberately does not own a
//! draw hook: the host calls `paint_hero_frames` from its flight-layer pass
//! (see `hero_transition::paint_flight_frames` for the public bridge).

use vello::{
    Scene,
    kurbo::{Affine, RoundedRect},
    peniko::{Color, Fill},
};

use crate::hero_transition::{HeroColor, HeroFrame, HeroLayer};

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// Convert the pure straight-RGBA hero colour to peniko, clamping channels.
pub fn hero_color_to_peniko(color: HeroColor) -> Color {
    Color::new([
        finite(color.r).clamp(0.0, 1.0),
        finite(color.g).clamp(0.0, 1.0),
        finite(color.b).clamp(0.0, 1.0),
        finite(color.a).clamp(0.0, 1.0),
    ])
}

/// Pure frame geometry helper: `[x1, y1, x2, y2]` with a finite, non-negative
/// radius. Hosts can pin the flight rect without rasterizing.
pub fn hero_frame_geometry(frame: &HeroFrame) -> ([f64; 4], f64) {
    let rect = frame.rect;
    (
        [
            f64::from(finite(rect.x)),
            f64::from(finite(rect.y)),
            f64::from(finite(rect.x + rect.w)),
            f64::from(finite(rect.y + rect.h)),
        ],
        f64::from(finite(frame.radius).max(0.0)),
    )
}

/// Paint one interpolated frame as a rounded fill. Only frames on
/// [`HeroLayer::Flight`] are painted by the bridge; settled frames stay owned
/// by their scene and are painted by the normal widget path.
pub fn paint_hero_frames(scene: &mut Scene, frames: &[HeroFrame]) {
    for frame in frames {
        if frame.clip != HeroLayer::Flight {
            continue;
        }
        let ([x1, y1, x2, y2], radius) = hero_frame_geometry(frame);
        if x2 <= x1 || y2 <= y1 {
            continue;
        }
        let shape = RoundedRect::new(x1, y1, x2, y2, radius);
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            hero_color_to_peniko(frame.color),
            None,
            &shape,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero_transition::{FLIGHT_Z, HeroOwner, HeroRect};

    fn flight_frame() -> HeroFrame {
        HeroFrame {
            rect: HeroRect::new(10.0, 20.0, 100.0, 50.0),
            radius: 8.0,
            color: HeroColor::WHITE,
            clip: HeroLayer::Flight,
            z: FLIGHT_Z,
            owner: HeroOwner::Flight,
        }
    }

    #[test]
    fn hero_colours_clamp_to_unit_rgba() {
        let converted = hero_color_to_peniko(HeroColor::new(-1.0, 2.0, f32::NAN, 0.5));
        let [r, g, b, a] = converted.components;
        assert_eq!(r, 0.0);
        assert_eq!(g, 1.0);
        assert_eq!(b, 0.0);
        assert_eq!(a, 0.5);
    }

    #[test]
    fn frame_geometry_is_finite_and_radius_non_negative() {
        let (rect, radius) = hero_frame_geometry(&flight_frame());
        assert_eq!(rect, [10.0, 20.0, 110.0, 70.0]);
        assert_eq!(radius, 8.0);
    }

    #[test]
    fn flight_bridge_paints_only_flight_frames_and_handles_empty_frames() {
        let mut scene = Scene::new();
        let mut settled = flight_frame();
        settled.clip = HeroLayer::Scene(3);
        paint_hero_frames(&mut scene, &[settled]);
        paint_hero_frames(&mut scene, &[]);
        paint_hero_frames(&mut scene, &[flight_frame()]);
    }
}
