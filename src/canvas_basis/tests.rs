use super::*;

fn close(got: f64, want: f64, eps: f64, label: &str) {
    assert!((got - want).abs() <= eps, "{label}: got {got}, want {want}");
}

fn value_eps(value: f64) -> f64 {
    1.0e-7 * value.abs().max(1.0)
}

/// PIN (REQ-542 completion condition): screen -> value -> screen round-trips
/// under zoom *and* pan on every axis kind, and value -> screen -> value
/// round-trips for every value currently on screen. A camera that scales
/// about the origin, or that loses precision in a non-linear space, fails.
#[test]
fn screen_value_round_trips_under_zoom_and_pan() {
    let spaces = [
        CoordSpace::linear(0.0, 100.0),
        CoordSpace::log(20.0, 20_000.0),
        CoordSpace::time(0.0, 60.0),
        CoordSpace::beat(0.0, 16.0, 480.0),
    ];
    for space in spaces {
        let view = ViewportTransform::new(1000.0)
            .zoom_at(640.0, 3.0)
            .pan_by_screen(-120.0)
            .zoom_at(300.0, 1.7);
        assert!(view.zoom() > 1.0, "{} zoomed in", space.kind().as_str());

        // Every pixel of the viewport maps back to itself exactly.
        for px in [0.0, 1.0, 123.5, 300.0, 500.0, 999.0, 1000.0] {
            let value = view.value_at_screen(px, &space);
            close(
                view.screen_at_value(value, &space),
                px,
                1.0e-6,
                "screen -> value -> screen",
            );
        }

        // Every on-screen value maps back to itself (relative tolerance).
        let range = view.visible_range(&space);
        for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let value = range.start + (range.end - range.start) * fraction;
            let px = view.screen_at_value(value, &space);
            close(
                view.value_at_screen(px, &space),
                value,
                value_eps(value),
                "value -> screen -> value",
            );
        }
    }
}

/// PIN: zoom is anchored at the pointer, not at the viewport center, and a
/// pan keeps the grabbed value under the pointer. Distinct anchors yield
/// distinct preserved values — this rejects a zoom-to-center shortcut.
#[test]
fn zoom_center_and_pan_keep_pointer_value_fixed() {
    let space = CoordSpace::linear(0.0, 100.0);
    let view = ViewportTransform::new(1000.0);

    let at_right = 700.0;
    let before_right = view.value_at_screen(at_right, &space);
    let zoomed_right = view.zoom_at(at_right, 4.0);
    close(
        zoomed_right.value_at_screen(at_right, &space),
        before_right,
        1.0e-9,
        "value under zoom anchor fixed",
    );
    close(zoomed_right.zoom(), 4.0, 1.0e-9, "zoom factor");

    let at_left = 200.0;
    let before_left = view.value_at_screen(at_left, &space);
    let zoomed_left = view.zoom_at(at_left, 4.0);
    close(
        zoomed_left.value_at_screen(at_left, &space),
        before_left,
        1.0e-9,
        "other anchor preserved",
    );
    assert!(
        (zoomed_left.value_at_screen(at_left, &space)
            - zoomed_right.value_at_screen(at_left, &space))
        .abs()
            > 1.0,
        "anchoring at different pixels must differ"
    );

    // Drag the value at x=700 to x=640; it stays under the pointer. Pan
    // needs headroom, so use a zoomed view (at full domain width the
    // window is clamped and cannot move at all).
    let pannable = view.zoom_at(500.0, 4.0);
    let grab_value = pannable.value_at_screen(700.0, &space);
    let dragged = pannable.pan_to_screen(700.0, 640.0);
    close(
        dragged.value_at_screen(640.0, &space),
        grab_value,
        1.0e-9,
        "grabbed value follows pointer",
    );

    // Non-finite / non-positive input is a no-op.
    assert_eq!(view.zoom_at(10.0, f64::NAN), view);
    assert_eq!(view.pan_by_screen(f64::INFINITY), view);
}

/// PIN (REQ-542 completion condition): only items intersecting the current
/// visible value range are drawn. Off-screen items are excluded while
/// straddling and exactly-on-edge items are kept; a reversed drag range
/// behaves identically. A naive "draw all items" host fails this pin.
#[test]
fn only_items_in_visible_range_are_drawn() {
    let space = CoordSpace::linear(0.0, 1000.0);
    let view = ViewportTransform::new(1000.0)
        .zoom_at(500.0, 4.0)
        .pan_by_screen(-50.0);
    let range = view.visible_range(&space);
    close(range.start, 387.5, 1.0e-9, "visible left edge");
    close(range.end, 637.5, 1.0e-9, "visible right edge");

    let items = vec![
        CanvasItem::new(1, 0.0, 100.0, "left"),
        CanvasItem::new(2, 300.0, 400.0, "straddles-left"),
        CanvasItem::new(3, 450.0, 500.0, "inside"),
        CanvasItem::new(4, 600.0, 650.0, "straddles-right"),
        CanvasItem::new(5, 700.0, 900.0, "right"),
        CanvasItem::new(6, 637.5, 637.5, "on-edge-point"),
    ];
    let visible = visible_items(&items, range);
    let ids: Vec<u64> = visible.iter().map(|item| item.id).collect();
    assert_eq!(ids, vec![2, 3, 4, 6]);
    assert!(visible.len() < items.len(), "a subset must be culled");
    assert_eq!(
        visible_items(&items, ValueRange::new(range.end, range.start)).len(),
        visible.len()
    );
    assert_eq!(visible[0].payload, "straddles-left");
}

/// PIN: visible-range culling is value-aware on a log axis too — the window
/// is geometric, not the arithmetic midpoint, and the filter follows it.
#[test]
fn log_visible_range_is_geometric() {
    let space = CoordSpace::log(20.0, 20_000.0);
    let view = ViewportTransform::new(800.0).zoom_at(400.0, 2.0);
    let range = view.visible_range(&space);
    // With a 2x zoom centered on the full domain, the visible window is
    // t = 0.25..0.75. The log scale uses a base-independent ln ratio, so
    // value(min) * (max/min)^t is the correct inverse at each endpoint.
    close(
        range.start,
        20.0 * 1000.0_f64.powf(0.25),
        1.0e-6,
        "log t=0.25",
    );
    close(
        range.end,
        20.0 * 1000.0_f64.powf(0.75),
        1.0e-5,
        "log t=0.75",
    );

    let items: Vec<(f64, f64)> = vec![
        (50.0, 90.0),
        (200.0, 300.0),
        (1_000.0, 1_200.0),
        (5_000.0, 9_000.0),
    ];
    let visible = visible_items(&items, range);
    assert_eq!(visible, vec![&(200.0, 300.0), &(1_000.0, 1_200.0)]);
}

/// PIN: hit testing happens in screen space under zoom. A pixel tolerance
/// remains a pixel tolerance on a log axis (a value-space epsilon would
/// miss), off-screen items are never picked, and the last item in draw
/// order wins an overlap.
#[test]
fn hit_test_under_zoom_uses_screen_geometry() {
    let space = CoordSpace::log(20.0, 20_000.0);
    let full = ViewportTransform::new(1000.0);
    let anchor = full.screen_at_value(1_000.0, &space);
    let view = full.zoom_at(anchor, 4.0);
    let items = vec![
        CanvasItem::new(1, 100.0, 200.0, "low"),
        CanvasItem::new(2, 800.0, 1_200.0, "mid"),
        CanvasItem::new(3, 9_000.0, 12_000.0, "high"),
    ];
    let mid_x = view.screen_at_value(1_000.0, &space);
    assert_eq!(
        hit_test(&items, view, &space, mid_x, 0.0).map(|i| i.id),
        Some(2)
    );
    assert_eq!(
        hit_test(&items, view, &space, mid_x + 6.0, 6.0).map(|i| i.id),
        Some(2)
    );
    assert_eq!(hit_test(&items, view, &space, 5.0, 0.0).map(|i| i.id), None);

    let linear = CoordSpace::linear(0.0, 100.0);
    let overlap = [
        CanvasItem::new(10, 10.0, 60.0, "back"),
        CanvasItem::new(11, 40.0, 90.0, "front"),
    ];
    let x = full.screen_at_value(50.0, &linear);
    assert_eq!(hit_test(&overlap, full, &linear, x, 0.0).unwrap().id, 11);
}

/// PIN: the ruler is derived from the very same viewport transform, so a
/// label stays aligned with content after zoom and pan; ticks are evenly
/// spaced in pixels and carry beat/tick conversions on a beat axis.
#[test]
fn ruler_stays_in_sync_with_content_after_zoom_and_pan() {
    let space = CoordSpace::beat(0.0, 16.0, 480.0);
    let view = ViewportTransform::new(1000.0)
        .zoom_at(500.0, 3.0)
        .pan_by_screen(-30.0);
    let ticks = ruler_ticks(&space, view, 120.0);
    assert!(!ticks.is_empty() && ticks.len() <= MAX_RULER_TICKS);
    for tick in &ticks {
        close(
            tick.screen_x,
            view.screen_at_value(tick.value, &space),
            1.0e-9,
            "ruler/content alignment",
        );
        assert!(view.visible_range(&space).contains(tick.value));
        close(
            space.beat_ticks(tick.value),
            tick.value * 480.0,
            1.0e-9,
            "PPQ",
        );
    }
    let spacing = ticks[1].screen_x - ticks[0].screen_x;
    assert!(spacing >= 120.0 - 1.0e-6 && spacing <= 240.0 + 1.0e-6);
}

/// PIN: axis kinds keep their distinct semantics and all host inputs are
/// finite-safe: NaN bounds, invalid PPQ, bad zoom factors and zero widths.
#[test]
fn axis_semantics_and_non_finite_input_are_safe() {
    let beat = CoordSpace::beat(0.0, 8.0, 480.0);
    assert_eq!(beat.ticks_per_beat(), Some(480.0));
    close(beat.beat_ticks(2.5), 1_200.0, 1.0e-9, "beats -> ticks");
    close(beat.beats_from_ticks(960.0), 2.0, 1.0e-9, "ticks -> beats");
    assert_eq!(beat.kind().as_str(), "beat");

    let time = CoordSpace::time(0.0, 60.0);
    assert_eq!(time.kind(), CoordKind::Time);
    close(time.value_at_t(0.5), 30.0, 1.0e-9, "time midpoint");
    assert_eq!(time.ticks_per_beat(), None);

    close(
        CoordSpace::log(20.0, 20_000.0).value_at_t(0.5),
        (20.0_f64 * 20_000.0).sqrt(),
        1.0e-6,
        "log midpoint is geometric",
    );

    let repaired = CoordSpace::new(f64::NAN, f64::INFINITY, CoordKind::Beat { ppq: -1.0 });
    assert!(repaired.min().is_finite() && repaired.max() > repaired.min());
    assert_eq!(repaired.ticks_per_beat(), Some(DEFAULT_PPQ));
    assert_eq!(ViewportTransform::new(f64::NAN).width_px(), 1.0);
    assert_eq!(
        visible_items(&[(0.0, f64::NAN)], ValueRange::new(0.0, 1.0)).len(),
        1
    );
}
