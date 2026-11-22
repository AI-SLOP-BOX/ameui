//! Pins for src/sdf.rs (split for the 800-line budget).

use super::*;

mod tests {
    use super::*;

    const EPS: f32 = 1e-4;

    /// PIN (REQ-362): primitives are signed (negative inside / positive
    /// outside), vanish on the boundary, and a circle's distance is metric
    /// (gradient magnitude ~= 1, the eikonal property a real SDF needs).
    #[test]
    fn primitives_are_signed_and_metric() {
        let circle = SdfShape::circle(0.0, 0.0, 10.0);
        assert!((sdf_at(circle, 0.0, 0.0) + 10.0).abs() < EPS);
        assert!(sdf_at(circle, 10.0, 0.0).abs() < EPS);
        assert!((sdf_at(circle, 15.0, 0.0) - 5.0).abs() < EPS);
        assert!(is_inside(sdf_at(circle, 9.0, 0.0)));
        assert!(!is_inside(sdf_at(circle, 11.0, 0.0)));

        let boxy = SdfShape::box2d(0.0, 0.0, 10.0, 4.0);
        assert!((sdf_at(boxy, 0.0, 0.0) + 4.0).abs() < EPS); // inside = -min(hx,hy)
        assert!(sdf_at(boxy, 10.0, 0.0).abs() < EPS); // right edge
        assert!((sdf_at(boxy, 13.0, 0.0) - 3.0).abs() < EPS); // outside to the right
        assert!((sdf_at(boxy, 0.0, 7.0) - 3.0).abs() < EPS); // outside above
        assert!(is_inside(sdf_at(boxy, 9.0, 3.0)));
        assert!(!is_inside(sdf_at(boxy, 11.0, 3.0)));

        // Circle SDF is 1-Lipschitz: |d(p) - d(q)| <= |p - q|.
        let a = sdf_at(circle, 3.0, 4.0);
        let b = sdf_at(circle, 6.0, 8.0);
        assert!((a - b).abs() <= 5.0 + EPS);
    }

    /// PIN (REQ-362) — completion condition, part 1: subtract and intersect
    /// classify the overlap band of two circles oppositely. A sign error on
    /// `b` (e.g. using `min` for both) fails these classifications.
    #[test]
    fn subtract_intersect_classify_expected_points() {
        let a = SdfShape::circle(0.0, 0.0, 10.0);
        let b = SdfShape::circle(12.0, 0.0, 10.0);

        let sample = |expr: &SdfExpr, x, y| sdf_expr_at(expr, x, y);
        let a_expr = SdfExpr::shape(a);
        let b_expr = SdfExpr::shape(b);
        let inter = SdfExpr::Intersect(Box::new(a_expr.clone()), Box::new(b_expr.clone()));
        let sub_ab = SdfExpr::Subtract(Box::new(a_expr.clone()), Box::new(b_expr.clone()));
        let sub_ba = SdfExpr::Subtract(Box::new(b_expr.clone()), Box::new(a_expr.clone()));

        // A-only point (origin): inside A, outside B.
        assert!(is_inside(sample(&a_expr, 0.0, 0.0)));
        assert!(!is_inside(sample(&b_expr, 0.0, 0.0)));
        assert!(
            !is_inside(sample(&inter, 0.0, 0.0)),
            "intersect excludes A-only"
        );
        assert!(is_inside(sample(&sub_ab, 0.0, 0.0)), "A-B keeps A-only");

        // Overlap point (midpoint x=6): inside both.
        assert!(
            is_inside(sample(&inter, 6.0, 0.0)),
            "intersect keeps overlap"
        );
        assert!(!is_inside(sample(&sub_ab, 6.0, 0.0)), "A-B removes overlap");
        assert!(!is_inside(sample(&sub_ba, 6.0, 0.0)), "B-A removes overlap");

        // B-only point (x=12): inside B, outside A.
        assert!(is_inside(sample(&sub_ba, 12.0, 0.0)), "B-A keeps B-only");
        assert!(!is_inside(sample(&sub_ab, 12.0, 0.0)));
        assert!(!is_inside(sample(&inter, 12.0, 0.0)));

        // Far point is outside everything.
        assert!(!is_inside(sample(&inter, 40.0, 40.0)));
        assert!(!is_inside(sample(&sub_ab, 40.0, 40.0)));
    }

    /// PIN (REQ-362) — completion condition, part 2: smooth union fuses two
    /// circles that a hard union leaves disconnected, AND its maximum signed
    /// distance along the junction (the centre-to-centre segment) is strictly
    /// lower than the hard union's. The hard union has a positive hump at the
    /// midpoint (a gap); the smooth union's bulge pushes it below zero.
    #[test]
    fn smooth_union_connected_and_lower_junction_max() {
        // radius 10, centres 22 apart -> a 2-unit gap at the midpoint.
        let left = SdfShape::circle(-11.0, 0.0, 10.0);
        let right = SdfShape::circle(11.0, 0.0, 10.0);
        let hard = |x, y| op_union(sdf_at(left, x, y), sdf_at(right, x, y));
        let smooth = |x, y| op_smooth_union(sdf_at(left, x, y), sdf_at(right, x, y), 8.0);

        // Diagnostic: the hard union leaves a positive gap at the midpoint;
        // smooth union bridges it below zero.
        let hard_mid = hard(0.0, 0.0);
        let smooth_mid = smooth(0.0, 0.0);
        assert!(
            (hard_mid - 1.0).abs() < EPS,
            "hard gap should be +1: {hard_mid}"
        );
        assert!(
            smooth_mid < 0.0,
            "smooth union must bridge below zero: {smooth_mid}"
        );
        assert!(smooth_mid < hard_mid);

        // Maximum signed distance along the centre-to-centre junction segment.
        let junction_max_hard = sample_line_max(hard, -11.0, 0.0, 11.0, 0.0, 221);
        let junction_max_smooth = sample_line_max(smooth, -11.0, 0.0, 11.0, 0.0, 221);
        assert!(
            junction_max_hard > 0.0,
            "hard junction has a gap: {junction_max_hard}"
        );
        assert!(
            junction_max_smooth < junction_max_hard,
            "smooth junction max ({junction_max_smooth}) must be lower than hard ({junction_max_hard})"
        );
        assert!(
            junction_max_smooth < 0.0,
            "whole smooth junction must be inside: {junction_max_smooth}"
        );

        // Connectivity on a raster: hard union = two blobs, smooth = one.
        let grid = SdfGrid::with_cell(80, 40, -40.0, -20.0, 1.0);
        let hard_components = connected_components_4(&classify(&rasterize(&grid, &hard)), 80, 40);
        let smooth_components =
            connected_components_4(&classify(&rasterize(&grid, &smooth)), 80, 40);
        assert_eq!(
            hard_components.len(),
            2,
            "hard union must be two regions: {hard_components:?}"
        );
        assert_eq!(
            smooth_components.len(),
            1,
            "smooth union must be one region: {smooth_components:?}"
        );
        assert!(
            smooth_components[0] > hard_components.iter().sum::<usize>(),
            "the smoothed single blob must include both cores plus a bridge"
        );
    }

    /// Helper: max of `f` along the segment from `(x0,y0)` to `(x1,y1)` with
    /// `steps` samples (inclusive).
    fn sample_line_max<F: Fn(f32, f32) -> f32>(
        f: F,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        steps: usize,
    ) -> f32 {
        let n = (steps - 1) as f32;
        (0..steps)
            .map(|i| {
                let t = i as f32 / n;
                f(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)
            })
            .fold(f32::NEG_INFINITY, f32::max)
    }

    /// PIN (REQ-362): smooth-min is bounded by `min` above and `min - k/4`
    /// below, equals `min` for `k <= 0`, and hits its exact lower bound when
    /// the two fields are equal. A wrong blend coefficient fails these.
    #[test]
    fn smooth_union_bounds_and_degenerate_k() {
        for (a, b) in [(2.0_f32, 5.0), (-3.0, 1.0), (0.0, 0.0), (7.0, 7.0)] {
            let m = a.min(b);
            let k = 8.0;
            let s = op_smooth_union(a, b, k);
            assert!(s <= m + EPS, "smooth must not exceed min: {s} > {m}");
            assert!(s >= m - k / 4.0 - EPS, "smooth below lower bound: {s}");
            assert!((op_smooth_union(a, b, 0.0) - m).abs() < EPS);
            assert!((op_smooth_union(a, b, -4.0) - m).abs() < EPS);
        }
        assert!((op_smooth_union(7.0, 7.0, 8.0) - 5.0).abs() < EPS); // min - k/4
    }

    /// PIN (REQ-362): normals point radially outward on a circle and the field
    /// behaves like a true distance (unit gradient) along an axis.
    #[test]
    fn normal_points_outward() {
        let circle = SdfShape::circle(0.0, 0.0, 10.0);
        let field = |x, y| sdf_at(circle, x, y);
        let (nx, ny) = normal_at(field, 10.0, 0.0, 0.01);
        assert!(
            (nx - 1.0).abs() < 0.01 && ny.abs() < 0.01,
            "normal at +x: {nx},{ny}"
        );
        let (nx, ny) = normal_at(field, 0.0, 10.0, 0.01);
        assert!(
            (ny - 1.0).abs() < 0.01 && nx.abs() < 0.01,
            "normal at +y: {nx},{ny}"
        );
        let (nx, ny) = normal_at(field, -10.0, 0.0, 0.01);
        assert!(
            (nx + 1.0).abs() < 0.01 && ny.abs() < 0.01,
            "normal at -x: {nx},{ny}"
        );
        // Works on a composed boolean field too (finite unit vector).
        let other = SdfExpr::shape(SdfShape::circle(6.0, 0.0, 10.0));
        let (nx, ny) = normal_at(|x, y| sdf_expr_at(&other, x, y), 6.0, 10.0, 0.01);
        assert!((nx * nx + ny * ny - 1.0).abs() < 0.01);
    }

    /// PIN (REQ-362): anti-aliased coverage is 0.5 on the contour, monotone,
    /// saturates at both ends, and a non-positive width is a hard step.
    #[test]
    fn anti_alias_coverage_profile() {
        let w = 2.0;
        assert!((anti_alias(0.0, w) - 0.5).abs() < EPS);
        assert_eq!(anti_alias(-1.0, w), 1.0);
        assert_eq!(anti_alias(1.0, w), 0.0);
        assert!(anti_alias(-0.5, w) > 0.5 && anti_alias(-0.5, w) < 1.0);
        let mut prev = 1.1;
        for d in [-2.0, -1.0, -0.5, 0.0, 0.5, 1.0, 2.0] {
            let a = anti_alias(d, w);
            assert!(a <= prev, "coverage must not rise: d={d}");
            assert!((0.0..=1.0).contains(&a));
            prev = a;
        }
        assert_eq!(anti_alias(-0.1, 0.0), 1.0);
        assert_eq!(anti_alias(0.1, 0.0), 0.0);
    }

    /// PIN (REQ-362): a transform's forward/inverse round-trip, the metric
    /// rescaling of its distance, and nested `SdfExpr` transform composition.
    #[test]
    fn transform_roundtrip_and_composition() {
        let t = Transform::compose(Transform::translate(100.0, 50.0), Transform::scale(2.0));
        let (wx, wy) = t.to_world(10.0, 0.0);
        assert!((wx - 120.0).abs() < EPS && (wy - 50.0).abs() < EPS);
        let (lx, ly) = t.to_local(wx, wy);
        assert!((lx - 10.0).abs() < EPS && (ly - 0.0).abs() < EPS);

        // Distance in world units = scale * local distance.
        let circle = SdfExpr::shape(SdfShape::circle(0.0, 0.0, 10.0)).transformed(t);
        assert!(sdf_expr_at(&circle, 120.0, 50.0).abs() < EPS); // boundary
        assert!((sdf_expr_at(&circle, 130.0, 50.0) - 10.0).abs() < EPS); // 5 local * 2

        // Rotation matters for a non-square box: a 90°-rotated box measured at
        // world (0, 5) sees local (5, 0) and is inside; without rotation it is
        // outside (past the short half-extent).
        let rotated = SdfExpr::shape(SdfShape::box2d(0.0, 0.0, 10.0, 2.0))
            .transformed(Transform::rotate(std::f32::consts::FRAC_PI_2));
        let plain = SdfExpr::shape(SdfShape::box2d(0.0, 0.0, 10.0, 2.0));
        assert!(is_inside(sdf_expr_at(&rotated, 0.0, 5.0)));
        assert!(!is_inside(sdf_expr_at(&plain, 0.0, 5.0)));

        // Nested transforms compose as a single similarity.
        let nested = SdfExpr::shape(SdfShape::circle(0.0, 0.0, 10.0))
            .transformed(Transform::scale(2.0))
            .transformed(Transform::translate(100.0, 0.0));
        assert!(sdf_expr_at(&nested, 120.0, 0.0).abs() < EPS);
    }

    /// PIN (REQ-362): clip composition keeps only the part of a shape inside
    /// the clip; hostile (NaN / zero-scale) inputs stay finite.
    #[test]
    fn clip_composition_and_finite_safety() {
        let big = SdfExpr::shape(SdfShape::circle(0.0, 0.0, 20.0));
        let clipped = big.clipped(SdfShape::box2d(0.0, 0.0, 8.0, 8.0));
        assert!(is_inside(sdf_expr_at(&clipped, 0.0, 0.0)));
        assert!(
            is_inside(sdf_expr_at(&clipped, 7.0, 0.0)),
            "inside circle and box"
        );
        assert!(
            !is_inside(sdf_expr_at(&clipped, 15.0, 0.0)),
            "inside circle, outside box"
        );
        assert!(
            !is_inside(sdf_expr_at(&clipped, 0.0, 15.0)),
            "outside box vertically"
        );

        let hostile = SdfShape::Circle {
            cx: f32::NAN,
            cy: f32::INFINITY,
            radius: f32::NAN,
        };
        for v in [f32::NAN, f32::INFINITY, -f32::INFINITY, 0.0, 12.0] {
            let d = sdf_at(hostile, v, v);
            assert!(d.is_finite() && d.abs() <= MAX_DIST, "sdf={d}");
        }
        let degenerate =
            SdfExpr::shape(SdfShape::circle(0.0, 0.0, 5.0)).transformed(Transform::scale(f32::NAN));
        let d = sdf_expr_at(&degenerate, 0.0, 0.0);
        assert!(d.is_finite(), "degenerate transform must stay finite: {d}");
        assert!(
            normal_at(|x, y| sdf_expr_at(&degenerate, x, y), 0.0, 0.0, f32::NAN)
                .0
                .is_finite()
        );
    }
}

// Residual (REQ-362): this is the CPU-side pure reference only. There is no
// GPU texture allocation / WGSL paint pass / Vello scene wiring, no widget or
// `.ame` DSL surface, and no upload of these fields to device buffers yet.
// A future host integration can evaluate the same `op_*` formulas per-pixel
// on the GPU; that work is intentionally out of scope for this slice.
