    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-8, "{a} != {b}");
    }

    #[test]
    fn object_transforms_compose_in_order_and_round_trip_through_inverse() {
        let local_to_world = Transform2D::from_scale(2.0, 0.5)
            .then(Transform2D::from_rotation(0.37))
            .then(Transform2D::from_translation(Point2::new(120.0, -35.0)));
        let local = Point2::new(-18.5, 92.25);
        let world = local_to_world.transform_point(local);
        let restored = local_to_world.inverse().unwrap().transform_point(world);
        close(restored.x, local.x);
        close(restored.y, local.y);

        let vector = local_to_world.transform_vector(Point2::new(1.0, 0.0));
        let origin = local_to_world.transform_point(Point2::ZERO);
        let endpoint = local_to_world.transform_point(Point2::new(1.0, 0.0));
        close(vector.x, endpoint.x - origin.x);
        close(vector.y, endpoint.y - origin.y);
    }

    #[test]
    fn singular_object_transform_has_no_inverse() {
        assert!(Transform2D::from_scale(1.0, 0.0).inverse().is_none());
    }

    #[test]
    fn object_transform_around_pivot_keeps_anchor_fixed() {
        let pivot = Point2::new(24.0, -17.0);
        let transform = Transform2D::around(
            pivot,
            Transform2D::from_scale(1.8, 0.7).then(Transform2D::from_rotation(0.6)),
        );
        let mapped = transform.transform_point(pivot);
        close(mapped.x, pivot.x);
        close(mapped.y, pivot.y);
    }

    #[test]
    fn camera_affine_can_join_object_transforms() {
        let camera = Camera2D::new(Point2::new(10.0, -8.0), 1.75)
            .with_rotation(0.2)
            .transform(640.0, 480.0);
        let object = Transform2D::from_translation(Point2::new(45.0, 18.0))
            .then(Transform2D::from_rotation(-0.1));
        let world = Point2::new(12.0, 21.0);
        let expected = camera.world_to_screen(object.transform_point(world));
        let actual = camera
            .to_transform2d()
            .transform_point(object.transform_point(world));
        close(actual.x, expected.x);
        close(actual.y, expected.y);
    }

    #[test]
    fn world_and_screen_coordinates_round_trip_with_rotation_and_zoom() {
        let transform = Camera2D::new(Point2::new(120.0, -35.0), 2.75)
            .with_rotation(0.43)
            .transform(900.0, 600.0);
        let world = Point2::new(-18.5, 92.25);
        let restored = transform.screen_to_world(transform.world_to_screen(world));
        close(restored.x, world.x);
        close(restored.y, world.y);
        let affine = transform.to_affine() * vello::kurbo::Point::new(world.x, world.y);
        let screen = transform.world_to_screen(world);
        close(affine.x, screen.x);
        close(affine.y, screen.y);
    }

    #[test]
    fn anchored_zoom_keeps_the_world_point_under_the_cursor() {
        let transform = Camera2D::new(Point2::new(15.0, 40.0), 1.5)
            .with_rotation(-0.2)
            .transform(800.0, 500.0);
        let cursor = Point2::new(173.0, 411.0);
        let anchor_before = transform.screen_to_world(cursor);
        let zoomed = transform.zoom_at(cursor, 2.0).transform(800.0, 500.0);
        let anchor_after = zoomed.screen_to_world(cursor);
        close(anchor_before.x, anchor_after.x);
        close(anchor_before.y, anchor_after.y);
    }

    #[test]
    fn visible_world_bounds_follow_camera_zoom_and_rotation() {
        let camera = Camera2D::new(Point2::ZERO, 2.0);
        let unrotated = camera.transform(200.0, 100.0).visible_world_bounds();
        assert!((unrotated.0.x + 50.0).abs() < 1e-9);
        assert!((unrotated.0.y + 25.0).abs() < 1e-9);
        assert!((unrotated.1.x - 50.0).abs() < 1e-9);
        assert!((unrotated.1.y - 25.0).abs() < 1e-9);

        let rotated = camera
            .with_rotation(std::f64::consts::FRAC_PI_2)
            .transform(200.0, 100.0)
            .visible_world_bounds();
        assert!((rotated.0.x + 25.0).abs() < 1e-9);
        assert!((rotated.0.y + 50.0).abs() < 1e-9);
        assert!((rotated.1.x - 25.0).abs() < 1e-9);
        assert!((rotated.1.y - 50.0).abs() < 1e-9);
    }

    #[test]
    fn pan_tracks_screen_delta_and_zoom_is_bounded() {
        let transform = Camera2D::default().transform(500.0, 300.0);
        let panned = transform.pan_by(Point2::new(40.0, -25.0));
        assert_eq!(panned.center, Point2::new(-40.0, 25.0));
        assert_eq!(
            transform.zoom_at(Point2::ZERO, 1e9).zoom,
            Camera2D::MAX_ZOOM
        );
        assert_eq!(transform.zoom_at(Point2::ZERO, 0.0).zoom, 1.0);
    }

    #[test]
    fn anchored_zoom_saturates_at_limits_without_overflow_fallback() {
        let transform = Camera2D::new(Point2::ZERO, 2.0).transform(800.0, 500.0);
        assert_eq!(
            transform.zoom_at(Point2::ZERO, f64::MAX).zoom,
            Camera2D::MAX_ZOOM
        );
        assert_eq!(
            transform.zoom_at(Point2::ZERO, f64::MIN_POSITIVE).zoom,
            Camera2D::MIN_ZOOM
        );
    }

    #[test]
    fn extreme_finite_coordinates_keep_canvas_mappings_finite() {
        let transform = Camera2D::new(Point2::new(-f64::MAX, f64::MAX), Camera2D::MIN_ZOOM)
            .with_rotation(0.7)
            .transform(800.0, 600.0);
        let screen = transform.world_to_screen(Point2::new(f64::MAX, -f64::MAX));
        let world = transform.screen_to_world(Point2::new(f64::MAX, -f64::MAX));
        let panned = transform.pan_by(Point2::new(f64::MAX, -f64::MAX));
        for value in [
            screen.x,
            screen.y,
            world.x,
            world.y,
            panned.center.x,
            panned.center.y,
        ] {
            assert!(
                value.is_finite(),
                "non-finite camera mapping result: {value}"
            );
        }

        let fit = Camera2D {
            center: Point2::ZERO,
            zoom: 1.0,
            rotation: f64::NAN,
        }
        .fit_bounds(Point2::ZERO, Point2::new(100.0, 80.0), 800.0, 600.0, 16.0);
        assert_eq!(fit.rotation, 0.0);
        assert!(fit.zoom.is_finite());
    }

    #[test]
    fn non_finite_mapping_inputs_are_treated_as_zero_coordinates() {
        let transform = Camera2D::new(Point2::new(10.0, 20.0), 2.0).transform(100.0, 100.0);
        let invalid = Point2::new(f64::NAN, f64::INFINITY);
        assert_eq!(
            transform.world_to_screen(invalid),
            transform.world_to_screen(Point2::ZERO)
        );
        assert_eq!(
            transform.screen_to_world(invalid),
            transform.screen_to_world(Point2::ZERO)
        );
        assert_eq!(transform.world_vector_to_screen(invalid), Point2::ZERO);
        assert_eq!(transform.screen_vector_to_world(invalid), Point2::ZERO);
    }

    #[test]
    fn fit_bounds_keeps_center_finite_for_large_finite_coordinates() {
        let camera = Camera2D::default().fit_bounds(
            Point2::new(1.0e308, 1.0e308),
            Point2::new(1.2e308, 1.2e308),
            800.0,
            600.0,
            16.0,
        );
        assert!(camera.center.x.is_finite());
        assert!(camera.center.y.is_finite());
        assert!(camera.zoom.is_finite());
        assert!((camera.center.x / 1.0e308 - 1.1).abs() < 1e-12);
        assert!((camera.center.y / 1.0e308 - 1.1).abs() < 1e-12);
    }
