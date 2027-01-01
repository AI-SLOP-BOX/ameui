//! REQ-363: hero-transition pins (split for the 800-line budget).

use super::*;

mod tests {
    use super::*;

    const EPS: f32 = 1.0e-4;

    fn close(got: f32, want: f32, label: &str) {
        assert!((got - want).abs() <= EPS, "{label}: got {got}, want {want}");
    }

    // Independent oracle so a broken HeroRect::lerp cannot mask a broken flight.
    fn oracle(a: f32, b: f32, t: f32) -> f32 {
        a * (1.0 - t) + b * t
    }

    fn source_snapshot() -> HeroSnapshot {
        HeroSnapshot::source(
            HeroRect::new(10.0, 20.0, 100.0, 50.0),
            8.0,
            HeroColor::new(0.1, 0.2, 0.3, 1.0),
            HeroLayer::Scene(1),
            2,
        )
    }

    fn destination_snapshot() -> HeroSnapshot {
        HeroSnapshot::destination(
            HeroRect::new(260.0, 140.0, 200.0, 110.0),
            24.0,
            HeroColor::new(0.9, 0.8, 0.7, 0.5),
            HeroLayer::Scene(9),
            7,
        )
    }

    fn matched() -> (HeroFlight, HeroSnapshot, HeroSnapshot) {
        (
            HeroFlight::begin(
                HeroId::new("hero"),
                source_snapshot(),
                destination_snapshot(),
                200,
            )
            .expect("valid matched pair"),
            source_snapshot(),
            destination_snapshot(),
        )
    }

    /// PIN (REQ-363): a matched pair produces one continuous flight rect from
    /// the exact source snapshot to the exact destination snapshot. Every
    /// interior frame equals the smoothstep lerp of rect, radius and colour,
    /// and each per-step delta equals the easing increment (no snap/jump).
    #[test]
    fn matched_pair_produces_continuous_flight_rect() {
        let (mut flight, src, dst) = matched();
        let first = flight.frame();
        assert_eq!(first.rect, src.rect, "flight starts on source rect");
        assert_eq!(first.radius, src.radius);
        assert_eq!(first.color, src.color);
        assert_eq!(first.clip, HeroLayer::Flight, "lifted off the source clip");
        assert_eq!(first.z, FLIGHT_Z, "above every scene z-order");
        assert_eq!(
            first.owner,
            HeroOwner::Flight,
            "no scene owns it mid-flight"
        );

        const STEPS: u32 = 20;
        let mut prev = first;
        for step in 1..=STEPS {
            let _ = flight.update(10);
            let frame = flight.frame();
            let t = step as f32 / STEPS as f32;
            let pt = (step - 1) as f32 / STEPS as f32;
            let e = smoothstep(t);
            let pe = smoothstep(pt);

            close(frame.rect.x, oracle(src.rect.x, dst.rect.x, e), "rect.x");
            close(frame.rect.y, oracle(src.rect.y, dst.rect.y, e), "rect.y");
            close(frame.rect.w, oracle(src.rect.w, dst.rect.w, e), "rect.w");
            close(frame.rect.h, oracle(src.rect.h, dst.rect.h, e), "rect.h");
            close(frame.radius, oracle(src.radius, dst.radius, e), "radius");
            close(
                frame.color.r,
                oracle(src.color.r, dst.color.r, e),
                "color.r",
            );
            close(
                frame.color.g,
                oracle(src.color.g, dst.color.g, e),
                "color.g",
            );
            close(
                frame.color.b,
                oracle(src.color.b, dst.color.b, e),
                "color.b",
            );
            close(
                frame.color.a,
                oracle(src.color.a, dst.color.a, e),
                "color.a",
            );

            // Continuity: the delta equals exactly the eased increment.
            close(
                frame.rect.x - prev.rect.x,
                (dst.rect.x - src.rect.x) * (e - pe),
                "step dx",
            );
            close(
                frame.rect.y - prev.rect.y,
                (dst.rect.y - src.rect.y) * (e - pe),
                "step dy",
            );

            if step < STEPS {
                assert_eq!(frame.clip, HeroLayer::Flight);
                assert_eq!(frame.z, FLIGHT_Z);
                assert_eq!(frame.owner, HeroOwner::Flight);
            }
            prev = frame;
        }

        assert_eq!(
            prev.rect, dst.rect,
            "last frame is exactly destination rect"
        );
        assert_eq!(prev.radius, dst.radius);
        assert_eq!(prev.color, dst.color);
        assert_eq!(flight.phase(), FlightPhase::Landed);
    }

    /// PIN (REQ-363): the flight escapes the source clip and z-order and hands
    /// off atomically onto the destination's clip/z. A matched source inside
    /// scene clip 1 and destination inside scene clip 9 must never be rendered
    /// under clip 1 while flying.
    #[test]
    fn flight_escapes_source_clip_and_hands_off_to_destination_clip() {
        let (mut flight, src, dst) = matched();
        assert_ne!(src.clip, dst.clip, "endpoints are in different branches");
        assert_ne!(src.z, dst.z, "endpoints have different z-orders");

        let half = flight.update(100);
        assert_eq!(half.clip, HeroLayer::Flight);
        assert!(
            half.z > src.z && half.z > dst.z,
            "flight is above both scenes"
        );

        let landed = flight.finish();
        assert_eq!(landed.clip, dst.clip, "atomic handoff to destination clip");
        assert_eq!(landed.z, dst.z);
        assert_eq!(landed.owner, HeroOwner::Destination);
        assert_eq!(flight.phase(), FlightPhase::Landed);
    }

    /// PIN (REQ-363): cancel returns ownership to the source side, restoring
    /// the exact source geometry/clip/z and suspending the destination owner.
    #[test]
    fn cancel_returns_ownership_to_source_side() {
        let (mut flight, src, dst) = matched();
        assert_eq!(flight.frame().owner, HeroOwner::Flight);
        let _ = flight.update(50);
        assert_eq!(
            flight.frame().owner,
            HeroOwner::Flight,
            "still unowned mid-flight"
        );

        let frame = flight.cancel();
        assert_eq!(flight.phase(), FlightPhase::Reverted);
        assert_eq!(frame.owner, HeroOwner::Source);
        assert_eq!(
            frame.owner, src.a11y_owner,
            "a11y owner agrees with source side"
        );
        assert_ne!(frame.owner, HeroOwner::Flight);
        assert_ne!(frame.owner, HeroOwner::Destination);
        assert_eq!(frame.rect, src.rect);
        assert_eq!(frame.radius, src.radius);
        assert_eq!(frame.color, src.color);
        assert_eq!(frame.clip, src.clip);
        assert_eq!(frame.z, src.z);
        // The destination never became an owner.
        assert_eq!(dst.a11y_owner, HeroOwner::Destination);
        assert_ne!(frame.owner, dst.a11y_owner);
    }

    /// PIN (REQ-363): finish after a mid-flight reverse returns ownership to
    /// the source side, and the reversal itself does not jump the rect.
    #[test]
    fn reverse_then_finish_returns_ownership_to_source_side() {
        let (mut flight, src, _dst) = matched();
        let _ = flight.update(40);
        let before = flight.frame();
        assert_eq!(before.owner, HeroOwner::Flight);
        let progress = flight.progress();
        assert!(progress > 0.0 && progress < 1.0);

        flight.reverse();
        assert_eq!(flight.frame(), before, "reverse must not jump the rect");
        assert_eq!(flight.progress(), progress);
        assert_eq!(flight.target(), HeroOwner::Source);

        let frame = flight.finish();
        assert_eq!(flight.phase(), FlightPhase::Reverted);
        assert_eq!(frame.owner, HeroOwner::Source);
        assert_eq!(frame.owner, src.a11y_owner);
        assert_eq!(
            frame.rect, src.rect,
            "reversed flight lands exactly on source"
        );
        assert_eq!(frame.clip, src.clip);
        assert_eq!(frame.z, src.z);

        // A second reverse restores the forward target, so a fresh finish on
        // that leg hands off to the destination again (symmetric flips).
        let (mut forward, _src, dst) = matched();
        let _ = forward.update(30);
        forward.reverse();
        forward.reverse();
        assert_eq!(forward.target(), HeroOwner::Destination);
        let landed = forward.finish();
        assert_eq!(landed.owner, dst.a11y_owner);
        assert_eq!(landed.rect, dst.rect);

        // Settled ownership cannot be stolen by a late reverse/update/finish.
        flight.reverse();
        let _ = flight.update(10);
        assert_eq!(flight.finish(), frame);
    }

    /// PIN (REQ-363): shared-id matching pairs only exact id collisions and
    /// reports one-sided ids; duplicate ids in a scene are conflicts.
    #[test]
    fn shared_id_matching_pairs_and_reports_one_sided() {
        let id = HeroId::new("card");
        let mut source = HeroScene::new();
        let mut destination = HeroScene::new();
        source.insert(id.clone(), source_snapshot());
        assert!(
            source.insert(id.clone(), source_snapshot()).is_some(),
            "duplicate id in a scene is a conflict"
        );
        destination.insert(id.clone(), destination_snapshot());
        let other = HeroId::new("ghost");
        source.insert(other.clone(), source_snapshot());

        let matches = match_heroes(&source, &destination);
        assert_eq!(matches.paired.len(), 1);
        assert_eq!(matches.paired[0].0, id);
        assert_eq!(matches.source_only.len(), 1);
        assert_eq!(matches.source_only[0].0, other);
        assert!(matches.destination_only.is_empty());
    }

    /// PIN (REQ-363): a missing endpoint produces no flight — the element stays
    /// on the present side with its own clip/z and a single correct owner.
    #[test]
    fn one_sided_never_enters_flight_layer() {
        let only_source = HeroFlight::one_sided(source_snapshot());
        assert_eq!(only_source.phase(), FlightPhase::Reverted);
        let frame = only_source.frame();
        assert_eq!(frame.owner, HeroOwner::Source);
        assert_eq!(frame.clip, HeroLayer::Scene(1));
        assert_ne!(frame.clip, HeroLayer::Flight);
        assert_ne!(frame.z, FLIGHT_Z);
        assert_eq!(frame.rect, source_snapshot().rect);

        let only_dest = HeroFlight::one_sided(destination_snapshot());
        assert_eq!(only_dest.phase(), FlightPhase::Landed);
        let frame = only_dest.frame();
        assert_eq!(frame.owner, HeroOwner::Destination);
        assert_eq!(frame.clip, HeroLayer::Scene(9));
        assert_ne!(frame.clip, HeroLayer::Flight);
    }

    /// PIN (REQ-363): a mis-tagged endpoint is rejected so a11y/input ownership
    /// can never silently start on the wrong side.
    #[test]
    fn begin_rejects_mistagged_owners() {
        let bad_source = source_snapshot().with_owner(HeroOwner::Destination);
        assert_eq!(
            HeroFlight::begin(HeroId::new("x"), bad_source, destination_snapshot(), 10).err(),
            Some(HeroError::SourceNotSourceOwned)
        );
        let bad_dest = destination_snapshot().with_owner(HeroOwner::Flight);
        assert_eq!(
            HeroFlight::begin(HeroId::new("x"), source_snapshot(), bad_dest, 10).err(),
            Some(HeroError::DestinationNotDestinationOwned)
        );
    }

    /// PIN (REQ-363): lerp is endpoint-exact and finite-safe.
    #[test]
    fn interpolation_is_total_and_endpoint_exact() {
        let a = HeroRect::new(0.0, 0.0, 10.0, 20.0);
        let b = HeroRect::new(100.0, 50.0, 30.0, 60.0);
        assert_eq!(
            (a.lerp(b, 0.0), a.lerp(b, 1.0), a.lerp(b, f32::NAN)),
            (a, b, a)
        );
        let mixed = a.lerp(HeroRect::new(f32::NAN, 1.0, f32::INFINITY, 4.0), 0.5);
        assert!(mixed.is_finite() && mixed.x == 0.0 && mixed.w == 0.0);
        assert_eq!(
            HeroColor::TRANSPARENT.lerp(HeroColor::WHITE, 0.5),
            HeroColor::new(0.5, 0.5, 0.5, 0.5)
        );
    }
}
