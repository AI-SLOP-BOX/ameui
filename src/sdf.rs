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
    Circle { cx: f32, cy: f32, radius: f32 },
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
        let outer_scale = Self::clean_scale(outer.scale);
        let inner_scale = Self::clean_scale(inner.scale);
        let scale = Self::clean_scale(outer_scale * inner_scale);
        let (c, s) = (outer.rotation.cos(), outer.rotation.sin());
        Self {
            scale,
            rotation: finite(outer.rotation + inner.rotation, MAX_COORD),
            tx: finite(
                outer.tx + outer_scale * (c * inner.tx - s * inner.ty),
                MAX_COORD,
            ),
            ty: finite(
                outer.ty + outer_scale * (s * inner.tx + c * inner.ty),
                MAX_COORD,
            ),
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
        SdfExpr::Clip { child, clip } => {
            op_intersect(sdf_expr_at(child, x, y), sdf_at(*clip, x, y))
        }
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
        let origin_x = if self.origin_x.is_finite() {
            self.origin_x
        } else {
            0.0
        };
        let origin_y = if self.origin_y.is_finite() {
            self.origin_y
        } else {
            0.0
        };
        let cell = if self.cell.is_finite() && self.cell > 0.0 {
            self.cell
        } else {
            1.0
        };
        (
            origin_x + (px as f32 + 0.5) * cell,
            origin_y + (py as f32 + 0.5) * cell,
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
    if w == 0 || h == 0 || mask.is_empty() {
        return Vec::new();
    }
    let limit = w.saturating_mul(h).min(mask.len());
    let mut visited = vec![false; limit];
    let mut out = Vec::new();
    for start_y in 0..h {
        let row_start = start_y.saturating_mul(w);
        if row_start >= limit {
            break;
        }
        for start_x in 0..w {
            let start = row_start + start_x;
            if start >= limit {
                break;
            }
            if !mask[start] || visited[start] {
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
                    if ni < limit && !visited[ni] && mask[ni] {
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
#[path = "sdf_tests.rs"]
mod sdf_tests;
