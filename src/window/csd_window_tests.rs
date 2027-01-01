//! REQ-529 pins split from csd_window.rs for the 800-line budget.

use super::*;

mod tests {
    use super::*;

    // PIN 1: a left press on a `.window_drag(true)` blank area starts the drag
    // with the right area id; passive areas, outside points, non-left buttons
    // and half-open rectangle edges never do.
    #[test]
    fn drag_area_starts_drag_only_on_enabled_left_press_inside() {
        let mut hits = DragAreaSet::new();
        let blank = hits.drag_area(Rect::new(0.0, 0.0, 200.0, 32.0));
        let passive = hits.window_drag(Rect::new(20.0, 0.0, 60.0, 32.0), false);

        assert_eq!(hits.len(), 2);
        assert!(!hits.drag_areas()[1].window_drag);
        assert_eq!(hits.drag_areas()[1].id, passive);

        let expected = DragIntent::StartWindowDrag { area: blank };
        assert_eq!(hits.drag_at(100.0, 10.0), expected);
        assert!(hits.drag_at(100.0, 10.0).starts_window_drag());
        assert_eq!(hits.drag_at(100.0, 10.0).area(), Some(blank));

        // `.window_drag(false)` region is a hole in the drag strip.
        assert_eq!(hits.drag_at(30.0, 10.0), DragIntent::NoDrag);
        // Outside the strip and the exclusive right/bottom edges.
        assert_eq!(hits.drag_at(300.0, 10.0), DragIntent::NoDrag);
        assert_eq!(hits.drag_at(200.0, 10.0), DragIntent::NoDrag);
        assert_eq!(hits.drag_at(100.0, 32.0), DragIntent::NoDrag);
        // Left/top edges are inside.
        assert_eq!(hits.drag_at(0.0, 0.0), expected);

        // Only a left press drags the window.
        assert_eq!(
            hits.drag_at_button(100.0, 10.0, PointerButton::Right),
            DragIntent::NoDrag
        );
        assert_eq!(
            hits.drag_at_button(100.0, 10.0, PointerButton::Middle),
            DragIntent::NoDrag
        );
        assert_eq!(
            hits.drag_at_button(100.0, 10.0, PointerButton::Left),
            expected
        );

        // A standalone area carries the same rule.
        let area = WindowDragArea::new(Rect::new(0.0, 0.0, 10.0, 10.0));
        assert_eq!(
            area.drag_at(5.0, 5.0),
            DragIntent::StartWindowDrag { area: AreaId(0) }
        );
        assert_eq!(
            area.window_drag(false).drag_at(5.0, 5.0),
            DragIntent::NoDrag
        );
    }

    // PIN 2: interactive controls win over an overlapping drag area regardless
    // of declaration order — a toolbar button must not move the window.
    #[test]
    fn control_swallows_press_regardless_of_declaration_order() {
        let button = Rect::new(8.0, 4.0, 60.0, 28.0);

        let mut drag_first = DragAreaSet::new();
        let strip = drag_first.drag_area(Rect::new(0.0, 0.0, 320.0, 40.0));
        let button_id = drag_first.control(button);
        assert_eq!(
            drag_first.drag_at(20.0, 12.0),
            DragIntent::Control { area: button_id }
        );
        assert_eq!(
            drag_first.drag_at(200.0, 12.0),
            DragIntent::StartWindowDrag { area: strip }
        );

        let mut control_first = DragAreaSet::new();
        let button_id = control_first.control(button);
        control_first.drag_area(Rect::new(0.0, 0.0, 320.0, 40.0));
        assert_eq!(
            control_first.drag_at(20.0, 12.0),
            DragIntent::Control { area: button_id }
        );

        // An empty set and non-finite points are harmless.
        assert_eq!(DragAreaSet::new().drag_at(1.0, 1.0), DragIntent::NoDrag);
        assert_eq!(drag_first.drag_at(f32::NAN, 12.0), DragIntent::NoDrag);
        assert_eq!(drag_first.drag_at(f32::INFINITY, 12.0), DragIntent::NoDrag);
    }

    // PIN 3: validation rejects NaN/infinite/negative radius and broken shadows;
    // `shadow: bool` folds into the exact default blur/offset and `false` removes
    // the shadow entirely. A custom shadow is preserved byte-for-byte.
    #[test]
    fn csd_spec_validates_and_folds_shadow_flag() {
        let plain = csd_spec(12.0, false).expect("valid");
        assert_eq!(plain.corner_radius, 12.0);
        assert_eq!(plain.shadow, None);
        assert_eq!(plain.validate(), Ok(()));

        let shadowed = csd_spec(12.0, true).expect("valid");
        assert_eq!(shadowed, CsdSpec::new(12.0, true).unwrap());
        let shadow = shadowed.shadow.expect("shadow: true sets a shadow");
        assert_eq!(shadow.blur, DEFAULT_SHADOW_BLUR);
        assert_eq!((shadow.offset_x, shadow.offset_y), (0.0, 8.0));
        assert_eq!(shadow, Shadow::default());
        assert_eq!(shadow.padding(), 24.0);
        // Shadow changes painting only, not the corner radius.
        assert_eq!(shadowed.corner_radius, plain.corner_radius);

        let custom = Shadow::new(8.0, -4.0, 5.0);
        let with = csd_spec_with_shadow(20.0, custom).expect("valid");
        assert_eq!(with.shadow, Some(custom));
        assert_eq!(with.shadow.expect("custom shadow").padding(), 13.0);
        assert_eq!(CsdSpec::with_shadow(20.0, custom).unwrap(), with);

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                csd_spec(bad, false),
                Err(CsdSpecError::NonFiniteCornerRadius)
            );
        }
        assert_eq!(
            csd_spec(-1.0, true),
            Err(CsdSpecError::NegativeCornerRadius)
        );
        // Radius errors win over shadow errors when both are invalid.
        assert_eq!(
            csd_spec(-1.0, true).unwrap_err().to_string(),
            "corner radius must be non-negative"
        );

        assert_eq!(
            csd_spec_with_shadow(4.0, Shadow::new(f32::NAN, 0.0, 0.0)),
            Err(CsdSpecError::NonFiniteShadowBlur)
        );
        assert_eq!(
            csd_spec_with_shadow(4.0, Shadow::new(-2.0, 0.0, 0.0)),
            Err(CsdSpecError::NegativeShadowBlur)
        );
        assert_eq!(
            csd_spec_with_shadow(4.0, Shadow::new(4.0, f32::INFINITY, 0.0)),
            Err(CsdSpecError::NonFiniteShadowOffset)
        );
        assert_eq!(
            csd_spec_with_shadow(4.0, Shadow::new(4.0, 0.0, f32::NAN)),
            Err(CsdSpecError::NonFiniteShadowOffset)
        );
        // A hand-built invalid spec cannot be smuggled past validate().
        let broken = CsdSpec {
            corner_radius: 4.0,
            shadow: Some(Shadow::new(-1.0, 0.0, 0.0)),
        };
        assert_eq!(broken.validate(), Err(CsdSpecError::NegativeShadowBlur));
    }

    // PIN 4: the rounded-corner cutout is part of hit testing — transparent CSD
    // corners cannot start a drag, while the arc interior can. Shadow does not
    // change the visible shape, and a radius of 0 leaves corners draggable.
    #[test]
    fn corner_cutout_blocks_drag_in_transparent_corners() {
        let mut window = CsdWindow::new(200.0, 80.0, 12.0, true).expect("valid");
        assert_eq!(window.size(), (200.0, 80.0));
        assert_eq!(window.csd_spec().corner_radius, 12.0);
        window
            .drag_areas_mut()
            .drag_area(Rect::new(0.0, 0.0, 200.0, 32.0));

        // Outside the rounded arc at the top-left corner: no drag.
        assert!(
            window
                .csd_spec()
                .outside_visible_shape(0.0, 0.0, 200.0, 80.0)
        );
        assert_eq!(window.drag_at(0.0, 0.0), DragIntent::NoDrag);
        assert_eq!(window.drag_at(2.0, 2.0), DragIntent::NoDrag);
        // Inside the arc and along the tangent edge: drag proceeds.
        assert!(
            !window
                .csd_spec()
                .outside_visible_shape(6.0, 6.0, 200.0, 80.0)
        );
        assert_eq!(
            window.drag_at(6.0, 6.0),
            DragIntent::StartWindowDrag { area: AreaId(1) }
        );
        assert_eq!(
            window.drag_at(20.0, 10.0),
            DragIntent::StartWindowDrag { area: AreaId(1) }
        );
        // Bottom-right corner is cut out too (even though no drag area covers it).
        assert!(
            window
                .csd_spec()
                .outside_visible_shape(199.0, 79.0, 200.0, 80.0)
        );

        // `shadow: false` yields the same shape: shadow never gates hit testing.
        let flat = CsdWindow::new(200.0, 80.0, 12.0, false).expect("valid");
        assert!(flat.csd_spec().outside_visible_shape(0.0, 0.0, 200.0, 80.0));
        assert_eq!(flat.csd_spec().corner_radius, 12.0);

        // Radius 0: square corners are visible and draggable.
        let mut square = CsdWindow::new(200.0, 80.0, 0.0, false).expect("valid");
        square
            .drag_areas_mut()
            .drag_area(Rect::new(0.0, 0.0, 200.0, 32.0));
        assert!(
            !square
                .csd_spec()
                .outside_visible_shape(0.0, 0.0, 200.0, 80.0)
        );
        assert_eq!(
            square.drag_at(0.0, 0.0),
            DragIntent::StartWindowDrag { area: AreaId(1) }
        );
    }

    // PIN 5: the shader-facing radius is clamped to half the shorter side, the
    // cutout test is finite-safe, and degenerate window sizes are rejected.
    #[test]
    fn geometry_clamps_and_rejects_degenerate_sizes() {
        let spec = csd_spec(999.0, false).expect("over-large radius is still valid");
        assert_eq!(spec.effective_corner_radius(100.0, 40.0), 20.0);
        assert_eq!(spec.effective_corner_radius(40.0, 100.0), 20.0);
        assert_eq!(spec.effective_corner_radius(0.0, 40.0), 0.0);
        assert_eq!(spec.effective_corner_radius(f32::NAN, 40.0), 0.0);
        assert_eq!(spec.effective_corner_radius(-10.0, 40.0), 0.0);

        // Out-of-window / non-finite points are outside the visible shape, and
        // never start a drag on a window whose drag area covers everything.
        assert!(spec.outside_visible_shape(-1.0, 5.0, 100.0, 40.0));
        assert!(spec.outside_visible_shape(100.0, 5.0, 100.0, 40.0));
        assert!(spec.outside_visible_shape(f32::NAN, 5.0, 100.0, 40.0));
        assert!(spec.outside_visible_shape(5.0, 5.0, f32::NAN, 40.0));

        for (w, h) in [
            (f32::NAN, 40.0),
            (100.0, f32::INFINITY),
            (0.0, 40.0),
            (100.0, -1.0),
        ] {
            assert_eq!(
                CsdWindow::new(w, h, 4.0, false).unwrap_err(),
                CsdSpecError::InvalidWindowSize
            );
        }
        // Invalid spec wins over invalid size when both are supplied.
        assert_eq!(
            CsdWindow::new(f32::NAN, 40.0, -1.0, false).unwrap_err(),
            CsdSpecError::NegativeCornerRadius
        );
    }

    // PIN 6: ids are stable, distinct and never reused; the declared-area views
    // expose exactly what was registered, so a host can map ids to widgets.
    #[test]
    fn area_ids_are_stable_distinct_and_never_reused() {
        let mut hits = DragAreaSet::new();
        let a = hits.window_drag(Rect::new(0.0, 0.0, 10.0, 10.0), true);
        let b = hits.control(Rect::new(20.0, 0.0, 10.0, 10.0));
        let c = hits.drag_area(Rect::new(40.0, 0.0, 10.0, 10.0));
        assert_eq!((a.get(), b.get(), c.get()), (1, 2, 3));
        assert_eq!(hits.drag_areas().len(), 2);
        assert_eq!(hits.controls().len(), 1);
        assert_eq!(a.to_string(), "area-1");

        // Re-applying a modifier through a fresh registration gets a new id;
        // earlier ids keep pointing at their original areas.
        let d = hits.window_drag(Rect::new(60.0, 0.0, 10.0, 10.0), false);
        assert_eq!(d.get(), 4);
        assert_eq!(
            hits.drag_at(5.0, 5.0),
            DragIntent::StartWindowDrag { area: a }
        );
        assert_eq!(
            hits.drag_at(45.0, 5.0),
            DragIntent::StartWindowDrag { area: c }
        );
        assert_eq!(hits.drag_at(25.0, 5.0), DragIntent::Control { area: b });
        assert_eq!(hits.drag_at(65.0, 5.0), DragIntent::NoDrag);
        assert_eq!(hits.drag_at(5.0, 5.0).area(), Some(a));
    }

    #[test]
    fn resize_edge_at_classifies_edges_corners_and_rejects_invalid() {
        let (w, h, b) = (400.0, 300.0, DEFAULT_RESIZE_BORDER);
        assert_eq!(
            resize_edge_at(0.0, 0.0, w, h, b),
            Some(ResizeEdge::NorthWest)
        );
        assert_eq!(
            resize_edge_at(399.0, 1.0, w, h, b),
            Some(ResizeEdge::NorthEast)
        );
        assert_eq!(
            resize_edge_at(1.0, 299.0, w, h, b),
            Some(ResizeEdge::SouthWest)
        );
        assert_eq!(
            resize_edge_at(399.0, 299.0, w, h, b),
            Some(ResizeEdge::SouthEast)
        );
        assert_eq!(resize_edge_at(200.0, 2.0, w, h, b), Some(ResizeEdge::North));
        assert_eq!(
            resize_edge_at(200.0, 297.0, w, h, b),
            Some(ResizeEdge::South)
        );
        assert_eq!(resize_edge_at(2.0, 150.0, w, h, b), Some(ResizeEdge::West));
        assert_eq!(
            resize_edge_at(397.0, 150.0, w, h, b),
            Some(ResizeEdge::East)
        );
        assert_eq!(resize_edge_at(200.0, 150.0, w, h, b), None);
        assert_eq!(resize_edge_at(-1.0, 150.0, w, h, b), None);
        assert_eq!(resize_edge_at(400.0, 150.0, w, h, b), None);
        assert_eq!(resize_edge_at(f32::NAN, 1.0, w, h, b), None);
        assert_eq!(resize_edge_at(1.0, 1.0, w, h, 0.0), None);
        let win = CsdWindow::new(w, h, 12.0, false).expect("valid");
        assert_eq!(win.resize_edge_at(2.0, 150.0, b), Some(ResizeEdge::West));
    }
}
