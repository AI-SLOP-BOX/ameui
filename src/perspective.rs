//! REQ-433 — opt-in 3-D perspective transform (`.perspective` / `.rotate_x` /
//! `.rotate_y`) as a **pure algorithm slice**.
//!
//! This module is the reusable, side-effect-free half of the requested modifier
//! trio. It provides:
//!
//! - [`Mat4`]: a 4x4 homogeneous transform with a perspective projection matrix
//!   ([`Mat4::perspective`]) that maps a 3-D surface point to screen coordinates
//!   via the perspective divide (`scale = d / (d - z)`).
//! - [`Perspective3D`]: the declarative modifier config (distance + two tilt
//!   angles, default = identity / opt-in). It projects a quad into a
//!   [`Trapezoid`] and hit-tests a screen point back into surface UV through a
//!   **projective (homography) inverse** — so a click on the tilted surface
//!   lands on the same logical place that was drawn there.
//! - [`Trapezoid`]: the four projected corners with width/height helpers. A
//!   `rotate_y(25°)` keystone makes the **top edge narrower than the bottom
//!   edge**; that shape (and the UV round-trip) is pinned in the tests below.
//!
//! Axis convention (named after the screen coordinate each tilt remaps):
//! `rotate_y` tilts in the Y–Z plane — the vertical / top-to-bottom keystone
//! used for card nod and modal rise (positive angle pushes the top **away**, so
//! the top narrows); `rotate_x` tilts in the X–Z plane — the horizontal /
//! left-to-right keystone (positive angle pushes the right edge away). Rotation
//! is about the rect centre; `+z` is toward the viewer and the screen plane is
//! `z = 0`. This is intentionally a *pure* module: no Vello paint, widget `View`
//! variant, event binding or `.ame` DSL wiring is performed here (all pending).

/// A finite screen-space point in pixels (absolute, top-left origin).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Euclidean distance to `other` (f64, so it cannot overflow to infinity
    /// for the coordinate magnitudes a UI rect uses).
    pub fn distance_to(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// Converts this point to [`vello::kurbo::Point`].
    pub fn to_kurbo(self) -> vello::kurbo::Point {
        vello::kurbo::Point::new(self.x, self.y)
    }

    /// Builds a [`Point`] from a [`vello::kurbo::Point`].
    pub fn from_kurbo(point: vello::kurbo::Point) -> Self {
        Self::new(point.x, point.y)
    }
}

impl From<Point> for vello::kurbo::Point {
    fn from(point: Point) -> Self {
        point.to_kurbo()
    }
}

impl From<vello::kurbo::Point> for Point {
    fn from(point: vello::kurbo::Point) -> Self {
        Self::from_kurbo(point)
    }
}

/// A point in the surface-centred 3-D frame: `x` right, `y` down, `z` toward the
/// viewer, with `(0, 0, 0)` at the rect centre on the projection plane.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Point3 {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self {
            x: if x.is_finite() { x } else { 0.0 },
            y: if y.is_finite() { y } else { 0.0 },
            z: if z.is_finite() { z } else { 0.0 },
        }
    }
}

/// Normalized surface coordinates: `u` runs 0->1 left-to-right, `v` runs 0->1
/// top-to-bottom. This is what a successful hit test reports back to a host.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Uv {
    pub u: f64,
    pub v: f64,
}

impl Uv {
    pub fn new(u: f64, v: f64) -> Self {
        Self { u, v }
    }

    /// True when both coordinates are inside the unit surface (with a tiny
    /// inclusive tolerance so an exact edge click is not lost to rounding).
    pub fn inside(self, eps: f64) -> bool {
        let eps = eps.max(0.0);
        (-eps..=1.0 + eps).contains(&self.u) && (-eps..=1.0 + eps).contains(&self.v)
    }
}

/// An axis-aligned layout rect in screen space (top-left origin), matching the
/// `x/y/width/height` a host already has from layout.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn center(self) -> Point {
        Point::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    /// Converts this rectangle to [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        vello::kurbo::Rect::from_origin_size((self.x, self.y), (self.width, self.height))
    }

    /// Builds a [`Rect`] from a [`vello::kurbo::Rect`].
    pub fn from_kurbo(rect: vello::kurbo::Rect) -> Self {
        Self::new(rect.x0, rect.y0, rect.width(), rect.height())
    }
}

impl From<Rect> for vello::kurbo::Rect {
    fn from(rect: Rect) -> Self {
        rect.to_kurbo()
    }
}

impl From<vello::kurbo::Rect> for Rect {
    fn from(rect: vello::kurbo::Rect) -> Self {
        Self::from_kurbo(rect)
    }
}

/// Row-major 4x4 homogeneous matrix. All math is `f64` so the perspective
/// divide and the 3x3 inverse stay accurate enough for a round-trip pin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4(pub [[f64; 4]; 4]);

impl Mat4 {
    pub const IDENTITY: Mat4 = Mat4([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);

    /// `self * rhs` (apply `rhs` first, then `self`).
    pub fn mul(&self, rhs: &Mat4) -> Mat4 {
        let mut out = [[0.0_f64; 4]; 4];
        for (i, out_row) in out.iter_mut().enumerate() {
            for (j, cell) in out_row.iter_mut().enumerate() {
                let mut sum = 0.0;
                for (k, rhs_row) in rhs.0.iter().enumerate() {
                    sum += self.0[i][k] * rhs_row[j];
                }
                *cell = sum;
            }
        }
        Mat4(out)
    }

    /// Perspective projection: viewer at `+z`, screen plane at `z = 0`.
    ///
    /// The bottom row is `[0, 0, -1/d, 1]`, so a point at depth `z` divides by
    /// `w = 1 - z/d` and lands at `scale = d/(d - z)` times its `x/y`. A
    /// non-finite or non-positive distance degrades to identity (orthographic),
    /// which keeps the operator total for bad host input.
    pub fn perspective(distance: f64) -> Mat4 {
        if !distance.is_finite() || distance <= 0.0 {
            return Mat4::IDENTITY;
        }
        let mut m = Mat4::IDENTITY;
        m.0[3][2] = -1.0 / distance;
        m
    }

    /// `rotate_x` modifier: tilt in the X–Z plane (horizontal keystone).
    /// Positive degrees push the right edge away.
    pub fn rotate_x(deg: f64) -> Mat4 {
        let a = if deg.is_finite() {
            deg.to_radians()
        } else {
            0.0
        };
        let (c, s) = (a.cos(), a.sin());
        Mat4([
            [c, 0.0, s, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [-s, 0.0, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// `rotate_y` modifier: tilt in the Y–Z plane (vertical keystone).
    /// Positive degrees push the top edge away, so the top narrows.
    pub fn rotate_y(deg: f64) -> Mat4 {
        let a = if deg.is_finite() {
            deg.to_radians()
        } else {
            0.0
        };
        let (c, s) = (a.cos(), a.sin());
        Mat4([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, c, -s, 0.0],
            [0.0, s, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Transform a homogeneous 4-vector.
    pub fn apply4(&self, p: [f64; 4]) -> [f64; 4] {
        let mut r = [0.0_f64; 4];
        for (dst, row) in r.iter_mut().zip(self.0.iter()) {
            for (&a, &b) in row.iter().zip(p.iter()) {
                *dst += a * b;
            }
        }
        r
    }

    /// Project a 3-D point to centre-relative screen coordinates.
    ///
    /// Returns `None` when the homogeneous `w` is zero/non-finite (point on or
    /// behind the projection plane) or the divided result is non-finite, so a
    /// degenerate transform can never produce a garbage hit region.
    pub fn project(&self, p: Point3) -> Option<Point> {
        let r = self.apply4([p.x, p.y, p.z, 1.0]);
        let w = r[3];
        // A non-positive `w` puts the point on/behind the eye plane; fail
        // closed so nothing behind the viewer is drawn or hit-tested.
        if !w.is_finite() || w <= 1e-12 {
            return None;
        }
        let x = r[0] / w;
        let y = r[1] / w;
        let out = Point::new(x, y);
        out.is_finite().then_some(out)
    }

    /// Invert the surface-plane sub-homography (the map `(x, y, 0) -> screen`
    /// implicitly defined by this matrix), returning the surface-centred
    /// `(x, y)` for a centre-relative screen point.
    ///
    /// The plane `z = 0` drops the third column, giving the 3x3 homography
    /// `[[m00, m01, m03], [m10, m11, m13], [m30, m31, m33]]`; its inverse maps a
    /// screen point back to the surface even under tilt + perspective.
    pub fn unproject_plane(&self, screen: Point) -> Option<Point> {
        let m = &self.0;
        let (a, b, c) = (m[0][0], m[0][1], m[0][3]);
        let (d, e, f) = (m[1][0], m[1][1], m[1][3]);
        let (g, h, i) = (m[3][0], m[3][1], m[3][3]);

        let c00 = e * i - f * h;
        let c01 = f * g - d * i;
        let c02 = d * h - e * g;
        let c10 = c * h - b * i;
        let c11 = a * i - c * g;
        let c12 = b * g - a * h;
        let c20 = b * f - c * e;
        let c21 = c * d - a * f;
        let c22 = a * e - b * d;

        let det = a * c00 + b * c01 + c * c02;
        if !det.is_finite() || det.abs() < 1e-12 {
            return None;
        }
        let inv = [
            [c00 / det, c10 / det, c20 / det],
            [c01 / det, c11 / det, c21 / det],
            [c02 / det, c12 / det, c22 / det],
        ];
        let sx = inv[0][0] * screen.x + inv[0][1] * screen.y + inv[0][2];
        let sy = inv[1][0] * screen.x + inv[1][1] * screen.y + inv[1][2];
        let sw = inv[2][0] * screen.x + inv[2][1] * screen.y + inv[2][2];
        if !sw.is_finite() || sw.abs() < 1e-12 {
            return None;
        }
        let out = Point::new(sx / sw, sy / sw);
        out.is_finite().then_some(out)
    }
}

/// Normalize a tilt angle: non-finite degrees become `0.0` (no tilt).
fn normalize_angle(deg: f64) -> f64 {
    if deg.is_finite() { deg } else { 0.0 }
}

/// Normalize a viewer distance: only finite, positive distances enable
/// perspective; everything else falls back to orthographic (`INFINITY`).
fn normalize_distance(distance: f64) -> f64 {
    if distance.is_finite() && distance > 0.0 {
        distance
    } else {
        f64::INFINITY
    }
}

/// Declarative modifier config. Default is fully opt-in: no perspective, no
/// tilt, i.e. an exact identity mapping (2-D rect drawn and hit-tested as-is).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Perspective3D {
    /// Viewer distance; `f64::INFINITY` means orthographic (no perspective).
    pub distance: f64,
    /// Horizontal / left-to-right keystone tilt, in degrees.
    pub rotate_x_deg: f64,
    /// Vertical / top-to-bottom keystone tilt, in degrees.
    pub rotate_y_deg: f64,
}

impl Default for Perspective3D {
    fn default() -> Self {
        Self::none()
    }
}

impl Perspective3D {
    /// Identity transform (the unmodified 2-D case).
    pub const fn none() -> Self {
        Self {
            distance: f64::INFINITY,
            rotate_x_deg: 0.0,
            rotate_y_deg: 0.0,
        }
    }

    /// All three modifiers at once (`.perspective(d).rotate_x(a).rotate_y(b)`).
    ///
    /// Non-finite/invalid inputs normalize to the identity values so a bad
    /// host animation clock can never produce a NaN transform.
    pub fn new(distance: f64, rotate_x_deg: f64, rotate_y_deg: f64) -> Self {
        Self {
            distance: normalize_distance(distance),
            rotate_x_deg: normalize_angle(rotate_x_deg),
            rotate_y_deg: normalize_angle(rotate_y_deg),
        }
    }

    /// Only `.perspective(distance)`.
    pub fn perspective(distance: f64) -> Self {
        Self {
            distance: normalize_distance(distance),
            ..Self::none()
        }
    }

    /// Only `.rotate_x(deg)`.
    pub fn rotate_x(deg: f64) -> Self {
        Self {
            rotate_x_deg: normalize_angle(deg),
            ..Self::none()
        }
    }

    /// Only `.rotate_y(deg)` (the top-narrowing keystone tilt).
    pub fn rotate_y(deg: f64) -> Self {
        Self {
            rotate_y_deg: normalize_angle(deg),
            ..Self::none()
        }
    }

    pub fn with_perspective(mut self, distance: f64) -> Self {
        self.distance = normalize_distance(distance);
        self
    }

    pub fn with_rotate_x(mut self, deg: f64) -> Self {
        self.rotate_x_deg = normalize_angle(deg);
        self
    }

    pub fn with_rotate_y(mut self, deg: f64) -> Self {
        self.rotate_y_deg = normalize_angle(deg);
        self
    }

    pub fn is_identity(self) -> bool {
        self.rotate_x_deg == 0.0
            && self.rotate_y_deg == 0.0
            && (!self.distance.is_finite() || self.distance <= 0.0)
    }

    /// Composite transform matrix `P * Rx * Ry`: the surface is tilted by
    /// `rotate_y` first, then `rotate_x`, then projected.
    pub fn matrix(self) -> Mat4 {
        let p = Mat4::perspective(self.distance);
        let rx = Mat4::rotate_x(self.rotate_x_deg);
        let ry = Mat4::rotate_y(self.rotate_y_deg);
        p.mul(&rx).mul(&ry)
    }

    /// Project a surface-centred 3-D point to centre-relative screen space.
    pub fn project_local(self, p: Point3) -> Option<Point> {
        self.matrix().project(p)
    }

    /// Convert a surface UV on `rect` to its absolute screen pixel.
    pub fn project_uv(self, rect: Rect, uv: Uv) -> Option<Point> {
        let local = Point3::new((uv.u - 0.5) * rect.width, (uv.v - 0.5) * rect.height, 0.0);
        let projected = self.project_local(local)?;
        let center = rect.center();
        Some(Point::new(center.x + projected.x, center.y + projected.y))
    }

    /// Project the four `rect` corners into a [`Trapezoid`] (corners in absolute
    /// screen space, order TL, TR, BR, BL).
    pub fn project_quad(self, rect: Rect) -> Option<Trapezoid> {
        if !rect.x.is_finite()
            || !rect.y.is_finite()
            || !rect.width.is_finite()
            || !rect.height.is_finite()
        {
            return None;
        }
        let tl = self.project_uv(rect, Uv::new(0.0, 0.0))?;
        let tr = self.project_uv(rect, Uv::new(1.0, 0.0))?;
        let br = self.project_uv(rect, Uv::new(1.0, 1.0))?;
        let bl = self.project_uv(rect, Uv::new(0.0, 1.0))?;
        Some(Trapezoid { tl, tr, br, bl })
    }

    /// Inverse hit test: an absolute screen point -> surface UV on `rect`.
    ///
    /// This uses the projective inverse of the same matrix used to draw, so a
    /// pixel on the tilted surface reports the UV that was rendered there.
    /// Returns `None` for degenerate matrices/rects, non-finite input, or points
    /// outside the unit surface.
    pub fn hit_test(self, rect: Rect, screen: Point) -> Option<Uv> {
        if !screen.is_finite()
            || !rect.width.is_finite()
            || !rect.height.is_finite()
            || rect.width <= 0.0
            || rect.height <= 0.0
        {
            return None;
        }
        let center = rect.center();
        let local_screen = Point::new(screen.x - center.x, screen.y - center.y);
        let matrix = self.matrix();
        let surface = matrix.unproject_plane(local_screen)?;
        matrix.project(Point3::new(surface.x, surface.y, 0.0))?;
        let uv = Uv::new(surface.x / rect.width + 0.5, surface.y / rect.height + 0.5);
        uv.inside(1e-9).then_some(uv)
    }
}

/// The projected quad. Corner order is TL, TR, BR, BL in absolute screen space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trapezoid {
    pub tl: Point,
    pub tr: Point,
    pub br: Point,
    pub bl: Point,
}

impl Trapezoid {
    /// Length of the top edge (TL -> TR).
    pub fn top_width(self) -> f64 {
        self.tl.distance_to(self.tr)
    }

    /// Length of the bottom edge (BL -> BR).
    pub fn bottom_width(self) -> f64 {
        self.bl.distance_to(self.br)
    }

    /// Length of the left edge (TL -> BL).
    pub fn left_height(self) -> f64 {
        self.tl.distance_to(self.bl)
    }

    /// Length of the right edge (TR -> BR).
    pub fn right_height(self) -> f64 {
        self.tr.distance_to(self.br)
    }

    /// True when opposite edges are unequal by more than `eps`, i.e. the
    /// perspective divide actually produced a keystone rather than a rectangle.
    pub fn is_trapezoid(self, eps: f64) -> bool {
        (self.top_width() - self.bottom_width()).abs() > eps
            || (self.left_height() - self.right_height()).abs() > eps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-8;
    const RECT: Rect = Rect {
        x: 40.0,
        y: 25.0,
        width: 200.0,
        height: 120.0,
    };

    /// PIN (REQ-433): `rotate_y(25°)` produces a real trapezoid with the **top
    /// narrower than the bottom** — the completion condition. Controls make the
    /// pin discriminating: at 0° the quad is an exact rectangle, at -25° the
    /// keystone flips (top wider), and the ratio sits in a physically plausible
    /// band (so a fixed/stub shape or the identity matrix fails).
    #[test]
    fn pin_rotate_y_produces_top_narrow_trapezoid() {
        let tilted = Perspective3D::new(300.0, 0.0, 25.0)
            .project_quad(RECT)
            .expect("projection must succeed");
        let top = tilted.top_width();
        let bottom = tilted.bottom_width();
        assert!(
            top < bottom - 1.0,
            "top edge must be narrower: top={top}, bottom={bottom}"
        );
        let ratio = top / bottom;
        assert!(
            (0.80..0.90).contains(&ratio),
            "perspective keystone ratio out of band: {ratio}"
        );
        assert!(tilted.is_trapezoid(0.5));

        // Control: no tilt => perfect rectangle (width/height preserved).
        let flat = Perspective3D::perspective(300.0)
            .project_quad(RECT)
            .unwrap();
        assert!((flat.top_width() - RECT.width).abs() < EPS);
        assert!((flat.bottom_width() - RECT.width).abs() < EPS);
        assert!(!flat.is_trapezoid(EPS));

        // Control: negative tilt mirrors the keystone.
        let mirrored = Perspective3D::new(300.0, 0.0, -25.0)
            .project_quad(RECT)
            .unwrap();
        assert!(mirrored.top_width() > mirrored.bottom_width() + 1.0);
    }

    /// PIN (REQ-433): hit-testing happens in the **tilted surface coordinates**.
    /// A screen pixel produced by projecting a UV must hit-test back to that UV
    /// through the projective inverse. A naive axis-aligned (untilted) inverse
    /// would miss these, so this discriminates a real inverse from a stub.
    #[test]
    fn pin_hit_test_round_trip_on_tilted_surface() {
        let configs = [
            Perspective3D::new(300.0, 0.0, 25.0),
            Perspective3D::new(280.0, 18.0, 25.0),
            Perspective3D::perspective(400.0), // keystone-free control
        ];
        let samples = [
            Uv::new(0.5, 0.5),
            Uv::new(0.25, 0.25),
            Uv::new(0.8, 0.7),
            Uv::new(0.0, 0.0),
            Uv::new(1.0, 1.0),
        ];
        for cfg in configs {
            for uv in samples {
                let screen = cfg.project_uv(RECT, uv).expect("project");
                let hit = cfg.hit_test(RECT, screen).expect("hit");
                assert!(
                    (hit.u - uv.u).abs() < 1e-9 && (hit.v - uv.v).abs() < 1e-9,
                    "cfg={cfg:?} uv={uv:?} -> screen={screen:?} -> hit={hit:?}"
                );
            }
        }
    }

    /// PIN (REQ-433): the perspective matrix matches the closed-form divide
    /// `scale = d / (d - z)` for points in front of, on, and behind the plane.
    #[test]
    fn pin_perspective_matrix_matches_closed_form() {
        let d = 600.0;
        let m = Mat4::perspective(d);
        for z in [-120.0, 0.0, 90.0] {
            let p = m.project(Point3::new(30.0, 40.0, z)).unwrap();
            let scale = d / (d - z);
            assert!((p.x - 30.0 * scale).abs() < EPS);
            assert!((p.y - 40.0 * scale).abs() < EPS);
        }
        // Points exactly on/behind the eye plane fail closed.
        assert!(m.project(Point3::new(0.0, 0.0, d)).is_none());
        assert!(m.project(Point3::new(0.0, 0.0, 2.0 * d)).is_none());

        // Identity config is an exact 2-D mapping (opt-in, no side effects).
        assert!(Perspective3D::default().is_identity());
        let id = Perspective3D::none();
        let uv = Uv::new(0.3, 0.6);
        let screen = id.project_uv(RECT, uv).unwrap();
        assert!((screen.x - (RECT.x + uv.u * RECT.width)).abs() < EPS);
        assert!((screen.y - (RECT.y + uv.v * RECT.height)).abs() < EPS);
        assert_eq!(id.hit_test(RECT, screen), Some(uv));
    }

    /// PIN (REQ-433): `rotate_x` is an independent horizontal keystone — it
    /// changes the left/right edge heights but leaves top/bottom widths equal,
    /// proving the two modifiers are distinct real transforms.
    #[test]
    fn pin_rotate_x_is_independent_horizontal_keystone() {
        let quad = Perspective3D::new(320.0, 25.0, 0.0)
            .project_quad(RECT)
            .unwrap();
        assert!(
            quad.left_height() > quad.right_height() + 1.0,
            "right edge recedes under +rotate_x"
        );
        assert!((quad.top_width() - quad.bottom_width()).abs() < EPS);
        // And the rotated surface still round-trips in its own coordinates.
        let uv = Uv::new(0.9, 0.1);
        let cfg = Perspective3D::new(320.0, 25.0, 0.0);
        let hit = cfg
            .hit_test(RECT, cfg.project_uv(RECT, uv).unwrap())
            .unwrap();
        assert!((hit.u - uv.u).abs() < 1e-9 && (hit.v - uv.v).abs() < 1e-9);
    }

    /// PIN (REQ-433): hit testing is total — outside points, non-finite input,
    /// degenerate rects and non-finite tilt/distance never panic or report a hit.
    #[test]
    fn pin_hit_test_rejects_invalid_input() {
        let cfg = Perspective3D::new(300.0, 0.0, 25.0);
        assert!(
            cfg.hit_test(RECT, Point::new(RECT.x - 1000.0, RECT.y))
                .is_none()
        );
        assert!(cfg.hit_test(RECT, Point::new(f64::NAN, 0.0)).is_none());
        assert!(cfg.hit_test(RECT, Point::new(f64::INFINITY, 0.0)).is_none());
        assert!(
            cfg.hit_test(Rect::new(0.0, 0.0, 0.0, 10.0), Point::default())
                .is_none()
        );
        assert!(
            cfg.project_quad(Rect::new(f64::NAN, 0.0, 1.0, 1.0))
                .is_none()
        );

        // Non-finite angles/distance normalize to identity and stay round-trippable.
        let bad = Perspective3D::new(f64::NAN, f64::INFINITY, f64::NAN);
        assert!(bad.is_identity());
        let uv = Uv::new(0.4, 0.4);
        let screen = bad.project_uv(RECT, uv).unwrap();
        assert_eq!(bad.hit_test(RECT, screen), Some(uv));
    }
}
