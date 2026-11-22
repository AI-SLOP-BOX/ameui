//! REQ-362 — GPU SDF shape boolean ops + smooth union (pure algorithm slice).
//!
//! This is the self-contained, deterministic, side-effect-free core of signed
//! distance field (SDF) shape booleans. It is **opt-in**: nothing here is wired
//! into a Vello scene, a GPU texture / WGSL paint pass, the widget tree or the
//! `.ame` DSL. Those host integrations (including any real GPU texture wiring
//! that evaluates these fields per-pixel on the device) remain pending — see
//! the residual note at the end of this module.
//!
//! The field convention is the standard one: **negative inside, zero on the
//! boundary, positive outside**, measured in world units. Shapes are circles
//! and axis-aligned boxes; booleans are the classic scalar combinations
//! (`union = min`, `subtract = max(a, -b)`, `intersect = max`), and the smooth
//! union is Inigo Quilez's polynomial smooth-min:
//!
//! ```text
//! h = clamp(0.5 + 0.5 * (b - a) / k, 0, 1)
//! smooth_union(a, b, k) = mix(b, a, h) - k * h * (1 - h)
//! ```
//!
//! Two properties make the pins discriminating:
//!
//! * `smooth_union <= min` everywhere, with equality only far from the seam,
//!   and it bottoms out at exactly `min - k/4` where `a == b`. That negative
//!   bulge bridges a gap that a hard `min` leaves open, so two circles that
//!   hard-union into two disconnected regions smooth-union into **one**.
//! * The subtraction/intersection operators differ by a sign on `b`, so they
//!   classify points in the overlap band of two shapes oppositely.
//!
//! [`Transform`] carries a similarity (translate + rotate + uniform scale);
//! evaluating a transformed shape applies the *inverse* to the sample point
//! and rescales the distance, which keeps the result a true distance.
//! [`SdfExpr`] composes shapes, transforms, clips and booleans into a tree that
//! can be sampled by [`sdf_expr_at`]. All public inputs are sanitized so every
//! emitted distance / normal / coverage is finite and bounded.

/// Largest magnitude accepted for a world coordinate before clamping.
const MAX_COORD: f32 = 1.0e6;
/// Largest magnitude accepted for an emitted distance before clamping.
const MAX_DIST: f32 = 1.0e7;
/// Smallest positive step used by numerical normals before falling back.
const MIN_EPS: f32 = 1.0e-6;

/// Clamp a scalar to `[-limit, limit]`, mapping NaN to `0.0`.
#[inline]
fn finite(value: f32, limit: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(-limit, limit)
    }
}

/// Clamp a scalar to `[0, limit]`, mapping NaN to `0.0`.
#[inline]
fn finite_nonneg(value: f32, limit: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, limit)
    }
}

/// A signed distance primitive in world space.
///
/// Coordinates, radii and half-extents are sanitized on construction, so a
/// hand-built shape with NaN/infinite fields still evaluates to a finite
/// distance through [`sdf_at`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SdfShape {
    /// Circle centred at `(cx, cy)` with the given radius.
    Circle {
        cx: f32,
        cy: f32,
        radius: f32,
    },
    /// Axis-aligned box centred at `(cx, cy)` with the given half-extents.
    Box {
        cx: f32,
        cy: f32,
        half_x: f32,
        half_y: f32,
    },
}

impl SdfShape {
    /// Circle at `(cx, cy)` with `radius`.
    pub fn circle(cx: f32, cy: f32, radius: f32) -> Self {
        Self::Circle {
            cx: finite(cx, MAX_COORD),
            cy: finite(cy, MAX_COORD),
            radius: finite_nonneg(radius, MAX_COORD),
        }
    }

    /// Axis-aligned box at `(cx, cy)` with half-extents `(half_x, half_y)`.
    pub fn box2d(cx: f32, cy: f32, half_x: f32, half_y: f32) -> Self {
        Self::Box {
            cx: finite(cx, MAX_COORD),
            cy: finite(cy, MAX_COORD),
            half_x: finite_nonneg(half_x, MAX_COORD),
            half_y: finite_nonneg(half_y, MAX_COORD),
        }
    }
}

/// Signed distance from `(x, y)` to `shape`: negative inside, zero on the
/// boundary, positive outside. Always finite and clamped to `[-MAX_DIST,
/// MAX_DIST]`, even for non-finite inputs (they are sanitized first).
pub fn sdf_at(shape: SdfShape, x: f32, y: f32) -> f32 {
    let (x, y) = (finite(x, MAX_COORD), finite(y, MAX_COORD));
    match shape {
        // Re-sanitize so a hand-built struct literal cannot smuggle in NaN.
        SdfShape::Circle { cx, cy, radius } => {
            let cx = finite(cx, MAX_COORD);
            let cy = finite(cy, MAX_COORD);
            let radius = finite_nonneg(radius, MAX_COORD);
            let dx = x - cx;
            let dy = y - cy;
            finite((dx * dx + dy * dy).sqrt() - radius, MAX_DIST)
        }
        SdfShape::Box {
            cx,
            cy,
            half_x,
            half_y,
        } => {
            let cx = finite(cx, MAX_COORD);
            let cy = finite(cy, MAX_COORD);
            let half_x = finite_nonneg(half_x, MAX_COORD);
            let half_y = finite_nonneg(half_y, MAX_COORD);
            let qx = (x - cx).abs() - half_x;
            let qy = (y - cy).abs() - half_y;
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let inside = qx.max(qy).min(0.0);
            finite(outside + inside, MAX_DIST)
        }
    }
}

/// Union of two distance fields: `min(a, b)`.
#[inline]
pub fn op_union(a: f32, b: f32) -> f32 {
    finite(a, MAX_DIST).min(finite(b, MAX_DIST))
}

/// Subtraction `a - b`: `max(a, -b)` (inside `a` but outside `b`).
#[inline]
pub fn op_subtract(a: f32, b: f32) -> f32 {
    finite(a, MAX_DIST).max(-finite(b, MAX_DIST))
}

/// Intersection of two distance fields: `max(a, b)`.
#[inline]
pub fn op_intersect(a: f32, b: f32) -> f32 {
    finite(a, MAX_DIST).max(finite(b, MAX_DIST))
}

/// Polynomial smooth union (smooth minimum) with blending radius `k`.
///
/// Satisfies `min(a,b) - k/4 <= result <= min(a,b)`, with equality to `min`
/// when `k <= 0` or the two fields are `k` or more apart. The `- k*h*(1-h)`
/// term is the negative bulge that fuses nearby fields into one contour.
pub fn op_smooth_union(a: f32, b: f32, k: f32) -> f32 {
    let a = finite(a, MAX_DIST);
    let b = finite(b, MAX_DIST);
    let k = finite_nonneg(k, MAX_DIST);
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    let mixed = b + (a - b) * h; // == mix(b, a, h)
    finite(mixed - k * h * (1.0 - h), MAX_DIST)
}

/// A 2-D similarity transform mapping local shape space to world space:
/// `world = scale * R(rotation) * local + (tx, ty)`.
///
/// `scale` is sanitized to a positive finite value on every use, so a zero or
/// non-finite scale never causes a division by zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub tx: f32,
    pub ty: f32,
    /// Rotation in radians.
    pub rotation: f32,
    pub scale: f32,
}

impl Transform {
    /// Identity transform.
    pub fn identity() -> Self {
        Self {
            tx: 0.0,
            ty: 0.0,
            rotation: 0.0,
            scale: 1.0,
        }
    }

    /// Pure translation by `(tx, ty)`.
    pub fn translate(tx: f32, ty: f32) -> Self {
        Self {
            tx: finite(tx, MAX_COORD),
            ty: finite(ty, MAX_COORD),
            ..Self::identity()
        }
    }

    /// Pure uniform scale.
    pub fn scale(scale: f32) -> Self {
        Self {
            scale: Self::clean_scale(scale),
            ..Self::identity()
        }
    }

    /// Pure rotation (radians).
    pub fn rotate(rotation: f32) -> Self {
        Self {
            rotation: finite(rotation, MAX_COORD),
            ..Self::identity()
        }
    }

    /// Compose two transforms so `compose(outer, inner)(p) == outer(inner(p))`.
    pub fn compose(outer: Self, inner: Self) -> Self {
        let scale = Self::clean_scale(outer.scale * inner.scale);
        let (c, s) = (outer.rotation.cos(), outer.rotation.sin());
        Self {
            scale,
            rotation: finite(outer.rotation + inner.rotation, MAX_COORD),
            tx: finite(outer.tx + outer.scale * (c * inner.tx - s * inner.ty), MAX_COORD),
            ty: finite(outer.ty + outer.scale * (s * inner.tx + c * inner.ty), MAX_COORD),
        }
    }

    #[inline]
    fn clean_scale(scale: f32) -> f32 {
        let scale = finite(scale, MAX_COORD);
        if scale > 0.0 { scale } else { 1.0 }
    }

    /// Map a world point into local shape space (the inverse transform).
    pub fn to_local(&self, x: f32, y: f32) -> (f32, f32) {
        let (c, s) = (self.rotation.cos(), self.rotation.sin());
        let dx = finite(x, MAX_COORD) - self.tx;
        let dy = finite(y, MAX_COORD) - self.ty;
        let inv = 1.0 / Self::clean_scale(self.scale);
        (
            finite((c * dx + s * dy) * inv, MAX_COORD),
            finite((-s * dx + c * dy) * inv, MAX_COORD),
        )
    }

    /// Map a local shape-space point into world space (the forward transform).
    pub fn to_world(&self, lx: f32, ly: f32) -> (f32, f32) {
        let (c, s) = (self.rotation.cos(), self.rotation.sin());
        let scale = Self::clean_scale(self.scale);
        (
            finite((c * lx - s * ly) * scale + self.tx, MAX_COORD),
            finite((s * lx + c * ly) * scale + self.ty, MAX_COORD),
        )
    }

    /// Rescale a local distance into world units. A similarity scales all
    /// distances uniformly, so this keeps [`SdfExpr`] fields metric-correct.
    #[inline]
    pub fn map_distance(&self, local_distance: f32) -> f32 {
        finite(local_distance * Self::clean_scale(self.scale), MAX_DIST)
    }
}

/// A composable signed-distance expression tree.
///
/// Lets callers nest transforms, clips and booleans and sample the result as a
/// single field with [`sdf_expr_at`]. This is the CPU reference for the kind of
/// field a GPU shader would assemble from the same primitives.
#[derive(Debug, Clone)]
pub enum SdfExpr {
    /// A single primitive shape.
    Shape(SdfShape),
    /// Evaluate `child` in the local space of `transform`.
    Transform {
        child: Box<SdfExpr>,
        transform: Transform,
    },
    /// Intersect `child` with a clip shape (keep only the part inside `clip`).
    Clip {
        child: Box<SdfExpr>,
        clip: SdfShape,
    },
    Union(Box<SdfExpr>, Box<SdfExpr>),
    Subtract(Box<SdfExpr>, Box<SdfExpr>),
    Intersect(Box<SdfExpr>, Box<SdfExpr>),
    SmoothUnion {
        a: Box<SdfExpr>,
        b: Box<SdfExpr>,
        k: f32,
    },
}

impl SdfExpr {
    /// Leaf expression for a shape.
    pub fn shape(shape: SdfShape) -> Self {
        Self::Shape(shape)
    }

    /// Wrap `self` in a transform.
    pub fn transformed(self, transform: Transform) -> Self {
        Self::Transform {
            child: Box::new(self),
            transform,
        }
    }

    /// Clip `self` to the given shape (intersection).
    pub fn clipped(self, clip: SdfShape) -> Self {
        Self::Clip {
            child: Box::new(self),
            clip,
        }
    }
}

/// Sample a composed [`SdfExpr`] field at a world point. Always finite.
pub fn sdf_expr_at(expr: &SdfExpr, x: f32, y: f32) -> f32 {
    match expr {
        SdfExpr::Shape(shape) => sdf_at(*shape, x, y),
        SdfExpr::Transform { child, transform } => {
            let (lx, ly) = transform.to_local(x, y);
            transform.map_distance(sdf_expr_at(child, lx, ly))
        }
        SdfExpr::Clip { child, clip } => op_intersect(sdf_expr_at(child, x, y), sdf_at(*clip, x, y)),
        SdfExpr::Union(a, b) => op_union(sdf_expr_at(a, x, y), sdf_expr_at(b, x, y)),
        SdfExpr::Subtract(a, b) => op_subtract(sdf_expr_at(a, x, y), sdf_expr_at(b, x, y)),
        SdfExpr::Intersect(a, b) => op_intersect(sdf_expr_at(a, x, y), sdf_expr_at(b, x, y)),
        SdfExpr::SmoothUnion { a, b, k } => {
            op_smooth_union(sdf_expr_at(a, x, y), sdf_expr_at(b, x, y), *k)
        }
    }
}

/// Outward unit normal of an arbitrary scalar field at `(x, y)`, estimated
/// with central differences of step `eps`. Degenerate (zero-length) gradients
/// fall back to `(1, 0)` so the result is always a finite unit vector.
///
/// `field` is any `Fn(x, y) -> distance`, so this works on raw shapes, composed
/// [`SdfExpr`] trees and boolean fields alike.
pub fn normal_at<F: Fn(f32, f32) -> f32>(field: F, x: f32, y: f32, eps: f32) -> (f32, f32) {
    let eps = finite(eps, MAX_COORD);
    let eps = if eps.abs() < MIN_EPS { MIN_EPS } else { eps };
    let (x, y) = (finite(x, MAX_COORD), finite(y, MAX_COORD));
    let gx = (field(x + eps, y) - field(x - eps, y)) / (2.0 * eps);
    let gy = (field(x, y + eps) - field(x, y - eps)) / (2.0 * eps);
    let len = (gx * gx + gy * gy).sqrt();
    if !len.is_finite() || len <= MIN_EPS {
        return (1.0, 0.0);
    }
    (finite(gx / len, 1.0), finite(gy / len, 1.0))
}

/// Anti-aliased coverage in `0..=1` from a signed distance and the pixel width
/// of the transition. Coverage is `0.5` exactly on the boundary, `1` at or
/// inside `width/2` past it and `0` at or beyond `width/2` outside. A
/// non-positive `width` degenerates to a hard step at distance `0`.
pub fn anti_alias(distance: f32, pixel_width: f32) -> f32 {
    let distance = finite(distance, MAX_DIST);
    let width = finite_nonneg(pixel_width, MAX_DIST);
    if width <= 0.0 {
        return if distance <= 0.0 { 1.0 } else { 0.0 };
    }
    (0.5 - distance / width).clamp(0.0, 1.0)
}

/// True when a signed distance is inside (on or behind the zero contour).
#[inline]
pub fn is_inside(distance: f32) -> bool {
    finite(distance, MAX_DIST) <= 0.0
}

/// Rectangular sampling grid over world space; each cell is sampled at its
/// centre. Mirrors the grid used by the metaball slice so the two can be
/// compared on the same raster.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SdfGrid {
    pub width: u32,
    pub height: u32,
    /// World coordinate of the top-left cell's corner.
    pub origin_x: f32,
    pub origin_y: f32,
    /// World size of one cell, sanitized positive on construction.
    pub cell: f32,
}

impl SdfGrid {
    /// Unit-cell grid with origin `(0, 0)`.
    pub fn new(width: u32, height: u32) -> Self {
        Self::with_cell(width, height, 0.0, 0.0, 1.0)
    }

    /// Grid with an explicit origin and cell size.
    pub fn with_cell(width: u32, height: u32, origin_x: f32, origin_y: f32, cell: f32) -> Self {
        let cell = finite(cell, MAX_COORD);
        Self {
            width,
            height,
            origin_x: finite(origin_x, MAX_COORD),
            origin_y: finite(origin_y, MAX_COORD),
            cell: if cell > 0.0 { cell } else { 1.0 },
        }
    }

    /// World coordinate of the centre of cell `(px, py)`.
    #[inline]
    pub fn world_at(&self, px: u32, py: u32) -> (f32, f32) {
        (
            self.origin_x + (px as f32 + 0.5) * self.cell,
            self.origin_y + (py as f32 + 0.5) * self.cell,
        )
    }

    /// Total cell count (`width * height`, saturating).
    pub fn len(&self) -> usize {
        (self.width as usize).saturating_mul(self.height as usize)
    }

    /// Whether the grid has no cells.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Sample an arbitrary field at every cell centre of `grid` (row-major).
pub fn rasterize<F: Fn(f32, f32) -> f32>(grid: &SdfGrid, field: F) -> Vec<f32> {
    let mut out = Vec::with_capacity(grid.len());
    for py in 0..grid.height {
        for px in 0..grid.width {
            let (wx, wy) = grid.world_at(px, py);
            out.push(field(wx, wy));
        }
    }
    out
}

/// Inside mask of a distance raster (row-major): `true` where `is_inside`.
pub fn classify(distance_raster: &[f32]) -> Vec<bool> {
    distance_raster.iter().map(|d| is_inside(*d)).collect()
}

/// Sizes of the 4-connected inside regions of a row-major mask.
///
/// Orthogonally adjacent inside cells belong to the same region; diagonal
/// touches do not. Uses an iterative flood fill (no recursion), so it is safe
/// on large rasters and treats out-of-range cells as outside.
pub fn connected_components_4(mask: &[bool], width: u32, height: u32) -> Vec<usize> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let mut visited = vec![false; w.saturating_mul(h)];
    let mut out = Vec::new();
    for start_y in 0..h {
        for start_x in 0..w {
            let start = start_y * w + start_x;
            if !mask.get(start).copied().unwrap_or(false) || visited[start] {
                continue;
            }
            let mut stack = vec![start];
            visited[start] = true;
            let mut size = 0usize;
            while let Some(idx) = stack.pop() {
                size += 1;
                let cx = idx % w;
                let cy = idx / w;
                let mut push = |nx: usize, ny: usize| {
                    let ni = ny * w + nx;
                    if !visited[ni] && mask.get(ni).copied().unwrap_or(false) {
                        visited[ni] = true;
                        stack.push(ni);
                    }
                };
                if cx > 0 {
                    push(cx - 1, cy);
                }
                if cx + 1 < w {
                    push(cx + 1, cy);
                }
                if cy > 0 {
                    push(cx, cy - 1);
                }
                if cy + 1 < h {
                    push(cx, cy + 1);
                }
            }
            out.push(size);
        }
    }
    out
}

#[cfg(test)]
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
        assert!(!is_inside(sample(&inter, 0.0, 0.0)), "intersect excludes A-only");
        assert!(is_inside(sample(&sub_ab, 0.0, 0.0)), "A-B keeps A-only");

        // Overlap point (midpoint x=6): inside both.
        assert!(is_inside(sample(&inter, 6.0, 0.0)), "intersect keeps overlap");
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
        assert!((hard_mid - 1.0).abs() < EPS, "hard gap should be +1: {hard_mid}");
        assert!(smooth_mid < 0.0, "smooth union must bridge below zero: {smooth_mid}");
        assert!(smooth_mid < hard_mid);

        // Maximum signed distance along the centre-to-centre junction segment.
        let junction_max_hard = sample_line_max(hard, -11.0, 0.0, 11.0, 0.0, 221);
        let junction_max_smooth = sample_line_max(smooth, -11.0, 0.0, 11.0, 0.0, 221);
        assert!(junction_max_hard > 0.0, "hard junction has a gap: {junction_max_hard}");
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
        assert_eq!(hard_components.len(), 2, "hard union must be two regions: {hard_components:?}");
        assert_eq!(smooth_components.len(), 1, "smooth union must be one region: {smooth_components:?}");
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
        assert!((nx - 1.0).abs() < 0.01 && ny.abs() < 0.01, "normal at +x: {nx},{ny}");
        let (nx, ny) = normal_at(field, 0.0, 10.0, 0.01);
        assert!((ny - 1.0).abs() < 0.01 && nx.abs() < 0.01, "normal at +y: {nx},{ny}");
        let (nx, ny) = normal_at(field, -10.0, 0.0, 0.01);
        assert!((nx + 1.0).abs() < 0.01 && ny.abs() < 0.01, "normal at -x: {nx},{ny}");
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
        assert!(is_inside(sdf_expr_at(&clipped, 7.0, 0.0)), "inside circle and box");
        assert!(!is_inside(sdf_expr_at(&clipped, 15.0, 0.0)), "inside circle, outside box");
        assert!(!is_inside(sdf_expr_at(&clipped, 0.0, 15.0)), "outside box vertically");

        let hostile = SdfShape::Circle {
            cx: f32::NAN,
            cy: f32::INFINITY,
            radius: f32::NAN,
        };
        for v in [f32::NAN, f32::INFINITY, -f32::INFINITY, 0.0, 12.0] {
            let d = sdf_at(hostile, v, v);
            assert!(d.is_finite() && d.abs() <= MAX_DIST, "sdf={d}");
        }
        let degenerate = SdfExpr::shape(SdfShape::circle(0.0, 0.0, 5.0))
            .transformed(Transform::scale(f32::NAN));
        let d = sdf_expr_at(&degenerate, 0.0, 0.0);
        assert!(d.is_finite(), "degenerate transform must stay finite: {d}");
        assert!(normal_at(|x, y| sdf_expr_at(&degenerate, x, y), 0.0, 0.0, f32::NAN).0.is_finite());
    }
}

// Residual (REQ-362): this is the CPU-side pure reference only. There is no
// GPU texture allocation / WGSL paint pass / Vello scene wiring, no widget or
// `.ame` DSL surface, and no upload of these fields to device buffers yet.
// A future host integration can evaluate the same `op_*` formulas per-pixel
// on the GPU; that work is intentionally out of scope for this slice.
