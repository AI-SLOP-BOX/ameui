// Pure-math helpers and path generation for REQ-441 (smooth corners / squircle).
//
// The math slice exposes two total, side-effect-free helpers:
//   * `smooth_corner_radius` — turn a `0.0..=1.0` corner-smoothing factor into
//     the effective corner radius (1.0x at 0.0, ~1.3x at 1.0), matching the
//     "squircle corner radius" approximation used by Apple-style continuous
//     corner smoothing.
//   * `squircle_distance` — a signed superellipse field
//     `|x/half|^exponent + |y/half|^exponent - 1`, whose zero set is the
//     squircle boundary (`exponent = 4` is the canonical squircle; `2` is a
//     circle). Negative inside, positive outside.
//
// `smooth_rounded_rect_path` turns a smoothing factor into an actual kurbo
// `BezPath`: four cubic Beziers, one per corner. A cubic quarter-corner with
// handle offset `k` has endpoint curvature `2(1-k)/(3 k^2 r)`, so `k = 0.5523`
// is the circular arc (curvature `1/r`, a visible kink against a straight
// edge) and `k -> 1` has zero endpoint curvature — G2 continuous with the
// straight sides, the superellipse-like "continuous corner" look. Interpolating
// `k` by `corner_smoothing` gives a deterministic, strictly monotone shape
// change that the pixel pin can observe.
//
// The DSL (`.clip_shape` / `corner_smoothing:` in `.ame`) is not lowered yet;
// the Rust `View::surface_smoothed` / `View::card_smoothed` constructors are the
// supported entry points today. See the REQ-441 report for the residual.

// The two legacy scalar helpers are retained as the public math reference for
// the request; only the path generator is consumed by the paint path so far.
#![allow(dead_code)]

use vello::kurbo::{BezPath, PathEl, Point};

/// Handle offset for a circular quarter-bezier (`sqrt(2) - 1` scaled so the
/// cubic's midpoint lands on the circle at 45 degrees).
const CIRCULAR_CORNER_K: f64 = 0.5522847498307936;

/// Cubic handle offset for one corner quadrant at a given smoothing factor.
///
/// `0.0` returns the circular-arc offset; `1.0` returns `1.0`, the limit where
/// the corner joins its straight edges with zero curvature (G2 continuous).
/// NaN collapses to `0.0`, out-of-range inputs clamp to `0.0..=1.0`.
pub(crate) fn corner_offset(smoothing: f32) -> f64 {
    let smoothing = if smoothing.is_nan() {
        0.0
    } else {
        smoothing.clamp(0.0, 1.0)
    } as f64;
    CIRCULAR_CORNER_K + (1.0 - CIRCULAR_CORNER_K) * smoothing
}

/// Endpoint curvature of the corner cubic: `2(1-k)/(3 k^2 r)`.
///
/// This is the curvature where the corner meets a straight edge; it tends to
/// zero as smoothing approaches `1.0`, which is precisely the G2 property a
/// circular corner lacks (its curvature jumps from `1/r` to `0`).
pub(crate) fn corner_endpoint_curvature(radius: f64, smoothing: f32) -> f64 {
    let k = corner_offset(smoothing);
    if radius <= 0.0 || k <= 0.0 {
        return 0.0;
    }
    2.0 * (1.0 - k) / (3.0 * k * k * radius)
}

/// Closed `BezPath` for a rectangle with four smooth corners.
///
/// The rectangle is normalized (swapped if necessary) and the radius clamped
/// to half the shorter side. Each corner is one cubic Bezier: `smoothing = 0`
/// reproduces the circular rounded rect, larger values progressively fill the
/// corner and flatten its curvature toward G2 continuity. The path is always a
/// `BezPath`, so callers do not need to branch on the smoothing factor when
/// filling or stroking.
pub(crate) fn smooth_rounded_rect_path(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    radius: f64,
    smoothing: f32,
) -> BezPath {
    let (x0, x1) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (y0, y1) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    let finite = [x0, y0, x1, y1, radius]
        .iter()
        .all(|value| value.is_finite());
    let mut path = BezPath::new();
    if !finite {
        path.move_to(Point::new(x0.max(0.0), y0.max(0.0)));
        path.line_to(Point::new(x1.max(0.0), y0.max(0.0)));
        path.line_to(Point::new(x1.max(0.0), y1.max(0.0)));
        path.line_to(Point::new(x0.max(0.0), y1.max(0.0)));
        path.close_path();
        return path;
    }
    let max_radius = ((x1 - x0).min(y1 - y0) * 0.5).max(0.0);
    let r = radius.clamp(0.0, max_radius);
    if r <= 0.0 {
        path.move_to(Point::new(x0, y0));
        path.line_to(Point::new(x1, y0));
        path.line_to(Point::new(x1, y1));
        path.line_to(Point::new(x0, y1));
        path.close_path();
        return path;
    }
    let k = corner_offset(smoothing);
    let handle = k * r;
    path.move_to(Point::new(x0 + r, y0));
    path.line_to(Point::new(x1 - r, y0));
    // Top-right: (x1-r, y0) -> (x1, y0+r), centre (x1-r, y0+r).
    path.push(PathEl::CurveTo(
        Point::new(x1 - r + handle, y0),
        Point::new(x1, y0 + r - handle),
        Point::new(x1, y0 + r),
    ));
    path.line_to(Point::new(x1, y1 - r));
    // Bottom-right: (x1, y1-r) -> (x1-r, y1), centre (x1-r, y1-r).
    path.push(PathEl::CurveTo(
        Point::new(x1, y1 - r + handle),
        Point::new(x1 - r + handle, y1),
        Point::new(x1 - r, y1),
    ));
    path.line_to(Point::new(x0 + r, y1));
    // Bottom-left: (x0+r, y1) -> (x0, y1-r), centre (x0+r, y1-r).
    path.push(PathEl::CurveTo(
        Point::new(x0 + r - handle, y1),
        Point::new(x0, y1 - r + handle),
        Point::new(x0, y1 - r),
    ));
    path.line_to(Point::new(x0, y0 + r));
    // Top-left: (x0, y0+r) -> (x0+r, y0), centre (x0+r, y0+r).
    path.push(PathEl::CurveTo(
        Point::new(x0, y0 + r - handle),
        Point::new(x0 + r - handle, y0),
        Point::new(x0 + r, y0),
    ));
    path.close_path();
    path
}

/// Closed `BezPath` for a rectangle with independent corner radii
/// (`[top_left, top_right, bottom_right, bottom_left]`).
pub(crate) fn rounded_rect_path_radii(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    radii: [f64; 4],
    smoothing: f32,
) -> BezPath {
    let (x0, x1) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (y0, y1) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    if [x0, y0, x1, y1].iter().any(|value| !value.is_finite()) {
        let mut path = BezPath::new();
        path.move_to(Point::new(x0.max(0.0), y0.max(0.0)));
        path.line_to(Point::new(x1.max(0.0), y0.max(0.0)));
        path.line_to(Point::new(x1.max(0.0), y1.max(0.0)));
        path.line_to(Point::new(x0.max(0.0), y1.max(0.0)));
        path.close_path();
        return path;
    }
    let (width, height) = ((x1 - x0).max(0.0), (y1 - y0).max(0.0));
    let mut radius: [f64; 4] = radii.map(|r| if r.is_finite() { r.max(0.0) } else { 0.0 });
    if width <= 0.0 || height <= 0.0 {
        radius = [0.0; 4];
    } else {
        // Adjacent corners that overlap shrink together, the rule CSS uses for
        // `border-radius`: scale every radius by the smallest ratio needed so
        // each side's pair fits its edge. Without it an oversized radius (for
        // example `radius_top_left: full`, which is PILL_RADIUS) makes the
        // outline fold back over itself.
        let mut scale = 1.0_f64;
        for (a, b, side) in [
            (radius[0], radius[1], width),
            (radius[3], radius[2], width),
            (radius[0], radius[3], height),
            (radius[1], radius[2], height),
        ] {
            let largest = a.max(b);
            if largest <= 0.0 {
                continue;
            }
            // Compute side / (a + b) through the normalized form so two huge
            // finite radii cannot overflow the sum to infinity and collapse
            // the corners to zero instead of scaling them.
            let ratio = (side / largest) / (a / largest + b / largest);
            if ratio < 1.0 {
                scale = scale.min(ratio);
            }
        }
        if scale < 1.0 {
            radius = radius.map(|r| r * scale);
        }
    }
    if radius.iter().all(|r| *r <= 0.0) {
        let mut path = BezPath::new();
        path.move_to(Point::new(x0, y0));
        path.line_to(Point::new(x1, y0));
        path.line_to(Point::new(x1, y1));
        path.line_to(Point::new(x0, y1));
        path.close_path();
        return path;
    }
    let k = corner_offset(smoothing);
    let tl = radius[0];
    let tr = radius[1];
    let br = radius[2];
    let bl = radius[3];
    let mut path = BezPath::new();
    path.move_to(Point::new(x0 + tl, y0));
    path.line_to(Point::new(x1 - tr, y0));
    if tr > 0.0 {
        let h = k * tr;
        path.push(PathEl::CurveTo(
            Point::new(x1 - tr + h, y0),
            Point::new(x1, y0 + tr - h),
            Point::new(x1, y0 + tr),
        ));
    }
    path.line_to(Point::new(x1, y1 - br));
    if br > 0.0 {
        let h = k * br;
        path.push(PathEl::CurveTo(
            Point::new(x1, y1 - br + h),
            Point::new(x1 - br + h, y1),
            Point::new(x1 - br, y1),
        ));
    }
    path.line_to(Point::new(x0 + bl, y1));
    if bl > 0.0 {
        let h = k * bl;
        path.push(PathEl::CurveTo(
            Point::new(x0 + bl - h, y1),
            Point::new(x0, y1 - bl + h),
            Point::new(x0, y1 - bl),
        ));
    }
    path.line_to(Point::new(x0, y0 + tl));
    if tl > 0.0 {
        let h = k * tl;
        path.push(PathEl::CurveTo(
            Point::new(x0, y0 + tl - h),
            Point::new(x0 + tl - h, y0),
            Point::new(x0 + tl, y0),
        ));
    }
    path.close_path();
    path
}

/// Effective corner radius for a continuous ("squircle") corner.
///
/// `smoothing` is clamped into `0.0..=1.0` and linearly interpolated:
/// `radius * (1.0 + 0.3 * smoothing)`. Thus `0.0` returns the original circular
/// radius and `1.0` returns `radius * 1.3`, the standard approximation for the
/// slightly larger radius a superellipse corner needs to look smooth.
///
/// Degenerate inputs collapse to `0.0` (a sharp corner): non-finite / negative
/// radius, and NaN smoothing. `+inf` smoothing saturates to `1.0`, `-inf` to
/// `0.0`. This keeps the helper total and prevents NaN/inf leaking into corner
/// geometry.
pub(crate) fn smooth_corner_radius(radius: f32, smoothing: f32) -> f32 {
    if !radius.is_finite() || radius < 0.0 {
        return 0.0;
    }
    let smoothing = if smoothing.is_nan() {
        0.0
    } else {
        smoothing.clamp(0.0, 1.0)
    };
    radius * (1.0 + 0.3 * smoothing)
}

/// Signed superellipse field for an axis-aligned square of half-extent `half`
/// centered at the origin: `(|x/half|^exponent + |y/half|^exponent) - 1.0`.
///
/// The zero set is the superellipse boundary; the value is negative inside and
/// positive outside. `exponent = 4` is the canonical squircle, `exponent = 2`
/// degenerates to a circle. This is a normalized *field* value, not a Euclidean
/// distance — callers can use its sign / relative magnitude for clipping or
/// antialiasing once the paint path is wired up.
///
/// Finite-safe: non-finite inputs, `half <= 0.0`, and `exponent <= 0.0`
/// collapse to `0.0` (neutral, on-boundary), and an overflowing field is
/// saturated to `f32::MAX` so NaN/inf never escape.
pub(crate) fn squircle_distance(x: f32, y: f32, half: f32, exponent: f32) -> f32 {
    if !x.is_finite()
        || !y.is_finite()
        || !half.is_finite()
        || !exponent.is_finite()
        || half <= 0.0
        || exponent <= 0.0
    {
        return 0.0;
    }
    let nx = (x / half).abs();
    let ny = (y / half).abs();
    let field = nx.powf(exponent) + ny.powf(exponent);
    (field - 1.0).clamp(-f32::MAX, f32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-4;

    /// PIN (REQ-441): smoothing is clamped to `0..=1` and grows the effective
    /// radius from 1.0x (smoothing 0) to 1.3x (smoothing 1). Neutering the
    /// formula to ignore smoothing (e.g. return `radius`) breaks every case
    /// except smoothing == 0.
    #[test]
    fn smooth_corner_radius_clamps_and_increases_radius() {
        let radius = 16.0;
        // Endpoints.
        assert!((smooth_corner_radius(radius, 0.0) - radius).abs() <= EPS);
        assert!((smooth_corner_radius(radius, 1.0) - radius * 1.3).abs() <= EPS);
        // Intermediate 0.6 factor (the REQ completion condition) -> 1.18x.
        assert!((smooth_corner_radius(radius, 0.6) - radius * 1.18).abs() <= EPS);
        // Clamping: below 0 behaves like 0, above 1 like 1, +inf like 1, NaN like 0.
        assert!((smooth_corner_radius(radius, -2.0) - radius).abs() <= EPS);
        assert!((smooth_corner_radius(radius, 2.0) - radius * 1.3).abs() <= EPS);
        assert!((smooth_corner_radius(radius, f32::INFINITY) - radius * 1.3).abs() <= EPS);
        assert!((smooth_corner_radius(radius, f32::NEG_INFINITY) - radius).abs() <= EPS);
        assert!((smooth_corner_radius(radius, f32::NAN) - radius).abs() <= EPS);
        // Strictly increasing across the valid range.
        let mut previous = smooth_corner_radius(radius, 0.0);
        for smoothing in [0.1_f32, 0.25, 0.5, 0.75, 0.9, 1.0] {
            let current = smooth_corner_radius(radius, smoothing);
            assert!(
                current > previous,
                "smooth_corner_radius must increase with smoothing: {current} <= {previous}"
            );
            previous = current;
        }
        // Degenerate radius collapses to a sharp corner.
        assert_eq!(smooth_corner_radius(-4.0, 0.5), 0.0);
        assert_eq!(smooth_corner_radius(f32::NAN, 0.5), 0.0);
        assert_eq!(smooth_corner_radius(f32::INFINITY, 0.5), 0.0);
    }

    /// PIN (REQ-441): the superellipse field is zero at the boundary, negative
    /// inside, and positive outside — independent of the exponent.
    #[test]
    fn squircle_distance_sign_at_axes_and_corner() {
        let h = 10.0;
        for exponent in [2.0_f32, 4.0, 8.0] {
            assert!(squircle_distance(h, 0.0, h, exponent).abs() <= EPS);
            assert!(squircle_distance(0.0, h, h, exponent).abs() <= EPS);
            assert!((squircle_distance(0.0, 0.0, h, exponent) + 1.0).abs() <= EPS);
            assert!((squircle_distance(h, h, h, exponent) - 1.0).abs() <= EPS);
        }
    }

    /// PIN (REQ-441): for a fixed point the field is monotone in the exponent —
    /// decreasing (deeper inside) for interior points near an axis/corner and
    /// increasing for exterior points. Neutering the exponent (e.g. ignoring
    /// it, or hard-coding a circle) collapses the progression and breaks these
    /// inequalities.
    #[test]
    fn squircle_distance_is_monotonic_in_exponent() {
        let h = 1.0;
        let exponents = [2.0_f32, 3.0, 4.0, 6.0, 8.0, 16.0];

        // Interior points (|p| < h): a higher exponent pushes the field down.
        for (x, y) in [(0.5_f32, 0.0_f32), (0.5, 0.5), (0.0, 0.8)] {
            let mut previous = squircle_distance(x, y, h, exponents[0]);
            for exponent in &exponents[1..] {
                let current = squircle_distance(x, y, h, *exponent);
                assert!(
                    current <= previous + EPS,
                    "interior ({x}, {y}) must be non-increasing in exponent: {current} > {previous} (n={exponent})"
                );
                previous = current;
            }
        }

        // Exterior points (|p| > h): a higher exponent pushes the field up.
        for (x, y) in [(2.0_f32, 0.0_f32), (1.5, 1.5), (0.0, 3.0)] {
            let mut previous = squircle_distance(x, y, h, exponents[0]);
            for exponent in &exponents[1..] {
                let current = squircle_distance(x, y, h, *exponent);
                assert!(
                    current >= previous - EPS,
                    "exterior ({x}, {y}) must be non-decreasing in exponent: {current} < {previous} (n={exponent})"
                );
                previous = current;
            }
        }
    }

    /// PIN (REQ-441): degenerate inputs never leak NaN/inf into the field, and
    /// an extreme exponent saturates instead of overflowing to infinity.
    #[test]
    fn squircle_distance_is_finite_safe() {
        assert_eq!(squircle_distance(f32::NAN, 0.0, 1.0, 4.0), 0.0);
        assert_eq!(squircle_distance(0.0, f32::INFINITY, 1.0, 4.0), 0.0);
        assert_eq!(squircle_distance(0.0, 0.0, 0.0, 4.0), 0.0);
        assert_eq!(squircle_distance(0.0, 0.0, -1.0, 4.0), 0.0);
        assert_eq!(squircle_distance(0.0, 0.0, 1.0, 0.0), 0.0);
        assert_eq!(squircle_distance(0.0, 0.0, f32::NAN, 4.0), 0.0);
        let extreme = squircle_distance(2.0, 2.0, 1.0, 1.0e6);
        assert!(extreme.is_finite(), "field must stay finite: {extreme}");
    }

    /// PIN (REQ-441, geometry): the path's corner cubic must change with the
    /// smoothing factor and lose its endpoint curvature (G2). If the smoothing
    /// path is neutered — e.g. the handle offset is hard-coded to the circular
    /// constant — the midpoint and curvature assertions collapse. This is the
    /// GPU-independent half of the REQ-441 pin; the pixel half lives in
    /// `tests/measurement/smooth_corners.rs`.
    #[test]
    fn smooth_rounded_rect_path_corner_is_discriminating() {
        let path = smooth_rounded_rect_path(0.0, 0.0, 100.0, 80.0, 30.0, 0.0);
        let cubics = path
            .elements()
            .iter()
            .filter_map(|element| match element {
                PathEl::CurveTo(a, b, c) => Some((*a, *b, *c)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(cubics.len(), 4, "one cubic per corner");

        // Cubic midpoint x of the top-right corner (start = (70, 0)).
        let midpoint_x = |smoothing: f32| {
            let path = smooth_rounded_rect_path(0.0, 0.0, 100.0, 80.0, 30.0, smoothing);
            let PathEl::CurveTo(a, b, c) = path.elements()[2] else {
                panic!("expected a corner cubic")
            };
            let p0 = Point::new(70.0, 0.0);
            (p0.x + 3.0 * a.x + 3.0 * b.x + c.x) / 8.0
        };
        let circular = midpoint_x(0.0);
        let smoothed = midpoint_x(0.6);
        assert!(
            smoothed - circular > 2.5,
            "corner_smoothing 0.6 must push the corner outward: circular={circular} smoothed={smoothed}"
        );
        // Monotone across the full range, clamped outside it.
        assert!(corner_offset(1.0) > corner_offset(0.6));
        assert_eq!(corner_offset(-1.0), corner_offset(0.0));
        assert_eq!(corner_offset(2.0), corner_offset(1.0));
        assert_eq!(corner_offset(f32::NAN), corner_offset(0.0));

        // Circular corners have curvature 1/r at the straight-edge join;
        // full smoothing flattens it to (nearly) zero.
        assert!((corner_endpoint_curvature(30.0, 0.0) - 1.0 / 30.0).abs() <= 1e-3);
        // At 0.6 the curvature is already below a fifth of the circular value.
        assert!(corner_endpoint_curvature(30.0, 0.6) < 0.2 / 30.0);
        assert!(corner_endpoint_curvature(30.0, 1.0) < 1e-9);

        // Without smoothing the path is still a well-formed closed rounded rect.
        assert!(matches!(path.elements().first(), Some(PathEl::MoveTo(_))));
        assert!(matches!(path.elements().last(), Some(PathEl::ClosePath)));
    }

    /// Regression: per-corner radii that exceed the box must shrink like CSS
    /// `border-radius` does. `radius_*: full` produces `PILL_RADIUS`, and a
    /// 200x40 pill card used to keep a 40px corner on every corner, folding the
    /// outline back over itself instead of painting a pill.
    #[test]
    fn rounded_rect_path_radii_clamps_oversized_pill_radii() {
        let pill = rounded_rect_path_radii(0.0, 0.0, 200.0, 40.0, [65_535.0; 4], 0.0);
        let expected = rounded_rect_path_radii(0.0, 0.0, 200.0, 40.0, [20.0; 4], 0.0);
        assert_eq!(pill, expected);
    }

    /// Regression: only the overlapping pair shrinks, by a single common
    /// factor across every corner.
    #[test]
    fn rounded_rect_path_radii_shrinks_overlapping_pairs_together() {
        let path = rounded_rect_path_radii(0.0, 0.0, 200.0, 40.0, [40.0, 0.0, 0.0, 40.0], 0.0);
        let clamped = rounded_rect_path_radii(0.0, 0.0, 200.0, 40.0, [20.0, 0.0, 0.0, 20.0], 0.0);
        assert_eq!(path, clamped);
    }
}
