use super::*;

/// Build the reference grid used by the placement + resize pins:
/// rows gutter(1) / content(4) / footer(1) = 6 fr,
/// cols nav(1) / main(3) / aside(1) = 5 fr.
fn reference_grid() -> NamedGrid {
    NamedGrid::new(
        vec![
            Track::new("gutter", 1.0),
            Track::new("content", 4.0),
            Track::new("footer", 1.0),
        ],
        vec![
            Track::new("nav", 1.0),
            Track::new("main", 3.0),
            Track::new("aside", 1.0),
        ],
    )
}

fn close(got: f64, want: f64, label: &str) {
    assert!(
        (got - want).abs() <= 1.0e-9 * want.abs().max(1.0),
        "{label}: got {got}, want {want}"
    );
}

/// PIN (REQ-563 completion condition — named placement): areas are declared
/// by *named* rows/cols with unequal weights, may span several cells, and a
/// widget assigned to a named area resolves to the exact expected rect.
/// An index-only grid, an equal-track grid, or an area that always covers a
/// single cell all fail these exact numbers.
#[test]
fn named_placement_resolves_exact_weighted_rects() {
    let mut grid = reference_grid();
    assert_eq!(grid.row_index("content"), Some(1));
    assert_eq!(grid.col_index("aside"), Some(2));
    assert_eq!(grid.row_index("missing"), None);

    // content: row "content" alone (1/6..5/6), col "main" alone (1/5..4/5).
    let content = grid
        .define_area("content", "content", "content", "main", "main")
        .unwrap();
    close(content.row_span.start, 1.0 / 6.0, "content row start");
    close(content.row_span.end, 5.0 / 6.0, "content row end");
    close(content.col_span.start, 1.0 / 5.0, "content col start");
    close(content.col_span.end, 4.0 / 5.0, "content col end");

    // header: 1 row but ALL three columns — a genuine multi-cell region.
    let header = grid
        .define_area("header", "gutter", "gutter", "nav", "aside")
        .unwrap();
    close(header.col_span.len(), 1.0, "header spans three columns");
    close(header.row_span.len(), 1.0 / 6.0, "header is one row");

    // sidebar: two rows ("content" + "footer") and the single "nav" column.
    let sidebar = grid
        .define_area("sidebar", "content", "footer", "nav", "nav")
        .unwrap();
    close(sidebar.row_span.len(), 5.0 / 6.0, "two rows (4fr + 1fr)");
    close(sidebar.col_span.len(), 1.0 / 5.0, "one column");

    grid.place("chart", "content").unwrap();
    grid.place("toolbar", "header").unwrap();
    assert_eq!(grid.area_of("chart"), Some("content"));
    assert_eq!(grid.area_of("toolbar"), Some("header"));

    let bounds = grid.resolve_bounds(Rect::new(0.0, 0.0, 1000.0, 600.0), grid.areas());
    assert_eq!(bounds.len(), 3);
    assert_eq!(bounds[0].name, "content");
    close(bounds[0].rect.x, 200.0, "content x");
    close(bounds[0].rect.y, 100.0, "content y");
    close(bounds[0].rect.width, 600.0, "content width");
    close(bounds[0].rect.height, 400.0, "content height");
    assert_eq!(bounds[1].name, "header");
    close(bounds[1].rect.width, 1000.0, "header width (3 cells)");
    close(bounds[1].rect.height, 100.0, "header height");
    assert_eq!(bounds[2].name, "sidebar");
    close(bounds[2].rect.x, 0.0, "sidebar x");
    close(bounds[2].rect.width, 200.0, "sidebar width");
    close(bounds[2].rect.height, 500.0, "sidebar height (2 cells)");

    // The free function and the method agree.
    assert_eq!(
        bounds,
        resolve_bounds(Rect::new(0.0, 0.0, 1000.0, 600.0), grid.areas())
    );
}

/// PIN (REQ-563 completion condition — resize stability): the widget->area
/// assignment and the normalized spans are unchanged across a resize, while
/// the resolved rects scale with the viewport (uniform AND non-uniform).
/// An implementation that snapshots pixel rects at placement time, or keys
/// the assignment by rect, fails here.
#[test]
fn assignment_survives_uniform_and_nonuniform_resize() {
    let mut grid = reference_grid();
    grid.define_area("content", "content", "content", "main", "main")
        .unwrap();
    grid.define_area("header", "gutter", "gutter", "nav", "aside")
        .unwrap();
    grid.place("chart", "content").unwrap();
    grid.place("toolbar", "header").unwrap();

    let placements_before = grid.placements().to_vec();
    let areas_before = grid.areas().to_vec();

    let at_1000 = grid.resolve_placed(Rect::new(0.0, 0.0, 1000.0, 600.0));
    let at_half = grid.resolve_placed(Rect::new(0.0, 0.0, 500.0, 300.0));
    let at_wide = grid.resolve_placed(Rect::new(0.0, 0.0, 800.0, 900.0));

    // Assignment is keyed by name and untouched by any resolution.
    assert_eq!(grid.placements(), placements_before.as_slice());
    assert_eq!(grid.areas(), areas_before.as_slice());
    assert_eq!(grid.area_of("chart"), Some("content"));
    assert_eq!(grid.area_of("toolbar"), Some("header"));

    // Uniform halving: every rect component halves, spans identical.
    assert_eq!(at_half.len(), 2);
    for (big, small) in at_1000.iter().zip(&at_half) {
        assert_eq!(big.widget, small.widget);
        assert_eq!(big.area, small.area);
        assert_eq!(big.row_span, small.row_span);
        assert_eq!(big.col_span, small.col_span);
        close(small.rect.x, big.rect.x * 0.5, "half x");
        close(small.rect.y, big.rect.y * 0.5, "half y");
        close(small.rect.width, big.rect.width * 0.5, "half width");
        close(small.rect.height, big.rect.height * 0.5, "half height");
    }
    close(at_half[0].rect.x, 100.0, "half content x");
    close(at_half[0].rect.width, 300.0, "half content width");

    // Non-uniform resize: x/width track the new width, y/height the height.
    close(at_wide[0].rect.x, 160.0, "wide content x");
    close(at_wide[0].rect.width, 480.0, "wide content width");
    close(at_wide[0].rect.y, 150.0, "wide content y");
    close(at_wide[0].rect.height, 600.0, "wide content height");
    close(
        at_wide[1].rect.width,
        800.0,
        "wide header still spans all cols",
    );
    close(at_wide[1].rect.height, 150.0, "wide header height");

    // Re-assignment is by name; it also survives a later resize.
    grid.place("chart", "header").unwrap();
    assert_eq!(grid.area_of("chart"), Some("header"));
    let after = grid.resolve_placed(Rect::new(0.0, 0.0, 500.0, 300.0));
    let chart = after.iter().find(|p| p.widget == "chart").unwrap();
    close(chart.rect.width, 500.0, "chart moved to multi-cell header");
    assert_eq!(grid.unplace("chart"), Some("header".to_string()));
    assert_eq!(grid.area_of("chart"), None);
    assert!(grid.unplace("chart").is_none());
}

/// PIN: hostile declarations and non-finite viewports never produce a
/// NaN/infinite rect, a reversed span, or a placement into a phantom area.
#[test]
fn hostile_input_fails_closed() {
    let mut grid = reference_grid();
    assert_eq!(
        grid.define_area("bad", "nav", "content", "main", "main"),
        Err(GridError::UnknownTrack("nav".to_string()))
    );
    assert_eq!(
        grid.define_area("bad", "footer", "gutter", "main", "main"),
        Err(GridError::ReversedRange {
            axis: "row",
            first: "footer".to_string(),
            last: "gutter".to_string(),
        })
    );
    assert_eq!(
        grid.define_area("dup", "gutter", "gutter", "nav", "nav"),
        Ok(GridArea::new(
            "dup",
            Span::new(0.0, 1.0 / 6.0),
            Span::new(0.0, 1.0 / 5.0)
        ))
    );
    assert_eq!(
        grid.define_area("dup", "gutter", "gutter", "nav", "nav"),
        Err(GridError::DuplicateArea("dup".to_string()))
    );
    assert_eq!(
        grid.place("ghost", "nowhere"),
        Err(GridError::UnknownArea("nowhere".to_string()))
    );
    assert_eq!(grid.place("", "dup"), Err(GridError::EmptyName));

    // Non-finite viewport and hostile spans yield finite, contained rects.
    let hostile = [
        GridArea::new(
            "nan",
            Span::new(f64::NAN, 0.5),
            Span::new(0.0, f64::INFINITY),
        ),
        GridArea::new("reversed", Span::new(0.8, 0.2), Span::new(-1.0, 2.0)),
    ];
    let rects = resolve_bounds(Rect::new(f64::NAN, 1.0, -50.0, f64::INFINITY), &hostile);
    assert_eq!(rects.len(), 2);
    for b in &rects {
        assert!(b.rect.is_finite(), "finite rect: {:?}", b.rect);
        assert!(b.row_span.sanitized().start <= b.row_span.sanitized().end);
        assert!(b.col_span.sanitized().start <= b.col_span.sanitized().end);
        assert!(b.rect.width >= 0.0 && b.rect.height >= 0.0);
    }
    assert!(resolve_bounds(Rect::new(0.0, 0.0, 10.0, 10.0), &[]).is_empty());

    // All-zero weights fall back to equal tracks rather than dividing by 0.
    let mut flat = NamedGrid::new(
        vec![Track::new("a", 0.0), Track::new("b", f64::NAN)],
        vec![Track::new("x", -1.0), Track::new("y", 0.0)],
    );
    let area = flat.define_area("half", "b", "b", "x", "y").unwrap();
    close(area.row_span.start, 0.5, "fallback row start");
    close(area.row_span.end, 1.0, "fallback row end");
    close(area.col_span.len(), 1.0, "fallback covers both cols");
}

/// PIN: a point placed at an area's center remains inside that same area's
/// rect at any viewport size — a lightweight hit-test consistency check on
/// the normalized geometry.
#[test]
fn area_center_hit_stays_inside_across_resize() {
    let mut grid = reference_grid();
    let area = grid
        .define_area("content", "content", "content", "main", "main")
        .unwrap();
    grid.place("chart", "content").unwrap();

    for viewport in [
        Rect::new(0.0, 0.0, 1000.0, 600.0),
        Rect::new(100.0, 50.0, 320.0, 240.0),
        Rect::new(-40.0, 10.0, 1.0, 1.0),
    ] {
        let bounds = grid.resolve_bounds(viewport, std::slice::from_ref(&area));
        let rect = bounds[0].rect;
        let center = Point::new(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
        assert!(rect.contains(center), "center of {area:?} inside {rect:?}");
    }
}
