//! Pins split from src/design_tokens.rs for the 800-line budget.

use super::*;

mod tests {
    use super::*;

    fn blue() -> Color {
        Color::new(0.0, 0.0, 1.0, 1.0)
    }

    fn orange() -> Color {
        Color::new(1.0, 0.5, 0.0, 1.0)
    }

    /// PIN (REQ-574 / token reuse): two independent derived sets and an alias
    /// all observe a *late* change to one base token. A stub that copies the
    /// value at derivation time, or that duplicates the literal in each
    /// consumer, cannot pass this.
    #[test]
    fn pin_tokens_are_single_source_and_inherited() {
        let base = Rc::new(RefCell::new(TokenSet::new()));
        base.borrow_mut().set_color("accent", blue());

        let mut surfaces = TokenSet::with_parent(&base);
        let mut buttons = TokenSet::with_parent(&base);
        surfaces.set_alias("surface_fill", "accent");
        buttons.set_alias("button_fill", "accent");

        // Both consumers resolve to the one declaration.
        assert_eq!(surfaces.resolve_color("surface_fill"), Some(blue()));
        assert_eq!(buttons.resolve_color("button_fill"), Some(blue()));
        assert_eq!(surfaces.resolve_color("accent"), Some(blue()));

        // Change the single source AFTER the derived sets exist: every
        // consumer sees the new value without being touched.
        base.borrow_mut().set_color("accent", orange());
        assert_eq!(surfaces.resolve_color("surface_fill"), Some(orange()));
        assert_eq!(buttons.resolve_color("button_fill"), Some(orange()));
        assert_eq!(base.borrow().resolve_color("accent"), Some(orange()));

        // A local override shadows the parent only here; it never mutates the
        // base or the sibling derived set.
        surfaces.set_color("accent", Color::BLACK);
        assert_eq!(surfaces.resolve_color("surface_fill"), Some(Color::BLACK));
        assert_eq!(buttons.resolve_color("button_fill"), Some(orange()));
        assert_eq!(base.borrow().resolve_color("accent"), Some(orange()));
    }

    /// PIN (REQ-574): local tokens shadow inherited ones, aliases chain, and
    /// cycles / missing names / type mismatches fail closed to `None`.
    #[test]
    fn pin_inheritance_alias_chains_and_cycles_fail_closed() {
        let base = Rc::new(RefCell::new(TokenSet::new()));
        base.borrow_mut().set_number("space", 8.0);
        base.borrow_mut().set_alias("spacing", "space");

        let mut set = TokenSet::with_parent(&base);
        set.set_alias("gap", "spacing");
        set.set_alias("pad", "gap");
        assert_eq!(set.resolve_number("pad"), Some(8.0));
        assert_eq!(set.resolve_number("space"), Some(8.0));

        // Shadowing in the child wins for that name only.
        set.set_number("spacing", 12.0);
        assert_eq!(set.resolve_number("spacing"), Some(12.0));
        assert_eq!(set.resolve_number("gap"), Some(12.0));
        assert_eq!(base.borrow().resolve_number("spacing"), Some(8.0));

        // Alias cycle, missing name and a colour/number mismatch are all None.
        set.set_alias("loop_a", "loop_b");
        set.set_alias("loop_b", "loop_a");
        assert_eq!(set.resolve("loop_a"), None);
        assert_eq!(set.resolve("missing"), None);
        assert_eq!(set.resolve_color("space"), None);
        assert!(set.local("gap").unwrap().is_alias());
        assert_eq!(set.local("space"), None, "inherited names are not local");
    }

    /// PIN (REQ-574 / non-opacity interpolation): colour AND per-corner radius
    /// reach exact linear midpoints and stay distinct from their endpoints. A
    /// stub that only animates opacity, or snaps to the nearest keyframe, fails.
    #[test]
    fn pin_non_opacity_properties_interpolate() {
        let color = PropertyTransition::new(
            PropertyValue::Color(blue()),
            PropertyValue::Color(orange()),
            200,
        );
        let mid = color.sample_ms(100);
        assert_eq!(
            mid,
            PropertyValue::Color(Color::new(0.5, 0.25, 0.5, 1.0)),
            "colour must reach an exact linear midpoint, not snap to an endpoint"
        );
        assert_ne!(mid, color.from());
        assert_ne!(mid, color.to());
        assert_eq!(color.sample_ms(0), color.from());
        assert_eq!(color.sample_ms(200), color.to());

        let rounded = Radius::new(0.0, 4.0, 8.0, 12.0);
        let sharp = Radius::ZERO;
        let radius = PropertyTransition::new(
            PropertyValue::Radius(sharp),
            PropertyValue::Radius(rounded),
            200,
        );
        assert_eq!(
            radius.sample_ms(100),
            PropertyValue::Radius(Radius::new(0.0, 2.0, 4.0, 6.0)),
            "each corner interpolates independently"
        );
        assert_eq!(radius.sample_ms(100).kind(), PropertyKind::Radius);
    }

    /// PIN (REQ-574): tokens drive non-opacity transitions; overriding a token
    /// in a derived set retargets the transition without touching paint code.
    #[test]
    fn pin_tokens_drive_property_transitions() {
        let base = Rc::new(RefCell::new(TokenSet::new()));
        base.borrow_mut().set_color("hover_fill", orange());
        base.borrow_mut().set_number("hover_radius", 16.0);

        let mut theme = TokenSet::with_parent(&base);
        let from = theme.resolve("hover_fill").unwrap();
        let to = TokenValue::Color(blue());
        let transition = PropertyTransition::from_tokens(from, to, 100);
        assert_eq!(transition.from(), PropertyValue::Color(orange()));
        assert_eq!(
            transition.sample_ms(50),
            PropertyValue::Color(Color::new(0.5, 0.25, 0.5, 1.0))
        );

        // Radius is a number token, promoted to a radius property endpoint.
        let radius_from = Radius::uniform(theme.resolve_number("hover_radius").unwrap());
        let radius = PropertyTransition::new(
            PropertyValue::Radius(radius_from),
            PropertyValue::Radius(Radius::ZERO),
            100,
        );
        assert_eq!(
            radius.sample_ms(50),
            PropertyValue::Radius(Radius::uniform(8.0))
        );

        // Retarget by overriding the token: the same code path picks up the
        // new value because resolution is by name.
        theme.set_color("hover_fill", Color::BLACK);
        let retargeted = PropertyTransition::from_tokens(
            theme.resolve("hover_fill").unwrap(),
            to,
            100,
        );
        assert_eq!(retargeted.from(), PropertyValue::Color(Color::BLACK));
        assert_eq!(base.borrow().resolve_color("hover_fill"), Some(orange()));
    }

    /// PIN (REQ-574): endpoints are exact, zero duration jumps to the target,
    /// cross-kind samples fail closed, and non-finite inputs never leak out.
    #[test]
    fn pin_endpoints_and_finite_safety() {
        let transition = PropertyTransition::new(
            PropertyValue::Number(0.0),
            PropertyValue::Number(10.0),
            100,
        )
        .with_ease(Ease::In);
        assert_eq!(transition.sample_ms(0), PropertyValue::Number(0.0));
        assert_eq!(transition.sample_ms(50), PropertyValue::Number(2.5));
        assert_eq!(transition.sample_ms(100), PropertyValue::Number(10.0));
        assert_eq!(transition.sample_ms(u64::MAX), PropertyValue::Number(10.0));
        assert!(transition.is_complete(100));
        assert!(!transition.is_complete(99));
        assert_eq!(transition.progress_ms(0), 0.0);
        assert_eq!(transition.progress_ms(100), 1.0);

        let instant = PropertyTransition::new(
            PropertyValue::Number(3.0),
            PropertyValue::Number(9.0),
            0,
        );
        assert_eq!(instant.sample_ms(0), PropertyValue::Number(9.0));
        assert!(instant.is_complete(0));

        // Cross-kind interior samples fail closed to `from`; endpoints still
        // land on the declared target so every transition terminates.
        let mixed = PropertyTransition::new(
            PropertyValue::Color(blue()),
            PropertyValue::Number(1.0),
            100,
        );
        assert_eq!(mixed.sample_ms(50), mixed.from());
        assert_eq!(mixed.sample_ms(100), mixed.to());

        // Non-finite inputs cannot produce NaN/infinite values.
        let nan = PropertyTransition::new(
            PropertyValue::Number(f32::NAN),
            PropertyValue::Number(f32::INFINITY),
            100,
        );
        assert_eq!(nan.sample_ms(50), PropertyValue::Number(0.0));
        assert_eq!(PropertyValue::Number(0.0).lerp(PropertyValue::Number(1.0), f32::NAN),
                   Some(PropertyValue::Number(0.0)));
        assert_eq!(Color::new(f32::NAN, f32::INFINITY, -1.0, 2.0),
                   Color::new(0.0, 0.0, 0.0, 1.0));
        assert_eq!(Radius::uniform(f32::NAN), Radius::ZERO);
    }
}
